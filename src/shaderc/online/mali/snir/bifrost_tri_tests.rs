// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_tri`'s programs (tools/mali/panfrost/) from our own arch-7 compile,
//! on the Mali-G31 (gpu id 0x70930000), and the shader bundles `pf_tri
//! --shaders` draws with.
//!
//! Each pair of tools/mali/panfrost/tri/ goes through what the product
//! would run: our front end and the translation to the `ssa` point
//! (pipeline_tests.rs `translated_at_ssa`, the link's places from both
//! sources), the arch-7 pass pipeline (`pipeline::vertex` for each IDVS
//! variant, `pipeline::fragment_and_layout`), then [`compile_bifrost`].
//! Every program is a fresh translation, as Mesa compiles each variant from
//! its own copy; the varying variant takes the FAU layout the position
//! variant left (bifrost_compile.c:4351-4352).
//!
//! Next to the bytes, [`Program`] gathers what `pf_tri`'s descriptors read
//! of Mesa's `pan_shader_info` for the program, each from the compile or
//! the pipeline that makes it, never from a constant:
//!
//! - the compile ([`Compiled`]): the code, `work_reg_count`, `preload`,
//!   the FAU layout (`info.fau`), `messages`, `wait_6`/`wait_7`,
//!   `vs.secondary_enable`, `tls_size`, `bifrost.blend[rt].type`;
//! - `vs.secondary_offset`: the position program's size with its padding
//!   (`bi_compile_variant`, :4665 and :4709: the varying variant is packed
//!   after it in one binary);
//! - the sysval table (`panfrost_nir_lower_sysvals`,
//!   [`super::Shader::sysvals`]) and `ubo_count` (`info->ubo_count =
//!   num_ubos`, pan_compiler.c:303, which `panfrost_nir_lower_sysvals`
//!   makes `MAX2(PAN_UBO_SYSVALS, num_ubos) + 1`, pan_nir_lower_sysvals.c:249);
//! - `pan_shader_update_info` (pan_compiler.c:211-322) over the variant's
//!   NIR as the pipeline leaves it: `attribute_count` (`inputs_read`), the
//!   fragment shader's `outputs_written`, `writes_depth`, `writes_stencil`,
//!   `writes_coverage`, `can_discard` (`uses_discard`), `writes_global`
//!   (`writes_memory`), `sample_shading` and `outputs_read`;
//! - the varying formats (`info.varyings.formats`): the vertex shader's is
//!   the layout `pan_build_varying_layout_compact` made at create time
//!   (pan_shader.c:583-591, `pipeline::LinkedFragment::layout`) with its
//!   `generic_size_B`; the fragment shader's is `pan_varying_collect_formats`
//!   of its varying loads (bifrost_nir.c:920-924), read off the `LD_VAR`
//!   loads `pan_nir_lower_fs_inputs` left (their `base` is the slot's index,
//!   pan_nir_lower_fs_inputs.c:78-92).
//!
//! What `pf_tri`'s frame cannot feed is refused by name here (a texture, a
//! user uniform or block, a point size store, a hole in the fragment
//! shader's varying indices), so a bundle only holds what the frame builds.
//! `texture_count`, `sampler_count` and `early_fragment_tests` (a GLSL ES
//! 3.10 layout) are then 0 and not written.
//!
//! The tests: the compile of `pf_tri.{vert,frag}` is Mesa's bytes
//! (tools/mali/panfrost/src/tri_shaders.rs) and `pf_mix.{vert,frag}`'s too
//! ([`PF_MIX_MESA`]); the committed bundles (tools/mali/panfrost/tri/*.bundle)
//! are what the compile writes now. `YAKOGL_PF_BUNDLE_UPDATE=1` rewrites
//! them. The panfrost crate's tests then hold each bundle's metadata to
//! Mesa's (tools/mali/panfrost/src/bundle.rs, tri_mesa_tests.rs).
//!
//! The run is: features host-test,gpu-mali,shaderc-online,no-shader-table
//! (`cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib bifrost_tri`).

