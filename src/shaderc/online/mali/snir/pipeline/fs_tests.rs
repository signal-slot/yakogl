// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment shader's texture coordinates (fs.rs) against Mesa's
//! prints.

extern crate std;
use super::super::lower_mediump_io;
use super::super::{mode, parse, Stage};
use super::fs::texcoord_varyings;

/// A varying a look-up reads as its coordinate stays 32-bit
/// (`bi_fp32_varying_mask`); the mediump colour output does not.
/// texmore_2 (fragment), Mesa's print before and after
/// `nir_lower_mediump_io`.
#[test]
fn a_texture_coordinate_stays_32_bit() {
    parse::check(Stage::Fragment, MEDIUMP_BEFORE, Some(MEDIUMP_AFTER), &mut |sh| {
        let fp32 = texcoord_varyings(sh);
        lower_mediump_io::lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !fp32)
    });
}

const MEDIUMP_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)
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
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    16x4   %4 = (float16)tex %3 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16     %5 = load_const (0x3800 = 0.500000)
    16x2   %6 = fmul %4.xy, %5 (0.500000).xx
    16     %7 = fmul %4.z, %5 (0.500000)
    16x4   %8 = (float16)tex %3 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16     %9 = load_const (0x3400 = 0.250000)
    16x2  %10 = fmul %8.xy, %9 (0.250000).xx
    16    %11 = fmul %8.z, %9 (0.250000)
    16x2  %12 = fadd %6, %10
    16    %13 = fadd %7, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %18 = load_const (0x00000000)
    32    %19 = load_const (0x3f800000 = 1.000000)
    32x4  %20 = vec4 %14, %15, %16, %19 (0x3f800000)
                @store_output (%20, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %22 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %23 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %24 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %25 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %26 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %27 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = load_const (0x00000000 = 0.000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = load_const (0x00000000 = 0.000000)
    32    %34 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
const MEDIUMP_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    16x4   %4 = (float16)tex %3 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16     %5 = load_const (0x3800 = 0.500000)
    16x2   %6 = fmul %4.xy, %5 (0.500000).xx
    16     %7 = fmul %4.z, %5 (0.500000)
    16x4   %8 = (float16)tex %3 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16     %9 = load_const (0x3400 = 0.250000)
    16x2  %10 = fmul %8.xy, %9 (0.250000).xx
    16    %11 = fmul %8.z, %9 (0.250000)
    16x2  %12 = fadd %6, %10
    16    %13 = fadd %7, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %18 = load_const (0x00000000)
    32    %19 = load_const (0x3f800000 = 1.000000)
    32x4  %20 = vec4 %14, %15, %16, %19 (0x3f800000)
    16x4  %21 = f2fmp %20
                @store_output (%21, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %22 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %23 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %24 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %25 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %26 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %27 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %28 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %29 = load_const (0x00000000 = 0.000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = load_const (0x00000000 = 0.000000)
    32    %34 = load_const (0x00000000 = 0.000000)
    32    %35 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
