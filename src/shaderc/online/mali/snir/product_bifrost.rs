// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A GLES2 program compiled for an arch-7 Mali (Bifrost, the Mali-G31) in
//! the product (feature `mali-bifrost`; docs/notes/mali-arch7-backend.md,
//! stage 6): both stages through the product's translation
//! ([`super::product`]: our front end with the program's attribute map, the
//! link's varying places from both modules, the translation to the `ssa`
//! point), the arch-7 pass pipeline (`pipeline::vertex` for each IDVS
//! variant, `pipeline::fragment_and_layout`) and [`compile_bifrost`], three
//! runs each from fresh translations as the measures and Mesa make them
//! (bifrost_tri_tests.rs, whose steps these are). The varying variant takes
//! the FAU layout the position variant left (bifrost_compile.c:4351-4352).
//!
//! Next to the bytes, [`BifrostProgram`] holds what the arch-7 frame builder
//! (src/mali/jm/) reads of Mesa's `pan_shader_info`, each from the compile
//! or the pipeline that makes it, as bifrost_tri_tests.rs gathers them for
//! a bundle (that file says where in Mesa each comes from): the compile's
//! fields, the position program's padded size as the varying program's
//! offset, the sysval tables and `ubo_count`, the attribute records, the
//! vertex shader's varying layout with `generic_size_B`, the fragment
//! shader's varying loads and its flags of `pan_shader_update_info`.
//!
//! What the frame builder does not feed yet is refused by name here: a
//! texture look-up, a load of a uniform buffer other than the sysvals', a
//! point size store, a special or buffer varying load, a hole in the
//! fragment shader's varying indices.

extern crate alloc;

use alloc::vec::Vec;

use yakogl_mali_bi_ir::early::{FauLayout, MessagePreload};

/// BIR's message preload, as [`BifrostFragment::messages`] holds it.
pub use yakogl_mali_bi_ir::early::MessagePreload as BiMessagePreload;

use super::compile_bifrost::{compile_bifrost, Compiled};
use super::io_link::VaryingLink;
use super::io_vs::{self, VaryingSection};
use super::link_varyings::{Place, Placement};
use super::pipeline::{self, FragmentOptions, Options, Variant};
use super::product::{at_ssa, front, precisions, Fp16, Sources};
use super::select_bifrost::{self, Idvs};
use super::{mode, AluType, InstrId, Kind, NirIndex, NirIntrinsic, PassError, Shader};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

type R<T> = Result<T, PassError>;

const PASS: &str = "the product's Bifrost program";

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oom<E>(_: E) -> PassError {
    PassError::Mali(super::super::MaliError::OutOfScratch)
}

/// `FRAG_RESULT_DEPTH`, `_STENCIL`, `_SAMPLE_MASK` (shader_enums.h).
const FRAG_RESULT_DEPTH: u32 = 0;
const FRAG_RESULT_STENCIL: u32 = 1;
const FRAG_RESULT_SAMPLE_MASK: u32 = 3;

/// `VERT_ATTRIB_GENERIC0` (shader_enums.h): a GL attribute location's
/// `VERT_ATTRIB_*` slot is this plus the location.
pub const VERT_ATTRIB_GENERIC0: u8 = 15;

/// What both stages carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BifrostStage {
    /// The program's bytes, with the compile's prefetch padding.
    pub code: Vec<u8>,
    pub work_reg_count: u32,
    pub preload: u64,
    pub tls_size: u32,
    /// `info.fau`: each pushed word's (UBO, byte offset).
    pub fau: Vec<(u16, u16)>,
    /// The sysval table (`PAN_SYSVAL_*`).
    pub sysvals: Vec<u32>,
    /// `info->ubo_count`.
    pub ubo_count: u32,
}

/// A slot of the vertex shader's varying layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VsVarying {
    /// `VARYING_SLOT_POS`, the position buffer.
    Position,
    /// A generic varying in the general buffer: its `gl_varying_slot`,
    /// type, components and byte offset.
    Generic { location: u8, alu_type: AluType, ncomps: u8, offset: u32 },
}

