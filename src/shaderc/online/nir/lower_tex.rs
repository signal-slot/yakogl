// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Broadcom
// SPDX-FileCopyrightText: 2023 Valve Corporation
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_tex.c (nir_lower_tex with the options of
//    st_finalize_nir and pan_preprocess_nir: project_src, the zero LOD, lower_zero_lod,
//    lower_gradient_cube_map, nir_lower_txs_lod)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (the texture instruction's predicates:
//    nir_tex_instr_is_query, nir_tex_instr_need_sampler, nir_tex_instr_has_implicit_derivative,
//    nir_shader_supports_implicit_lod, nir_tex_instr_has_explicit_tg4_offsets)
// Upstream-Copyright: Copyright (C) 2015 Broadcom, Copyright (C) 2023 Valve Corporation
//    (nir_lower_tex.c)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_tex` with the options its two callers on an ES program for
//! panfrost give it:
//!
//! - the state tracker's `st_finalize_nir` (st_glsl_to_nir.cpp:731-740):
//!   panfrost has `texrect` (u_screen.c:163) and not
//!   `texture_gather_offsets`, so the pass runs with `lower_tg4_offsets`
//!   only ([`Options::ST`]);
//! - `pan_preprocess_nir` (pan_compiler.c:117-129): `lower_txs_lod`,
//!   `lower_txp = ~0`, `lower_tg4_offsets`, `lower_tg4_broadcom_swizzle`,
//!   `lower_txd_cube_map` and `lower_invalid_implicit_lod`; `lower_txd` is
//!   off from v6 on ([`Options::PAN`]).
//!
//! With these options the walk (`nir_lower_tex_block`, :1560-1862) does,
//! on each texture instruction in program order:
//!
//! - a projector is divided out of the coordinate and the comparator
//!   (`project_src`, :54-109; every dimension with `lower_txp = ~0`);
//! - a `txf`, `txs`, `txl` or `query_levels` without a LOD gets a LOD of
//!   0 (:1782-1793);
//! - in a stage without implicit derivatives (a vertex shader), a `tex`
//!   or `txb` becomes a `txl` of LOD 0 (`lower_zero_lod`, :296-307);
//! - a `txd` of a cube map becomes a `txl` of the LOD its gradients give
//!   (`lower_gradient_cube_map`, :681-824);
//! - a `txs` of a LOD other than the constant 0 reads LOD 0 and is
//!   minified (`nir_lower_txs_lod`, :1236-1278).
//!
//! Refused by name, before the shader changes, are the forms these
//! options lower and this port does not have: a `tg4` (the broadcom
//! swizzle, explicit offsets), a `lod` query in a stage without implicit derivatives, and a bias or
//! minimum LOD on a look-up `lower_zero_lod` changes (GLSL ES has neither
//! in a vertex shader). The other options are off at both call sites.
//!
//! The pass reports progress as Mesa computes it; whatever it returns,
//! `nir_lower_tex_impl` keeps only the control-flow metadata (:1878,
//! `nir_progress(true, ...)`).

use super::nir_builder::{channel, src_as_const, swizzle, trim_vector, vec};
use super::{
    metadata, AluType, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, SamplerDim, Shader, Stage, Tex, TexOp,
    TexSrcType,
};

const PASS: &str = "nir_lower_tex";

type R<T> = Result<T, PassError>;

/// The `nir_lower_tex_options` fields the two call sites set (the others
/// are 0 at both).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// `lower_txp`: a bit per `glsl_sampler_dim`.
    pub lower_txp: u32,
    pub lower_txs_lod: bool,
    pub lower_tg4_offsets: bool,
    pub lower_tg4_broadcom_swizzle: bool,
    pub lower_txd_cube_map: bool,
    pub lower_invalid_implicit_lod: bool,
}

impl Options {
    /// `st_finalize_nir`'s options on panfrost (st_glsl_to_nir.cpp:
    /// 731-740: `lower_rect` is 0, `texrect` being set).
    pub const ST: Options = Options {
        lower_txp: 0,
        lower_txs_lod: false,
        lower_tg4_offsets: true,
        lower_tg4_broadcom_swizzle: false,
        lower_txd_cube_map: false,
        lower_invalid_implicit_lod: false,
    };

    /// `pan_preprocess_nir`'s options from v6 on (pan_compiler.c:118-126).
    pub const PAN: Options = Options {
        lower_txp: !0,
        lower_txs_lod: true,
        lower_tg4_offsets: true,
        lower_tg4_broadcom_swizzle: true,
        lower_txd_cube_map: true,
        lower_invalid_implicit_lod: true,
    };
}

