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
//! The user uniforms are Mesa's block (UBO 0, `nir_lower_uniforms_to_ubo`)
//! in the packed layout the shared selection computes for Valhall
//! ([`select::ubo_layout`]: `PackedDriverUniformStorage`, a fragment
//! shader's mediump floats as fp16 halves, which panfrost asks for on every
//! arch from 6, `fp16_const_buffers`, Mesa 26.2.1 src/gallium/drivers/
//! panfrost/pan_screen.c:588): each word `bi_opt_push_ubo` pushed is named
//! as the front end's uniform dword it holds ([`BiPush`]), and a stage that
//! still reads the block from memory (`ubo_mask` bit 0) carries the block's
//! rows ([`BifrostStage::ubo`]) for the frame to upload.
//!
//! A stage's texture look-ups are reported as the descriptor indices they
//! read ([`BifrostStage::textures`]); the GL path binds the textures of the
//! link's sampler bindings there.
//!
//! The program is compiled at glLinkProgram (online/backend.rs
//! `arch7_program`) and kept in the record of the program's fragment
//! shader ([`KeptProgram`], `MaliShader::arch7`) for as long as a program
//! holds it; nothing of it is compiled at a draw. A vertex shader that
//! writes gl_PointSize is compiled as its one program without IDVS
//! (`bi_should_idvs`, bifrost_nir.c:1170-1187), as Mesa does below arch
//! 9. A blend shader is compiled at the draw by the back end
//! (snir/blend_bifrost.rs, src/mali/backend_jm.rs `draw_blend_shader`);
//! the fragment shader is compiled for one colour buffer, as Mesa's
//! default key (`nr_cbufs_for_fragcolor` 1), so the record holds no
//! variant.
//!
//! The link can move an expression of the fragment shader's into the vertex
//! shader (`nir_opt_varyings`), with the uniforms it reads: the vertex
//! stage's words then name dwords past the vertex shader's own block, which
//! the draw fills from the fragment shader's ([`BifrostVertex::moved`]).
//!
//! What the frame builder does not feed yet is refused by name here: a
//! look-up of a texture index in a register, a load of a uniform buffer
//! other than the uniforms' and the sysvals', a varying load from a buffer
//! (LD_VAR_BUF), a hole in the fragment shader's varying indices; and
//! ([`fed`]) a sysval, a pushed word,
//! a uniform buffer, a varying or an attribute the job manager's draw does
//! not fill (src/mali/backend_jm.rs reads each of these names).

extern crate alloc;

use alloc::vec::Vec;

use yakogl_mali_bi_ir::early::{FauLayout, MessagePreload};

/// BIR's message preload, as [`BifrostFragment::messages`] holds it.
pub use yakogl_mali_bi_ir::early::MessagePreload as BiMessagePreload;

use super::super::fau::FauWord;
use super::super::select::{UboLayout, UboRow};
use super::compile_bifrost::{compile_bifrost, Compiled};
use super::io_link::VaryingLink;
use super::io_vs::{self, VaryingSection};
use super::link_varyings::{Place, Placement};
use super::pipeline::{self, FragmentOptions, Options, Variant};
use super::product::{at_ssa, at_ssa_keyed, front, front_over, precisions, Fp16, Sources};
use super::select;
pub use super::select::MovedRow;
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

/// `VARYING_SLOT_PSIZ` (shader_enums.h).
const VARYING_SLOT_PSIZ: u8 = 12;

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
    /// What each word of [`BifrostStage::fau`] holds, in FAU order.
    pub push: Vec<BiPush>,
    /// The sysval table (`PAN_SYSVAL_*`).
    pub sysvals: Vec<u32>,
    /// `info->ubo_count`.
    pub ubo_count: u32,
    /// The uniform block's rows (UBO 0, Mesa's packed words), when the
    /// program still loads from it in memory (`ctx->ubo_mask` bit 0, which
    /// makes `panfrost_emit_const_buf` upload the block, Mesa 26.2.1
    /// src/gallium/drivers/panfrost/pan_cmdstream.c:1557-1577); empty when
    /// every read is pushed.
    pub ubo: Vec<UboRow>,
    /// The texture descriptor indices the look-ups read, bit i for index
    /// i ([`textures_used`]).
    pub textures: u64,
    /// The sampler binding whose texture index i of the stage's tables
    /// holds, for i below the highest index read (`MaliShader::samplers`'
    /// form, snir/product.rs `Samplers`).
    pub samplers: Vec<u8>,
    /// Bit i: index i holds a cube map's sampler binding (a `samplerCube`
    /// uniform), whose fallback for an incomplete texture is a cube
    /// (`MaliShader::cube_samplers`).
    pub cube_samplers: u64,
}

/// One pushed word (`info.fau`): a word of the sysval buffer (UBO 1,
/// `PAN_UBO_SYSVALS`) at its byte offset, or a word of the uniform block
/// (UBO 0) as the layout names it ([`UboLayout::fau`]: a front-end
/// uniform dword, two of them as fp16 halves).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiPush {
    Sysval { offset: u16 },
    Uniform(FauWord),
}

/// A slot of the vertex shader's varying layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VsVarying {
    /// `VARYING_SLOT_POS`, the position buffer.
    Position,
    /// A generic varying in the general buffer: its `gl_varying_slot`,
    /// type, components and byte offset.
    Generic { location: u8, alu_type: AluType, ncomps: u8, offset: u32 },
    /// `VARYING_SLOT_PSIZ`, the point size buffer (an fp16 a vertex,
    /// `PAN_VARYING_SECTION_ATTRIBS`): a vertex shader that writes
    /// gl_PointSize, compiled without IDVS ([`BifrostVertex::idvs`]).
    PointSize,
}

