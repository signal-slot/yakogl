// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2026 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_tex.c (va_lower_tex, build_cube_desc,
//    va_tex_handle, bi_lower_texs, bi_lower_tex, build_bi_texc)
// Upstream-Copyright: Copyright (C) 2026 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `pan_nir_lower_tex` on v9 and up (`va_lower_tex_instr`,
//! pan_nir_lower_tex.c:1077-1107, called at bifrost_nir.c:963): a texture
//! look-up's sources become what Valhall's TEX instructions read.
//!
//! `va_lower_tex` (:802-973) takes all sources off the instruction
//! (`steal_tex_srcs`, :34-66), packs the texture and sampler handles into
//! one constant (`va_tex_handle`, :723-745), and adds:
//!
//! - a `texture_handle` source: the packed handle and the narrow word
//!   (here 0, or a constant `txf` LOD in bits 12-15 on v9 and v10);
//! - a `backend1` source of the staging words in their order (:787-800):
//!   the coordinate's components (a cube map's as `build_cube_desc`,
//!   :68-134, makes them from `cubeface_pan`, `cube_ssel_pan`,
//!   `cube_tsel_pan`), the array index, the comparator;
//! - `backend_flags`, the `pan_va_tex_flags` bits (pan_nir.h:236-248):
//!   the LOD mode (`BI_VA_LOD_MODE_*`: 0 a LOD of the constant 0, 1 the
//!   computed LOD, 2 an explicit LOD, 3 the computed LOD with a bias or a
//!   minimum), the array and compare bits. An explicit LOD, a bias and a
//!   minimum LOD are 8.8 fixed point words in `backend1` after the
//!   comparator (`build_sfixed_8_8`, `build_lod_bias_clamp`, :137-149).
//!
//! Refused by name, before the shader changes, are the forms this port
//! does not have: a size, level or sample query (`va_lower_tex_query`, it
//! reads the descriptor with `load_ssbo`), a `lod` query, a texel buffer
//! fetch, a `tg4`, a run-time texture or sampler index (wide indices), a
//! texel offset or multisample index, a `txf` at a run-time LOD, a
//! gradient (`build_va_gradient_desc` makes a `gradient_pan` look-up).
//!
//! Below arch 9 (Bifrost, the Mali-G31) it is `bi_lower_tex_instr`
//! (:673-702) instead: a `tex` or `txl` of LOD 0 on a 2D or cube map
//! with small indices becomes `texs_2d_pan` or `texs_cube_pan`
//! (`bi_lower_texs`, :202-277), every other `tex`, `txb`, `txl`, `txd` or
//! `txf` `texc0_pan`, `texc1_pan` or `texc2_pan` with a
//! `bifrost_texture_operation` descriptor (`bi_lower_tex`, :488-625,
//! `build_bi_texc`, :328-420): 2D, 3D and cube maps, arrays (the layer
//! rounded by `f2u32_rtne`), depth comparisons, texel offsets, gradients
//! (`build_bi_gradient_desc`, :422-447), float and integer results. A
//! `txs` is left as it is: `panfrost_nir_lower_sysvals` makes it a
//! TEXTURE_SIZE sysval. Refused by name there: what GLSL ES 3.00 cannot
//! write, so no reference can be drawn (a multisample fetch, a gather, a
//! `lod` query, a texel buffer, a level or sample query), a run-time
//! texture or sampler index, a 1D look-up.
use super::io_vs::imm_float_n;
use super::lower_tex;
use super::nir_builder::{channel, scalar_chase_movs, trim_vector, vec, vec_scalars};
use super::{
    metadata, AluType, Builder, Cursor, DefId, InstrId, Ix, Kind, NirIndex, NirIntrinsic, NirOp, PassError, SamplerDim,
    Shader, TexOp, TexSrcType,
};

const PASS: &str = "pan_nir_lower_tex";

type R<T> = Result<T, PassError>;

/// `BI_VA_LOD_MODE_*` (bi_opcodes.h).
const LOD_MODE_ZERO_LOD: u32 = 0;
const LOD_MODE_COMPUTED_LOD: u32 = 1;
const LOD_MODE_EXPLICIT: u32 = 2;
const LOD_MODE_COMPUTED_BIAS: u32 = 3;

/// `struct pan_va_tex_flags` (pan_nir.h:236-248) as its bits.
mod flags {
    pub const ARRAY_ENABLE: u32 = 1 << 2;
    pub const COMPARE_ENABLE: u32 = 1 << 4;
    pub const LOD_MODE_SHIFT: u32 = 5;
}

/// `va_is_valid_const_table` (valhall.h:145-149).
fn is_valid_const_table(table: u32) -> bool {
    table <= 11 || (60..=63).contains(&table)
}

/// The refusal for look-up `i` (texture `n`), when it takes a form this
/// port does not have.
fn not_ported(sh: &Shader, i: InstrId, n: u32, arch: u32) -> Option<&'static str> {
    if arch < 9 {
        return bi_not_ported(sh, i, n, arch);
    }
    let t = sh.tex(n);
    match t.op {
        TexOp::Tex | TexOp::Txb | TexOp::Txl | TexOp::Txd | TexOp::Txf | TexOp::TxfMs => {}
        TexOp::Tg4 => return Some("a tg4"),
        TexOp::Lod => return Some("a lod query (va_lower_lod)"),
        TexOp::Txs | TexOp::QueryLevels | TexOp::TextureSamples => {
            return Some("a size, level or sample query (va_lower_tex_query)")
        }
        /* va_lower_tex_instr leaves the other ops (:1103-1105) */
        _ => return None,
    }
    if t.dim == SamplerDim::Buf {
        return Some("a texel buffer fetch (va_lower_txf_buf)");
    }
    if !(9..11).contains(&arch) {
        return Some("an arch other than v6 to v10");
    }
    let mut lod = None;
    for s in sh.instr_srcs(i) {
        match sh.src(s).tex_src_type {
            TexSrcType::Coord | TexSrcType::Comparator | TexSrcType::Bias | TexSrcType::MinLod => {}
            TexSrcType::Lod => lod = Some(sh.src_def(s)),
            TexSrcType::TextureOffset | TexSrcType::SamplerOffset => {
                return Some("a texture or sampler index at a run-time offset (wide indices)")
            }
            TexSrcType::Offset | TexSrcType::MsIndex => return Some("a texel offset or multisample index"),
            TexSrcType::Ddx | TexSrcType::Ddy => return Some("a gradient (build_va_gradient_desc)"),
            _ => return Some("a texture source steal_tex_srcs does not take"),
        }
    }
    if let Some(d) = lod {
        if t.op == TexOp::Txf && const_component(sh, d).is_none() {
            return Some("a txf at a run-time LOD");
        }
    }
    let coord = sh.tex_src_index(i, TexSrcType::Coord).map(|k| sh.src_def(sh.instr_src(i, k)));
    if t.dim == SamplerDim::Cube && t.op != TexOp::Txf && coord.is_some_and(|c| sh.def(c).bits != 32) {
        return Some("a cube map coordinate of other than 32 bits");
    }
    None
}

/// Component 0 of `d` when it is a load_const (`nir_scalar_is_const` of
/// `nir_get_scalar(d, 0)`, no chase), as `nir_scalar_as_uint`.
fn const_component(sh: &Shader, d: DefId) -> Option<u64> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => {
            let bits = sh.def(d).bits;
            let mask = if bits >= 64 { !0 } else { (1u64 << bits) - 1 };
            Some(sh.const_values(i)[0] & mask)
        }
        _ => None,
    }
}

/// `build_cube_coord2_face` (:68-115): the cube map's S, T and face.
fn build_cube_coord2_face(b: &mut Builder, coord: DefId) -> R<DefId> {
    let x = channel(b, coord, 0)?;
    let y = channel(b, coord, 1)?;
    let z = channel(b, coord, 2)?;
    let cf = b.intrinsic(NirIntrinsic::CubefacePan, 0, 32, &[x, y, z], &[])?;
    let max_xyz = channel(b, cf, 0)?;
    let face = channel(b, cf, 1)?;
    let s = b.intrinsic(NirIntrinsic::CubeSselPan, 0, 32, &[z, x, face], &[])?;
    let t = b.intrinsic(NirIntrinsic::CubeTselPan, 0, 32, &[y, z, face], &[])?;
    /* 0.5 / max{x, y, z} */
    let half = b.imm_f32(0.5)?;
    let fma1 = b.alu(NirOp::Fdiv, &[half.into(), max_xyz.into()])?;
    let half = b.imm_f32(0.5)?;
    let s = b.alu(NirOp::Ffma, &[s.into(), fma1.into(), half.into()])?;
    let s = b.alu(NirOp::Fsat, &[s.into()])?;
    let half = b.imm_f32(0.5)?;
    let t = b.alu(NirOp::Ffma, &[t.into(), fma1.into(), half.into()])?;
    let t = b.alu(NirOp::Fsat, &[t.into()])?;
    Ok(vec(b, &[s, t, face])?)
}