/// The vertex shader: the position program with the varying program
/// after it in one binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BifrostVertex {
    pub stage: BifrostStage,
    /// The varying program: (offset in `stage.code`, `work_reg_count`,
    /// `preload`), when it has bytes (`vs.secondary_enable`).
    pub secondary: Option<(u32, u32, u64)>,
    /// Attribute record r's `VERT_ATTRIB_*` slot, records from 0.
    pub attributes: Vec<u8>,
    /// The varying layout, slot by slot.
    pub varyings: Vec<VsVarying>,
    /// `generic_size_B`: the general buffer's bytes a vertex.
    pub generic_size: u32,
}

/// The fragment shader.
#[derive(Clone, Debug)]
pub struct BifrostFragment {
    pub stage: BifrostStage,
    /// Each varying index it loads: (`gl_varying_slot`, type).
    pub varyings: Vec<(u8, AluType)>,
    pub messages: [MessagePreload; 2],
    pub wait_6: bool,
    pub wait_7: bool,
    pub outputs_written: u64,
    pub writes_depth: bool,
    pub writes_stencil: bool,
    pub writes_coverage: bool,
    pub can_discard: bool,
    pub writes_global: bool,
    pub sample_shading: bool,
    /// `info.fs.outputs_read`, any framebuffer fetch as bit 0.
    pub outputs_read: u32,
    /// `bifrost.blend[rt].type` (`nir_alu_type`, 0 for a target not
    /// written).
    pub blend_types: [u8; 8],
}

/// A program for an arch-7 Mali.
#[derive(Clone, Debug)]
pub struct BifrostProgram {
    pub gpu_id: u32,
    pub vs: BifrostVertex,
    pub fs: BifrostFragment,
}

/// Every instruction of `sh` in block order.
fn instrs(sh: &Shader) -> Vec<InstrId> {
    let mut out = Vec::new();
    let mut b = sh.start_block();
    while !b.is_none() {
        out.extend(sh.block_instrs(b));
        b = sh.block_cf_tree_next(b);
    }
    out
}