/// `nir_tex_instr_is_query` (nir.c:3542-3584) for the ops [`TexOp`] has.
pub fn is_query(op: TexOp) -> bool {
    matches!(
        op,
        TexOp::Txs
            | TexOp::Lod
            | TexOp::TextureSamples
            | TexOp::QueryLevels
            | TexOp::LodBias
            | TexOp::DescriptorAmd
            | TexOp::SamplerDescriptorAmd
            | TexOp::ImageMinLodAgx
            | TexOp::CustomBorderColorAgx
            | TexOp::HasCustomBorderColorAgx
            | TexOp::HdrDimNv
            | TexOp::TexTypeNv
            | TexOp::SamplePosNv
            | TexOp::ResinfoIntel
            | TexOp::SparseResidencyIntel
            | TexOp::SparseResidencyTxfIntel
    )
}

/// `nir_tex_instr_need_sampler` (nir.c:3441-3461) for the ops [`TexOp`]
/// has.
pub fn need_sampler(op: TexOp) -> bool {
    !matches!(
        op,
        TexOp::Txf
            | TexOp::TxfMs
            | TexOp::Txs
            | TexOp::QueryLevels
            | TexOp::TextureSamples
            | TexOp::SamplesIdentical
            | TexOp::DescriptorAmd
            | TexOp::ImageMinLodAgx
            | TexOp::FragmentMaskFetchAmd
            | TexOp::FragmentFetchAmd
            | TexOp::ResinfoIntel
            | TexOp::SparseResidencyTxfIntel
    )
}

/// `nir_tex_instr_has_implicit_derivative` (nir.c:3586-3599).
pub fn has_implicit_derivative(sh: &Shader, n: u32) -> bool {
    let t = sh.tex(n);
    match t.op {
        TexOp::Tex | TexOp::Txb | TexOp::Lod => true,
        TexOp::Tg4 => t.is_gather_implicit_lod,
        _ => false,
    }
}

/// `nir_shader_supports_implicit_lod` (nir.c:2404-2410) for the stages
/// an ES program has.
fn supports_implicit_lod(sh: &Shader) -> bool {
    sh.stage == Stage::Fragment
}

/// `nir_tex_instr_has_explicit_tg4_offsets` (nir.c:1023-1030).
fn has_explicit_tg4_offsets(sh: &Shader, n: u32) -> bool {
    let t = sh.tex(n);
    t.op == TexOp::Tg4 && t.tg4_offsets != [[0, 1], [1, 1], [1, 0], [0, 0]]
}

/// The look-up `i` (texture `n`), when [`Options`] `o` lowers it in a way
/// this port does not have: the refusal's text.
fn not_ported(sh: &Shader, i: InstrId, n: u32, o: &Options) -> Option<&'static str> {
    let t = sh.tex(n);
    if t.op == TexOp::Tg4 && (o.lower_tg4_broadcom_swizzle || (o.lower_tg4_offsets && has_explicit_tg4_offsets(sh, n)))
    {
        return Some("a tg4 (the broadcom swizzle or explicit offsets)");
    }
    if o.lower_invalid_implicit_lod
        && has_implicit_derivative(sh, n)
        && t.dim != SamplerDim::Rect
        && !supports_implicit_lod(sh)
    {
        if t.op == TexOp::Lod {
            return Some("a lod query without implicit derivatives");
        }
        if sh.tex_src_index(i, TexSrcType::Bias).is_some() || sh.tex_src_index(i, TexSrcType::MinLod).is_some() {
            return Some("an implicit LOD with a bias or a minimum LOD, where there are no derivatives");
        }
    }
    None
}