/// Whether a cube look-up of `sh` is read as the 2D array of the cube's six
/// faces (not Mesa's, docs/notes/mali-cube-noseam.md): a vertex shader's,
/// in a build that reports ES 2.0, as the old path's vertex walk reads it
/// (`mali::vertex_cubes_as_layers`). The record names its descriptor index
/// in `MaliShader::cube_layers` (select.rs, snir/product.rs).
fn cube_as_layers(sh: &Shader) -> bool {
    sh.stage == super::Stage::Vertex && super::super::vertex_cubes_as_layers()
}

/// `build_cube_desc` (:117-134): the cube map descriptor's two words, S
/// with the face in its top three bits and T.
fn build_cube_desc(b: &mut Builder, coord: DefId) -> R<DefId> {
    let coord2_face = build_cube_coord2_face(b, coord)?;
    let s = channel(b, coord2_face, 0)?;
    let t = channel(b, coord2_face, 1)?;
    let face = channel(b, coord2_face, 2)?;
    let mask = b.imm(32, (1 << 29) - 1)?;
    let s = b.alu(NirOp::BitfieldSelect, &[mask.into(), s.into(), face.into()])?;
    Ok(vec(b, &[s, t])?)
}

/// `nir_fmul_imm` (nir_builder.h): `x * y`, the constant at `x`'s bit size
/// made first.
fn fmul_imm(b: &mut Builder, x: DefId, y: f32) -> R<DefId> {
    let bits = b.sh.def(x).bits;
    let c = imm_float_n(b, y, bits)?;
    Ok(b.alu(NirOp::Fmul, &[x.into(), c.into()])?)
}

/// `build_sfixed_8_8` (:136-141): `x` as a signed 8.8 fixed point 16-bit
/// integer, `f2i16(fsat_signed(x / 16) * 4096)`.
fn build_sfixed_8_8(b: &mut Builder, x: DefId) -> R<DefId> {
    let x_div16 = fmul_imm(b, x, 1.0 / 16.0)?;
    let x_div16_sat = b.alu(NirOp::FsatSigned, &[x_div16.into()])?;
    let scaled = fmul_imm(b, x_div16_sat, 16.0 * 256.0)?;
    Ok(b.alu(NirOp::F2i16, &[scaled.into()])?)
}

/// `build_lod_bias_clamp` (:143-149): the bias and the minimum LOD (0 for
/// one not given) as 8.8 fixed point, packed into one word, bias low.
fn build_lod_bias_clamp(b: &mut Builder, bias: Option<DefId>, min: Option<DefId>) -> R<DefId> {
    let bias = match bias {
        Some(d) => build_sfixed_8_8(b, d)?,
        None => b.imm(16, 0)?,
    };
    let min = match min {
        Some(d) => build_sfixed_8_8(b, d)?,
        None => b.imm(16, 0)?,
    };
    let v = vec(b, &[bias, min])?;
    Ok(b.alu(NirOp::Pack32_2x16, &[v.into()])?)
}

/// `nir_u2u32`: the value itself at 32 bits, else a `u2u32`.
fn u2u32(b: &mut Builder, x: DefId) -> R<DefId> {
    if b.sh.def(x).bits == 32 {
        return Ok(x);
    }
    Ok(b.alu(NirOp::U2u32, &[x.into()])?)
}

/// `va_lower_tex` (:802-973) for the forms [`not_ported`] lets through.
fn va_lower_tex(sh: &mut Shader, i: InstrId, n: u32) -> R<()> {
    /* steal_tex_srcs (:34-66) */
    let mut srcs = [(TexSrcType::None, DefId::NONE); 8];
    let count = sh.tex_clear_srcs(i, &mut srcs)?;
    let find = |t: TexSrcType| srcs[..count].iter().find(|s| s.0 == t).map(|s| s.1);
    let (coord, z_cmpr, mut lod) = (find(TexSrcType::Coord), find(TexSrcType::Comparator), find(TexSrcType::Lod));
    let (bias, min_lod) = (find(TexSrcType::Bias), find(TexSrcType::MinLod));
    let tex = *sh.tex(n);
    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
    /* combine_index (:25-32) without an offset */
    b.imm(32, tex.texture_index as u64)?;
    b.imm(32, tex.sampler_index as u64)?;

    /* va_tex_handle (:723-745): two constant handles pack into one */
    let (tex_table, tex_index) = (tex.texture_index >> 24, tex.texture_index & 0xff_ffff);
    let (samp_table, samp_index) = (tex.sampler_index >> 24, tex.sampler_index & 0xff_ffff);
    if !is_valid_const_table(tex_table) || tex_index >= 1024 || !is_valid_const_table(samp_table) || samp_index >= 1024
    {
        return Err(PassError::Refused { pass: PASS, shape: "a handle that does not pack (wide indices)" });
    }
    let packed = (tex_table << 27) | (tex_index << 16) | (samp_table << 11) | samp_index;
    let tex_h = b.imm(32, packed as u64)?;
    let mut fl = 0u32;
    let mut narrow = 0u32;
    let mut sr = [DefId::NONE; 8];
    let mut count_sr = 0;

    /* TEX_FETCH has no cube: a cube is a 2D array */
    let (mut dim, mut is_array) = (tex.dim, tex.is_array);
    if dim == SamplerDim::Cube && tex.op == TexOp::Txf {
        dim = SamplerDim::D2;
        is_array = true;
    }
    let coord_comps = tex.coord_components - is_array as u8;
    if let Some(c) = coord {
        if dim == SamplerDim::Cube && !is_array && cube_as_layers(b.sh) {
            /* not Mesa's: the six-layer read (docs/notes/mali-cube-noseam.md),
             * S, T, then the face as the layer of the cube's 2D array view,
             * `u2f32(face >> 29)`; the look-up stays a cube with the array
             * bit, which the selection reads as that view */
            let coord2_face = build_cube_coord2_face(&mut b, c)?;
            sr[0] = channel(&mut b, coord2_face, 0)?;
            sr[1] = channel(&mut b, coord2_face, 1)?;
            let face = channel(&mut b, coord2_face, 2)?;
            let shift = b.imm(32, 29)?;
            let index = b.alu(NirOp::Ushr, &[face.into(), shift.into()])?;
            sr[2] = b.alu(NirOp::U2f32, &[index.into()])?;
            count_sr = 3;
            fl |= flags::ARRAY_ENABLE;
        } else if dim == SamplerDim::Cube {
            let desc = build_cube_desc(&mut b, c)?;
            sr[0] = channel(&mut b, desc, 0)?;
            sr[1] = channel(&mut b, desc, 1)?;
            count_sr = 2;
        } else {
            for k in 0..coord_comps {
                sr[count_sr] = channel(&mut b, c, k)?;
                count_sr += 1;
            }
        }
        if is_array {
            /* v9 and v10: the array index in its own word (:842-854) */
            let (d, comp) = scalar_chase_movs(b.sh, c, coord_comps);
            sr[count_sr] = channel(&mut b, d, comp)?;
            count_sr += 1;
            fl |= flags::ARRAY_ENABLE;
        }
    }
    if let Some(z) = z_cmpr {
        sr[count_sr] = z;
        count_sr += 1;
        fl |= flags::COMPARE_ENABLE;
    }
    /* v9 and v10: a constant txf LOD is the narrow LOD (:862-872) */
    if tex.op == TexOp::Txf {
        if let Some(v) = lod.and_then(|d| const_component(b.sh, d)) {
            narrow |= (v.min(15) as u32) << 12;
            lod = None;
        }
    } else {
        /* :930-950, without the gradient (refused in `not_ported`); the
         * LOD word is VA_TEX_SR_LOD, after the comparator (no texel offset
         * here) */
        let mode = if let Some(l) = lod {
            /* nir_scalar_is_zero(nir_get_scalar(lod, 0)) */
            if const_component(b.sh, l) == Some(0) {
                LOD_MODE_ZERO_LOD
            } else {
                let fixed = build_sfixed_8_8(&mut b, l)?;
                sr[count_sr] = u2u32(&mut b, fixed)?;
                count_sr += 1;
                LOD_MODE_EXPLICIT
            }
        } else if bias.is_some() || min_lod.is_some() {
            sr[count_sr] = build_lod_bias_clamp(&mut b, bias, min_lod)?;
            count_sr += 1;
            LOD_MODE_COMPUTED_BIAS
        } else {
            LOD_MODE_COMPUTED_LOD
        };
        fl |= mode << flags::LOD_MODE_SHIFT;
    }
    debug_assert!(lod.is_none() || tex.op != TexOp::Txf);

    let t = b.sh.tex_mut(n);
    t.dim = dim;
    t.is_array = is_array;
    t.backend_flags = fl;
    let narrow = b.imm(32, narrow as u64)?;
    let tex_h = vec(&mut b, &[tex_h, narrow])?;
    b.sh.tex_add_src(i, TexSrcType::TextureHandle, tex_h)?;
    let sr0 = vec(&mut b, &sr[..count_sr.min(4)])?;
    b.sh.tex_add_src(i, TexSrcType::Backend1, sr0)?;
    if count_sr > 4 {
        let sr1 = vec(&mut b, &sr[4..count_sr])?;
        b.sh.tex_add_src(i, TexSrcType::Backend2, sr1)?;
    }
    Ok(())
}