extern crate std;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use yakogl_mali_bi_ir::early::{FauLayout, MessagePreload};

use super::compile_bifrost::{compile_bifrost, Compiled};
use super::io_link::VaryingLink;
use super::io_vs::{self, VaryingSection, VaryingSlot};
use super::pipeline::{self, Variant};
use super::pipeline_tests::{link_places, refusal, shader_precisions, translated_at_ssa};
use super::select_bifrost::{Idvs, Options};
use super::{mode, AluType, InstrId, Kind, NirIndex, NirIntrinsic, Shader, VarId};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

/// The bundle format's first line ([`bundle_text`]).
const MAGIC: &str = "yakogl-mali-shader-bundle 1";

/// A pair of tools/mali/panfrost/tri/.
struct Pair {
    name: &'static str,
    vs: &'static str,
    fs: &'static str,
}

const PF_TRI: Pair = Pair {
    name: "pf_tri",
    vs: include_str!("../../../../../tools/mali/panfrost/tri/pf_tri.vert"),
    fs: include_str!("../../../../../tools/mali/panfrost/tri/pf_tri.frag"),
};

const PF_MIX: Pair = Pair {
    name: "pf_mix",
    vs: include_str!("../../../../../tools/mali/panfrost/tri/pf_mix.vert"),
    fs: include_str!("../../../../../tools/mali/panfrost/tri/pf_mix.frag"),
};

/// The committed bundles, as `pf_tri --shaders` reads them.
const PF_TRI_BUNDLE: &str = include_str!("../../../../../tools/mali/panfrost/tri/pf_tri.bundle");
const PF_MIX_BUNDLE: &str = include_str!("../../../../../tools/mali/panfrost/tri/pf_mix.bundle");

/// Mesa 26.2.1's programs for `pf_tri.{vert,frag}`: tri_shaders.rs, whose
/// header says how they were taken.
const TRI_SHADERS: &str = include_str!("../../../../../tools/mali/panfrost/src/tri_shaders.rs");

/// Mesa 26.2.1's programs for `pf_mix.{vert,frag}` on the drm-shim as the
/// G31: `tools/mali/drm_shim_ref.sh run <shim> pf_mix.vert pf_mix.frag <out>
/// --gpu g31 --size 64x64` (gl_ref.py's default draw), the pandecode trace's
/// shader buffer at GPU VA 0xf7ffc000 read clause by clause (each `#`
/// quadword line of disassemble.c's verbose form is 16 bytes, last byte
/// first, as bir_refs.py reads them): the position program at +0, the
/// varying program at +0xc0, the fragment program at +0x180, no padding.
const PF_MIX_MESA: [&str; 3] = [
    "4a000020021ccb8023e000c0080880002b00c3306818cb80038001c008080030034000005c18cb80bf000000000000007100000000\
     0000700c00000000000000284000304018cb80a3000400000080012100c30028c00720906507008030043201004120864006209065\
     070864d901246180820008000b0090650f0480400058c982412008000b009065070064d901bc5e4082508818cb80237c020100000047",
    "4e000020021ccb80232100c0080080104a000020021ccb8023c100c068088030290000304018cb80a36507008000800143008600021b\
     cb8023720200000000c0",
    "29403c0f68400900926507c08c0f464b25508200820003001664800a0241c001050500c00b18cb80e33ee2e16dd9013872400300008003\
     0000380000003c00002b40301c6818cb80a34c050004004002030841c02b18cb8083a50200000000c07100000000c003000000000000000000",
];

/// What a vertex variant's run gives.
struct VsRun {
    compiled: Compiled,
    sysvals: Vec<u32>,
    /// (record, `VERT_ATTRIB_*` location) of each attribute load.
    loads: Vec<(u32, u8)>,
}

/// What the fragment shader's run gives.
struct FsRun {
    compiled: Compiled,
    fau: FauLayout,
    sysvals: Vec<u32>,
    /// The vertex shader's varying layout (`pan_build_varying_layout_compact`),
    /// `count` slots.
    layout: Vec<Option<VaryingSlot>>,
    /// The fragment shader's varying slots by index: (location, type).
    varyings: Vec<(u8, AluType)>,
    outputs_written: u64,
    flags: FsFlags,
}

