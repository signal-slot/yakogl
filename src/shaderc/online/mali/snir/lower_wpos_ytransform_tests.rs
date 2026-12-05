// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `st_nir_lower_wpos_ytransform` (lower_wpos_ytransform.rs) and the place
//! its state uniform takes in `io_link::lower_uniforms`, against Mesa's
//! NIR text.
//!
//! Each case is Mesa 26.2.1's NIR (drm-shim, NIR_DEBUG=print_fs, uncut) of
//! a fragment shader drawn with
//!   attribute vec4 p; varying vec2 v; void main() { v = p.xy; gl_Position = p; }
//! (precision highp in the fragment shader): the dump before the pass
//! and the one after it.

extern crate std;

use super::io_link::lower_uniforms;
use super::lower_wpos_ytransform::*;
use super::parse::check;
use super::{PassError, Stage};

fn wpos(sh: &mut super::Shader) -> Result<bool, PassError> {
    st_nir_lower_wpos_ytransform(sh, &Options::panfrost(10), FsCoordInfo::default())
}

/// gl_FragCoord.xy and .w: x + 0.5, (y + 0.5) * t.x + t.y, the transform
/// loaded once at the start.
#[test]
fn frag_coord_takes_the_bias_and_the_flip() {
    check(Stage::Fragment, WPOS_VEC4_BEFORE, Some(WPOS_VEC4_AFTER), &mut wpos);
}

/// A ddy's source is multiplied by t.x, with the transform of the
/// gl_FragCoord load before it.
#[test]
fn ddy_takes_the_flip() {
    check(Stage::Fragment, WPOS_DDY_BEFORE, Some(WPOS_DDY_AFTER), &mut wpos);
}

/// A shader without gl_FragCoord or ddy is left as it is; so is a vertex
/// shader (st_glsl_to_nir.cpp:399-402).
#[test]
fn nothing_to_flip() {
    check(Stage::Fragment, UNIFORMS_VEC4_AFTER_NO_FRAG_COORD, None, &mut wpos);
    check(Stage::Vertex, UNIFORMS_VEC4_AFTER_NO_FRAG_COORD, None, &mut wpos);
}

/// The transform after a vec4 uniform is at dword 4 (`range_base=16`).
#[test]
fn the_transform_follows_a_vec4_uniform() {
    check(Stage::Fragment, UNIFORMS_VEC4_BEFORE, Some(UNIFORMS_VEC4_AFTER), &mut |sh| lower_uniforms(sh).map(|p| p.0));
}

/// After a float uniform the transform is at the next vec4, dword 4, not
/// dword 1 (prog_parameter.c:282-283).
#[test]
fn the_transform_starts_at_a_vec4() {
    check(Stage::Fragment, UNIFORMS_DDY_BEFORE, Some(UNIFORMS_DDY_AFTER), &mut |sh| lower_uniforms(sh).map(|p| p.0));
}

/// The refusals, before any change.
#[test]
fn refusals() {
    use super::parse::run;
    let integer = FsCoordInfo { origin_upper_left: false, pixel_center_integer: true };
    assert_eq!(
        run(Stage::Fragment, WPOS_VEC4_BEFORE, &mut |sh| nir_lower_wpos_ytransform(sh, &Options::panfrost(5), integer)),
        Err(PassError::Refused {
            pass: "st_nir_lower_wpos_ytransform",
            shape: "a y bias that depends on the flip (layout(pixel_center_integer))"
        })
    );
    let none = Options {
        fs_coord_origin_upper_left: false,
        fs_coord_origin_lower_left: false,
        fs_coord_pixel_center_integer: true,
        fs_coord_pixel_center_half_integer: false,
    };
    assert_eq!(
        run(Stage::Fragment, WPOS_VEC4_BEFORE, &mut |sh| nir_lower_wpos_ytransform(sh, &none, FsCoordInfo::default())),
        Err(PassError::Refused { pass: "st_nir_lower_wpos_ytransform", shape: "invalid options" })
    );
}