/// `project_src` (:54-109): the coordinate and the comparator times the
/// reciprocal of the projector, which goes; an array index keeps its
/// value.
fn project_src(sh: &mut Shader, i: InstrId, n: u32) -> R<bool> {
    let Some(proj) = sh.tex_steal_src(i, TexSrcType::Projector) else { return Ok(false) };
    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
    let inv_proj = b.alu(NirOp::Frcp, &[proj.into()])?;
    for k in 0..b.sh.instr_num_srcs(i) {
        let s = b.sh.instr_src(i, k);
        let t = b.sh.src(s).tex_src_type;
        if !matches!(t, TexSrcType::Coord | TexSrcType::Comparator) {
            continue;
        }
        let unprojected = b.sh.src_def(s);
        let mut projected = b.alu(NirOp::Fmul, &[unprojected.into(), inv_proj.into()])?;
        let tex = *b.sh.tex(n);
        if tex.is_array && t == TexSrcType::Coord {
            let last = tex.coord_components - 1;
            let mut comps = [DefId::NONE; 4];
            for (c, d) in comps.iter_mut().enumerate().take(last as usize) {
                *d = channel(&mut b, projected, c as u8)?;
            }
            comps[last as usize] = channel(&mut b, unprojected, last)?;
            projected = vec(&mut b, &comps[..tex.coord_components as usize])?;
        }
        b.sh.src_rewrite(s, projected);
    }
    Ok(true)
}

/// `lower_lod` (:267-288) after `lower_zero_lod` (:296-307) of a `tex` or
/// `txb` with neither bias nor minimum LOD ([`not_ported`]): a LOD source
/// of the 32-bit integer 0, and the op `txl`.
fn lower_zero_lod(sh: &mut Shader, i: InstrId, n: u32) -> R<()> {
    let zero = Builder::at(sh, Cursor::BeforeInstr(i)).imm(32, 0)?;
    sh.tex_add_src(i, TexSrcType::Lod, zero)?;
    sh.tex_mut(n).op = TexOp::Txl;
    Ok(())
}

/// `nir_lower_txs_lod` (:1236-1278): a size query of a LOD other than
/// the constant 0 reads LOD 0, and its result is minified,
/// `min(txs, max(txs >> lod, 1))`, but for an array's layer count.
fn lower_txs_lod(sh: &mut Shader, i: InstrId, n: u32) -> R<bool> {
    let Some(k) = sh.tex_src_index(i, TexSrcType::Lod) else { return Ok(false) };
    let s = sh.instr_src(i, k);
    if src_as_const(sh, s).is_some_and(|v| v as u32 == 0) {
        return Ok(false);
    }
    let def = sh.instr(i).def;
    let dest_size = sh.def(def).comps;
    let lod = sh.src_def(s);
    let zero = Builder::at(sh, Cursor::BeforeInstr(i)).imm(32, 0)?;
    sh.src_rewrite(s, zero);
    let mut b = Builder::at(sh, Cursor::AfterInstr(i));
    let shifted = b.alu(NirOp::Ushr, &[def.into(), lod.into()])?;
    let one = b.imm(32, 1)?;
    let at_least_one = b.alu(NirOp::Imax, &[shifted.into(), one.into()])?;
    let mut minified = b.alu(NirOp::Imin, &[def.into(), at_least_one.into()])?;
    if b.sh.tex(n).is_array {
        let mut comps = [DefId::NONE; 3];
        for (c, d) in comps.iter_mut().enumerate().take(dest_size as usize - 1) {
            *d = channel(&mut b, minified, c as u8)?;
        }
        comps[dest_size as usize - 1] = channel(&mut b, def, dest_size - 1)?;
        minified = vec(&mut b, &comps[..dest_size as usize])?;
    }
    let after = b.sh.def_instr(minified);
    sh.def_rewrite_uses_after_instr(def, minified, after);
    Ok(true)
}

/// `nir_get_texture_size` (nir_builtin_builder.c:456-464): a size query of
/// the look-up `i`'s texture (`n`) at LOD 0, before it.
fn texture_size(b: &mut Builder, i: InstrId, n: u32) -> R<DefId> {
    let t = *b.sh.tex(n);
    let mut srcs = [(TexSrcType::None, DefId::NONE); 7];
    let mut count = 0;
    for s in b.sh.instr_srcs(i) {
        let ty = b.sh.src(s).tex_src_type;
        if matches!(
            ty,
            TexSrcType::TextureDeref
                | TexSrcType::SamplerDeref
                | TexSrcType::TextureOffset
                | TexSrcType::SamplerOffset
                | TexSrcType::TextureHandle
                | TexSrcType::SamplerHandle
        ) {
            srcs[count] = (ty, b.sh.src_def(s));
            count += 1;
        }
    }
    let mut q = Tex::new(TexOp::Txs, t.dim, AluType::INT32);
    q.is_array = t.is_array;
    q.is_shadow = t.is_shadow;
    q.is_new_style_shadow = t.is_new_style_shadow;
    q.texture_index = t.texture_index;
    q.sampler_index = t.sampler_index;
    q.can_speculate = t.can_speculate;
    srcs[count] = (TexSrcType::Lod, b.imm(32, 0)?);
    /* nir_tex_instr_dest_size of the query */
    let comps = if t.dim == SamplerDim::D3 { 3 } else { 2 } + t.is_array as u8;
    let i = b.sh.tex_create(q, &srcs[..count + 1], comps, 32)?;
    b.insert(i)?;
    Ok(b.sh.instr(i).def)
}