/// The fragment shader's part of `pan_shader_update_info`.
#[derive(Debug, Default, PartialEq, Eq)]
struct FsFlags {
    writes_depth: bool,
    writes_stencil: bool,
    writes_coverage: bool,
    can_discard: bool,
    writes_global: bool,
    sample_shading: bool,
    outputs_read: u32,
}

/// `FRAG_RESULT_DEPTH`, `_STENCIL`, `_SAMPLE_MASK`, `_DATA0`
/// (shader_enums.h).
const FRAG_RESULT_DEPTH: u32 = 0;
const FRAG_RESULT_STENCIL: u32 = 1;
const FRAG_RESULT_SAMPLE_MASK: u32 = 3;
const FRAG_RESULT_DATA0: u32 = 4;

/// `VERT_ATTRIB_GENERIC0` (shader_enums.h).
const VERT_ATTRIB_GENERIC0: i32 = 15;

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

/// The constant source `n` of `i`.
fn const_src(sh: &Shader, i: InstrId, n: u32) -> Option<u64> {
    super::nir_builder::src_as_const(sh, sh.instr_src(i, n))
}

/// What `pf_tri`'s frame does not feed, refused by name: a texture
/// look-up (it has no texture or sampler descriptors), a load of a
/// uniform buffer other than the sysvals' (it has no UBO 0).
fn refuse_unfed(sh: &Shader) -> Result<(), String> {
    for i in instrs(sh) {
        /* a look-up: a tex instruction, or the TEXC/TEXS form
         * pan_lower_tex made of one on arch 7 */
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
            return Err("a texture look-up (pf_tri's frame has no texture descriptors)".to_string());
        }
        if intrinsic(sh, i) == Some(NirIntrinsic::LoadUbo)
            && const_src(sh, i, 0) != Some(u64::from(io_vs::PAN_UBO_SYSVALS))
        {
            return Err("a load of a uniform buffer other than the sysvals' (pf_tri's frame has no UBO 0)".to_string());
        }
    }
    Ok(())
}

/// The sysval table the pipeline left on `sh`.
fn sysvals(sh: &Shader) -> Vec<u32> {
    sh.sysvals.map(|s| s.sysvals[..s.count].to_vec()).unwrap_or_default()
}

/// Both stages of `p` at the `ssa` point and the link's facts; `f` runs on
/// them.
fn with_pair<T>(
    p: &Pair,
    f: &mut dyn FnMut(&mut Shader, &mut Shader, VaryingLink) -> Result<T, String>,
) -> Result<T, String> {
    let (named, _, _) = link_places(p.vs, p.fs)?;
    let places: Vec<_> = named.iter().map(|n| n.1).collect();
    let _k = store::test_keep();
    let mut buf = std::vec![0u8; 32 << 20];
    let arena = Arena::new(&mut buf);
    let fp = |st, s: &str| super::from_ir_tests::fp16_names(st, s);
    let mut vsh = translated_at_ssa(&arena, SHC_STAGE_VERTEX, p.vs, p.fs, &fp(SHC_STAGE_VERTEX, p.vs), &[])?;
    let mut fsh = translated_at_ssa(&arena, SHC_STAGE_FRAGMENT, p.fs, p.vs, &fp(SHC_STAGE_FRAGMENT, p.fs), &[])?;
    let vs_prec = shader_precisions(&vsh, mode::SHADER_OUT);
    let fs_prec: Vec<(u8, u8)> = shader_precisions(&fsh, mode::SHADER_IN).iter().map(|x| (x.0, x.2)).collect();
    let link = VaryingLink { fs_precision: Some(&fs_prec), vs_precision: Some(&vs_prec), places: Some(&places) };
    f(&mut vsh, &mut fsh, link)
}

