// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2023 Valve Corporation
// SPDX-FileCopyrightText: 2024, 2026 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_frag_coord_to_pixel_coord.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_var_special.c
// Upstream-Copyright: Copyright 2023 Valve Corpoation (nir_lower_frag_coord_to_pixel_coord.c)
// Upstream-Copyright: Copyright (C) 2024,2026 Collabora Ltd. (pan_nir_lower_var_special.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! gl_FragCoord in a fragment shader on Valhall, the two passes of
//! `bifrost_postprocess_nir` (bifrost_nir.c:910-911):
//!
//! - `nir_lower_frag_coord_to_pixel_coord`: each `load_frag_coord` becomes
//!   `vec4(u2f32(load_pixel_coord).xy, load_frag_coord_z,
//!   load_frag_coord_w)`. The pixel coordinate is the preloaded i16vec2
//!   (r59, `bi_emit_intrinsic`, bifrost_compile.c:1945-1948); its integer
//!   is the pixel's corner, and `st_nir_lower_wpos_ytransform` has added
//!   the 0.5 already.
//! - `pan_nir_lower_var_special_pan`: `load_frag_coord_z` and `_w` become
//!   `load_var_special_pan` of `BI_VARYING_NAME_FRAG_Z` or `_W` with a
//!   noperspective `load_barycentric_pixel`, and so does `load_point_coord`
//!   (gl_PointCoord) with `BI_VARYING_NAME_POINT`.

use super::nir_builder::{channel, intrinsics_pass, vec};
use super::{metadata, Builder, Cursor, InstrId, Ix, Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader};

type R<T> = Result<T, PassError>;

/// `INTERP_MODE_NOPERSPECTIVE` (shader_enums.h).
const INTERP_MODE_NOPERSPECTIVE: i32 = 3;

/// `enum bi_varying_name` (the generated bi_opcodes.h).
pub const BI_VARYING_NAME_POINT: i32 = 0;
pub const BI_VARYING_NAME_FRAG_W: i32 = 2;
pub const BI_VARYING_NAME_FRAG_Z: i32 = 3;

fn intrinsic_op(sh: &Shader, i: InstrId) -> Option<NirIntrinsic> {
    match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

/// `nir_lower_frag_coord_to_pixel_coord`
/// (nir_lower_frag_coord_to_pixel_coord.c:10-37). The `load_frag_coord`
/// stays, unused, for a later `nir_opt_dce`, as in Mesa
/// (`nir_def_rewrite_uses`). The build evaluates `nir_vec4`'s arguments
/// right to left (the reference's print: `load_frag_coord_w`,
/// `load_frag_coord_z`, then the `y` and `x` channels).
pub fn nir_lower_frag_coord_to_pixel_coord(sh: &mut Shader) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        if intrinsic_op(sh, i) != Some(NirIntrinsic::LoadFragCoord) {
            return Ok(false);
        }
        let def = sh.instr(i).def;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let pixel = b.intrinsic(NirIntrinsic::LoadPixelCoord, 0, 16, &[], &[])?;
        let xy = b.alu(NirOp::U2f32, &[pixel.into()])?;
        let w = b.intrinsic(NirIntrinsic::LoadFragCoordW, 0, 32, &[], &[])?;
        let z = b.intrinsic(NirIntrinsic::LoadFragCoordZ, 0, 32, &[], &[])?;
        let y = channel(&mut b, xy, 1)?;
        let x = channel(&mut b, xy, 0)?;
        let v = vec(&mut b, &[x, y, z, w])?;
        sh.def_rewrite_uses(def, v);
        Ok(true)
    })
}