/// The vertex shader: the position program with the varying program
/// after it in one binary, or (gl_PointSize below arch 9, `bi_should_idvs`,
/// bifrost_nir.c:1170-1187) its one program without IDVS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BifrostVertex {
    pub stage: BifrostStage,
    /// `info.vs.idvs`: the binary is the IDVS pair; false for the one
    /// program of `BI_IDVS_NONE`, which a vertex job runs before the
    /// tiler job (`GENX(jm_launch_draw)`, pan_jm.c:951-1027).
    pub idvs: bool,
    /// The varying program: (offset in `stage.code`, `work_reg_count`,
    /// `preload`), when it has bytes (`vs.secondary_enable`).
    pub secondary: Option<(u32, u32, u64)>,
    /// Attribute record r's `VERT_ATTRIB_*` slot, records from 0.
    pub attributes: Vec<u8>,
    /// The varying layout, slot by slot.
    pub varyings: Vec<VsVarying>,
    /// `generic_size_B`: the general buffer's bytes a vertex.
    pub generic_size: u32,
    /// The fragment shader's uniforms the link moved into this shader: the
    /// dwords the stage's words name them by, past the vertex shader's own
    /// block, and where the fragment shader's block holds them.
    pub moved: Vec<MovedRow>,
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
    /// `bifrost.blend[rt].return_offset`: where a blend shader of target
    /// rt returns to in [`BifrostStage::code`], 0 for none (the blend
    /// shader ends the thread).
    pub blend_returns: [u32; 8],
    /// NIR's `fs.needs_coarse_quad_helper_invocations` (an implicit-LOD
    /// look-up, a derivative), which makes Mesa's `contains_barrier`
    /// (pan_compiler.c:276).
    pub helper_threads: bool,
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

/// A load of a uniform buffer other than the uniforms' and the sysvals',
/// refused.
fn refuse_unfed(sh: &Shader) -> R<()> {
    for i in instrs(sh) {
        if intrinsic(sh, i) == Some(NirIntrinsic::LoadUbo)
            && !matches!(const_src(sh, i, 0), Some(b) if b == u64::from(io_vs::PAN_UBO_SYSVALS) || b == UNIFORM_UBO)
        {
            return refuse("a load of a uniform buffer other than the uniforms' and the sysvals'");
        }
    }
    Ok(())
}

/// The source of `texc0_pan`, `texc1_pan` and `texc2_pan` that holds the
/// `bifrost_texture_operation` word.
const TEXC_DESCRIPTOR_SRC: u32 = 2;

/// The texture descriptor indices of the sampler uniforms (`b`) the
/// stage's look-ups read, bit i for index i, every element of an array one
/// of whose elements is read (`record_textures_used`,
/// gl_nir_lower_samplers_as_deref.c:232-242; Mesa's `textures_used`, whose last bit is `texture_count` and
/// `sampler_count`, pan_compiler.c:305-306), from pan_nir_lower_tex's
/// intrinsics: a TEXS's flags (`pan_bi_tex_flags`, the texture index in
/// bits 24-31), a TEXC's descriptor word (the index in bits 4-10 when the
/// indices are immediate or the mode names an immediate texture,
/// bifrost_compile.c `bi_emit_texc`'s `bifrost_texture_operation`). A
/// look-up of a texture index in a register is refused.
fn textures_used(sh: &Shader, b: &super::lower_samplers::Bindings) -> R<u64> {
    let mut used = 0u64;
    for i in instrs(sh) {
        let index = match intrinsic(sh, i) {
            Some(NirIntrinsic::Texs2dPan | NirIntrinsic::TexsCubePan) => {
                let Some(flags) = sh.index(i, NirIndex::Flags) else { return refuse("a TEXS without flags") };
                (flags as u32 >> 24) & 0xff
            }
            Some(NirIntrinsic::Texc0Pan | NirIntrinsic::Texc1Pan | NirIntrinsic::Texc2Pan) => {
                /* the descriptor is source 2 of all three, after the
                 * coordinate's x and y and before the staging vectors
                 * (nir_intrinsics.py `texc0_pan`..`texc2_pan`; `bi_emit_
                 * intrinsic` reads it as `instr->src[2]`,
                 * bifrost_compile.c:1907-1912) */
                let Some(w) = const_src(sh, i, TEXC_DESCRIPTOR_SRC) else {
                    return refuse("a TEXC whose descriptor is not a constant");
                };
                let w = w as u32;
                /* `immediate_indices`, or mode 0 (shared) / 2 (texture) */
                if w & (1 << 11) == 0 && !matches!(w & 3, 0 | 2) {
                    return refuse("a texture look-up of a texture index in a register");
                }
                (w >> 4) & 0x7f
            }
            _ => continue,
        };
        if index >= 64 {
            return refuse("a texture index past 63");
        }
        used |= 1 << index;
    }
    for (&v, &first) in b.vars[..b.n].iter().zip(&b.index[..b.n]) {
        let end = first + sh.var(v).ty.array.max(1);
        if end > 64 {
            return refuse("a texture index past 63");
        }
        let all = (first..end).fold(0u64, |m, i| m | 1 << i);
        if used & all != 0 {
            used |= all;
        }
    }
    Ok(used)
}