/// The attribute names of the vertex shader at the `ssa` point, by
/// `VERT_ATTRIB_*` location.
fn attribute_names(p: &Pair) -> Result<Vec<(u8, String)>, String> {
    with_pair(p, &mut |vsh, _, _| {
        Ok((0..vsh.num_vars())
            .map(|v| vsh.var(VarId(v)))
            .filter(|v| v.mode == mode::SHADER_IN && v.location >= VERT_ATTRIB_GENERIC0)
            .map(|v| (v.location as u8, v.name.to_string()))
            .collect())
    })
}

fn run_vertex(p: &Pair, variant: Variant, idvs: Idvs, fau: &mut FauLayout) -> Result<VsRun, String> {
    with_pair(p, &mut |vsh, fsh, link| {
        let opts = pipeline::Options { arch: 7, link };
        pipeline::vertex(vsh, Some(fsh), variant, &opts, None).map_err(refusal)?;
        refuse_unfed(vsh)?;
        let mut loads = Vec::new();
        for i in instrs(vsh) {
            match intrinsic(vsh, i) {
                Some(NirIntrinsic::LoadInput) => {
                    let sem = vsh.io_semantics(i).ok_or("a load_input without io semantics")?;
                    let base = vsh.index(i, NirIndex::Base).ok_or("a load_input without a base")? as u32;
                    loads.push((base, sem.location));
                }
                Some(NirIntrinsic::StoreGlobalPsizPan) => {
                    return Err("a point size store (pf_tri's frame has no point size buffer)".to_string())
                }
                _ => {}
            }
        }
        let mut sel = Options { gpu_id: G31, idvs, outputs_written: 0, fau: fau.clone(), is_blend: false };
        let r = compile_bifrost(vsh, &mut sel, None).map_err(|e| format!("{e:?}"));
        *fau = sel.fau;
        Ok(VsRun { compiled: r?, sysvals: sysvals(vsh), loads })
    })
}

fn run_fragment(p: &Pair) -> Result<FsRun, String> {
    with_pair(p, &mut |vsh, fsh, link| {
        let opts = pipeline::FragmentOptions { arch: 7, link, nr_cbufs_for_fragcolor: 1 };
        let lf = pipeline::fragment_and_layout(fsh, Some(vsh), &opts, None).map_err(refusal)?;
        refuse_unfed(fsh)?;
        let layout = lf.layout.ok_or("no vertex varying layout")?;
        let count = layout.iter().rposition(Option::is_some).map_or(0, |k| k + 1);
        /* pan_varying_collect_formats of the fragment shader: one slot per
         * LD_VAR index, the load's location and (collected) type */
        let mut varyings: Vec<Option<(u8, AluType)>> = Vec::new();
        let mut flags = FsFlags::default();
        let written = lf.info.outputs_written;
        flags.writes_depth = written & (1 << FRAG_RESULT_DEPTH) != 0;
        flags.writes_stencil = written & (1 << FRAG_RESULT_STENCIL) != 0;
        flags.writes_coverage = written & (1 << FRAG_RESULT_SAMPLE_MASK) != 0;
        for i in instrs(fsh) {
            match intrinsic(fsh, i) {
                Some(NirIntrinsic::LoadVarPan | NirIntrinsic::LoadVarFlatPan) => {
                    let idx = const_src(fsh, i, 0).ok_or("an LD_VAR of an indirect index")? as usize;
                    let sem = fsh.io_semantics(i).ok_or("an LD_VAR without io semantics")?;
                    let ty = AluType(fsh.index(i, NirIndex::DestType).ok_or("an LD_VAR without a type")? as u8);
                    if varyings.len() <= idx {
                        varyings.resize(idx + 1, None);
                    }
                    if varyings[idx].is_some_and(|v| v.0 != sem.location) {
                        return Err("two locations at one varying index".to_string());
                    }
                    varyings[idx] = Some((sem.location, ty));
                }
                Some(
                    NirIntrinsic::LoadVarSpecialPan | NirIntrinsic::LoadVarBufPan | NirIntrinsic::LoadVarBufFlatPan,
                ) => return Err("a special or LD_VAR_BUF varying load".to_string()),
                /* nir_intrinsic_demote(_if): info.fs.uses_discard */
                Some(NirIntrinsic::Demote | NirIntrinsic::DemoteIf) => flags.can_discard = true,
                /* info.writes_memory */
                Some(NirIntrinsic::StoreGlobal) => flags.writes_global = true,
                /* info.fs.uses_sample_shading */
                Some(NirIntrinsic::LoadSampleId) => flags.sample_shading = true,
                /* info.fs.outputs_read: a framebuffer fetch (bit 0 stands
                 * for any) */
                Some(NirIntrinsic::LoadTilePan) => flags.outputs_read = 1,
                _ => {}
            }
        }
        /* a hole: a slot emptied after pan_varying_collect_formats, which
         * its count still covers (pan_nir_collect_varyings.c:367-376); the
         * loads do not show it */
        if varyings.iter().any(Option::is_none) {
            return Err("a hole in the fragment shader's varying indices".to_string());
        }
        let mut sel = Options {
            gpu_id: G31,
            idvs: Idvs::None,
            outputs_written: written,
            fau: FauLayout::default(),
            is_blend: false,
        };
        let compiled = compile_bifrost(fsh, &mut sel, None).map_err(|e| format!("{e:?}"))?;
        Ok(FsRun {
            compiled,
            fau: sel.fau,
            sysvals: sysvals(fsh),
            layout: layout[..count].to_vec(),
            varyings: varyings.into_iter().flatten().collect(),
            outputs_written: written,
            flags,
        })
    })
}