/// `pan_nir_lower_var_special_pan` (pan_nir_lower_var_special.c:12-48):
/// the load goes (`nir_def_replace`).
pub fn pan_nir_lower_var_special_pan(sh: &mut Shader) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let name = match intrinsic_op(sh, i) {
            Some(NirIntrinsic::LoadFragCoordZ) => BI_VARYING_NAME_FRAG_Z,
            Some(NirIntrinsic::LoadFragCoordW) => BI_VARYING_NAME_FRAG_W,
            Some(NirIntrinsic::LoadPointCoord) => BI_VARYING_NAME_POINT,
            _ => return Ok(false),
        };
        let def = sh.instr(i).def;
        let comps = sh.def(def).comps;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let bary = b.intrinsic(
            NirIntrinsic::LoadBarycentricPixel,
            0,
            32,
            &[],
            &[Ix::Set(NirIndex::InterpMode, INTERP_MODE_NOPERSPECTIVE)],
        )?;
        let new =
            b.intrinsic(NirIntrinsic::LoadVarSpecialPan, comps, 32, &[bary], &[Ix::Set(NirIndex::Flags, name)])?;
        sh.def_rewrite_uses(def, new);
        sh.instr_remove(i);
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    //! Mesa 26.2.1's print (drm-shim, NIR_DEBUG=print_fs, uncut) of
    //!   uniform vec4 u; varying vec2 v; void main() {
    //!     gl_FragColor = vec4(gl_FragCoord.xy * v, u.x, gl_FragCoord.w); }
    //! (precision highp) before and after each pass.

    use super::super::parse::check;
    use super::super::Stage;
    use super::*;

    #[test]
    fn frag_coord_becomes_the_pixel_coordinate() {
        check(Stage::Fragment, PIXEL_BEFORE, Some(PIXEL_AFTER), &mut nir_lower_frag_coord_to_pixel_coord);
    }

    #[test]
    fn frag_coord_z_and_w_become_special_varyings() {
        check(Stage::Fragment, SPECIAL_BEFORE, Some(SPECIAL_AFTER), &mut pan_nir_lower_var_special_pan);
    }

    const PIXEL_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec4 u (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none vec4 gl_FbWposYTransform (0, 4, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
decl_var ubo INTERP_MODE_NONE none vec4[2] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32x4   %0 = @load_frag_coord
    32     %1 = load_const (0x3f000000 = 0.500000)
    32     %2 = fadd %0.x, %1 (0.500000)
    32     %3 = fadd %0.y, %1 (0.500000)
    32     %4 = load_const (0x00000000)
    32     %5 = load_const (0x00000010 = 16)
    32x4   %6 = @load_ubo (%4 (0x0), %5 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32     %7 = fmul %3, %6.x
    32     %8 = fadd %7, %6.y
    32     %9 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2  %10 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %11 = load_const (0x00000000)
    32x2  %12 = @load_interpolated_input (%10, %11 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %13 = fmul %2, %12.x
    32    %14 = fmul %8, %12.y
    32    %15 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %16 = load_const (0x00000000)
    32x4  %17 = @load_ubo (%4 (0x0), %4 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32x4  %18 = vec4 %13, %14, %17.x, %0.w
                @store_output (%18, %16 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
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
                // succs: b1
    block b1:
}
";
    const PIXEL_AFTER: &str = r"impl main {
    block b0:   // preds:
    16x2   %0 = @load_pixel_coord
    32x2   %1 = u2f32 %0
    32     %2 = @load_frag_coord_w
    32     %3 = @load_frag_coord_z
    32     %4 = mov %1.y
    32     %5 = mov %1.x
    32x4   %6 = vec4 %5, %4, %3, %2
    32x4   %7 = @load_frag_coord
    32     %8 = load_const (0x3f000000 = 0.500000)
    32     %9 = fadd %6.x, %8 (0.500000)
    32    %10 = fadd %6.y, %8 (0.500000)
    32    %11 = load_const (0x00000000)
    32    %12 = load_const (0x00000010 = 16)
    32x4  %13 = @load_ubo (%11 (0x0), %12 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32    %14 = fmul %10, %13.x
    32    %15 = fadd %14, %13.y
    32    %16 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2  %17 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %18 = load_const (0x00000000)
    32x2  %19 = @load_interpolated_input (%17, %18 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %20 = fmul %9, %19.x
    32    %21 = fmul %15, %19.y
    32    %22 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %23 = load_const (0x00000000)
    32x4  %24 = @load_ubo (%11 (0x0), %11 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32x4  %25 = vec4 %20, %21, %24.x, %6.w
                @store_output (%25, %23 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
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
                // succs: b1
    block b1:
}
";
    const SPECIAL_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec4 u (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none vec4 gl_FbWposYTransform (0, 4, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
decl_var ubo INTERP_MODE_NONE none vec4[2] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    16x2   %0 = @load_pixel_coord
    32x2   %1 = u2f32 %0
    32     %2 = @load_frag_coord_w
    32     %3 = @load_frag_coord_z
    32     %4 = mov %1.y
    32     %5 = mov %1.x
    32x4   %6 = vec4 %5, %4, %3, %2
    32x4   %7 = @load_frag_coord
    32     %8 = load_const (0x3f000000 = 0.500000)
    32     %9 = fadd %6.x, %8 (0.500000)
    32    %10 = fadd %6.y, %8 (0.500000)
    32    %11 = load_const (0x00000000)
    32    %12 = load_const (0x00000010 = 16)
    32x4  %13 = @load_ubo (%11 (0x0), %12 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32    %14 = fmul %10, %13.x
    32    %15 = fadd %14, %13.y
    32    %16 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2  %17 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %18 = load_const (0x00000000)
    32x2  %19 = @load_interpolated_input (%17, %18 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %20 = fmul %9, %19.x
    32    %21 = fmul %15, %19.y
    32    %22 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %23 = load_const (0x00000000)
    32x4  %24 = @load_ubo (%11 (0x0), %11 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32x4  %25 = vec4 %20, %21, %24.x, %6.w
                @store_output (%25, %23 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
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
                // succs: b1
    block b1:
}
";
    const SPECIAL_AFTER: &str = r"impl main {
    block b0:   // preds:
    16x2   %0 = @load_pixel_coord
    32x2   %1 = u2f32 %0
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_NOPERSPECTIVE)
    32     %3 = @load_var_special_pan (%2) (flags=2)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_NOPERSPECTIVE)
    32     %5 = @load_var_special_pan (%4) (flags=3)
    32     %6 = mov %1.y
    32     %7 = mov %1.x
    32x4   %8 = vec4 %7, %6, %5, %3
    32x4   %9 = @load_frag_coord
    32    %10 = load_const (0x3f000000 = 0.500000)
    32    %11 = fadd %8.x, %10 (0.500000)
    32    %12 = fadd %8.y, %10 (0.500000)
    32    %13 = load_const (0x00000000)
    32    %14 = load_const (0x00000010 = 16)
    32x4  %15 = @load_ubo (%13 (0x0), %14 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32    %16 = fmul %12, %15.x
    32    %17 = fadd %16, %15.y
    32    %18 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2  %19 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %20 = load_const (0x00000000)
    32x2  %21 = @load_interpolated_input (%19, %20 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %22 = fmul %11, %21.x
    32    %23 = fmul %17, %21.y
    32    %24 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %25 = load_const (0x00000000)
    32x4  %26 = @load_ubo (%13 (0x0), %13 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32x4  %27 = vec4 %22, %23, %26.x, %8.w
                @store_output (%27, %25 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %28 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %29 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %30 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %31 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %32 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %33 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %34 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %35 = load_const (0x00000000 = 0.000000)
    32    %36 = load_const (0x00000000 = 0.000000)
    32    %37 = load_const (0x00000000 = 0.000000)
    32    %38 = load_const (0x00000000 = 0.000000)
    32    %39 = load_const (0x00000000 = 0.000000)
    32    %40 = load_const (0x00000000 = 0.000000)
    32    %41 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
}
