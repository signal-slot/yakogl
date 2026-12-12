// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `panfrost_nir_lower_res_indices` (lower_res_indices.rs) against Mesa's
//! prints before and after the pass.

extern crate std;
use super::super::{parse, Stage};
use super::lower_res_indices::lower_res_indices;

/// `panfrost_nir_lower_res_indices` gives a look-up the texture and
/// sampler tables' handles; a `txf` and a `txs` (no sampler) take
/// sampler 0, which they do not print. texmore_2 and texmore_48
/// (fragment), Mesa's prints before and after the pass.
#[test]
fn look_ups_take_the_tables_handles() {
    parse::check(Stage::Fragment, RES_TWO_BEFORE, Some(RES_TWO_AFTER), &mut lower_res_indices);
    parse::check(Stage::Fragment, RES_TXF_BEFORE, Some(RES_TXF_AFTER), &mut lower_res_indices);
}

const RES_TWO_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)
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
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %5 = @load_interpolated_input (%4, %3 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    16x4   %6 = (float16)tex %5 (coord), 0 (texture), 0 (sampler), 2D
    16x2   %7 = fmul %6.xy, %0 (0.500000).xx
    16     %8 = fmul %6.z, %0 (0.500000)
    16x4   %9 = (float16)tex %5 (coord), 1 (texture), 1 (sampler), 2D
    16x2  %10 = fmul %9.xy, %1 (0.250000).xx
    16    %11 = fmul %9.z, %1 (0.250000)
    16x2  %12 = fadd %7, %10
    16    %13 = fadd %8, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = load_const (0x3f800000 = 1.000000)
    32x4  %18 = vec4 %14, %15, %16, %17 (0x3f800000)
    32    %19 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %20 = load_const (0x00000000)
                @store_output (%18, %20 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %24 = load_const (0x00000000 = 0.000000)
    32    %25 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %34 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
const RES_TWO_AFTER: &str = r"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %5 = @load_interpolated_input (%4, %3 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    16x4   %6 = (float16)tex %5 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16x2   %7 = fmul %6.xy, %0 (0.500000).xx
    16     %8 = fmul %6.z, %0 (0.500000)
    16x4   %9 = (float16)tex %5 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16x2  %10 = fmul %9.xy, %1 (0.250000).xx
    16    %11 = fmul %9.z, %1 (0.250000)
    16x2  %12 = fadd %7, %10
    16    %13 = fadd %8, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = load_const (0x3f800000 = 1.000000)
    32x4  %18 = vec4 %14, %15, %16, %17 (0x3f800000)
    32    %19 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %20 = load_const (0x00000000)
                @store_output (%18, %20 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %24 = load_const (0x00000000 = 0.000000)
    32    %25 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %34 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
const RES_TXF_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp sampler3D vol (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float zz (1, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f000000 = 0.500000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x2   %2 = load_const (0x00000000, 0x00000000)
    32     %3 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %6 = @load_interpolated_input (%5, %4 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32     %7 = fmul %6.x, %0 (0.500000)
    32     %8 = fmul %6.y, %0 (0.500000)
    32     %9 = fadd %7, %0 (0.500000)
    32    %10 = fadd %8, %0 (0.500000)
    32    %11 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x3  %12 = (int32)txs %1 (0x0) (lod), 0 (texture), 3D
    32    %13 = i2f32 %12.z
    32    %14 = fmul %11, %13
    32    %15 = f2i32 %14
    32x3  %16 = vec3 %9, %10, %11
    32x4  %17 = (float32)tex %16 (coord), 0 (texture), 0 (sampler), 3D
    32x4  %18 = (float32)txl %16 (coord), %1 (0.000000) (lod), 0 (texture), 0 (sampler), 3D
    32x3  %19 = vec3 %2 (0x0, 0x0).x, %2 (0x0, 0x0).y, %15
    32x4  %20 = (float32)txf %19 (coord), %1 (0x0) (lod), 0 (texture), 3D
    32    %21 = load_const (0x3b808081 = 0.003922)
    32    %22 = fmul %13, %21 (0.003922)
    32x4  %23 = vec4 %17.x, %18.x, %20.z, %22
    32    %24 = deref_var &fragColor (shader_out highp vec4)
    32    %25 = load_const (0x00000000)
                @store_output (%23, %25 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
                // succs: b1
    block b1:
}
";
const RES_TXF_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f000000 = 0.500000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x2   %2 = load_const (0x00000000, 0x00000000)
    32     %3 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %6 = @load_interpolated_input (%5, %4 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32     %7 = fmul %6.x, %0 (0.500000)
    32     %8 = fmul %6.y, %0 (0.500000)
    32     %9 = fadd %7, %0 (0.500000)
    32    %10 = fadd %8, %0 (0.500000)
    32    %11 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x3  %12 = (int32)txs %1 (0x0) (lod), 67108864 (texture), 3D
    32    %13 = i2f32 %12.z
    32    %14 = fmul %11, %13
    32    %15 = f2i32 %14
    32x3  %16 = vec3 %9, %10, %11
    32x4  %17 = (float32)tex %16 (coord), 67108864 (texture), 50331648 (sampler), 3D
    32x4  %18 = (float32)txl %16 (coord), %1 (0.000000) (lod), 67108864 (texture), 50331648 (sampler), 3D
    32x3  %19 = vec3 %2 (0x0, 0x0).x, %2 (0x0, 0x0).y, %15
    32x4  %20 = (float32)txf %19 (coord), %1 (0x0) (lod), 67108864 (texture), 3D
    32    %21 = load_const (0x3b808081 = 0.003922)
    32    %22 = fmul %13, %21 (0.003922)
    32x4  %23 = vec4 %17.x, %18.x, %20.z, %22
    32    %24 = deref_var &fragColor (shader_out highp vec4)
    32    %25 = load_const (0x00000000)
                @store_output (%23, %25 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
                // succs: b1
    block b1:
}
";