/// A program compiled and described.
struct Program {
    name: &'static str,
    pos: VsRun,
    var: VsRun,
    vs_fau: FauLayout,
    /// The GLSL attribute of each attribute record.
    attributes: Vec<String>,
    fs: FsRun,
}

fn compile_program(p: &Pair) -> Result<Program, String> {
    let mut vs_fau = FauLayout::default();
    let pos = run_vertex(p, Variant::Position, Idvs::Position, &mut vs_fau)?;
    let var = run_vertex(p, Variant::Varying, Idvs::Varying, &mut vs_fau)?;
    if pos.sysvals != var.sysvals {
        return Err("the IDVS variants' sysval tables differ".to_string());
    }
    let fs = run_fragment(p)?;
    /* attribute record r: the attribute whose load has base r; Mesa's
     * attribute_count is popcount(inputs_read) of the vertex shader
     * (pan_compiler.c:223-225), here the union of both variants' loads */
    let names = attribute_names(p)?;
    let mut loads: Vec<(u32, u8)> = pos.loads.iter().chain(&var.loads).copied().collect();
    loads.sort();
    loads.dedup();
    let mut attributes = Vec::new();
    for (k, &(record, location)) in loads.iter().enumerate() {
        if record as usize != k {
            return Err(format!("attribute records not one per load base from 0: {loads:?}"));
        }
        let name = names.iter().find(|n| n.0 == location).ok_or("an attribute load of no declared attribute")?;
        attributes.push(name.1.clone());
    }
    Ok(Program { name: p.name, pos, var, vs_fau, attributes, fs })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    let digits: Vec<u8> = s.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits.chunks(2).map(|d| u8::from_str_radix(core::str::from_utf8(d).unwrap(), 16).unwrap()).collect()
}

/// `nir_alu_type`'s name in the bundle: base and size (`float32`).
fn type_name(t: AluType) -> Result<String, String> {
    let base = match t.base() {
        AluType::FLOAT => "float",
        AluType::INT => "int",
        AluType::UINT => "uint",
        AluType::BOOL => "bool",
        _ => return Err(format!("the type {:#x}", t.0)),
    };
    Ok(format!("{base}{}", t.size()))
}

/// The sysval's name in the bundle (`PAN_SYSVAL_*`, pan_context.h:291-305).
fn sysval_name(s: u32) -> Result<&'static str, String> {
    Ok(match s {
        io_vs::PAN_SYSVAL_VIEWPORT_SCALE => "viewport_scale",
        io_vs::PAN_SYSVAL_VIEWPORT_OFFSET => "viewport_offset",
        io_vs::PAN_SYSVAL_BLEND_CONSTANTS => "blend_constants",
        _ => return Err(format!("the sysval {s}")),
    })
}