// ---- Bifrost (arch 6 to 8) ----

/// `enum bifrost_tex_op`, `bifrost_lod_mode`, `bifrost_texture_format`,
/// `bifrost_texture_format_full`, `bifrost_texture_fetch`, `bifrost_index`
/// (bifrost.h:386-480).
const BIFROST_TEX_OP_GRDESC_DER: u32 = 4;
const BIFROST_TEX_OP_FETCH: u32 = 6;
const BIFROST_TEX_OP_TEX: u32 = 7;
const BIFROST_LOD_MODE_EXPLICIT: u32 = 4;
const BIFROST_LOD_MODE_BIAS: u32 = 5;
const BIFROST_LOD_MODE_ZERO: u32 = 6;
const BIFROST_LOD_MODE_COMPUTE: u32 = 7;
const BIFROST_TEXTURE_FORMAT_F16: u32 = 0;
const BIFROST_TEXTURE_FORMAT_F32: u32 = 4;
const BIFROST_TEXTURE_FORMAT_U16: u32 = 12;
const BIFROST_TEXTURE_FORMAT_S16: u32 = 13;
const BIFROST_TEXTURE_FORMAT_U32: u32 = 14;
const BIFROST_TEXTURE_FORMAT_S32: u32 = 15;
const BIFROST_TEXTURE_FETCH_TEXEL: u32 = 1;
const BIFROST_INDEX_IMMEDIATE_SHARED: u32 = 0;
const BIFROST_INDEX_IMMEDIATE_SAMPLER: u32 = 1;
const BIFROST_INDEX_IMMEDIATE_TEXTURE: u32 = 2;
const BIFROST_INDEX_REGISTER: u32 = 3;
const BIFROST_TEXTURE_OPERATION_SINGLE: u32 = 3;

/// `nir_type_int16`, `nir_type_uint16`.
const INT16: AluType = AluType(AluType::INT.0 | 16);
const UINT16: AluType = AluType(AluType::UINT.0 | 16);

/// `struct bifrost_texture_operation` (bifrost.h:484-532) as its fields.
#[derive(Clone, Copy, Default)]
struct BiTexOp {
    sampler_index_or_mode: u32,
    index: u32,
    immediate_indices: bool,
    op: u32,
    offset_or_bias_disable: bool,
    shadow_or_clamp_disable: bool,
    array: bool,
    dimension: u32,
    lod_or_fetch: u32,
    format: u32,
    mask: u32,
}

impl BiTexOp {
    /// The packed word: bits 0-3, 4-10, 11, 12-14, 15, 16, 17, 18-19,
    /// 20-22, (23 zero), 24-27, 28-31.
    fn packed(self) -> u32 {
        (self.sampler_index_or_mode & 0xf)
            | (self.index & 0x7f) << 4
            | (self.immediate_indices as u32) << 11
            | (self.op & 7) << 12
            | (self.offset_or_bias_disable as u32) << 15
            | (self.shadow_or_clamp_disable as u32) << 16
            | (self.array as u32) << 17
            | (self.dimension & 3) << 18
            | (self.lod_or_fetch & 7) << 20
            | (self.format & 0xf) << 24
            | (self.mask & 0xf) << 28
    }
}

/// `struct pan_bi_tex_flags` (pan_nir.h:215-221) as its bits.
fn bi_tex_flags(explicit_lod: bool, sampler_idx: u32, texture_idx: u32) -> i32 {
    ((explicit_lod as u32) << 1 | (sampler_idx & 0xff) << 16 | (texture_idx & 0xff) << 24) as i32
}

/// The refusal for look-up `i` (texture `n`) below arch 9, where
/// `bi_lower_tex_instr` (:673-702) runs: the queries are left to
/// `panfrost_nir_lower_sysvals` (a `txs`) or refused.
fn bi_not_ported(sh: &Shader, i: InstrId, n: u32, arch: u32) -> Option<&'static str> {
    let t = sh.tex(n);
    if arch < 6 {
        return Some("an arch before v6 (Midgard)");
    }
    match t.op {
        TexOp::Tex | TexOp::Txb | TexOp::Txl | TexOp::Txd | TexOp::Txf => {}
        /* GLSL ES 3.00 has none of these, so no reference can be drawn */
        TexOp::TxfMs => return Some("a multisample fetch (texelFetch of a sampler2DMS, GLSL ES 3.10)"),
        TexOp::Tg4 => return Some("a gather (textureGather, GLSL ES 3.10)"),
        TexOp::Lod => return Some("a lod query (bi_lower_lod; textureQueryLod is not GLSL ES)"),
        /* left to panfrost_nir_lower_sysvals (TEXTURE_SIZE) */
        TexOp::Txs => return None,
        TexOp::QueryLevels | TexOp::TextureSamples => {
            return Some("a level or sample query (no Bifrost lowering in pan_nir_lower_tex, not GLSL ES 3.00)")
        }
        /* bi_lower_tex_instr leaves the other ops (:699-700) */
        _ => return None,
    }
    if t.dim == SamplerDim::Buf {
        return Some("a texel buffer fetch (bi_lower_txf_buf, GLSL ES 3.20)");
    }
    if !matches!(t.dim, SamplerDim::D2 | SamplerDim::D3 | SamplerDim::Cube | SamplerDim::External | SamplerDim::Rect) {
        return Some("a look-up other than 2D, 3D or cube");
    }
    if !matches!(t.dest_type, AluType::FLOAT16 | AluType::FLOAT32 | INT16 | AluType::INT32 | UINT16 | AluType::UINT32) {
        return Some("a look-up of a type bi_texture_format does not have");
    }
    let mut offset = None;
    for s in sh.instr_srcs(i) {
        match sh.src(s).tex_src_type {
            TexSrcType::Coord
            | TexSrcType::Bias
            | TexSrcType::MinLod
            | TexSrcType::Lod
            | TexSrcType::Comparator
            | TexSrcType::Ddx
            | TexSrcType::Ddy => {}
            TexSrcType::Offset => offset = Some(sh.src_def(s)),
            TexSrcType::TextureOffset | TexSrcType::SamplerOffset => {
                return Some("a texture or sampler index at a run-time offset")
            }
            _ => return Some("a texture source steal_tex_srcs does not take"),
        }
    }
    let coord = sh.tex_src_index(i, TexSrcType::Coord).map(|k| sh.src_def(sh.instr_src(i, k)));
    if coord.is_none_or(|c| sh.def(c).bits != 32) {
        return Some("a coordinate of other than 32 bits");
    }
    if offset.is_some_and(|o| sh.def(o).comps != t.coord_components - t.is_array as u8) {
        return Some("a texel offset of another size than the coordinate");
    }
    None
}