/// `lower_gradient_cube_map` (:681-824) and `replace_gradient_with_lod`
/// (:664-678) with no minimum LOD: the gradients on the face the coordinate
/// selects, by the quotient rule, and the LOD
/// `-1 + 0.5 * log2(L * L * max(dot(dx, dx), dot(dy, dy)))` of a face of L
/// texels; the look-up becomes a `txl` at it. A call's arguments are
/// evaluated right to left (GCC).
fn lower_gradient_cube_map(sh: &mut Shader, i: InstrId, n: u32) -> R<()> {
    let src = |sh: &Shader, t: TexSrcType| {
        let k = sh.tex_src_index(i, t).ok_or(PassError::Refused { pass: PASS, shape: "a txd without a source" })?;
        Ok::<_, PassError>(sh.src_def(sh.instr_src(i, k)))
    };
    let p = src(sh, TexSrcType::Coord)?;
    let (ddx, ddy) = (src(sh, TexSrcType::Ddx)?, src(sh, TexSrcType::Ddy)?);
    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
    let b = &mut b;
    let size = texture_size(b, i, n)?;
    let size = b.alu(NirOp::I2f32, &[size.into()])?;
    let abs_p = b.alu(NirOp::Fabs, &[p.into()])?;
    let x = channel(b, abs_p, 0)?;
    let y = channel(b, abs_p, 1)?;
    let z = channel(b, abs_p, 2)?;
    /* 1. the face */
    let m = b.alu(NirOp::Fmax, &[x.into(), y.into()])?;
    let cond_z = b.alu(NirOp::Fge, &[z.into(), m.into()])?;
    let m = b.alu(NirOp::Fmax, &[x.into(), z.into()])?;
    let cond_y = b.alu(NirOp::Fge, &[y.into(), m.into()])?;
    let on_face = |b: &mut Builder, v: DefId| -> R<DefId> {
        let yzx = swizzle(b, v, &[1, 2, 0])?;
        let xzy = swizzle(b, v, &[0, 2, 1])?;
        let other = b.alu(NirOp::Bcsel, &[cond_y.into(), xzy.into(), yzx.into()])?;
        Ok(b.alu(NirOp::Bcsel, &[cond_z.into(), v.into(), other.into()])?)
    };
    let q = on_face(b, p)?;
    let dqdx = on_face(b, ddx)?;
    let dqdy = on_face(b, ddy)?;
    /* 2. the quotient rule: d = recip * (dQ.xy - Q.xy * recip * dQ.z) */
    let qz = channel(b, q, 2)?;
    let recip = b.alu(NirOp::Frcp, &[qz.into()])?;
    let q_xy = trim_vector(b, q, 2)?;
    let tmp = b.alu(NirOp::Fmul, &[q_xy.into(), recip.into()])?;
    let quotient = |b: &mut Builder, dq: DefId| -> R<DefId> {
        let xy = trim_vector(b, dq, 2)?;
        let z = channel(b, dq, 2)?;
        let t = b.alu(NirOp::Fmul, &[tmp.into(), z.into()])?;
        let d = b.alu(NirOp::Fsub, &[xy.into(), t.into()])?;
        Ok(b.alu(NirOp::Fmul, &[recip.into(), d.into()])?)
    };
    let dx = quotient(b, dqdx)?;
    let dy = quotient(b, dqdy)?;
    let dot_y = b.alu(NirOp::Fdot2, &[dy.into(), dy.into()])?;
    let dot_x = b.alu(NirOp::Fdot2, &[dx.into(), dx.into()])?;
    let m = b.alu(NirOp::Fmax, &[dot_x.into(), dot_y.into()])?;
    let l = channel(b, size, 0)?;
    let lm = b.alu(NirOp::Fmul, &[l.into(), m.into()])?;
    let llm = b.alu(NirOp::Fmul, &[l.into(), lm.into()])?;
    let log = b.alu(NirOp::Flog2, &[llm.into()])?;
    let half = b.imm_f32(0.5)?;
    let half_log = b.alu(NirOp::Fmul, &[half.into(), log.into()])?;
    let minus_one = b.imm_f32(-1.0)?;
    let lod = b.alu(NirOp::Fadd, &[minus_one.into(), half_log.into()])?;
    /* 3. the LOD in the gradients' place */
    sh.tex_steal_src(i, TexSrcType::Ddx);
    sh.tex_steal_src(i, TexSrcType::Ddy);
    sh.tex_add_src(i, TexSrcType::Lod, lod)?;
    sh.tex_mut(n).op = TexOp::Txl;
    Ok(())
}