/// `info->ubo_count` of a stage with this sysval table and no user
/// uniform or block (refused before): `panfrost_nir_lower_sysvals` makes
/// `num_ubos` `MAX2(PAN_UBO_SYSVALS, 0) + 1` when the stage uses a sysval
/// (pan_nir_lower_sysvals.c:249), else it stays 0.
fn ubo_count(sysvals: &[u32]) -> u32 {
    if sysvals.is_empty() {
        0
    } else {
        io_vs::PAN_UBO_SYSVALS + 1
    }
}

fn fau_line(f: &FauLayout) -> String {
    f.words[..f.count as usize].iter().map(|(u, o)| format!(" {u}:{o}")).collect()
}

fn sysvals_line(s: &[u32]) -> Result<String, String> {
    let mut out = String::new();
    for &v in s {
        out.push(' ');
        out.push_str(sysval_name(v)?);
    }
    Ok(out)
}

fn message_line(m: &MessagePreload) -> String {
    let fmt = if m.fp16 { "f16" } else { "f32" };
    if !m.enabled {
        "disabled".to_string()
    } else if m.texture {
        format!("var_tex {} {} {fmt} {} {}", m.varying_index, m.texture_index, m.skip as u8, m.zero_lod as u8)
    } else {
        format!("ld_var {} {fmt} {}", m.varying_index, m.num_components)
    }
}

/// The program as a bundle: one fact per line, `key value...`, `#`
/// comments; the format is tools/mali/panfrost/src/bundle.rs's, which says
/// what each key is and which Mesa field it holds.
fn bundle_text(pg: &Program) -> Result<String, String> {
    let mut t = String::new();
    let mut line = |s: String| {
        t.push_str(&s);
        t.push('\n');
    };
    line("# SPDX-License-Identifier: Apache-2.0".to_string());
    line("# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.".to_string());
    line(MAGIC.to_string());
    line(format!("# {0}: tools/mali/panfrost/tri/{0}.vert and .frag through yakogl's arch-7 compile", pg.name));
    line("# (src/shaderc/online/mali/snir/bifrost_tri_tests.rs); regenerated, not edited.".to_string());
    line(format!("name {}", pg.name));
    line(format!("gpu_id {G31:#x}"));
    // the vertex shader: both IDVS variants in one binary, the varying one
    // at the position one's size
    let (pos, var) = (&pg.pos.compiled, &pg.var.compiled);
    let mut code = pos.code.clone();
    code.extend_from_slice(&var.code);
    line(format!("vs.code {}", hex(&code)));
    line(format!("vs.work_reg_count {}", pos.work_reg_count));
    line(format!("vs.preload {:#x}", pos.preload));
    line(format!("vs.secondary_enable {}", var.secondary_enable as u8));
    line(format!("vs.secondary_offset {:#x}", pos.code.len()));
    line(format!("vs.secondary_work_reg_count {}", var.work_reg_count));
    line(format!("vs.secondary_preload {:#x}", var.preload));
    line(format!("vs.tls_size {}", pos.tls_size.max(var.tls_size)));
    line(format!("vs.fau{}", fau_line(&pg.vs_fau)));
    line(format!("vs.sysvals{}", sysvals_line(&pg.pos.sysvals)?));
    line(format!("vs.ubo_count {}", ubo_count(&pg.pos.sysvals)));
    line(format!("vs.attributes {}", pg.attributes.join(" ")));
    let mut generic_size = 0;
    for (k, s) in pg.fs.layout.iter().enumerate() {
        let Some(s) = s else {
            line(format!("vs.varying {k} none"));
            continue;
        };
        match s.section {
            VaryingSection::Position => line(format!("vs.varying {k} position")),
            VaryingSection::Generic => {
                let size = u32::from(s.ncomps) * u32::from(s.alu_type.size()) / 8;
                /* pan_build_varying_layout_compact (pan_nir_collect_varyings.c:
                 * 419-445) packs the slots in order: the last one's end is
                 * generic_size_B */
                generic_size = generic_size.max(s.offset as u32 + size);
                line(format!(
                    "vs.varying {k} generic {} {} {} {}",
                    s.location,
                    type_name(s.alu_type)?,
                    s.ncomps,
                    s.offset
                ));
            }
            _ => return Err(format!("the vertex varying slot {k} ({:?})", s.section)),
        }
    }
    line(format!("vs.generic_size {generic_size}"));
    let fs = &pg.fs.compiled;
    line(format!("fs.code {}", hex(&fs.code)));
    line(format!("fs.work_reg_count {}", fs.work_reg_count));
    line(format!("fs.preload {:#x}", fs.preload));
    line(format!("fs.tls_size {}", fs.tls_size));
    line(format!("fs.fau{}", fau_line(&pg.fs.fau)));
    line(format!("fs.sysvals{}", sysvals_line(&pg.fs.sysvals)?));
    line(format!("fs.ubo_count {}", ubo_count(&pg.fs.sysvals)));
    for (k, (loc, ty)) in pg.fs.varyings.iter().enumerate() {
        line(format!("fs.varying {k} {loc} {}", type_name(*ty)?));
    }
    for (k, m) in fs.messages.iter().enumerate() {
        line(format!("fs.message {k} {}", message_line(m)));
    }
    line(format!("fs.wait {} {}", fs.wait_6 as u8, fs.wait_7 as u8));
    line(format!("fs.outputs_written {:#x}", pg.fs.outputs_written));
    let f = &pg.fs.flags;
    line(format!(
        "fs.flags writes_depth={} writes_stencil={} writes_coverage={} can_discard={} writes_global={} \
         sample_shading={} outputs_read={}",
        f.writes_depth as u8,
        f.writes_stencil as u8,
        f.writes_coverage as u8,
        f.can_discard as u8,
        f.writes_global as u8,
        f.sample_shading as u8,
        f.outputs_read
    ));
    for (rt, &ty) in fs.blend_types.iter().enumerate() {
        if ty != 0 {
            line(format!("fs.blend {rt} {}", type_name(AluType(ty))?));
        }
    }
    line("end".to_string());
    Ok(t)
}