/// The uniform block's index (`nir_lower_uniforms_to_ubo`: UBO 0).
const UNIFORM_UBO: u64 = 0;

fn sysvals(sh: &Shader) -> Vec<u32> {
    sh.sysvals.map(|s| s.sysvals[..s.count].to_vec()).unwrap_or_default()
}

/// `info->ubo_count` of a stage with this sysval table, with or without
/// user uniforms: `nir_lower_uniforms_to_ubo` makes the uniforms UBO 0
/// (`num_ubos` 1, st_glsl_to_nir.cpp), and the sysvals then take
/// `MAX2(PAN_UBO_SYSVALS, num_ubos) + 1` (Mesa 26.2.1
/// src/gallium/drivers/panfrost/pan_nir_lower_sysvals.c:256); `info->ubo_count`
/// is `num_ubos` (pan_compiler.c:303).
fn ubo_count(sysvals: &[u32], uniforms: bool) -> u32 {
    let n = u32::from(uniforms);
    if sysvals.is_empty() {
        n
    } else {
        io_vs::PAN_UBO_SYSVALS.max(n) + 1
    }
}

/// The stage's pushed words as [`BiPush`]: a sysval word by its offset,
/// a word of the uniform block by what `layouts` (the variants' layouts of
/// the block, which agree on every word they both name) put there.
fn push_words(fau: &[(u16, u16)], layouts: &[&UboLayout]) -> R<Vec<BiPush>> {
    let mut out = Vec::new();
    for &(ubo, offset) in fau {
        out.push(if u32::from(ubo) == io_vs::PAN_UBO_SYSVALS {
            BiPush::Sysval { offset }
        } else if u64::from(ubo) == UNIFORM_UBO && offset % 4 == 0 {
            let w = layouts.iter().find_map(|l| l.fau(offset / 4));
            BiPush::Uniform(w.map_or(refuse("a pushed uniform word no row of the block holds"), Ok)?)
        } else {
            return refuse("a pushed word of a uniform buffer other than the uniforms' and the sysvals'");
        });
    }
    Ok(out)
}

/// The block's rows of the variants that read it from memory, one row a
/// word, in word order.
fn memory_rows(reads: &[(bool, &UboLayout)]) -> Vec<UboRow> {
    let mut rows: Vec<UboRow> = Vec::new();
    for (_, l) in reads.iter().filter(|r| r.0) {
        for r in l.as_slice() {
            if !rows.iter().any(|o| o.word == r.word) {
                rows.push(*r);
            }
        }
    }
    rows.sort_unstable_by_key(|r| r.word);
    rows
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
/// on them. The compile's sampler-state key (`shaderc::compile_lod_key`,
/// which `backend.rs` `arch7_program` sets to the vertex record's) moves
/// the vertex shader's magnification switch: the G31's texture unit
/// magnifies at levels at or below 0, ES 2.0 at or below 0.5 with mag
/// LINEAR and min NEAREST_MIPMAP_* (lodkey.rs).
fn with_pair<'a, T>(
    a: &'a Arena<'a>,
    src: Sources<'_>,
    vertex: bool,
    f: &mut dyn FnMut(&mut Shader<'a, 'a>, &mut Shader<'a, 'a>, VaryingLink) -> R<T>,
) -> R<T> {
    let (vm, bound) = front_over(SHC_STAGE_VERTEX, src.vs, src.map, true, a)?;
    let (fm, _) = front(SHC_STAGE_FRAGMENT, src.fs, None, a)?;
    let fp16v = Fp16::of(SHC_STAGE_VERTEX, src.vs, a).ok_or_else(|| oom(()))?;
    let fp16f = Fp16::of(SHC_STAGE_FRAGMENT, src.fs, a).ok_or_else(|| oom(()))?;
    let placement = Placement::of(&vm, &fm, a)?;
    let places: &[Place] = placement.places(&fm, a)?;
    let switch = crate::shaderc::compile_lod_key().mag_switch;
    /* the room of the precision lists comes before the shaders; the other
     * stage gives the instruction table's far end back at once, as it did
     * before the link's passes ahead of it ([`ahead_of_link`]) */
    let vs_room = a.alloc_filled(vm.outputs.len(), (0u8, 0u8, 0u8)).map_err(oom)?;
    let fs_room = a.alloc_filled(fm.inputs.len(), (0u8, 0u8, 0u8)).map_err(oom)?;
    let (mut vsh, mut fsh, vs_prec, fs_prec3) = if vertex {
        let mut fsh = at_ssa(&fm, &vm, &fp16f, None, a)?;
        let fs_prec3 = precisions(&fsh, mode::SHADER_IN, fs_room, a)?;
        fsh.instrs_from_far_end()?;
        let vsh = at_ssa_keyed(&vm, &fm, &fp16v, bound, switch, a)?;
        let vs_prec = precisions(&vsh, mode::SHADER_OUT, vs_room, a)?;
        (vsh, fsh, vs_prec, fs_prec3)
    } else {
        let mut vsh = at_ssa_keyed(&vm, &fm, &fp16v, bound, switch, a)?;
        let vs_prec = precisions(&vsh, mode::SHADER_OUT, vs_room, a)?;
        vsh.instrs_from_far_end()?;
        let fsh = at_ssa(&fm, &vm, &fp16f, None, a)?;
        let fs_prec3 = precisions(&fsh, mode::SHADER_IN, fs_room, a)?;
        (vsh, fsh, vs_prec, fs_prec3)
    };
    let fs_prec = a.alloc_filled(fs_prec3.len(), (0u8, 0u8)).map_err(oom)?;
    for (o, x) in fs_prec.iter_mut().zip(fs_prec3) {
        *o = (x.0, x.2);
    }
    let link = VaryingLink { fs_precision: Some(fs_prec), vs_precision: Some(vs_prec), places: Some(places) };
    f(&mut vsh, &mut fsh, link)
}