fn intrinsic(sh: &Shader, i: InstrId) -> Option<NirIntrinsic> {
    match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

fn const_src(sh: &Shader, i: InstrId, n: u32) -> Option<u64> {
    super::nir_builder::src_as_const(sh, sh.instr_src(i, n))
}

/// A texture look-up or a load of a uniform buffer other than the
/// sysvals', refused.
fn refuse_unfed(sh: &Shader) -> R<()> {
    for i in instrs(sh) {
        let tex = matches!(sh.instr(i).kind, Kind::Tex(_))
            || matches!(
                intrinsic(sh, i),
                Some(
                    NirIntrinsic::Texc0Pan
                        | NirIntrinsic::Texc1Pan
                        | NirIntrinsic::Texc2Pan
                        | NirIntrinsic::Texs2dPan
                        | NirIntrinsic::TexsCubePan
                )
            );
        if tex {
            return refuse("a texture look-up (the arch-7 frame builds no texture yet)");
        }
        if intrinsic(sh, i) == Some(NirIntrinsic::LoadUbo)
            && const_src(sh, i, 0) != Some(u64::from(io_vs::PAN_UBO_SYSVALS))
        {
            return refuse("a load of a uniform buffer other than the sysvals' (the arch-7 frame builds no UBO 0 yet)");
        }
    }
    Ok(())
}

fn sysvals(sh: &Shader) -> Vec<u32> {
    sh.sysvals.map(|s| s.sysvals[..s.count].to_vec()).unwrap_or_default()
}

/// `info->ubo_count` of a stage with this sysval table and no user
/// uniform buffer (refused before): `MAX2(PAN_UBO_SYSVALS, 0) + 1` with a
/// sysval (pan_nir_lower_sysvals.c:249), else 0.
fn ubo_count(sysvals: &[u32]) -> u32 {
    if sysvals.is_empty() {
        0
    } else {
        io_vs::PAN_UBO_SYSVALS + 1
    }
}

fn compile_error(e: super::compile_bifrost::CompileError) -> PassError {
    use super::compile_bifrost::CompileError as E;
    match e {
        E::Select(p) => p,
        E::Ra(_) => PassError::Refused { pass: PASS, shape: "register allocation needs spilling (not transcribed)" },
        E::Schedule(_) => PassError::Refused { pass: PASS, shape: "the scheduler refused an instruction" },
        E::Pack(_) => PassError::Refused { pass: PASS, shape: "the packer refused the program" },
    }
}

/// Both stages of `src` at the `ssa` point in `a`, the run's own stage
/// translated last (as product.rs `run`), and the link's facts; `f` runs
/// on them.
fn with_pair<'a, T>(
    a: &'a Arena<'a>,
    src: Sources<'_>,
    vertex: bool,
    f: &mut dyn FnMut(&mut Shader<'a, 'a>, &mut Shader<'a, 'a>, VaryingLink) -> R<T>,
) -> R<T> {
    let (vm, bound) = front(SHC_STAGE_VERTEX, src.vs, src.map, a)?;
    let (fm, _) = front(SHC_STAGE_FRAGMENT, src.fs, None, a)?;
    let fp16v = Fp16::of(SHC_STAGE_VERTEX, src.vs, a).ok_or_else(|| oom(()))?;
    let fp16f = Fp16::of(SHC_STAGE_FRAGMENT, src.fs, a).ok_or_else(|| oom(()))?;
    let placement = Placement::of(&vm, &fm, a)?;
    let places: &[Place] = placement.places(&fm, a)?;
    let (mut vsh, mut fsh) = if vertex {
        let fsh = at_ssa(&fm, &vm, &fp16f, None, false, a)?;
        (at_ssa(&vm, &fm, &fp16v, bound, true, a)?, fsh)
    } else {
        let vsh = at_ssa(&vm, &fm, &fp16v, bound, false, a)?;
        (vsh, at_ssa(&fm, &vm, &fp16f, None, true, a)?)
    };
    let vs_prec = precisions(&vsh, mode::SHADER_OUT, a)?;
    let fs_prec3 = precisions(&fsh, mode::SHADER_IN, a)?;
    let fs_prec = a.alloc_filled(fs_prec3.len(), (0u8, 0u8)).map_err(oom)?;
    for (o, x) in fs_prec.iter_mut().zip(fs_prec3) {
        *o = (x.0, x.2);
    }
    let link = VaryingLink { fs_precision: Some(fs_prec), vs_precision: Some(vs_prec), places: Some(places) };
    f(&mut vsh, &mut fsh, link)
}

struct VsRun {
    compiled: Compiled,
    sysvals: Vec<u32>,
    /// (record, `VERT_ATTRIB_*` slot) of each attribute load.
    loads: Vec<(u32, u8)>,
}

fn run_vertex<'a>(
    a: &'a Arena<'a>,
    src: Sources<'_>,
    variant: Variant,
    idvs: Idvs,
    gpu_id: u32,
    fau: &mut FauLayout,
) -> R<VsRun> {
    with_pair(a, src, true, &mut |vsh, fsh, link| {
        let opts = Options { arch: 7, link };
        pipeline::vertex(vsh, Some(fsh), variant, &opts, None)?;
        refuse_unfed(vsh)?;
        let mut loads = Vec::new();
        for i in instrs(vsh) {
            match intrinsic(vsh, i) {
                Some(NirIntrinsic::LoadInput) => {
                    let (Some(sem), Some(base)) = (vsh.io_semantics(i), vsh.index(i, NirIndex::Base)) else {
                        return refuse("a load_input without io semantics or a base");
                    };
                    loads.push((base as u32, sem.location));
                }
                Some(NirIntrinsic::StoreGlobalPsizPan) => {
                    return refuse("a point size store (the arch-7 frame builds no point size buffer yet)")
                }
                _ => {}
            }
        }
        let mut sel = select_bifrost::Options { gpu_id, idvs, outputs_written: 0, fau: fau.clone() };
        let r = compile_bifrost(vsh, &mut sel, None).map_err(compile_error);
        *fau = sel.fau;
        Ok(VsRun { compiled: r?, sysvals: sysvals(vsh), loads })
    })
}