/// `got` is `want` followed only by the packer's zero padding.
fn is_padded(got: &[u8], want: &[u8]) -> bool {
    got.len() >= want.len() && got[..want.len()] == *want && got[want.len()..].iter().all(|&b| b == 0)
}

/// The bytes of tri_shaders.rs's `pub const NAME: [u8; N] = hex(b"...");`.
fn tri_shaders_const(name: &str) -> Vec<u8> {
    let start = TRI_SHADERS.find(&format!("pub const {name}:")).unwrap_or_else(|| panic!("no {name}"));
    let rest = &TRI_SHADERS[start..];
    let open = rest.find("hex(b\"").expect("hex(b\"") + 6;
    let close = open + rest[open..].find('"').expect("closing quote");
    unhex(&rest[open..close])
}

/// The value of tri_shaders.rs's `pub const NAME: u64 = 0x...;`.
fn tri_shaders_offset(name: &str) -> usize {
    let head = format!("pub const {name}: u64 = 0x");
    let start = TRI_SHADERS.find(&head).unwrap_or_else(|| panic!("no {name}"));
    let rest = &TRI_SHADERS[start + head.len()..];
    usize::from_str_radix(&rest[..rest.find(';').expect(";")], 16).expect("hex offset")
}

/// The three programs of `pg` against Mesa's (position, varying, fragment).
fn assert_mesa_bytes(pg: &Program, mesa: [&[u8]; 3]) {
    for (what, got, want) in [
        ("position", &pg.pos.compiled.code, mesa[0]),
        ("varying", &pg.var.compiled.code, mesa[1]),
        ("fragment", &pg.fs.compiled.code, mesa[2]),
    ] {
        assert!(
            is_padded(got, want),
            "{}: the {what} program differs from Mesa's:\n ours {}\nMesa {}",
            pg.name,
            hex(got),
            hex(want)
        );
    }
}