struct VsRun {
    compiled: Compiled,
    textures: u64,
    sysvals: Vec<u32>,
    /// The variant's layout of the uniform block.
    ubo: UboLayout,
    /// The fragment shader's uniforms the link moved into the variant
    /// ([`BifrostVertex::moved`]).
    moved: Vec<MovedRow>,
    /// (record, `VERT_ATTRIB_*` slot) of each attribute load.
    loads: Vec<(u32, u8)>,
    /// (record, `VERT_ATTRIB_*` slot) of each input variable the link
    /// numbered ([`numbered_inputs`]).
    inputs: Vec<(u32, u8)>,
    /// The sampler bindings by descriptor index, and the cube ones.
    samplers: (Vec<u8>, u64),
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
        let bindings = pipeline::vertex_and_samplers(vsh, Some(fsh), variant, &opts, None)?;
        refuse_unfed(vsh)?;
        let textures = textures_used(vsh, &bindings)?;
        /* the uniform block's words by the front end's module, as the
         * Valhall product maps them (product.rs `run`) */
        let m = super::super::lower_source(SHC_STAGE_VERTEX, src.vs, &[], a)
            .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses the vertex shader" })?;
        let fl = super::super::lower_source(SHC_STAGE_FRAGMENT, src.fs, &[], a)
            .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses the fragment shader" })?;
        /* the fragment uniforms the link moved here: past the vertex
         * shader's own block, as the Valhall product places them
         * (product.rs `with_moved_rows`); the program holds both stages,
         * so the draw takes their values from the fragment shader's block
         * and the vertex record names none of them */
        let moved = select::moved_uniforms(&m.module, &fl.module, vsh)?;
        let ubo = select::ubo_layout(&select::with_moved(&m.module, &fl.module, &moved, a)?, vsh)?;
        let moved = select::moved_rows(&m.module, &fl.module, &moved).collect::<R<Vec<_>>>()?;
        let samplers = stage_samplers(vsh, &bindings, &m.module, textures)?;
        let inputs = numbered_inputs(vsh)?;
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
        let mut sel = select_bifrost::Options { gpu_id, idvs, outputs_written: 0, fau: fau.clone(), is_blend: false };
        let r = compile_bifrost(vsh, &mut sel, None).map_err(compile_error);
        *fau = sel.fau;
        Ok(VsRun { compiled: r?, textures, sysvals: sysvals(vsh), ubo, moved, loads, inputs, samplers })
    })
}