fn run_fragment<'a>(a: &'a Arena<'a>, src: Sources<'_>, gpu_id: u32) -> R<(BifrostFragment, Vec<VsVarying>, u32)> {
    with_pair(a, src, false, &mut |vsh, fsh, link| {
        let opts = FragmentOptions { arch: 7, link, nr_cbufs_for_fragcolor: 1 };
        let lf = pipeline::fragment_and_layout(fsh, Some(vsh), &opts, None)?;
        refuse_unfed(fsh)?;
        let Some(layout) = lf.layout else { return refuse("no vertex varying layout") };
        let count = layout.iter().rposition(Option::is_some).map_or(0, |k| k + 1);
        /* `pan_varying_collect_formats` of the fragment shader: one slot a
         * LD_VAR index, the load's location and type */
        let mut varyings: Vec<Option<(u8, AluType)>> = Vec::new();
        let written = lf.info.outputs_written;
        let mut fs = BifrostFragment {
            stage: BifrostStage {
                code: Vec::new(),
                work_reg_count: 0,
                preload: 0,
                tls_size: 0,
                fau: Vec::new(),
                sysvals: Vec::new(),
                ubo_count: 0,
            },
            varyings: Vec::new(),
            messages: [MessagePreload::default(); 2],
            wait_6: false,
            wait_7: false,
            outputs_written: written,
            writes_depth: written & (1 << FRAG_RESULT_DEPTH) != 0,
            writes_stencil: written & (1 << FRAG_RESULT_STENCIL) != 0,
            writes_coverage: written & (1 << FRAG_RESULT_SAMPLE_MASK) != 0,
            can_discard: false,
            writes_global: false,
            sample_shading: false,
            outputs_read: 0,
            blend_types: [0; 8],
        };
        for i in instrs(fsh) {
            match intrinsic(fsh, i) {
                Some(NirIntrinsic::LoadVarPan | NirIntrinsic::LoadVarFlatPan) => {
                    let Some(idx) = const_src(fsh, i, 0) else { return refuse("an LD_VAR of an indirect index") };
                    let idx = idx as usize;
                    let (Some(sem), Some(ty)) = (fsh.io_semantics(i), fsh.index(i, NirIndex::DestType)) else {
                        return refuse("an LD_VAR without io semantics or a type");
                    };
                    if varyings.len() <= idx {
                        varyings.resize(idx + 1, None);
                    }
                    if varyings[idx].is_some_and(|v| v.0 != sem.location) {
                        return refuse("two locations at one varying index");
                    }
                    varyings[idx] = Some((sem.location, AluType(ty as u8)));
                }
                Some(
                    NirIntrinsic::LoadVarSpecialPan | NirIntrinsic::LoadVarBufPan | NirIntrinsic::LoadVarBufFlatPan,
                ) => return refuse("a special or LD_VAR_BUF varying load"),
                Some(NirIntrinsic::Demote | NirIntrinsic::DemoteIf) => fs.can_discard = true,
                Some(NirIntrinsic::StoreGlobal) => fs.writes_global = true,
                Some(NirIntrinsic::LoadSampleId) => fs.sample_shading = true,
                Some(NirIntrinsic::LoadTilePan) => fs.outputs_read = 1,
                _ => {}
            }
        }
        if varyings.iter().any(Option::is_none) {
            return refuse("a hole in the fragment shader's varying indices");
        }
        let mut sel =
            select_bifrost::Options { gpu_id, idvs: Idvs::None, outputs_written: written, fau: FauLayout::default() };
        let c = compile_bifrost(fsh, &mut sel, None).map_err(compile_error)?;
        let sv = sysvals(fsh);
        fs.stage = BifrostStage {
            code: c.code,
            work_reg_count: c.work_reg_count,
            preload: c.preload,
            tls_size: c.tls_size,
            fau: sel.fau.words[..sel.fau.count as usize].to_vec(),
            ubo_count: ubo_count(&sv),
            sysvals: sv,
        };
        fs.varyings = varyings.into_iter().flatten().collect();
        fs.messages = c.messages;
        fs.wait_6 = c.wait_6;
        fs.wait_7 = c.wait_7;
        fs.blend_types = c.blend_types;
        /* the vertex layout `pan_build_varying_layout_compact` made, slots
         * packed in order: the last one's end is `generic_size_B`
         * (pan_nir_collect_varyings.c:419-445) */
        let mut vs = Vec::new();
        let mut generic_size = 0u32;
        for s in &layout[..count] {
            let Some(s) = s else { return refuse("an empty vertex varying slot") };
            match s.section {
                VaryingSection::Position => vs.push(VsVarying::Position),
                VaryingSection::Generic => {
                    let offset = u32::try_from(s.offset).map_err(|_| oom(()))?;
                    let size = u32::from(s.ncomps) * u32::from(s.alu_type.size()) / 8;
                    generic_size = generic_size.max(offset + size);
                    vs.push(VsVarying::Generic {
                        location: s.location,
                        alu_type: s.alu_type,
                        ncomps: s.ncomps,
                        offset,
                    });
                }
                _ => return refuse("a vertex varying slot outside the position and general buffers"),
            }
        }
        Ok((fs, vs, generic_size))
    })
}

