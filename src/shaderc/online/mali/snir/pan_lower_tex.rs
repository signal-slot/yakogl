// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2026 Collabora, Ltd.
// Derived from Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_tex.c (MIT;
// holder from that file's header). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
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
//!   computed LOD), the array and compare bits.
//!
//! Refused by name, before the shader changes, are the forms this port
//! does not have: a size, level or sample query (`va_lower_tex_query`, it
//! reads the descriptor with `load_ssbo`), a `lod` query, a texel buffer
//! fetch, a `tg4`, a run-time texture or sampler index (wide indices), a
//! texel offset or multisample index, a `txf` at a run-time LOD, a
//! gradient (`build_va_gradient_desc` makes a `gradient_pan` look-up), and
//! an explicit LOD other than the constant 0 or a bias or minimum LOD
//! (`build_sfixed_8_8` builds `f2i16` and `pack_32_2x16`, which are not in
//! tools/mali/snir_ops.txt).

use super::nir_builder::{channel, scalar_chase_movs, vec};
use super::{
    metadata, Builder, Cursor, DefId, InstrId, Kind, NirIntrinsic, NirOp, PassError, SamplerDim, Shader, TexOp,
    TexSrcType,
};

const PASS: &str = "pan_nir_lower_tex";

type R<T> = Result<T, PassError>;

/// `BI_VA_LOD_MODE_*` (bi_opcodes.h).
const LOD_MODE_ZERO_LOD: u32 = 0;
const LOD_MODE_COMPUTED_LOD: u32 = 1;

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
        return Some("an arch other than v9 and v10");
    }
    let mut lod = None;
    for s in sh.instr_srcs(i) {
        match sh.src(s).tex_src_type {
            TexSrcType::Coord | TexSrcType::Comparator => {}
            TexSrcType::Lod => lod = Some(sh.src_def(s)),
            TexSrcType::TextureOffset | TexSrcType::SamplerOffset => {
                return Some("a texture or sampler index at a run-time offset (wide indices)")
            }
            TexSrcType::Offset | TexSrcType::MsIndex => return Some("a texel offset or multisample index"),
            TexSrcType::Ddx | TexSrcType::Ddy => return Some("a gradient (build_va_gradient_desc)"),
            TexSrcType::Bias | TexSrcType::MinLod => {
                return Some("a bias or minimum LOD (f2i16 and pack_32_2x16 are not in snir_ops.txt)")
            }
            _ => return Some("a texture source steal_tex_srcs does not take"),
        }
    }
    if let Some(d) = lod {
        let zero = const_component(sh, d).is_some_and(|v| v == 0);
        let constant = const_component(sh, d).is_some();
        if t.op == TexOp::Txf && !constant {
            return Some("a txf at a run-time LOD");
        }
        if t.op != TexOp::Txf && !zero {
            return Some("an explicit LOD other than 0 (f2i16 is not in snir_ops.txt)");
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

/// `build_cube_coord2_face` (:68-115) and `build_cube_desc` (:117-134):
/// the cube map descriptor's two words, S with the face in its top three
/// bits and T.
fn build_cube_desc(b: &mut Builder, coord: DefId) -> R<DefId> {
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
    let coord2_face = vec(b, &[s, t, face])?;
    let s = channel(b, coord2_face, 0)?;
    let t = channel(b, coord2_face, 1)?;
    let face = channel(b, coord2_face, 2)?;
    let mask = b.imm(32, (1 << 29) - 1)?;
    let s = b.alu(NirOp::BitfieldSelect, &[mask.into(), s.into(), face.into()])?;
    Ok(vec(b, &[s, t])?)
}

/// `va_lower_tex` (:802-973) for the forms [`not_ported`] lets through.
fn va_lower_tex(sh: &mut Shader, i: InstrId, n: u32) -> R<()> {
    /* steal_tex_srcs (:34-66) */
    let mut srcs = [(TexSrcType::None, DefId::NONE); 8];
    let count = sh.tex_clear_srcs(i, &mut srcs)?;
    let find = |t: TexSrcType| srcs[..count].iter().find(|s| s.0 == t).map(|s| s.1);
    let (coord, z_cmpr, mut lod) = (find(TexSrcType::Coord), find(TexSrcType::Comparator), find(TexSrcType::Lod));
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
        if dim == SamplerDim::Cube {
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
        /* a LOD source here is the constant 0 (`not_ported`) */
        let mode = if lod.is_some() { LOD_MODE_ZERO_LOD } else { LOD_MODE_COMPUTED_LOD };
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

/// `pan_nir_lower_tex` (:1109-1122) on v9 and up: true when a look-up was
/// lowered. `arch` is `pan_arch(gpu_id)`.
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
    /* nir_shader_tex_pass (nir_builder.h), nir_metadata_none */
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
}