fn run_fragment<'a>(a: &'a Arena<'a>, src: Sources<'_>, gpu_id: u32) -> R<(BifrostFragment, Vec<VsVarying>, u32)> {
    with_pair(a, src, false, &mut |vsh, fsh, link| {
        let opts = FragmentOptions { arch: 7, link, nr_cbufs_for_fragcolor: 1 };
        let lf = pipeline::fragment_and_layout(fsh, Some(vsh), &opts, None)?;
        refuse_unfed(fsh)?;
        let textures = textures_used(fsh, &lf.samplers)?;
        let m = super::super::lower_source(SHC_STAGE_FRAGMENT, src.fs, &[], a)
            .map_err(|_| PassError::Refused { pass: PASS, shape: "the front end refuses the fragment shader" })?;
        let ubo = select::ubo_layout(&m.module, fsh)?;
        let (samplers, cube_samplers) = stage_samplers(fsh, &lf.samplers, &m.module, textures)?;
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
                push: Vec::new(),
                sysvals: Vec::new(),
                ubo_count: 0,
                ubo: Vec::new(),
                textures,
                samplers: Vec::new(),
                cube_samplers: 0,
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
            blend_returns: [0; 8],
            helper_threads: lf.info.needs_coarse_quad_helper_invocations,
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
                /* gl_PointCoord, gl_FragCoord.z and gl_FragCoord.w
                 * (pan_nir_lower_var_special.c:12-48,
                 * `bi_emit_load_var_special_pan`, bifrost_compile.c:
                 * 1419-1441): LD_VAR_SPECIAL of the point, frag_z or
                 * frag_w, which reads no varying record nor buffer: only
                 * Midgard has special varying buffers for them
                 * (`panfrost_bi_varying_present`, `#if PAN_ARCH <= 5`,
                 * G/pan_cmdstream.c:2599-2632). The Renderer State gives
                 * the point's origin. gl_FragCoord.xy is the preloaded
                 * pixel position ([`BifrostStage::preload`]) */
                Some(NirIntrinsic::LoadVarSpecialPan) => {}
                Some(NirIntrinsic::LoadVarBufPan | NirIntrinsic::LoadVarBufFlatPan) => {
                    return refuse("a varying load from a buffer (LD_VAR_BUF)")
                }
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
        let mut sel = select_bifrost::Options {
            gpu_id,
            idvs: Idvs::None,
            outputs_written: written,
            fau: FauLayout::default(),
            is_blend: false,
        };
        let c = compile_bifrost(fsh, &mut sel, None).map_err(compile_error)?;
        let sv = sysvals(fsh);
        let fau = sel.fau.words[..sel.fau.count as usize].to_vec();
        fs.stage = BifrostStage {
            code: c.code,
            work_reg_count: c.work_reg_count,
            preload: c.preload,
            tls_size: c.tls_size,
            push: push_words(&fau, &[&ubo])?,
            fau,
            ubo_count: ubo_count(&sv, ubo.rows() != 0),
            sysvals: sv,
            ubo: memory_rows(&[(c.ubo_mask & 1 != 0, &ubo)]),
            textures,
            samplers,
            cube_samplers,
        };
        fs.varyings = varyings.into_iter().flatten().collect();
        fs.messages = c.messages;
        fs.wait_6 = c.wait_6;
        fs.wait_7 = c.wait_7;
        fs.blend_types = c.blend_types;
        fs.blend_returns = c.blend_returns;
        /* the vertex layout `pan_build_varying_layout_compact` made, slots
         * packed in order: the last one's end is `generic_size_B`
         * (pan_nir_collect_varyings.c:419-445) */
        let mut vs = Vec::new();
        let mut generic_size = 0u32;
        for s in &layout[..count] {
            let Some(s) = s else { return refuse("an empty vertex varying slot") };
            match s.section {
                VaryingSection::Position => vs.push(VsVarying::Position),
                VaryingSection::Attribs if s.location == VARYING_SLOT_PSIZ => vs.push(VsVarying::PointSize),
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
                _ => return refuse("a vertex varying slot outside the position, point size and general buffers"),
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
    let mut peak = 0;
    let r = compile_in(&mut buf[..], src, gpu_id, &mut peak);
    // SAFETY: `buf` is the scratch's latest allocation, and no run's arena
    // or anything they made is alive.
    unsafe { scratch.give_back_room(buf, peak) };
    let p = r?;
    fed(&p)?;
    Ok(p)
}

/// The scratch ran out in one of [`compile_pair`]'s runs, named by the
/// run. Each run holds what Mesa's link holds: both stages' front-end
/// modules and both stages' NIR (the run's own stage and its partner,
/// which the link's varying passes read), and the run's peak is the
/// translation of its second stage to NIR (`product::at_ssa`) or the
/// pipeline after it; the Bifrost compile of the stage (BIR, register
/// allocation, scheduling, packing) takes none of it
/// (docs/notes/mali-arch7-backend.md section 5, "The scratch").
pub const RAN_OUT_POSITION: &str =
    "the scratch arena ran out in the arch-7 compile's vertex run (both stages' NIR at once, as Mesa's link holds them)";
pub const RAN_OUT_VARYING: &str =
    "the scratch arena ran out in the arch-7 compile's varying run (both stages' NIR at once, as Mesa's link holds them)";
pub const RAN_OUT_FRAGMENT: &str =
    "the scratch arena ran out in the arch-7 compile's fragment run (both stages' NIR at once, as Mesa's link holds them)";

/// A run's exhaustion of the scratch as the run's refusal; any other
/// error as it is.
fn ran_out(shape: &'static str) -> impl Fn(PassError) -> PassError {
    move |e| match e {
        PassError::Mali(super::super::MaliError::OutOfScratch) => PassError::Refused { pass: PASS, shape },
        e => e,
    }
}

/// [`compile_pair`]'s runs; `peak` is the most one of them held of `buf`.
fn compile_in(buf: &mut [u8], src: Sources<'_>, gpu_id: u32, peak: &mut usize) -> R<BifrostProgram> {
    let mut fau = FauLayout::default();
    let first = {
        let a = Arena::new(&mut buf[..]);
        let r = run_vertex(&a, src, Variant::Position, Idvs::Position, gpu_id, &mut fau);
        *peak = (*peak).max(a.peak());
        r.map_err(ran_out(RAN_OUT_POSITION))
    };
    /* a vertex shader that writes gl_PointSize has no IDVS below arch 9
     * (`bi_should_idvs`, bifrost_nir.c:1170-1187): its one program,
     * `BI_IDVS_NONE`, in place of the two variants */
    let (pos, var) = match first {
        Err(PassError::Refused { pass: "bi_should_idvs", shape }) if shape == pipeline::NO_IDVS => {
            fau = FauLayout::default();
            let a = Arena::new(&mut buf[..]);
            let r = run_vertex(&a, src, Variant::None, Idvs::None, gpu_id, &mut fau);
            *peak = (*peak).max(a.peak());
            (r.map_err(ran_out(RAN_OUT_POSITION))?, None)
        }
        first => {
            let pos = first?;
            let a = Arena::new(&mut buf[..]);
            let r = run_vertex(&a, src, Variant::Varying, Idvs::Varying, gpu_id, &mut fau);
            *peak = (*peak).max(a.peak());
            (pos, Some(r.map_err(ran_out(RAN_OUT_VARYING))?))
        }
    };
    let idvs = var.is_some();
    /* without IDVS the one program stands for both variants below: each
     * union of the two (the tables, the loads, the pushed words, the
     * memory rows, the flags) is then the program's own */
    let var = var.as_ref().unwrap_or(&pos);
    if pos.sysvals != var.sysvals {
        return refuse("the IDVS variants' sysval tables differ");
    }
    /* both variants read the vertex shader's tables: one list, the longer,
     * which must agree with the other where both have an index (product.rs
     * `Samplers::union`) */
    let (long, short) = if pos.samplers.0.len() >= var.samplers.0.len() {
        (&pos.samplers, &var.samplers)
    } else {
        (&var.samplers, &pos.samplers)
    };
    if long.0[..short.0.len()] != short.0[..] {
        return refuse("the vertex variants' look-ups at one index of two bindings");
    }
    let vs_samplers = (long.0.clone(), pos.samplers.1 | var.samplers.1);
    let (fs, varyings, generic_size) = {
        let a = Arena::new(&mut buf[..]);
        let r = run_fragment(&a, src, gpu_id);
        *peak = (*peak).max(a.peak());
        r.map_err(ran_out(RAN_OUT_FRAGMENT))?
    };
    let attributes = attribute_records(&[&pos, var])?;
    let mut code = pos.compiled.code.clone();
    let secondary = (idvs && var.compiled.secondary_enable).then_some((
        pos.compiled.code.len() as u32,
        var.compiled.work_reg_count,
        var.compiled.preload,
    ));
    if idvs {
        code.extend_from_slice(&var.compiled.code);
    }
    let words = fau.words[..fau.count as usize].to_vec();
    /* a uniform's place is the same in both variants (`moved_dword`) */
    let mut moved = pos.moved.clone();
    moved.extend(var.moved.iter().filter(|r| !pos.moved.contains(r)));
    let vs = BifrostVertex {
        stage: BifrostStage {
            code,
            work_reg_count: pos.compiled.work_reg_count,
            preload: pos.compiled.preload,
            tls_size: pos.compiled.tls_size.max(var.compiled.tls_size),
            push: push_words(&words, &[&pos.ubo, &var.ubo])?,
            fau: words,
            ubo_count: ubo_count(&pos.sysvals, pos.ubo.rows() != 0 || var.ubo.rows() != 0),
            ubo: memory_rows(&[(pos.compiled.ubo_mask & 1 != 0, &pos.ubo), (var.compiled.ubo_mask & 1 != 0, &var.ubo)]),
            sysvals: pos.sysvals.clone(),
            textures: pos.textures | var.textures,
            samplers: vs_samplers.0,
            cube_samplers: vs_samplers.1,
        },
        idvs,
        secondary,
        attributes,
        varyings,
        generic_size,
        moved,
    };
    Ok(BifrostProgram { gpu_id, vs, fs })
}

/// The input variables of a vertex shader at selection as (record,
/// `VERT_ATTRIB_*` slot): the numbering the link gave them
/// (`driver_location`), which is Mesa's base of their loads. st/mesa makes
/// vertex element i from the i-th location in `inputs_read`
/// (st_atom_array.cpp) and `nir_recompute_io_bases` numbers the loads the
/// same way (docs/notes/mali-builtin-inputs.md, "Attribute records: the
/// locations Mesa numbers"); the variables stay in the shader to the back
/// end, one per location, also when a fold of the back end's
/// (`bifrost_preprocess_nir`'s `bi_optimize_loop`) removed the location's
/// last load, which keeps its record (snir/select.rs `numbered_attributes`,
/// the same rule on arch 10).
fn numbered_inputs(sh: &Shader) -> R<Vec<(u32, u8)>> {
    let mut out = Vec::new();
    for k in 0..sh.num_vars() {
        let v = sh.var(super::VarId(k));
        if v.mode != mode::SHADER_IN {
            continue;
        }
        let Ok(slot) = u8::try_from(v.location) else { return refuse("an input variable without a slot") };
        out.push((v.driver_location, slot));
    }
    Ok(out)
}

/// Attribute record r's `VERT_ATTRIB_*` slot, records from 0: every
/// location the link numbered, read by a load or not (Mesa's
/// `attribute_count` is `popcount(inputs_read)`, pan_compiler.c:223-225,
/// and `panfrost_emit_vertex_data` packs a descriptor for each, Mesa
/// 26.2.1 src/gallium/drivers/panfrost/pan_cmdstream.c:2333-2336, 2524-2549), from
/// the runs of the vertex shader's variants. A load whose base no input
/// variable numbers, a record of two slots or a hole in the records is
/// refused.
fn attribute_records(runs: &[&VsRun]) -> R<Vec<u8>> {
    let mut records: Vec<(u32, u8)> = runs.iter().flat_map(|r| r.inputs.iter().copied()).collect();
    records.sort_unstable();
    records.dedup();
    for r in runs {
        if r.loads.iter().any(|l| !records.contains(l)) {
            return refuse("an attribute load whose base no input variable numbers");
        }
    }
    let mut attributes = Vec::new();
    for (k, &(record, slot)) in records.iter().enumerate() {
        if record as usize != k {
            return refuse("attribute records that are not one a location from 0");
        }
        attributes.push(slot);
    }
    Ok(attributes)
}

/// The sampler bindings of a stage's look-ups by descriptor index
/// (product.rs `sampler_bindings`), and bit i set for an index whose
/// binding is a cube map's sampler uniform (or an element of one).
fn stage_samplers(
    sh: &Shader,
    b: &super::lower_samplers::Bindings,
    m: &crate::shaderc::online::ir::Module<'_>,
    textures: u64,
) -> R<(Vec<u8>, u64)> {
    let (binding, n) = super::product::sampler_bindings(sh, b, m, textures)?;
    let mut cube = 0u64;
    for (i, &at) in binding[..n].iter().enumerate() {
        let is_cube = m.uniforms.iter().any(|u| {
            u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && CUBE_SAMPLERS.contains(&u.gl_type)
                && (u16::from(u.binding)..u16::from(u.binding) + u.array_len.max(1)).contains(&u16::from(at))
        });
        if is_cube {
            cube |= 1 << i;
        }
    }
    Ok((binding[..n].to_vec(), cube))
}

/// The cube map sampler types' GL tokens (ES 3.0 table 2.10:
/// `samplerCube`, `samplerCubeShadow`, `isamplerCube`, `usamplerCube`).
const CUBE_SAMPLERS: [u16; 4] = [0x8B60, 0x8DC5, 0x8DCC, 0x8DD4];

/// A sysval the job manager's draw does not fill (it fills the viewport's
/// and the blend constants).
pub const NOT_FED_SYSVAL: &str =
    "mali jm: a program reading a sysval other than the viewport's and the blend constants is not built";
/// A pushed word of a kind the job manager's draw does not fill.
pub const NOT_FED_PUSH: &str = "mali jm: a program pushing a word other than a uniform's or a sysval's is not built";
/// A uniform buffer past UBO 0 (the uniforms) and the sysvals': ES 2.0
/// has no uniform blocks.
pub const NOT_FED_UNIFORMS: &str =
    "mali jm: a program naming a uniform buffer past the uniforms' and the sysvals' is not built";
/// A varying that is not a 16- or 32-bit vector at a generic location
/// (a built-in slot).
pub const NOT_FED_VARYING: &str =
    "mali jm: a varying other than a 16- or 32-bit vector at a generic location is not built";
/// A vertex input at a non-generic slot.
pub const NOT_FED_ATTRIBUTE: &str = "mali jm: a vertex input other than a generic attribute is not built";

/// `VARYING_SLOT_VAR0` (shader_enums.h).
const VARYING_SLOT_VAR0: u8 = 32;

/// Whether `pan_varying_format` (pan_nir_collect_varyings.c:15-55) has a
/// format for a varying of `ty` and `ncomps` components: 16- and 32-bit
/// floats, uints and ints, of 1 to 4 components.
fn varying_fed(ty: AluType, ncomps: u8) -> bool {
    matches!(ty.base(), AluType::FLOAT | AluType::UINT | AluType::INT)
        && matches!(ty.size(), 16 | 32)
        && (1..=4).contains(&ncomps)
}

/// What the job manager's draw (src/mali/backend_jm.rs) fills of a
/// program, refused by name at the compile, so that the link fails and
/// no draw finds it: the sysvals, the pushed words, the uniform buffers,
/// the varyings' formats (a fragment slot read at its own base type with
/// the vertex shader's size and count, `panfrost_bi_emit_varying_descs`,
/// G/pan_cmdstream.c:2737-2824) and the attribute slots.
fn fed(p: &BifrostProgram) -> R<()> {
    for st in [&p.vs.stage, &p.fs.stage] {
        let sysval_fed = |v: &u32| {
            matches!(
                *v,
                io_vs::PAN_SYSVAL_VIEWPORT_SCALE
                    | io_vs::PAN_SYSVAL_VIEWPORT_OFFSET
                    | io_vs::PAN_SYSVAL_BLEND_CONSTANTS
            )
        };
        if !st.sysvals.iter().all(sysval_fed) {
            return refuse(NOT_FED_SYSVAL);
        }
        let push_fed = |w: &BiPush| {
            matches!(
                w,
                BiPush::Sysval { .. }
                    | BiPush::Uniform(
                        FauWord::Uniform { .. } | FauWord::UniformHalves { .. } | FauWord::FbWposYTransform(_)
                    )
            )
        };
        if !st.push.iter().all(push_fed) {
            return refuse(NOT_FED_PUSH);
        }
        if st.ubo_count > 2 {
            return refuse(NOT_FED_UNIFORMS);
        }
    }
    for v in &p.vs.varyings {
        if let VsVarying::Generic { location, alu_type, ncomps, .. } = *v {
            if location < VARYING_SLOT_VAR0 || !varying_fed(alu_type, ncomps) {
                return refuse(NOT_FED_VARYING);
            }
        }
    }
    for &(location, ty) in &p.fs.varyings {
        if location < VARYING_SLOT_VAR0 {
            return refuse(NOT_FED_VARYING);
        }
        let vs = p.vs.varyings.iter().find_map(|v| match *v {
            VsVarying::Generic { location: l, alu_type, ncomps, .. } if l == location => Some((alu_type, ncomps)),
            _ => None,
        });
        if let Some((vty, ncomps)) = vs {
            if !varying_fed(AluType(ty.base().0 | vty.size()), ncomps) {
                return refuse(NOT_FED_VARYING);
            }
        }
    }
    if p.vs.attributes.iter().any(|&slot| slot < VERT_ATTRIB_GENERIC0) {
        return refuse(NOT_FED_ATTRIBUTE);
    }
    Ok(())
}

/// One stage of a [`KeptProgram`]: [`BifrostStage`] in the record's
/// memory (without `fau`, which [`BifrostStage::push`] names).
#[derive(Clone, Copy, Debug)]
pub struct KeptStage<'k> {
    pub code: &'k [u8],
    pub work_reg_count: u32,
    pub preload: u64,
    pub tls_size: u32,
    pub push: &'k [BiPush],
    pub sysvals: &'k [u32],
    pub ubo_count: u32,
    pub ubo: &'k [UboRow],
    pub textures: u64,
    pub samplers: &'k [u8],
    pub cube_samplers: u64,
}

/// [`BifrostVertex`] in the record's memory.
#[derive(Clone, Copy, Debug)]
pub struct KeptVertex<'k> {
    pub stage: KeptStage<'k>,
    pub idvs: bool,
    pub secondary: Option<(u32, u32, u64)>,
    pub attributes: &'k [u8],
    pub varyings: &'k [VsVarying],
    pub generic_size: u32,
    pub moved: &'k [MovedRow],
}

/// [`BifrostFragment`] in the record's memory.
#[derive(Clone, Copy, Debug)]
pub struct KeptFragment<'k> {
    pub stage: KeptStage<'k>,
    pub varyings: &'k [(u8, AluType)],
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
    pub outputs_read: u32,
    pub blend_types: [u8; 8],
    pub blend_returns: [u32; 8],
    pub helper_threads: bool,
}

/// A [`BifrostProgram`] as the record of its program's fragment shader
/// holds it (`MaliShader::arch7`): every slice in the record's keep
/// extent, freed with the record when the last program holding it lets go.
#[derive(Clone, Copy, Debug)]
pub struct KeptProgram<'k> {
    /// This record's own number, never zero: what is derived from the
    /// program, or uploaded of it, is kept under it. Its address would not
    /// do, which a later link may be given again.
    pub serial: core::num::NonZeroU32,
    pub gpu_id: u32,
    pub vs: KeptVertex<'k>,
    pub fs: KeptFragment<'k>,
}