/// `nir_lower_tex_block` (:1560-1862) on one texture instruction.
fn lower_tex_instr(sh: &mut Shader, i: InstrId, n: u32, o: &Options) -> R<bool> {
    let mut progress = false;
    let op = sh.tex(n).op;
    if o.lower_txp & (1 << sh.tex(n).dim as u32) != 0 {
        progress |= project_src(sh, i, n)?;
    }
    if op == TexOp::Txd && o.lower_txd_cube_map && sh.tex(n).dim == SamplerDim::Cube {
        lower_gradient_cube_map(sh, i, n)?;
        return Ok(true);
    }
    /* TXF, TXS and TXL require a LOD (:1782-1793) */
    if sh.tex_src_index(i, TexSrcType::Lod).is_none()
        && matches!(op, TexOp::Txf | TexOp::Txs | TexOp::Txl | TexOp::QueryLevels)
    {
        let zero = Builder::at(sh, Cursor::BeforeInstr(i)).imm(32, 0)?;
        sh.tex_add_src(i, TexSrcType::Lod, zero)?;
        return Ok(true);
    }
    if o.lower_invalid_implicit_lod
        && has_implicit_derivative(sh, n)
        && sh.tex(n).dim != SamplerDim::Rect
        && !supports_implicit_lod(sh)
    {
        lower_zero_lod(sh, i, n)?;
        progress = true;
    }
    if o.lower_txs_lod && sh.tex(n).op == TexOp::Txs {
        progress |= lower_txs_lod(sh, i, n)?;
    }
    Ok(progress)
}