/// A uniform shader without gl_FragCoord (the uniform part of the first
/// case, cut to the uniform's load).
const UNIFORMS_VEC4_AFTER_NO_FRAG_COORD: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec4 u (0, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &u (uniform highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
               // succs: b1
    block b1:
}
";

/// uniform vec4 u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, u.x, gl_FragCoord.w): before st_nir_lower_wpos_ytransform.
const WPOS_VEC4_BEFORE: &str = r"decl_var system INTERP_MODE_NONE none mediump vec4 gl_FragCoord (SYSTEM_VALUE_FRAG_COORD)
decl_var uniform INTERP_MODE_NONE none highp vec4 u (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragCoord (system mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %5 = mov %4.x
    32     %6 = mov %4.y
    32x2   %7 = vec2 %5, %6
    32x2   %8 = fmul %1.xy, %7
    32     %9 = deref_var &u (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x4  %11 = vec4 %8.x, %8.y, %10.x, %1.w
                @store_output (%11, %2 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform vec4 u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, u.x, gl_FragCoord.w): after it.
const WPOS_VEC4_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FbWposYTransform (uniform vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = deref_var &gl_FragCoord (system mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    32     %5 = mov %3.y
    32     %6 = mov %3.z
    32     %7 = mov %3.w
    32     %8 = load_const (0x3f000000 = 0.500000)
    32     %9 = fadd %4, %8 (0.500000)
    32    %10 = load_const (0x3f000000 = 0.500000)
    32    %11 = fadd %5, %10 (0.500000)
    32    %12 = mov %1.y
    32    %13 = mov %1.x
    32    %14 = ffma_weak %11, %13, %12
    32x4  %15 = vec4 %9, %14, %6, %7
    32    %16 = load_const (0x00000000)
    32x2  %17 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2  %18 = @load_interpolated_input (%17, %16 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32    %19 = mov %18.x
    32    %20 = mov %18.y
    32x2  %21 = vec2 %19, %20
    32x2  %22 = fmul %15.xy, %21
    32    %23 = deref_var &u (uniform highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
    32x4  %25 = vec4 %22.x, %22.y, %24.x, %15.w
                @store_output (%25, %16 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform vec4 u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, u.x, gl_FragCoord.w): before the state tracker's nir_lower_io of the uniforms.
const UNIFORMS_VEC4_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec4 u (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none vec4 gl_FbWposYTransform (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FbWposYTransform (uniform vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32x4   %2 = @load_frag_coord
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32     %5 = mov %2.z
    32     %6 = mov %2.w
    32     %7 = load_const (0x3f000000 = 0.500000)
    32     %8 = fadd %3, %7 (0.500000)
    32     %9 = load_const (0x3f000000 = 0.500000)
    32    %10 = fadd %4, %9 (0.500000)
    32    %11 = mov %1.y
    32    %12 = mov %1.x
    32    %13 = ffma_weak %10, %12, %11
    32x4  %14 = vec4 %8, %13, %5, %6
    32    %15 = load_const (0x00000000)
    32x2  %16 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2  %17 = @load_interpolated_input (%16, %15 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32    %18 = mov %17.x
    32    %19 = mov %17.y
    32x2  %20 = vec2 %18, %19
    32x2  %21 = fmul %14.xy, %20
    32    %22 = deref_var &u (uniform highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32x4  %24 = vec4 %21.x, %21.y, %23.x, %14.w
                @store_output (%24, %15 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform vec4 u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, u.x, gl_FragCoord.w): after nir_lower_uniforms_to_ubo.
const UNIFORMS_VEC4_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FbWposYTransform (uniform vec4)
    32     %1 = load_const (0x00000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000002)
    32     %4 = ishl %1 (0x0), %3 (0x2)
    32     %5 = load_const (0x00000010 = 16)
    32     %6 = iadd %4, %5 (0x10)
    32x4   %7 = @load_ubo (%2 (0x0), %6) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32x4   %8 = @load_frag_coord
    32     %9 = mov %8.x
    32    %10 = mov %8.y
    32    %11 = mov %8.z
    32    %12 = mov %8.w
    32    %13 = load_const (0x3f000000 = 0.500000)
    32    %14 = fadd %9, %13 (0.500000)
    32    %15 = load_const (0x3f000000 = 0.500000)
    32    %16 = fadd %10, %15 (0.500000)
    32    %17 = mov %7.y
    32    %18 = mov %7.x
    32    %19 = ffma_weak %16, %18, %17
    32x4  %20 = vec4 %14, %19, %11, %12
    32    %21 = load_const (0x00000000)
    32x2  %22 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2  %23 = @load_interpolated_input (%22, %21 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32    %24 = mov %23.x
    32    %25 = mov %23.y
    32x2  %26 = vec2 %24, %25
    32x2  %27 = fmul %20.xy, %26
    32    %28 = deref_var &u (uniform highp vec4)
    32    %29 = load_const (0x00000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000002)
    32    %32 = ishl %29 (0x0), %31 (0x2)
    32x4  %33 = @load_ubo (%30 (0x0), %32) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32x4  %34 = vec4 %27.x, %27.y, %33.x, %20.w
                @store_output (%34, %21 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform float u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, dFdy(v.x) * u, gl_FragCoord.w): before st_nir_lower_wpos_ytransform.
const WPOS_DDY_BEFORE: &str = r"decl_var system INTERP_MODE_NONE none mediump vec4 gl_FragCoord (SYSTEM_VALUE_FRAG_COORD)
decl_var uniform INTERP_MODE_NONE none highp float u (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragCoord (system mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %5 = mov %4.x
    32     %6 = mov %4.y
    32x2   %7 = vec2 %5, %6
    32x2   %8 = fmul %1.xy, %7
    32     %9 = @ddy (%5) (fp-fast-math)
    32    %10 = deref_var &u (uniform highp float)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = fmul %9, %11
    32x4  %13 = vec4 %8.x, %8.y, %12, %1.w
                @store_output (%13, %2 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform float u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, dFdy(v.x) * u, gl_FragCoord.w): after it.
const WPOS_DDY_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FbWposYTransform (uniform vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = deref_var &gl_FragCoord (system mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    32     %5 = mov %3.y
    32     %6 = mov %3.z
    32     %7 = mov %3.w
    32     %8 = load_const (0x3f000000 = 0.500000)
    32     %9 = fadd %4, %8 (0.500000)
    32    %10 = load_const (0x3f000000 = 0.500000)
    32    %11 = fadd %5, %10 (0.500000)
    32    %12 = mov %1.y
    32    %13 = mov %1.x
    32    %14 = ffma_weak %11, %13, %12
    32x4  %15 = vec4 %9, %14, %6, %7
    32    %16 = load_const (0x00000000)
    32x2  %17 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2  %18 = @load_interpolated_input (%17, %16 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32    %19 = mov %18.x
    32    %20 = mov %18.y
    32x2  %21 = vec2 %19, %20
    32x2  %22 = fmul %15.xy, %21
    32    %23 = mov %1.x
    32    %24 = fmul %19, %23
    32    %25 = @ddy (%24) (fp-fast-math)
    32    %26 = deref_var &u (uniform highp float)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = fmul %25, %27
    32x4  %29 = vec4 %22.x, %22.y, %28, %15.w
                @store_output (%29, %16 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform float u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, dFdy(v.x) * u, gl_FragCoord.w): before the state tracker's nir_lower_io of the uniforms.
const UNIFORMS_DDY_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none vec4 gl_FbWposYTransform (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FbWposYTransform (uniform vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32x4   %2 = @load_frag_coord
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32     %5 = mov %2.z
    32     %6 = mov %2.w
    32     %7 = load_const (0x3f000000 = 0.500000)
    32     %8 = fadd %3, %7 (0.500000)
    32     %9 = load_const (0x3f000000 = 0.500000)
    32    %10 = fadd %4, %9 (0.500000)
    32    %11 = mov %1.y
    32    %12 = mov %1.x
    32    %13 = ffma_weak %10, %12, %11
    32x4  %14 = vec4 %8, %13, %5, %6
    32    %15 = load_const (0x00000000)
    32x2  %16 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2  %17 = @load_interpolated_input (%16, %15 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32    %18 = mov %17.x
    32    %19 = mov %17.y
    32x2  %20 = vec2 %18, %19
    32x2  %21 = fmul %14.xy, %20
    32    %22 = mov %1.x
    32    %23 = fmul %18, %22
    32    %24 = @ddy (%23) (fp-fast-math)
    32    %25 = deref_var &u (uniform highp float)
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = fmul %24, %26
    32x4  %28 = vec4 %21.x, %21.y, %27, %14.w
                @store_output (%28, %15 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
/// uniform float u; ... gl_FragColor = vec4(gl_FragCoord.xy * v, dFdy(v.x) * u, gl_FragCoord.w): after nir_lower_uniforms_to_ubo.
const UNIFORMS_DDY_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FbWposYTransform (uniform vec4)
    32     %1 = load_const (0x00000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000002)
    32     %4 = ishl %1 (0x0), %3 (0x2)
    32     %5 = load_const (0x00000010 = 16)
    32     %6 = iadd %4, %5 (0x10)
    32x4   %7 = @load_ubo (%2 (0x0), %6) (access=none, align_mul=1073741824, align_offset=16, range_base=16, range=16)
    32x4   %8 = @load_frag_coord
    32     %9 = mov %8.x
    32    %10 = mov %8.y
    32    %11 = mov %8.z
    32    %12 = mov %8.w
    32    %13 = load_const (0x3f000000 = 0.500000)
    32    %14 = fadd %9, %13 (0.500000)
    32    %15 = load_const (0x3f000000 = 0.500000)
    32    %16 = fadd %10, %15 (0.500000)
    32    %17 = mov %7.y
    32    %18 = mov %7.x
    32    %19 = ffma_weak %16, %18, %17
    32x4  %20 = vec4 %14, %19, %11, %12
    32    %21 = load_const (0x00000000)
    32x2  %22 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2  %23 = @load_interpolated_input (%22, %21 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32    %24 = mov %23.x
    32    %25 = mov %23.y
    32x2  %26 = vec2 %24, %25
    32x2  %27 = fmul %20.xy, %26
    32    %28 = mov %7.x
    32    %29 = fmul %24, %28
    32    %30 = @ddy (%29) (fp-fast-math)
    32    %31 = deref_var &u (uniform highp float)
    32    %32 = load_const (0x00000000)
    32    %33 = load_const (0x00000000 = 0.000000)
    32    %34 = load_const (0x00000002)
    32    %35 = ishl %32 (0x0), %34 (0x2)
    32    %36 = @load_ubo (%33 (0x0), %35) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %37 = fmul %30, %36
    32x4  %38 = vec4 %27.x, %27.y, %37, %20.w
                @store_output (%38, %21 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