/// The next [`KeptProgram::serial`].
fn next_serial() -> core::num::NonZeroU32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    static LAST: AtomicU32 = AtomicU32::new(0);
    loop {
        if let Some(n) = core::num::NonZeroU32::new(LAST.fetch_add(1, Ordering::Relaxed).wrapping_add(1)) {
            return n;
        }
    }
}

impl<'k> KeptProgram<'k> {
    /// Stage `vertex` (else the fragment stage)'s sampler bindings by
    /// descriptor index and its cube ones (`MaliShader::samplers`,
    /// `cube_samplers`).
    pub fn samplers(&self, vertex: bool) -> (&'k [u8], u64) {
        let s = if vertex { &self.vs.stage } else { &self.fs.stage };
        (s.samplers, s.cube_samplers)
    }

    /// The attribute records ([`BifrostVertex::attributes`]).
    pub fn attribute_count(&self) -> usize {
        self.vs.attributes.len()
    }

    /// The GL location attribute record `r` reads (its `VERT_ATTRIB_*`
    /// slot less [`VERT_ATTRIB_GENERIC0`]; [`fed`] refuses any other).
    pub fn attribute_location(&self, r: usize) -> Option<u8> {
        self.vs.attributes.get(r).and_then(|s| s.checked_sub(VERT_ATTRIB_GENERIC0))
    }
}