/// `nir_lower_tex` (:1883-1904) with the options `o`.
pub fn lower_tex(sh: &mut Shader, o: &Options) -> R<bool> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Tex(n) = sh.instr(i).kind {
                if let Some(shape) = not_ported(sh, i, n, o) {
                    return Err(PassError::Refused { pass: PASS, shape });
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    /* With both tg4 options the offsets run as a pass of their own first
     * (:1889-1899); it lowers nothing a tg4 refusal has not stopped. */
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_block = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if let Kind::Tex(n) = sh.instr(i).kind {
                progress |= lower_tex_instr(sh, i, n, o)?;
            }
            i = next;
        }
        b = next_block;
    }
    sh.metadata_preserve(metadata::CONTROL_FLOW);
    Ok(progress)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::super::parse::check;
    use super::super::{Builder, PassError, SamplerDim, Shader, Stage, Tex, TexOp, TexSrcType};
    use super::*;
    use crate::shaderc::online::arena::Arena;

    fn pan(sh: &mut Shader) -> R<bool> {
        lower_tex(sh, &Options::PAN)
    }

    fn st(sh: &mut Shader) -> R<bool> {
        lower_tex(sh, &Options::ST)
    }

    /// texture2DProj: the projector is divided out of the coordinate
    /// (`project_src`). deqp_fmaloc_tk_proj_vec3 (fragment), Mesa's print
    /// before and after pan_preprocess_nir's nir_lower_tex, cut to the
    /// first of its eight outputs.
    #[test]
    fn a_projector_is_divided_out() {
        check(Stage::Fragment, PROJ_BEFORE, Some(PROJ_AFTER), &mut pan);
    }

    /// The state tracker's options lower nothing but a tg4's offsets.
    #[test]
    fn the_state_tracker_lowers_no_projector() {
        check(Stage::Fragment, PROJ_BEFORE, None, &mut st);
        check(Stage::Vertex, VS_BEFORE, None, &mut st);
    }

    /// A vertex shader has no implicit derivatives: its `tex` becomes a
    /// `txl` of LOD 0 (`lower_zero_lod`). deqp_posvary_tex_uniform_w
    /// (vertex), Mesa's print before and after pan_preprocess_nir's
    /// nir_lower_tex.
    #[test]
    fn a_vertex_look_up_takes_lod_0() {
        check(Stage::Vertex, VS_BEFORE, Some(VS_AFTER), &mut pan);
    }

    /// A tg4 is refused before the shader changes (a hand-made shader).
    #[test]
    fn a_tg4_is_refused() {
        let mut buf = std::vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let coord = b.load_const(32, &[0, 0]).unwrap();
        let mut tex = Tex::new(TexOp::Tg4, SamplerDim::D2, super::super::AluType::FLOAT32);
        tex.coord_components = 2;
        let i = b.sh.tex_create(tex, &[(TexSrcType::Coord, coord)], 4, 32).unwrap();
        b.insert(i).unwrap();
        assert_eq!(
            pan(&mut sh),
            Err(PassError::Refused {
                pass: "nir_lower_tex",
                shape: "a tg4 (the broadcom swizzle or explicit offsets)"
            })
        );
    }

    const PROJ_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_sampler (0, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec3 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec3)
    32x3   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.z
    32x2   %3 = vec2 %1.x, %1.y
    16x4   %4 = (float16)tex %3 (coord), %2 (projector), 0 (texture), 0 (sampler), 2D
    32     %5 = f2f32 %4.x
    32     %6 = f2f32 %4.y
    32     %7 = f2f32 %4.z
    32     %8 = f2f32 %4.w
    32x4   %9 = vec4 %5, %6, %7, %8
    32    %10 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const PROJ_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec3)
    32x3   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.z
    32x2   %3 = vec2 %1.x, %1.y
    32     %4 = frcp %2
    32x2   %5 = fmul %3, %4.xx
    16x4   %6 = (float16)tex %5 (coord), 0 (texture), 0 (sampler), 2D
    32     %7 = f2f32 %6.x
    32     %8 = f2f32 %6.y
    32     %9 = f2f32 %6.z
    32    %10 = f2f32 %6.w
    32x4  %11 = vec4 %7, %8, %9, %10
    32    %12 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%12, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const VS_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump float16_t s_a (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec3 s_b (1, 1, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D s_c (2, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a_coords (shader_in highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = load_const (0x00000000)
    32     %3 = load_const (0x00000004)
    16x3   %4 = @load_ubo (%2 (0x0), %3 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=8)
    32     %5 = f2f32 %4.x
    32     %6 = f2f32 %4.y
    32     %7 = f2f32 %4.z
    32     %8 = fmul %1.x, %5
    32     %9 = fmul %1.y, %6
    32    %10 = fadd %8, %7
    32    %11 = fadd %9, %7
    32x2  %12 = vec2 %10, %11
    16x4  %13 = (float16)tex %12 (coord), 0 (texture), 0 (sampler), 2D
    16    %14 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %15 = f2f32 %13.x
    32    %16 = f2f32 %13.y
    32    %17 = f2f32 %13.z
    32    %18 = f2f32 %14
    32x4  %19 = vec4 %15, %16, %17, %18
    32    %20 = deref_var &a_position (shader_in highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%22, %21) (wrmask=xyzw, access=none)
    32    %23 = deref_var &v_color (shader_out mediump vec4)
                @store_deref (%23, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const VS_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &a_coords (shader_in highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = load_const (0x00000000)
    32     %3 = load_const (0x00000004)
    16x3   %4 = @load_ubo (%2 (0x0), %3 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=8)
    32     %5 = f2f32 %4.x
    32     %6 = f2f32 %4.y
    32     %7 = f2f32 %4.z
    32     %8 = fmul %1.x, %5
    32     %9 = fmul %1.y, %6
    32    %10 = fadd %8, %7
    32    %11 = fadd %9, %7
    32x2  %12 = vec2 %10, %11
    32    %13 = load_const (0x00000000 = 0.000000)
    16x4  %14 = (float16)txl %12 (coord), %13 (0.000000) (lod), 0 (texture), 0 (sampler), 2D
    16    %15 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %16 = f2f32 %14.x
    32    %17 = f2f32 %14.y
    32    %18 = f2f32 %14.z
    32    %19 = f2f32 %15
    32x4  %20 = vec4 %16, %17, %18, %19
    32    %21 = deref_var &a_position (shader_in highp vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%23, %22) (wrmask=xyzw, access=none)
    32    %24 = deref_var &v_color (shader_out mediump vec4)
                @store_deref (%24, %20) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
}