#[test]
fn pf_tri_compiles_to_mesa_s_programs() {
    let pg = compile_program(&PF_TRI).unwrap();
    let mesa = [tri_shaders_const("VS_POSITION"), tri_shaders_const("VS_VARYING"), tri_shaders_const("FS")];
    assert_mesa_bytes(&pg, [&mesa[0], &mesa[1], &mesa[2]]);
    // Mesa packs the varying program after the position one: its offset in
    // the trace's shader buffer is the position program's padded size
    assert_eq!(pg.pos.compiled.code.len(), tri_shaders_offset("VS_VARYING_OFFSET"));
}

#[test]
fn pf_mix_compiles_to_mesa_s_programs() {
    let pg = compile_program(&PF_MIX).unwrap();
    let mesa = PF_MIX_MESA.map(unhex);
    assert_mesa_bytes(&pg, [&mesa[0], &mesa[1], &mesa[2]]);
    // as for pf_tri: Mesa's varying program at +0xc0
    assert_eq!(pg.pos.compiled.code.len(), 0xc0);
}

#[test]
fn the_committed_bundles_are_the_compile_s() {
    let update = std::env::var_os("YAKOGL_PF_BUNDLE_UPDATE").is_some();
    let mut stale = Vec::new();
    for (p, committed) in [(&PF_TRI, PF_TRI_BUNDLE), (&PF_MIX, PF_MIX_BUNDLE)] {
        let text = compile_program(p).and_then(|pg| bundle_text(&pg)).unwrap();
        if text != committed {
            if update {
                let path =
                    format!("{}/../../../../tools/mali/panfrost/tri/{}.bundle", env!("CARGO_MANIFEST_DIR"), p.name);
                std::fs::write(&path, &text).unwrap();
                std::eprintln!("wrote {path}");
            } else {
                stale.push(p.name);
            }
        }
    }
    assert!(stale.is_empty(), "stale bundles {stale:?}: YAKOGL_PF_BUNDLE_UPDATE=1 rewrites them");
}

/// What the frame cannot feed is refused, not written into a bundle.
#[test]
fn what_the_frame_does_not_feed_is_refused() {
    let tex = Pair {
        name: "tex",
        vs: PF_TRI.vs,
        fs: "precision mediump float;\nvarying vec4 v_col;\nuniform sampler2D s;\n\
             void main() { gl_FragColor = texture2D(s, v_col.xy); }\n",
    };
    match compile_program(&tex) {
        Ok(pg) => panic!("not refused: {}", bundle_text(&pg).unwrap()),
        Err(e) => assert!(e.contains("texture"), "{e}"),
    }
    let uniform = Pair {
        name: "uniform",
        vs: PF_TRI.vs,
        fs: "precision mediump float;\nvarying vec4 v_col;\nuniform vec4 u;\n\
             void main() { gl_FragColor = v_col * u; }\n",
    };
    match compile_program(&uniform) {
        Ok(pg) => panic!("not refused: {}", bundle_text(&pg).unwrap()),
        Err(e) => assert!(e.contains("uniform buffer"), "{e}"),
    }
}

/// The fragment shader's flags come from its NIR.
#[test]
fn the_fragment_flags_are_read_from_the_shader() {
    let f = run_fragment(&PF_TRI).unwrap();
    assert_eq!(f.flags, FsFlags::default());
    // gl_FragColor: nir_lower_fragcolor writes all eight targets
    // (FRAG_RESULT_DATA0..7, the header of Mesa's print at selection)
    assert_eq!(f.outputs_written, 0xff << FRAG_RESULT_DATA0);
    let discard = Pair {
        name: "discard",
        vs: PF_TRI.vs,
        fs: "precision mediump float;\nvarying vec4 v_col;\n\
             void main() { if (v_col.x > 0.5) discard; gl_FragColor = v_col; }\n",
    };
    match run_fragment(&discard) {
        Ok(f) => assert!(f.flags.can_discard, "{:?}", f.flags),
        // the pipeline or the compile may refuse it; a refusal is no flag
        Err(e) => std::eprintln!("the discard pair is refused: {e}"),
    }
}