/// `bi_lower_texs` (:202-277): a `tex` or `txl` of LOD 0 that TEXS takes
/// becomes `texs_2d_pan` or `texs_cube_pan`; false (nothing changed) for
/// another.
fn bi_lower_texs(sh: &mut Shader, i: InstrId, n: u32) -> R<bool> {
    let t = *sh.tex(n);
    if t.dest_type != AluType::FLOAT32 && t.dest_type != AluType::FLOAT16 {
        return Ok(false);
    }
    if t.is_shadow || t.is_array {
        return Ok(false);
    }
    let cube = match t.dim {
        SamplerDim::D2 | SamplerDim::External | SamplerDim::Rect => false,
        /* LOD can't be specified with TEXS_CUBE */
        SamplerDim::Cube if t.op != TexOp::Txl => true,
        _ => return Ok(false),
    };
    let mut coord = DefId::NONE;
    for s in sh.instr_srcs(i) {
        match sh.src(s).tex_src_type {
            TexSrcType::Coord => coord = sh.src_def(s),
            TexSrcType::Lod => {
                /* nir_src_is_zero */
                let d = sh.src_def(s);
                if sh.def(d).comps != 1 || const_component(sh, d) != Some(0) {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
    }
    let max_index = if cube { 3 } else { 7 };
    if t.sampler_index >= max_index || t.texture_index >= max_index {
        return Ok(false);
    }
    let flags = bi_tex_flags(t.op == TexOp::Txl, t.sampler_index, t.texture_index);
    let def = sh.instr(i).def;
    let bits = sh.def(def).bits;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
    let ix = [Ix::Set(NirIndex::DestType, t.dest_type.0 as i32), Ix::Set(NirIndex::Flags, flags)];
    let res = if cube {
        let c = build_cube_coord2_face(&mut b, coord)?;
        /* the arguments, right to left (GCC) */
        let face = channel(&mut b, c, 2)?;
        let t_ = channel(&mut b, c, 1)?;
        let s_ = channel(&mut b, c, 0)?;
        b.intrinsic(NirIntrinsic::TexsCubePan, 0, bits, &[s_, t_, face], &ix)?
    } else {
        let y = channel(&mut b, coord, 1)?;
        let x = channel(&mut b, coord, 0)?;
        b.intrinsic(NirIntrinsic::Texs2dPan, 0, bits, &[x, y], &ix)?
    };
    sh.def_rewrite_uses(def, res);
    sh.instr_remove(i);
    Ok(true)
}

/// `bi_texture_format` (:279-299) with `BI_CLAMP_NONE`.
fn bi_texture_format(t: AluType) -> u32 {
    match t {
        AluType::FLOAT16 => BIFROST_TEXTURE_FORMAT_F16,
        AluType::FLOAT32 => BIFROST_TEXTURE_FORMAT_F32,
        UINT16 => BIFROST_TEXTURE_FORMAT_U16,
        INT16 => BIFROST_TEXTURE_FORMAT_S16,
        AluType::UINT32 => BIFROST_TEXTURE_FORMAT_U32,
        /* the last of the types bi_not_ported lets through */
        _ => BIFROST_TEXTURE_FORMAT_S32,
    }
}

/// `bifrost_tex_format` (:301-326): the descriptor's dimension, 0 for a
/// cube map.
fn bifrost_tex_format(dim: SamplerDim) -> u32 {
    match dim {
        SamplerDim::D1 | SamplerDim::Buf => 1,
        SamplerDim::D3 => 3,
        SamplerDim::Cube => 0,
        _ => 2,
    }
}

/// `build_bi_texc` (:328-420): the descriptor's indices, immediate or in
/// staging words after `sr`, and the `texc*_pan` that reads them.
#[allow(clippy::too_many_arguments)]
fn build_bi_texc(
    b: &mut Builder,
    dest_type: AluType,
    tex_idx: DefId,
    samp_idx: DefId,
    dim: SamplerDim,
    coord_xy: DefId,
    mut desc: BiTexOp,
    explicit_lod: bool,
    sr: &[DefId],
) -> R<DefId> {
    let flags = bi_tex_flags(explicit_lod, 0, 0);
    desc.dimension = bifrost_tex_format(dim);
    desc.format = bi_texture_format(dest_type);
    let coord_x = channel(b, coord_xy, 0)?;
    let coord_y = if b.sh.def(coord_xy).comps > 1 { channel(b, coord_xy, 1)? } else { b.imm(32, 0)? };
    let imm_tex = const_component(b.sh, tex_idx).map_or(u32::MAX, |v| v as u32);
    let imm_samp = const_component(b.sh, samp_idx).map_or(u32::MAX, |v| v as u32);
    let (mut tex_reg, mut samp_reg) = (Some(tex_idx), Some(samp_idx));
    if imm_tex < 128 && imm_samp < 16 {
        desc.immediate_indices = true;
        desc.sampler_index_or_mode = imm_samp;
        desc.index = imm_tex;
        (tex_reg, samp_reg) = (None, None);
    } else if imm_tex == imm_samp && imm_tex < 128 {
        desc.sampler_index_or_mode = BIFROST_INDEX_IMMEDIATE_SHARED | BIFROST_TEXTURE_OPERATION_SINGLE << 2;
        desc.index = imm_tex;
        (tex_reg, samp_reg) = (None, None);
    } else if imm_tex < 128 {
        desc.sampler_index_or_mode = BIFROST_INDEX_IMMEDIATE_TEXTURE | BIFROST_TEXTURE_OPERATION_SINGLE << 2;
        desc.index = imm_tex;
        tex_reg = None;
    } else if imm_samp < 16 {
        desc.sampler_index_or_mode = BIFROST_INDEX_IMMEDIATE_SAMPLER | BIFROST_TEXTURE_OPERATION_SINGLE << 2;
        desc.index = imm_samp;
        samp_reg = None;
    } else {
        desc.sampler_index_or_mode = BIFROST_INDEX_REGISTER | BIFROST_TEXTURE_OPERATION_SINGLE << 2;
    }
    let mut all = [DefId::NONE; 8];
    let mut count = sr.len();
    all[..count].copy_from_slice(sr);
    for r in [samp_reg, tex_reg].into_iter().flatten() {
        all[count] = r;
        count += 1;
    }
    let bits = dest_type.size();
    let ix = [Ix::Set(NirIndex::DestType, dest_type.0 as i32), Ix::Set(NirIndex::Flags, flags)];
    /* the arguments, right to left (GCC): the staging vectors, then the
     * descriptor */
    Ok(if count == 0 {
        let d = b.imm(32, desc.packed() as u64)?;
        b.intrinsic(NirIntrinsic::Texc0Pan, 0, bits, &[coord_x, coord_y, d], &ix)?
    } else if count <= 4 {
        let v = vec(b, &all[..count])?;
        let d = b.imm(32, desc.packed() as u64)?;
        b.intrinsic(NirIntrinsic::Texc1Pan, 0, bits, &[coord_x, coord_y, d, v], &ix)?
    } else {
        let v1 = vec(b, &all[4..count])?;
        let v0 = vec(b, &all[..4])?;
        let d = b.imm(32, desc.packed() as u64)?;
        b.intrinsic(NirIntrinsic::Texc2Pan, 0, bits, &[coord_x, coord_y, d, v0, v1], &ix)?
    })
}

/// The `texc0_pan` look-up `bi_lower_tex` and `build_bi_texc` make of a
/// `txl` at the constant LOD 0 of a 2D texture `texture` through sampler
/// `sampler` (both immediate), whose result is `dest_type` and of which
/// the channels `mask` are read: its descriptor word and its
/// `pan_bi_tex_flags`. What the arch-7 frame shaders sample a `uint`
/// plane with (pan_fb_preload.c:375-575: such a look-up is not a TEXS,
/// `bi_lower_texs` takes floats only), built here so the word is the one
/// this pass packs.
pub fn texc_txl_zero_2d(dest_type: AluType, texture: u32, sampler: u32, mask: u32) -> (u32, i32) {
    let mut desc = BiTexOp {
        op: BIFROST_TEX_OP_TEX,
        lod_or_fetch: BIFROST_LOD_MODE_ZERO,
        immediate_indices: true,
        sampler_index_or_mode: sampler,
        index: texture,
        mask,
        ..BiTexOp::default()
    };
    desc.dimension = bifrost_tex_format(SamplerDim::D2);
    desc.format = bi_texture_format(dest_type);
    (desc.packed(), bi_tex_flags(true, 0, 0))
}

/// The `texs_2d_pan` flags `bi_lower_texs` gives a `txl` (an explicit LOD)
/// of texture `texture` through sampler `sampler`.
pub fn texs_txl_flags(texture: u32, sampler: u32) -> i32 {
    bi_tex_flags(true, sampler, texture)
}

/// `build_bi_gradient_desc` (:422-447): the gradient descriptor of the
/// derivatives `ddx` and `ddy`, by a `GRDESC_DER` look-up.
fn build_bi_gradient_desc(
    b: &mut Builder,
    tex_idx: DefId,
    samp_idx: DefId,
    dim: SamplerDim,
    ddx: DefId,
    ddy: DefId,
) -> R<DefId> {
    let desc = BiTexOp {
        op: BIFROST_TEX_OP_GRDESC_DER,
        offset_or_bias_disable: true,
        shadow_or_clamp_disable: true,
        mask: 0xf,
        ..BiTexOp::default()
    };
    let mut sr = [DefId::NONE; 4];
    let mut count = 0;
    let (nx, ny) = (b.sh.def(ddx).comps, b.sh.def(ddy).comps);
    let ddx_xy = trim_vector(b, ddx, nx.min(2))?;
    for k in 2..nx {
        sr[count] = channel(b, ddx, k)?;
        count += 1;
    }
    for k in 0..ny {
        if count == sr.len() {
            return Err(PassError::Refused { pass: PASS, shape: "derivatives of more than four staging words" });
        }
        sr[count] = channel(b, ddy, k)?;
        count += 1;
    }
    build_bi_texc(b, AluType::FLOAT32, tex_idx, samp_idx, dim, ddx_xy, desc, true, &sr[..count])
}

/// `enum bifrost_tex_sreg` (:473-485): the staging words in their order.
mod sreg {
    pub const Z_COORD: usize = 0;
    pub const LOD: usize = 2;
    pub const SHADOW: usize = 5;
    pub const ARRAY: usize = 6;
    pub const OFFSET: usize = 7;
    pub const COUNT: usize = 10;
}

/// `bi_lower_tex` (:488-625) for the forms [`bi_not_ported`] lets through.
fn bi_lower_tex(sh: &mut Shader, i: InstrId, n: u32) -> R<()> {
    if !lower_tex::need_sampler(sh.tex(n).op) {
        sh.tex_mut(n).sampler_index = 0;
    }
    let mut desc = BiTexOp { mask: sh.def_components_read(sh.instr(i).def), ..BiTexOp::default() };
    /* steal_tex_srcs (:34-66) */
    let mut srcs = [(TexSrcType::None, DefId::NONE); 8];
    let count = sh.tex_clear_srcs(i, &mut srcs)?;
    let find = |t: TexSrcType| srcs[..count].iter().find(|s| s.0 == t).map(|s| s.1);
    let (coord, lod, bias, min_lod) =
        (find(TexSrcType::Coord), find(TexSrcType::Lod), find(TexSrcType::Bias), find(TexSrcType::MinLod));
    let (ddx, ddy, z_cmpr, offset) =
        (find(TexSrcType::Ddx), find(TexSrcType::Ddy), find(TexSrcType::Comparator), find(TexSrcType::Offset));
    let Some(coord) = coord else {
        return Err(PassError::Refused { pass: PASS, shape: "a look-up without a coordinate" });
    };
    let tex = *sh.tex(n);
    let def = sh.instr(i).def;
    let explicit_lod = !lower_tex::has_implicit_derivative(sh, n);
    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
    /* combine_index (:25-32) without an offset */
    let tex_h = b.imm(32, tex.texture_index as u64)?;
    let samp_h = b.imm(32, tex.sampler_index as u64)?;

    let mut sr = [DefId::NONE; sreg::COUNT];
    let coord_comps = tex.coord_components - tex.is_array as u8;
    let coord_xy = if tex.dim == SamplerDim::Cube {
        build_cube_desc(&mut b, coord)?
    } else {
        let xy = trim_vector(&mut b, coord, coord_comps.min(2))?;
        if tex.dim == SamplerDim::D3 {
            sr[sreg::Z_COORD] = channel(&mut b, coord, 2)?;
        }
        xy
    };
    if tex.is_array {
        let mut arr_idx = channel(&mut b, coord, coord_comps)?;
        /* the layer is clamp(RNE(r), 0, dt - 1): rounded here, clamped by
         * the hardware */
        if tex.op != TexOp::Txf {
            arr_idx = b.alu(NirOp::F2u32Rtne, &[arr_idx.into()])?;
        }
        sr[sreg::ARRAY] = arr_idx;
        desc.array = true;
    }
    if tex.op == TexOp::Txf {
        desc.op = BIFROST_TEX_OP_FETCH;
        /* FETCH takes the LOD as 8.8 fixed point (nir_ishl_imm) */
        sr[sreg::LOD] = match lod {
            Some(l) => {
                let eight = b.imm(32, 8)?;
                b.alu(NirOp::Ishl, &[l.into(), eight.into()])?
            }
            None => b.imm(32, 0)?,
        };
        desc.lod_or_fetch = BIFROST_TEXTURE_FETCH_TEXEL;
    } else {
        desc.op = BIFROST_TEX_OP_TEX;
        if let Some(l) = lod {
            /* nir_scalar_is_zero(nir_get_scalar(lod, 0)) */
            if const_component(b.sh, l) == Some(0) {
                desc.lod_or_fetch = BIFROST_LOD_MODE_ZERO;
            } else {
                desc.lod_or_fetch = BIFROST_LOD_MODE_EXPLICIT;
                let fixed = build_sfixed_8_8(&mut b, l)?;
                sr[sreg::LOD] = u2u32(&mut b, fixed)?;
            }
        } else if bias.is_some() || min_lod.is_some() {
            desc.lod_or_fetch = BIFROST_LOD_MODE_BIAS;
            sr[sreg::LOD] = build_lod_bias_clamp(&mut b, bias, min_lod)?;
        } else if ddx.is_some() || ddy.is_some() {
            let (Some(ddx), Some(ddy)) = (ddx, ddy) else {
                return Err(PassError::Refused { pass: PASS, shape: "a gradient with one derivative" });
            };
            desc.lod_or_fetch = BIFROST_LOD_MODE_EXPLICIT;
            let grdesc = build_bi_gradient_desc(&mut b, tex_h, samp_h, tex.dim, ddx, ddy)?;
            sr[sreg::LOD] = channel(&mut b, grdesc, 0)?;
        } else {
            desc.lod_or_fetch = BIFROST_LOD_MODE_COMPUTE;
        }
    }
    if let Some(z) = z_cmpr {
        sr[sreg::SHADOW] = z;
        desc.shadow_or_clamp_disable = true;
    }
    if let Some(o) = offset {
        /* <off_s, off_t, off_r, ms_index> as a u8vec4, the missing ones a
         * zero each (no multisample index: bi_not_ported) */
        let mut comps = [(DefId::NONE, 0u8); 4];
        for (k, c) in comps.iter_mut().enumerate().take(coord_comps as usize) {
            *c = (o, k as u8);
        }
        for c in comps.iter_mut() {
            if c.0.is_none() {
                *c = (b.imm(32, 0)?, 0);
            }
        }
        let v = vec_scalars(&mut b, &comps)?;
        let v8 = b.alu(NirOp::I2i8, &[v.into()])?;
        sr[sreg::OFFSET] = b.alu(NirOp::Pack32_4x8, &[v8.into()])?;
        desc.offset_or_bias_disable = true;
    }
    let mut packed = [DefId::NONE; sreg::COUNT];
    let mut sr_count = 0;
    for d in sr {
        if !d.is_none() {
            packed[sr_count] = d;
            sr_count += 1;
        }
    }
    let bits = b.sh.def(def).bits;
    let dest_type = AluType(tex.dest_type.base().0 | bits);
    let mut res =
        build_bi_texc(&mut b, dest_type, tex_h, samp_h, tex.dim, coord_xy, desc, explicit_lod, &packed[..sr_count])?;
    /* for a shadow look-up, the result may be trimmed */
    let comps = b.sh.def(def).comps;
    if comps < b.sh.def(res).comps {
        res = trim_vector(&mut b, res, comps)?;
    }
    sh.def_rewrite_uses(def, res);
    sh.instr_remove(i);
    Ok(())
}

/// `pan_nir_lower_tex` (:1109-1122): true when a look-up was lowered.
/// `arch` is `pan_arch(gpu_id)`: `va_lower_tex_instr` on v9 and up,
/// `bi_lower_tex_instr` (:673-702) on v6 to v8.
pub fn pan_nir_lower_tex(sh: &mut Shader, arch: u32) -> R<bool> {
    let mut blk = sh.start_block();
    while !blk.is_none() {
        for i in sh.block_instrs(blk) {
            if let Kind::Tex(n) = sh.instr(i).kind {
                if let Some(shape) = not_ported(sh, i, n, arch) {
                    return Err(PassError::Refused { pass: PASS, shape });
                }
            }
        }
        blk = sh.block_cf_tree_next(blk);
    }
    /* nir_shader_tex_pass (nir_builder.h): nir_metadata_control_flow on
     * v6 to v8, nir_metadata_none on v9 and up (:1112-1118) */
    if arch < 9 {
        return super::nir_builder::instructions_pass::<PassError>(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
            let Kind::Tex(n) = sh.instr(i).kind else { return Ok(false) };
            let op = sh.tex(n).op;
            match op {
                TexOp::Tex | TexOp::Txl if bi_lower_texs(sh, i, n)? => Ok(true),
                TexOp::Tex | TexOp::Txl | TexOp::Txb | TexOp::Txd | TexOp::Txf => bi_lower_tex(sh, i, n).map(|()| true),
                _ => Ok(false),
            }
        });
    }
    let progress = super::nir_builder::instructions_pass::<PassError>(sh, metadata::NONE, &mut |sh, i| {
        let Kind::Tex(n) = sh.instr(i).kind else { return Ok(false) };
        if !matches!(sh.tex(n).op, TexOp::Tex | TexOp::Txb | TexOp::Txl | TexOp::Txd | TexOp::Txf | TexOp::TxfMs) {
            return Ok(false);
        }
        va_lower_tex(sh, i, n)?;
        Ok(true)
    })?;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::*;

    fn v10(sh: &mut Shader) -> R<bool> {
        pan_nir_lower_tex(sh, 10)
    }

    /// A cube map look-up of LOD 0: the cube descriptor's words in
    /// `backend1`, the packed handle, LOD mode 0 (no flags). case41
    /// (fragment), Mesa's print before and after pan_nir_lower_tex.
    #[test]
    fn a_cube_map_look_up() {
        check(Stage::Fragment, CUBE_BEFORE, Some(CUBE_AFTER), &mut v10);
    }

    /// Two 2D look-ups of the computed LOD (flags 0x20), the second of
    /// texture and sampler 1. texmore_2 (fragment), Mesa's print before
    /// and after pan_nir_lower_tex.
    #[test]
    fn two_2d_look_ups() {
        check(Stage::Fragment, TWO_BEFORE, Some(TWO_AFTER), &mut v10);
    }

    const CUBE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp samplerCube cube (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec3 axis (1, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    16     %7 = f2fmp %6.x
    16     %8 = f2fmp %6.y
    16     %9 = load_const (0x0000 = 0.000000)
    16x3  %10 = vec3 %7, %8, %9 (0x0)
    16    %11 = load_const (0x3a66 = 0.799805)
    16x2  %12 = fmul %10.xy, %11 (0.799805).xx
    32    %13 = load_const (0x00000000 = 0.000000)
    16x3  %14 = @load_ubo (%13 (0x0), %13 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %15 = fadd %14.xy, %12
    32    %16 = f2f32 %15.x
    32    %17 = f2f32 %15.y
    32    %18 = f2f32 %14.z
    32x3  %19 = vec3 %16, %17, %18
    16x4  %20 = (float16)txl %19 (coord), %13 (0.000000) (lod), 67108864 (texture), 50331648 (sampler), Cube
    32    %21 = f2f32 %20.x
    32    %22 = f2f32 %20.y
    32    %23 = f2f32 %20.z
    32    %24 = f2f32 %20.w
    32    %25 = deref_var &fragColor (shader_out mediump vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32x4  %27 = vec4 %21, %22, %23, %24
    16x4  %28 = f2fmp %27
    32    %29 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%29, %28) (wrmask=xyzw, access=none)
    32    %30 = @load_cumulative_coverage_pan
    32    %31 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %32 = @load_deref (%31) (access=none)
    16    %33 = mov %32.w
    32    %34 = @atest_pan (%30, %33)
    32    %35 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %36 = @load_deref (%35) (access=none)
    64    %37 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%34, %37, %36) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const CUBE_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    16     %7 = f2fmp %6.x
    16     %8 = f2fmp %6.y
    16     %9 = load_const (0x0000 = 0.000000)
    16x3  %10 = vec3 %7, %8, %9 (0x0)
    16    %11 = load_const (0x3a66 = 0.799805)
    16x2  %12 = fmul %10.xy, %11 (0.799805).xx
    32    %13 = load_const (0x00000000)
    16x3  %14 = @load_ubo (%13 (0x0), %13 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %15 = fadd %14.xy, %12
    32    %16 = f2f32 %15.x
    32    %17 = f2f32 %15.y
    32    %18 = f2f32 %14.z
    32x3  %19 = vec3 %16, %17, %18
    32    %20 = load_const (0x04000000 = 0.000000 = 67108864)
    32    %21 = load_const (0x03000000 = 0.000000 = 50331648)
    32    %22 = load_const (0x20001800 = 536877056)
    32    %23 = mov %19.x
    32    %24 = mov %19.y
    32    %25 = mov %19.z
    32x2  %26 = @cubeface_pan (%23, %24, %25)
    32    %27 = mov %26.x
    32    %28 = mov %26.y
    32    %29 = @cube_ssel_pan (%25, %23, %28)
    32    %30 = @cube_tsel_pan (%24, %25, %28)
    32    %31 = load_const (0x3f000000 = 0.500000)
    32    %32 = fdiv %31 (0.500000), %27
    32    %33 = load_const (0x3f000000 = 0.500000)
    32    %34 = ffma %29, %32, %33 (0.500000)
    32    %35 = fsat %34
    32    %36 = load_const (0x3f000000 = 0.500000)
    32    %37 = ffma %30, %32, %36 (0.500000)
    32    %38 = fsat %37
    32x3  %39 = vec3 %35, %38, %28
    32    %40 = mov %39.x
    32    %41 = mov %39.y
    32    %42 = mov %39.z
    32    %43 = load_const (0x1fffffff = 536870911)
    32    %44 = bitfield_select %43 (0x1fffffff), %40, %42
    32x2  %45 = vec2 %44, %41
    32    %46 = mov %45.x
    32    %47 = mov %45.y
    32    %48 = load_const (0x00000000)
    32x2  %49 = vec2 %22 (0x20001800), %48 (0x0)
    32x2  %50 = vec2 %46, %47
    16x4  %51 = (float16)txl %49 (texture_handle), %50 (backend1), 67108864 (texture), 50331648 (sampler), Cube
    32    %52 = f2f32 %51.x
    32    %53 = f2f32 %51.y
    32    %54 = f2f32 %51.z
    32    %55 = f2f32 %51.w
    32    %56 = deref_var &fragColor (shader_out mediump vec4)
    32    %57 = load_const (0x00000000 = 0.000000)
    32x4  %58 = vec4 %52, %53, %54, %55
    16x4  %59 = f2fmp %58
    32    %60 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%60, %59) (wrmask=xyzw, access=none)
    32    %61 = @load_cumulative_coverage_pan
    32    %62 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %63 = @load_deref (%62) (access=none)
    16    %64 = mov %63.w
    32    %65 = @atest_pan (%61, %64)
    32    %66 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %67 = @load_deref (%66) (access=none)
    64    %68 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%65, %68, %67) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const TWO_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex1 (1, 1, 1)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    16x4   %7 = (float16)tex %6 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16     %8 = load_const (0x3800 = 0.500000)
    16x2   %9 = fmul %7.xy, %8 (0.500000).xx
    16    %10 = fmul %7.z, %8 (0.500000)
    16x4  %11 = (float16)tex %6 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16    %12 = load_const (0x3400 = 0.250000)
    16x2  %13 = fmul %11.xy, %12 (0.250000).xx
    16    %14 = fmul %11.z, %12 (0.250000)
    16x2  %15 = fadd %9, %13
    16    %16 = fadd %10, %14
    32    %17 = f2f32 %15.x
    32    %18 = f2f32 %15.y
    32    %19 = f2f32 %16
    32    %20 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %21 = load_const (0x00000000 = 0.000000)
    32    %22 = load_const (0x3f800000 = 1.000000)
    32x4  %23 = vec4 %17, %18, %19, %22 (0x3f800000)
    16x4  %24 = f2fmp %23
    32    %25 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%25, %24) (wrmask=xyzw, access=none)
    32    %26 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %27 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %28 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %29 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %30 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %31 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %32 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %33 = load_const (0x00000000 = 0.000000)
    32    %34 = load_const (0x00000000 = 0.000000)
    32    %35 = load_const (0x00000000 = 0.000000)
    32    %36 = load_const (0x00000000 = 0.000000)
    32    %37 = load_const (0x00000000 = 0.000000)
    32    %38 = load_const (0x00000000 = 0.000000)
    32    %39 = load_const (0x00000000 = 0.000000)
    32    %40 = @load_cumulative_coverage_pan
    32    %41 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %42 = @load_deref (%41) (access=none)
    16    %43 = mov %42.w
    32    %44 = @atest_pan (%40, %43)
    32    %45 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %46 = @load_deref (%45) (access=none)
    64    %47 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%44, %47, %46) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const TWO_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    32     %7 = load_const (0x04000000 = 0.000000 = 67108864)
    32     %8 = load_const (0x03000000 = 0.000000 = 50331648)
    32     %9 = load_const (0x20001800 = 536877056)
    32    %10 = mov %6.x
    32    %11 = mov %6.y
    32    %12 = load_const (0x00000000)
    32x2  %13 = vec2 %9 (0x20001800), %12 (0x0)
    32x2  %14 = vec2 %10, %11
    16x4  %15 = (float16)tex %13 (texture_handle), %14 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x20, 2D
    16    %16 = load_const (0x3800 = 0.500000)
    16x2  %17 = fmul %15.xy, %16 (0.500000).xx
    16    %18 = fmul %15.z, %16 (0.500000)
    32    %19 = load_const (0x04000001 = 0.000000 = 67108865)
    32    %20 = load_const (0x03000001 = 0.000000 = 50331649)
    32    %21 = load_const (0x20011801 = 536942593)
    32    %22 = mov %6.x
    32    %23 = mov %6.y
    32    %24 = load_const (0x00000000)
    32x2  %25 = vec2 %21 (0x20011801), %24 (0x0)
    32x2  %26 = vec2 %22, %23
    16x4  %27 = (float16)tex %25 (texture_handle), %26 (backend1), 67108865 (texture), 50331649 (sampler), backend_flags=0x20, 2D
    16    %28 = load_const (0x3400 = 0.250000)
    16x2  %29 = fmul %27.xy, %28 (0.250000).xx
    16    %30 = fmul %27.z, %28 (0.250000)
    16x2  %31 = fadd %17, %29
    16    %32 = fadd %18, %30
    32    %33 = f2f32 %31.x
    32    %34 = f2f32 %31.y
    32    %35 = f2f32 %32
    32    %36 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %37 = load_const (0x00000000 = 0.000000)
    32    %38 = load_const (0x3f800000 = 1.000000)
    32x4  %39 = vec4 %33, %34, %35, %38 (0x3f800000)
    16x4  %40 = f2fmp %39
    32    %41 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%41, %40) (wrmask=xyzw, access=none)
    32    %42 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %43 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %44 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %45 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %46 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %47 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %48 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %49 = load_const (0x00000000 = 0.000000)
    32    %50 = load_const (0x00000000 = 0.000000)
    32    %51 = load_const (0x00000000 = 0.000000)
    32    %52 = load_const (0x00000000 = 0.000000)
    32    %53 = load_const (0x00000000 = 0.000000)
    32    %54 = load_const (0x00000000 = 0.000000)
    32    %55 = load_const (0x00000000 = 0.000000)
    32    %56 = @load_cumulative_coverage_pan
    32    %57 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %58 = @load_deref (%57) (access=none)
    16    %59 = mov %58.w
    32    %60 = @atest_pan (%56, %59)
    32    %61 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %62 = @load_deref (%61) (access=none)
    64    %63 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%60, %63, %62) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";

    /// A bias from a uniform: an 8.8 fixed point bias, a minimum of 0,
    /// packed into the word after the coordinate, LOD mode 3 (flags 0x60).
    /// Mesa's print of
    /// `uniform float b; ... texture2D(s, v, b)` (precision highp).
    #[test]
    fn a_bias() {
        check(Stage::Fragment, BIAS_BEFORE, Some(BIAS_AFTER), &mut v10);
    }

    /// A constant bias in a mediump shader (`texture2D(s, v, 1.5)`).
    #[test]
    fn a_constant_bias() {
        check(Stage::Fragment, BIAS16_BEFORE, Some(BIAS16_AFTER), &mut v10);
    }

    /// An explicit LOD from a uniform in a vertex shader
    /// (`texture2DLod(s, p.xy, l)`): its 8.8 fixed point word made 32-bit,
    /// LOD mode 2 (flags 0x40).
    #[test]
    fn an_explicit_lod() {
        check(Stage::Vertex, LOD_BEFORE, Some(LOD_AFTER), &mut v10);
    }

    const BIAS_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D s (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float b (1, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    32     %7 = load_const (0x00000000)
    32     %8 = @load_ubo (%7 (0x0), %7 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    16x4   %9 = (float16)txb %6 (coord), %8 (bias), 67108864 (texture), 50331648 (sampler), 2D
    32    %10 = f2f32 %9.x
    32    %11 = f2f32 %9.y
    32    %12 = f2f32 %9.z
    32    %13 = f2f32 %9.w
    32    %14 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %15 = load_const (0x00000000 = 0.000000)
    32x4  %16 = vec4 %10, %11, %12, %13
    16x4  %17 = f2fmp %16
    32    %18 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%18, %17) (wrmask=xyzw, access=none)
    32    %19 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %20 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %21 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %22 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %23 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %24 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %25 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = load_const (0x00000000 = 0.000000)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = load_const (0x00000000 = 0.000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = @load_cumulative_coverage_pan
    32    %34 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %35 = @load_deref (%34) (access=none)
    16    %36 = mov %35.w
    32    %37 = @atest_pan (%33, %36)
    32    %38 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %39 = @load_deref (%38) (access=none)
    64    %40 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%37, %40, %39) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const BIAS_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    32     %7 = load_const (0x00000000)
    32     %8 = @load_ubo (%7 (0x0), %7 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %9 = load_const (0x04000000 = 0.000000 = 67108864)
    32    %10 = load_const (0x03000000 = 0.000000 = 50331648)
    32    %11 = load_const (0x20001800 = 536877056)
    32    %12 = mov %6.x
    32    %13 = mov %6.y
    32    %14 = load_const (0x3d800000 = 0.062500)
    32    %15 = fmul %8, %14 (0.062500)
    32    %16 = fsat_signed %15
    32    %17 = load_const (0x45800000 = 4096.000000)
    32    %18 = fmul %16, %17 (4096.000000)
    16    %19 = f2i16 %18
    16    %20 = load_const (0x0000)
    16x2  %21 = vec2 %19, %20 (0x0)
    32    %22 = pack_32_2x16 %21
    32    %23 = load_const (0x00000000)
    32x2  %24 = vec2 %11 (0x20001800), %23 (0x0)
    32x3  %25 = vec3 %12, %13, %22
    16x4  %26 = (float16)txb %24 (texture_handle), %25 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x60, 2D
    32    %27 = f2f32 %26.x
    32    %28 = f2f32 %26.y
    32    %29 = f2f32 %26.z
    32    %30 = f2f32 %26.w
    32    %31 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %32 = load_const (0x00000000 = 0.000000)
    32x4  %33 = vec4 %27, %28, %29, %30
    16x4  %34 = f2fmp %33
    32    %35 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%35, %34) (wrmask=xyzw, access=none)
    32    %36 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %37 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %38 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %39 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %40 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %41 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %42 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %43 = load_const (0x00000000 = 0.000000)
    32    %44 = load_const (0x00000000 = 0.000000)
    32    %45 = load_const (0x00000000 = 0.000000)
    32    %46 = load_const (0x00000000 = 0.000000)
    32    %47 = load_const (0x00000000 = 0.000000)
    32    %48 = load_const (0x00000000 = 0.000000)
    32    %49 = load_const (0x00000000 = 0.000000)
    32    %50 = @load_cumulative_coverage_pan
    32    %51 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %52 = @load_deref (%51) (access=none)
    16    %53 = mov %52.w
    32    %54 = @atest_pan (%50, %53)
    32    %55 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %56 = @load_deref (%55) (access=none)
    64    %57 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%54, %57, %56) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const BIAS16_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D s (0, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    32     %7 = load_const (0x3fc00000 = 1.500000)
    16x4   %8 = (float16)txb %6 (coord), %7 (1.500000) (bias), 67108864 (texture), 50331648 (sampler), 2D
    32     %9 = f2f32 %8.x
    32    %10 = f2f32 %8.y
    32    %11 = f2f32 %8.z
    32    %12 = f2f32 %8.w
    32    %13 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %14 = load_const (0x00000000 = 0.000000)
    32x4  %15 = vec4 %9, %10, %11, %12
    16x4  %16 = f2fmp %15
    32    %17 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%17, %16) (wrmask=xyzw, access=none)
    32    %18 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %19 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %20 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %21 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %22 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %23 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %24 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %25 = load_const (0x00000000 = 0.000000)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = load_const (0x00000000 = 0.000000)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = load_const (0x00000000 = 0.000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32    %32 = @load_cumulative_coverage_pan
    32    %33 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %34 = @load_deref (%33) (access=none)
    16    %35 = mov %34.w
    32    %36 = @atest_pan (%32, %35)
    32    %37 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %38 = @load_deref (%37) (access=none)
    64    %39 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%36, %39, %38) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const BIAS16_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    32     %7 = load_const (0x3fc00000 = 1.500000)
    32     %8 = load_const (0x04000000 = 0.000000 = 67108864)
    32     %9 = load_const (0x03000000 = 0.000000 = 50331648)
    32    %10 = load_const (0x20001800 = 536877056)
    32    %11 = mov %6.x
    32    %12 = mov %6.y
    32    %13 = load_const (0x3d800000 = 0.062500)
    32    %14 = fmul %7 (1.500000), %13 (0.062500)
    32    %15 = fsat_signed %14
    32    %16 = load_const (0x45800000 = 4096.000000)
    32    %17 = fmul %15, %16 (4096.000000)
    16    %18 = f2i16 %17
    16    %19 = load_const (0x0000)
    16x2  %20 = vec2 %18, %19 (0x0)
    32    %21 = pack_32_2x16 %20
    32    %22 = load_const (0x00000000)
    32x2  %23 = vec2 %10 (0x20001800), %22 (0x0)
    32x3  %24 = vec3 %11, %12, %21
    16x4  %25 = (float16)txb %23 (texture_handle), %24 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x60, 2D
    32    %26 = f2f32 %25.x
    32    %27 = f2f32 %25.y
    32    %28 = f2f32 %25.z
    32    %29 = f2f32 %25.w
    32    %30 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %31 = load_const (0x00000000 = 0.000000)
    32x4  %32 = vec4 %26, %27, %28, %29
    16x4  %33 = f2fmp %32
    32    %34 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%34, %33) (wrmask=xyzw, access=none)
    32    %35 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %36 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %37 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %38 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %39 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %40 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %41 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %42 = load_const (0x00000000 = 0.000000)
    32    %43 = load_const (0x00000000 = 0.000000)
    32    %44 = load_const (0x00000000 = 0.000000)
    32    %45 = load_const (0x00000000 = 0.000000)
    32    %46 = load_const (0x00000000 = 0.000000)
    32    %47 = load_const (0x00000000 = 0.000000)
    32    %48 = load_const (0x00000000 = 0.000000)
    32    %49 = @load_cumulative_coverage_pan
    32    %50 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %51 = @load_deref (%50) (access=none)
    16    %52 = mov %51.w
    32    %53 = @atest_pan (%49, %52)
    32    %54 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %55 = @load_deref (%54) (access=none)
    64    %56 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%53, %56, %55) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const LOD_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D s (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float l (1, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#0
    block b0:   // preds:
    32     %0 = deref_var &p (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %3 = load_const (0x00000000)
    32     %4 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x2   %5 = vec2 %2.x, %2.y
    16x4   %6 = (float16)txl %5 (coord), %4 (lod), 67108864 (texture), 50331648 (sampler), 2D
    32     %7 = f2f32 %6.x
    32     %8 = f2f32 %6.y
    32     %9 = f2f32 %6.z
    32    %10 = f2f32 %6.w
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
    32    %12 = load_const (0x00000000 = 0.000000)
    32x3  %13 = @load_viewport_scale
    32x3  %14 = @load_viewport_offset
    32    %15 = mov %2.w
    32    %16 = frcp %15
    32    %17 = load_const (0x47000000 = 32768.000000)
    32    %18 = load_const (0xc7000000 = -32768.000000)
    32    %19 = fmax %16, %18 (-32768.000000)
    32    %20 = fmin %19, %17 (32768.000000)
    32x3  %21 = mov %2.xyz
    32x3  %22 = fmul %21, %20.xxx
    32x3  %23 = fmul %22, %13
    32x3  %24 = fadd %23, %14
    32    %25 = mov %24.z
    32    %26 = mov %24.y
    32    %27 = mov %24.x
    32x4  %28 = vec4 %27, %26, %25, %20
    32    %29 = mov %28.w
    32    %30 = frcp %29
    32    %31 = @load_noperspective_varyings_pan
    32    %32 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%32, %28) (wrmask=xyzw, access=none)
    32    %33 = deref_var &c (shader_out mediump vec4)
    32    %34 = load_const (0x00000000 = 0.000000)
    32x4  %35 = vec4 %7, %8, %9, %10
    32    %36 = load_const (0x00000001)
    32    %37 = iand %31, %36 (0x1)
    32    %38 = load_const (0x00000000)
    1     %39 = ine %37, %38 (0x0)
    32x4  %40 = fmul %35, %30.xxxx
    32x4  %41 = bcsel %39.xxxx, %40, %35
    32    %42 = deref_var &vs_out_tmp#0 (function_temp vec4)
                @store_deref (%42, %41) (wrmask=xyzw, access=none)
    32    %43 = @load_shader_output_pan
    32    %44 = load_const (0x00000001)
    32    %45 = iand %43, %44 (0x1)
    32    %46 = load_const (0x00000000)
    1     %47 = ine %45, %46 (0x0)
                // succs: b1 b2
    if %47 {
        block b1:   // preds: b0
        32    %48 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %49 = @load_deref (%48) (access=none)
        32    %50 = @load_idvs_output_buf_index_pan
        32    %51 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %52 = @lea_buf_pan (%51 (0x3d000000), %50)
        64    %53 = pack_64_2x32 %52
        64    %54 = load_const (0x0000000000000000)
        64    %55 = iadd %53, %54 (0x0)
                    @store_global (%49, %55) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %56 = load_const (0x00000004)
    32    %57 = iand %43, %56 (0x4)
    32    %58 = load_const (0x00000000)
    1     %59 = ine %57, %58 (0x0)
                // succs: b4 b5
    if %59 {
        block b4:   // preds: b3
        32    %60 = deref_var &vs_out_tmp#0 (function_temp vec4)
        32x4  %61 = @load_deref (%60) (access=none)
        32    %62 = @load_idvs_output_buf_index_pan
        32    %63 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %64 = @lea_buf_pan (%63 (0x3d000000), %62)
        64    %65 = pack_64_2x32 %64
        64    %66 = load_const (0x0000000000000000)
        64    %67 = iadd %65, %66 (0x0)
                    @store_global (%61, %67) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
    const LOD_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#0
    block b0:   // preds:
    32     %0 = deref_var &p (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %3 = load_const (0x00000000)
    32     %4 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x2   %5 = vec2 %2.x, %2.y
    32     %6 = load_const (0x04000000 = 0.000000 = 67108864)
    32     %7 = load_const (0x03000000 = 0.000000 = 50331648)
    32     %8 = load_const (0x20001800 = 536877056)
    32     %9 = mov %5.x
    32    %10 = mov %5.y
    32    %11 = load_const (0x3d800000 = 0.062500)
    32    %12 = fmul %4, %11 (0.062500)
    32    %13 = fsat_signed %12
    32    %14 = load_const (0x45800000 = 4096.000000)
    32    %15 = fmul %13, %14 (4096.000000)
    16    %16 = f2i16 %15
    32    %17 = u2u32 %16
    32    %18 = load_const (0x00000000)
    32x2  %19 = vec2 %8 (0x20001800), %18 (0x0)
    32x3  %20 = vec3 %9, %10, %17
    16x4  %21 = (float16)txl %19 (texture_handle), %20 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x40, 2D
    32    %22 = f2f32 %21.x
    32    %23 = f2f32 %21.y
    32    %24 = f2f32 %21.z
    32    %25 = f2f32 %21.w
    32    %26 = deref_var &gl_Position (shader_out highp vec4)
    32    %27 = load_const (0x00000000 = 0.000000)
    32x3  %28 = @load_viewport_scale
    32x3  %29 = @load_viewport_offset
    32    %30 = mov %2.w
    32    %31 = frcp %30
    32    %32 = load_const (0x47000000 = 32768.000000)
    32    %33 = load_const (0xc7000000 = -32768.000000)
    32    %34 = fmax %31, %33 (-32768.000000)
    32    %35 = fmin %34, %32 (32768.000000)
    32x3  %36 = mov %2.xyz
    32x3  %37 = fmul %36, %35.xxx
    32x3  %38 = fmul %37, %28
    32x3  %39 = fadd %38, %29
    32    %40 = mov %39.z
    32    %41 = mov %39.y
    32    %42 = mov %39.x
    32x4  %43 = vec4 %42, %41, %40, %35
    32    %44 = mov %43.w
    32    %45 = frcp %44
    32    %46 = @load_noperspective_varyings_pan
    32    %47 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%47, %43) (wrmask=xyzw, access=none)
    32    %48 = deref_var &c (shader_out mediump vec4)
    32    %49 = load_const (0x00000000 = 0.000000)
    32x4  %50 = vec4 %22, %23, %24, %25
    32    %51 = load_const (0x00000001)
    32    %52 = iand %46, %51 (0x1)
    32    %53 = load_const (0x00000000)
    1     %54 = ine %52, %53 (0x0)
    32x4  %55 = fmul %50, %45.xxxx
    32x4  %56 = bcsel %54.xxxx, %55, %50
    32    %57 = deref_var &vs_out_tmp#0 (function_temp vec4)
                @store_deref (%57, %56) (wrmask=xyzw, access=none)
    32    %58 = @load_shader_output_pan
    32    %59 = load_const (0x00000001)
    32    %60 = iand %58, %59 (0x1)
    32    %61 = load_const (0x00000000)
    1     %62 = ine %60, %61 (0x0)
                // succs: b1 b2
    if %62 {
        block b1:   // preds: b0
        32    %63 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %64 = @load_deref (%63) (access=none)
        32    %65 = @load_idvs_output_buf_index_pan
        32    %66 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %67 = @lea_buf_pan (%66 (0x3d000000), %65)
        64    %68 = pack_64_2x32 %67
        64    %69 = load_const (0x0000000000000000)
        64    %70 = iadd %68, %69 (0x0)
                    @store_global (%64, %70) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %71 = load_const (0x00000004)
    32    %72 = iand %58, %71 (0x4)
    32    %73 = load_const (0x00000000)
    1     %74 = ine %72, %73 (0x0)
                // succs: b4 b5
    if %74 {
        block b4:   // preds: b3
        32    %75 = deref_var &vs_out_tmp#0 (function_temp vec4)
        32x4  %76 = @load_deref (%75) (access=none)
        32    %77 = @load_idvs_output_buf_index_pan
        32    %78 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %79 = @lea_buf_pan (%78 (0x3d000000), %77)
        64    %80 = pack_64_2x32 %79
        64    %81 = load_const (0x0000000000000000)
        64    %82 = iadd %80, %81 (0x0)
                    @store_global (%76, %82) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
}