impl BifrostProgram {
    /// The program copied into `keep` ([`KeptProgram`]).
    pub fn keep<'k>(
        &self,
        keep: &'k Arena<'k>,
    ) -> Result<&'k KeptProgram<'k>, crate::shaderc::online::arena::ArenaError> {
        let stage = |s: &BifrostStage| -> Result<KeptStage<'k>, crate::shaderc::online::arena::ArenaError> {
            Ok(KeptStage {
                code: keep.alloc_copy(&s.code)?,
                work_reg_count: s.work_reg_count,
                preload: s.preload,
                tls_size: s.tls_size,
                push: keep.alloc_copy(&s.push)?,
                sysvals: keep.alloc_copy(&s.sysvals)?,
                ubo_count: s.ubo_count,
                ubo: keep.alloc_copy(&s.ubo)?,
                textures: s.textures,
                samplers: keep.alloc_copy(&s.samplers)?,
                cube_samplers: s.cube_samplers,
            })
        };
        let (v, f) = (&self.vs, &self.fs);
        let kept = KeptProgram {
            serial: next_serial(),
            gpu_id: self.gpu_id,
            vs: KeptVertex {
                stage: stage(&v.stage)?,
                idvs: v.idvs,
                secondary: v.secondary,
                attributes: keep.alloc_copy(&v.attributes)?,
                varyings: keep.alloc_copy(&v.varyings)?,
                generic_size: v.generic_size,
                moved: keep.alloc_copy(&v.moved)?,
            },
            fs: KeptFragment {
                stage: stage(&f.stage)?,
                varyings: keep.alloc_copy(&f.varyings)?,
                messages: f.messages,
                wait_6: f.wait_6,
                wait_7: f.wait_7,
                outputs_written: f.outputs_written,
                writes_depth: f.writes_depth,
                writes_stencil: f.writes_stencil,
                writes_coverage: f.writes_coverage,
                can_discard: f.can_discard,
                writes_global: f.writes_global,
                sample_shading: f.sample_shading,
                outputs_read: f.outputs_read,
                blend_types: f.blend_types,
                blend_returns: f.blend_returns,
                helper_threads: f.helper_threads,
            },
        };
        let one: &'k [KeptProgram<'k>] = keep.alloc_copy(core::slice::from_ref(&kept))?;
        Ok(&one[0])
    }
}