/// Program `src` for the arch-7 GPU `gpu_id`, its three runs each in an
/// arena of its own over the same part of `scratch`; the first refusal.
pub fn compile_pair(src: Sources<'_>, gpu_id: u32, scratch: &Arena<'_>) -> R<BifrostProgram> {
    if gpu_id >> 28 != 7 {
        return refuse("a GPU that is not arch 7");
    }
    let room = scratch.left() & !7;
    let buf = scratch.alloc_filled(room, 0u8).map_err(oom)?;
    let mut fau = FauLayout::default();
    let pos = {
        let a = Arena::new(&mut buf[..]);
        run_vertex(&a, src, Variant::Position, Idvs::Position, gpu_id, &mut fau)?
    };
    let var = {
        let a = Arena::new(&mut buf[..]);
        run_vertex(&a, src, Variant::Varying, Idvs::Varying, gpu_id, &mut fau)?
    };
    if pos.sysvals != var.sysvals {
        return refuse("the IDVS variants' sysval tables differ");
    }
    let (fs, varyings, generic_size) = {
        let a = Arena::new(&mut buf[..]);
        run_fragment(&a, src, gpu_id)?
    };
    // SAFETY: `buf` is the scratch's latest allocation, and no run's arena
    // or anything they made is alive.
    unsafe { scratch.give_back(buf) };
    /* attribute record r: the attribute whose load has base r (Mesa's
     * attribute_count is popcount(inputs_read), pan_compiler.c:223-225:
     * here both variants' loads) */
    let mut loads: Vec<(u32, u8)> = pos.loads.iter().chain(&var.loads).copied().collect();
    loads.sort_unstable();
    loads.dedup();
    let mut attributes = Vec::new();
    for (k, &(record, slot)) in loads.iter().enumerate() {
        if record as usize != k {
            return refuse("attribute records that are not one a load base from 0");
        }
        attributes.push(slot);
    }
    let mut code = pos.compiled.code.clone();
    let secondary = var.compiled.secondary_enable.then_some((
        pos.compiled.code.len() as u32,
        var.compiled.work_reg_count,
        var.compiled.preload,
    ));
    code.extend_from_slice(&var.compiled.code);
    let vs = BifrostVertex {
        stage: BifrostStage {
            code,
            work_reg_count: pos.compiled.work_reg_count,
            preload: pos.compiled.preload,
            tls_size: pos.compiled.tls_size.max(var.compiled.tls_size),
            fau: fau.words[..fau.count as usize].to_vec(),
            ubo_count: ubo_count(&pos.sysvals),
            sysvals: pos.sysvals,
        },
        secondary,
        attributes,
        varyings,
        generic_size,
    };
    Ok(BifrostProgram { gpu_id, vs, fs })
}
