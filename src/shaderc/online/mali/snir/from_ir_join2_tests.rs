// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Shapes that met when the statement forms (from_ir/statements.rs) came
//! onto the line beside control flow, precision and the aggregates,
//! against Mesa's own NIR: a swizzle of a swizzle (`Splat::Chain`, two
//! `mov`s), a constructor of fewer lanes of a swizzle, a mediump matrix
//! written by column, an `if` whose condition GLSL folds.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage, drawn on the drm-shim with `NIR_DEBUG=print_vs` or `print_fs`
//! (tools/mali/drm_shim_ref.sh): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, with the other stage from_ir_tests.rs's
//! `hand_partner`. The texts are compared after from_ir_tests.rs's
//! normalisation.

extern crate std;

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use super::PassError;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const CASES: &[Case] = &[
    /* a swizzle of a swizzle: two movs (glsl_to_nir.cpp:2623-2628) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec4 v; void main() { gl_FragColor = vec4(v.wzyx.xy, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp vec2)
    32x2   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxy
                @store_deref (%2, %5) (wrmask=zw, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &v (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x4   %9 = mov %8.wzyx
    32x2  %10 = mov %9.xy
    32x4  %11 = mov %10.xyxx
                @store_deref (%6, %11) (wrmask=xy, access=none)
    32    %12 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %13 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constructor of fewer lanes of a swizzle: the argument's mov, then the constructor's (ast_function.cpp:1621-1626) */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 v; void main() { vec2 t = vec2(v.yzwx); t.x += 1.0; gl_Position = vec4(t, t); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec2 t
    decl_var  INTERP_MODE_NONE none highp vec2 vec_ctor
    decl_var  INTERP_MODE_NONE none highp vec2 assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &t (function_temp highp vec2)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.yzwx
    32x2   %6 = mov %5.xy
                @store_deref (%2, %6) (wrmask=xy, access=none)
    32     %7 = deref_var &t (function_temp highp vec2)
    32     %8 = deref_var &t (function_temp highp vec2)
    32x2   %9 = @load_deref (%8) (access=none)
    32    %10 = mov %9.x
    32    %11 = deref_var &const_temp (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = fadd %10, %12
    32x2  %14 = mov %13.xx
    32    %15 = mov %14.x
    32x2  %16 = mov %15.xx
                @store_deref (%7, %16) (wrmask=x, access=none)
    32    %17 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %18 = deref_var &t (function_temp highp vec2)
    32x2  %19 = @load_deref (%18) (access=none)
    32x4  %20 = mov %19.xyxx
                @store_deref (%17, %20) (wrmask=xy, access=none)
    32    %21 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %22 = deref_var &t (function_temp highp vec2)
    32x2  %23 = @load_deref (%22) (access=none)
    32x4  %24 = mov %23.xxxy
                @store_deref (%21, %24) (wrmask=zw, access=none)
    32    %25 = deref_var &gl_Position (shader_out highp vec4)
    32    %26 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %27 = @load_deref (%26) (access=none)
                @store_deref (%25, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a mediump matrix written by column, a column of vec2(v.yzwx) * 0.5 */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 coords; void main() { mat2 tmp; tmp[0] = coords.xy; tmp[1] = vec2(coords.yzwx) * 0.5; gl_FragColor = vec4(tmp[0], tmp[1]); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none mediump f16vec2 vec_ctor
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none float16_t const_temp#1
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor#2
    decl_var  INTERP_MODE_NONE none int const_temp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float16_t)
    16     %5 = load_const (0x3800 = 0.500000)
                @store_deref (%4, %5 (0.500000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#3 (function_temp int)
    32     %7 = load_const (0x00000000)
                @store_deref (%6, %7 (0x0)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0x00000001)
                @store_deref (%8, %9 (0x1)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp (function_temp int)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &tmp (function_temp mediump f16mat2)
    32    %13 = deref_array &(*%12)[%11] (function_temp mediump f16vec2)  // &tmp[%11]
    32    %14 = deref_var &coords (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    16x4  %16 = f2fmp %15
    16x2  %17 = mov %16.xy
                @store_deref (%13, %17) (wrmask=xy, access=none)
    32    %18 = deref_var &const_temp#0 (function_temp int)
    32    %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &tmp (function_temp mediump f16mat2)
    32    %21 = deref_array &(*%20)[%19] (function_temp mediump f16vec2)  // &tmp[%19]
    32    %22 = deref_var &coords (shader_in mediump vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    16x4  %24 = f2fmp %23
    16x4  %25 = mov %24.yzwx
    16x2  %26 = mov %25.xy
    32    %27 = deref_var &const_temp#1 (function_temp float16_t)
    16    %28 = @load_deref (%27) (access=none)
    16x2  %29 = fmul %26, %28.xx
                @store_deref (%21, %29) (wrmask=xy, access=none)
    32    %30 = deref_var &vec_ctor#2 (function_temp mediump f16vec4)
    32    %31 = deref_var &const_temp#3 (function_temp int)
    32    %32 = @load_deref (%31) (access=none)
    32    %33 = deref_var &tmp (function_temp mediump f16mat2)
    32    %34 = deref_array &(*%33)[%32] (function_temp mediump f16vec2)  // &tmp[%32]
    16x2  %35 = @load_deref (%34) (access=none)
    16x4  %36 = mov %35.xyxx
                @store_deref (%30, %36) (wrmask=xy, access=none)
    32    %37 = deref_var &vec_ctor#2 (function_temp mediump f16vec4)
    32    %38 = deref_var &const_temp#4 (function_temp int)
    32    %39 = @load_deref (%38) (access=none)
    32    %40 = deref_var &tmp (function_temp mediump f16mat2)
    32    %41 = deref_array &(*%40)[%39] (function_temp mediump f16vec2)  // &tmp[%39]
    16x2  %42 = @load_deref (%41) (access=none)
    16x4  %43 = mov %42.xxxy
                @store_deref (%37, %43) (wrmask=zw, access=none)
    32    %44 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %45 = deref_var &vec_ctor#2 (function_temp mediump f16vec4)
    16x4  %46 = @load_deref (%45) (access=none)
    32x4  %47 = f2f32 %46
                @store_deref (%44, %47) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a mediump matrix local of a vertex shader written by column */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; void main() { mediump mat2 t; t[0] = a.xy; t[1] = a.zw; gl_Position = vec4(t[0], t[1]); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 t
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000000)
                @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp (function_temp int)
    32     %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &t (function_temp mediump f16mat2)
    32    %11 = deref_array &(*%10)[%9] (function_temp mediump f16vec2)  // &t[%9]
    32    %12 = deref_var &a (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x2  %14 = mov %13.xy
    16x2  %15 = f2fmp %14
                @store_deref (%11, %15) (wrmask=xy, access=none)
    32    %16 = deref_var &const_temp#0 (function_temp int)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &t (function_temp mediump f16mat2)
    32    %19 = deref_array &(*%18)[%17] (function_temp mediump f16vec2)  // &t[%17]
    32    %20 = deref_var &a (shader_in highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32x2  %22 = mov %21.zw
    16x2  %23 = f2fmp %22
                @store_deref (%19, %23) (wrmask=xy, access=none)
    32    %24 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %25 = deref_var &const_temp#1 (function_temp int)
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = deref_var &t (function_temp mediump f16mat2)
    32    %28 = deref_array &(*%27)[%26] (function_temp mediump f16vec2)  // &t[%26]
    16x2  %29 = @load_deref (%28) (access=none)
    16x4  %30 = mov %29.xyxx
                @store_deref (%24, %30) (wrmask=xy, access=none)
    32    %31 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %32 = deref_var &const_temp#2 (function_temp int)
    32    %33 = @load_deref (%32) (access=none)
    32    %34 = deref_var &t (function_temp mediump f16mat2)
    32    %35 = deref_array &(*%34)[%33] (function_temp mediump f16vec2)  // &t[%33]
    16x2  %36 = @load_deref (%35) (access=none)
    16x4  %37 = mov %36.xxxy
                @store_deref (%31, %37) (wrmask=zw, access=none)
    32    %38 = deref_var &gl_Position (shader_out highp vec4)
    32    %39 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %40 = @load_deref (%39) (access=none)
    32x4  %41 = f2f32 %40
                @store_deref (%38, %41) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* an if whose condition is a constant expression of a const global: do_if_simplification keeps the branch it takes (opt_if_simplification.cpp:87-101) */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 p; const bool h = true; void main() { vec4 c = p; if (2 * 1 != int(h)) c = c * 2.0; else c = c + vec4(0.001); gl_Position = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none bool assignment_tmp#0
    decl_var  INTERP_MODE_NONE none bool const_temp#1
    decl_var  INTERP_MODE_NONE none bool h
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &h (function_temp bool)
    1      %3 = load_const (true)
                @store_deref (%2, %3 (true)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp bool)
    1      %5 = load_const (true)
                @store_deref (%4, %5 (true)) (wrmask=x, access=none)
    32     %6 = deref_var &assignment_tmp#0 (function_temp bool)
    32     %7 = deref_var &const_temp#1 (function_temp bool)
    1      %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=x, access=none)
    32     %9 = deref_var &h (function_temp bool)
    32    %10 = deref_var &assignment_tmp#0 (function_temp bool)
    1     %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=x, access=none)
    32    %12 = deref_var &c (function_temp highp vec4)
    32    %13 = deref_var &p (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &c (function_temp highp vec4)
    32    %16 = deref_var &c (function_temp highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &const_temp (function_temp float)
    32    %19 = @load_deref (%18) (access=none)
    32x4  %20 = fmul %17, %19.xxxx
                @store_deref (%15, %20) (wrmask=xyzw, access=none)
    32    %21 = deref_var &gl_Position (shader_out highp vec4)
    32    %22 = deref_var &c (function_temp highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
                @store_deref (%21, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* bool(c) of a mediump c beside an int in a vector constructor: b2f16, each argument its own tree (ast_function.cpp:1621-1626) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump float c; uniform int a; void main() { gl_FragColor = vec4(bool(c), c, 0.0, a); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x00000000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp float)
    32     %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxx
                @store_deref (%2, %5) (wrmask=z, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &c (shader_in mediump float)
    32     %8 = @load_deref (%7) (access=none)
    16     %9 = f2fmp %8
    16    %10 = load_const (0x0000 = 0.000000)
    1     %11 = fneu %9, %10 (0.000000)
    16    %12 = b2f16 %11
    32    %13 = f2f32 %12
    32x4  %14 = mov %13.xxxx
                @store_deref (%6, %14) (wrmask=x, access=none)
    32    %15 = deref_var &vec_ctor (function_temp highp vec4)
    32    %16 = deref_var &c (shader_in mediump float)
    32    %17 = @load_deref (%16) (access=none)
    16    %18 = f2fmp %17
    32    %19 = f2f32 %18
    32x4  %20 = mov %19.xxxx
                @store_deref (%15, %20) (wrmask=y, access=none)
    32    %21 = deref_var &vec_ctor (function_temp highp vec4)
    32    %22 = deref_var &a (uniform mediump int)
    32    %23 = @load_deref (%22) (access=none)
    32    %24 = i2f32 %23
    32x4  %25 = mov %24.xxxx
                @store_deref (%21, %25) (wrmask=w, access=none)
    32    %26 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %27 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %28 = @load_deref (%27) (access=none)
                @store_deref (%26, %28) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a mediump uniform read at 32 bits inside an if's condition: lower_precision's lowerp temporary, which tree grafting does not move into the condition */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform mediump float k; uniform int l; varying vec4 v; void main() { vec4 c = v; if (l <= int(k)) c = c * 2.0; gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 c
    decl_var  INTERP_MODE_NONE none mediump f16vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float lowerp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none vec4 lowerp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &c (function_temp mediump f16vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
                @store_deref (%2, %5) (wrmask=xyzw, access=none)
    32     %6 = deref_var &lowerp (function_temp float)
    32     %7 = deref_var &k (uniform mediump float16_t)
    16     %8 = @load_deref (%7) (access=none)
    32     %9 = f2f32 %8
                @store_deref (%6, %9) (wrmask=x, access=none)
    32    %10 = deref_var &lowerp (function_temp float)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = f2i32 %11
    32    %13 = deref_var &l (uniform mediump int)
    32    %14 = @load_deref (%13) (access=none)
    1     %15 = ige %12, %14
                // succs: b1 b2
    if %15 {
        block b1:   // preds: b0
        32    %16 = deref_var &c (function_temp mediump f16vec4)
        32    %17 = deref_var &c (function_temp mediump f16vec4)
        16x4  %18 = @load_deref (%17) (access=none)
        32    %19 = deref_var &const_temp (function_temp float16_t)
        16    %20 = @load_deref (%19) (access=none)
        16x4  %21 = fmul %18, %20.xxxx
                    @store_deref (%16, %21) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %22 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %23 = deref_var &c (function_temp mediump f16vec4)
    16x4  %24 = @load_deref (%23) (access=none)
    32x4  %25 = f2f32 %24
                @store_deref (%22, %25) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* if (a) {} else if (b): do_if_simplification and opt_flatten_nested_if_blocks make it !a && b; the logic_not right after a's tree */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 p; attribute float g; attribute float f; void main() { vec4 c = p; if (g > 1.0) {} else if (f < 2.0) c = c * 2.0; gl_Position = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
                @store_deref (%4, %5 (2.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &c (function_temp highp vec4)
    32     %7 = deref_var &p (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &const_temp (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &g (shader_in highp float)
    32    %12 = @load_deref (%11) (access=none)
    1     %13 = flt %10, %12 // preserve:inf
    1     %14 = inot %13
    32    %15 = deref_var &f (shader_in highp float)
    32    %16 = @load_deref (%15) (access=none)
    32    %17 = deref_var &const_temp#0 (function_temp float)
    32    %18 = @load_deref (%17) (access=none)
    1     %19 = flt %16, %18 // preserve:inf
    1     %20 = iand %14, %19
                // succs: b1 b2
    if %20 {
        block b1:   // preds: b0
        32    %21 = deref_var &c (function_temp highp vec4)
        32    %22 = deref_var &c (function_temp highp vec4)
        32x4  %23 = @load_deref (%22) (access=none)
        32    %24 = deref_var &const_temp#1 (function_temp float)
        32    %25 = @load_deref (%24) (access=none)
        32x4  %26 = fmul %23, %25.xxxx
                    @store_deref (%21, %26) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %27 = deref_var &gl_Position (shader_out highp vec4)
    32    %28 = deref_var &c (function_temp highp vec4)
    32x4  %29 = @load_deref (%28) (access=none)
                @store_deref (%27, %29) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* if (c) -4; else S: the expression statement makes no instruction, so the then is empty and the if takes the else under logic_not (opt_if_simplification.cpp:118-126) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying float d; uniform float c; varying vec4 v; void main() { gl_FragColor = v; if (d < c) -4; else gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%0, %1 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &d (shader_in mediump float)
    32     %6 = @load_deref (%5) (access=none)
    16     %7 = f2fmp %6
    32     %8 = deref_var &c (uniform mediump float16_t)
    16     %9 = @load_deref (%8) (access=none)
    1     %10 = flt %7, %9 // preserve:inf
    1     %11 = inot %10
                // succs: b1 b2
    if %11 {
        block b1:   // preds: b0
        32    %12 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %13 = deref_var &const_temp (function_temp vec4)
        32x4  %14 = @load_deref (%13) (access=none)
                    @store_deref (%12, %14) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
",
    },
    /* a highp local initialized from a mediump uniform (16-bit storage): f2f32 of the read, the initializer's mediump assignment_tmp grafted away with no conversion of its own */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 p; uniform mediump float m; void main() { float j = m; gl_Position = p * j; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float j
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none float lowerp
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &p (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &m (uniform mediump float16_t)
    16    %4 = @load_deref (%3) (access=none)
    32    %5 = f2f32 %4
    32x4  %6 = fmul %2, %5.xxxx
               @store_deref (%0, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* a highp local nothing reads, initialized by a mediump tree: lowerp = f2f32 of the tree (lowerp read of the 16-bit assignment_tmp, the tree grafted in, the local's assignment dead) */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 p; attribute float o; varying mediump float a; void main() { gl_Position = p; a = p.x; highp float q = a * 2.0; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none float lowerp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &p (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &a (shader_out mediump float)
    32     %6 = deref_var &p (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = mov %7.x
                @store_deref (%5, %8) (wrmask=x, access=none)
    32     %9 = deref_var &lowerp (function_temp float)
    32    %10 = deref_var &a (shader_out mediump float)
    32    %11 = @load_deref (%10) (access=none)
    16    %12 = f2fmp %11
    32    %13 = deref_var &const_temp (function_temp float16_t)
    16    %14 = @load_deref (%13) (access=none)
    16    %15 = fmul %12, %14
    32    %16 = f2f32 %15
                @store_deref (%9, %16) (wrmask=x, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constructor's constant lanes assigned after its arguments' statements: vec4(1.0, 0.5, 0.75, vec3(i, g, h) == ...) makes the inner vec_ctor first (ast_function.cpp:1534-1626) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform int i; uniform float g; const int h = -2; varying vec4 a; void main() { gl_FragColor = vec4(1.0, 0.5, 0.75, vec3(i, g, h) == vec3(g, g, 3.0)); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec3 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none mediump f16vec3 vec_ctor#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#2
    decl_var  INTERP_MODE_NONE none vec3 const_temp#3
    decl_var  INTERP_MODE_NONE none vec3 lowerp
    decl_var  INTERP_MODE_NONE none int assignment_tmp
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none mediump int h
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0xc0000000 = -2.000000)
                @store_deref (%0, %1 (-2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x40400000 = 3.000000)
                @store_deref (%2, %3 (3.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#3 (function_temp vec3)
    32x3   %5 = load_const (0x3f800000, 0x3f000000, 0x3f400000) = (1.000000, 0.500000, 0.750000)
                @store_deref (%4, %5 (1.000000, 0.500000, 0.750000)) (wrmask=xyz, access=none)
    32     %6 = deref_var &h (function_temp mediump int)
    32     %7 = load_const (0xfffffffe = -2 = 4294967294)
                @store_deref (%6, %7 (0xfffffffe)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0xfffffffe = -2 = 4294967294)
                @store_deref (%8, %9 (0xfffffffe)) (wrmask=x, access=none)
    32    %10 = deref_var &assignment_tmp (function_temp int)
    32    %11 = deref_var &const_temp#4 (function_temp int)
    32    %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=x, access=none)
    32    %13 = deref_var &h (function_temp mediump int)
    32    %14 = deref_var &assignment_tmp (function_temp int)
    32    %15 = @load_deref (%14) (access=none)
                @store_deref (%13, %15) (wrmask=x, access=none)
    32    %16 = deref_var &vec_ctor (function_temp highp vec3)
    32    %17 = deref_var &const_temp (function_temp float)
    32    %18 = @load_deref (%17) (access=none)
    32x3  %19 = mov %18.xxx
                @store_deref (%16, %19) (wrmask=z, access=none)
    32    %20 = deref_var &vec_ctor (function_temp highp vec3)
    32    %21 = deref_var &i (uniform mediump int)
    32    %22 = @load_deref (%21) (access=none)
    32    %23 = i2f32 %22
    32x3  %24 = mov %23.xxx
                @store_deref (%20, %24) (wrmask=x, access=none)
    32    %25 = deref_var &vec_ctor (function_temp highp vec3)
    32    %26 = deref_var &g (uniform mediump float16_t)
    16    %27 = @load_deref (%26) (access=none)
    32    %28 = f2f32 %27
    32x3  %29 = mov %28.xxx
                @store_deref (%25, %29) (wrmask=y, access=none)
    32    %30 = deref_var &vec_ctor#0 (function_temp mediump f16vec3)
    32    %31 = deref_var &const_temp#1 (function_temp float)
    32    %32 = @load_deref (%31) (access=none)
    16    %33 = f2fmp %32
    16x3  %34 = mov %33.xxx
                @store_deref (%30, %34) (wrmask=z, access=none)
    32    %35 = deref_var &vec_ctor#0 (function_temp mediump f16vec3)
    32    %36 = deref_var &g (uniform mediump float16_t)
    16    %37 = @load_deref (%36) (access=none)
    16x3  %38 = mov %37.xxx
                @store_deref (%35, %38) (wrmask=x, access=none)
    32    %39 = deref_var &vec_ctor#0 (function_temp mediump f16vec3)
    32    %40 = deref_var &g (uniform mediump float16_t)
    16    %41 = @load_deref (%40) (access=none)
    16x3  %42 = mov %41.xxx
                @store_deref (%39, %42) (wrmask=y, access=none)
    32    %43 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %44 = deref_var &const_temp#3 (function_temp vec3)
    32x3  %45 = @load_deref (%44) (access=none)
    32x4  %46 = mov %45.xyzx
                @store_deref (%43, %46) (wrmask=xyz, access=none)
    32    %47 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %48 = deref_var &vec_ctor (function_temp highp vec3)
    32x3  %49 = @load_deref (%48) (access=none)
    32    %50 = deref_var &vec_ctor#0 (function_temp mediump f16vec3)
    16x3  %51 = @load_deref (%50) (access=none)
    32x3  %52 = f2f32 %51
    1     %53 = ball_fequal3 %49, %52 // preserve:inf,nan
    32    %54 = b2f32 %53
    32x4  %55 = mov %54.xxxx
                @store_deref (%47, %55) (wrmask=w, access=none)
    32    %56 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %57 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32x4  %58 = @load_deref (%57) (access=none)
                @store_deref (%56, %58) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* if (c) <a constructor's expression statement>; else S: the constructor's stores make the then non-empty for do_if_simplification; dead code empties it later */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying float e; varying vec4 v; uniform float u; void main() { gl_FragColor = v; if (u > 0.5) -7 + ivec3(e, 2, 3).s; else gl_FragColor = v * 2.0; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none float16_t const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3800 = 0.500000)
                @store_deref (%0, %1 (0.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float16_t)
    16     %3 = load_const (0x4000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &const_temp (function_temp float16_t)
    16     %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &u (uniform mediump float16_t)
    16    %10 = @load_deref (%9) (access=none)
    1     %11 = flt %8, %10 // preserve:inf
                // succs: b1 b2
    if %11 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:   // preds: b0
        32    %12 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %13 = deref_var &v (shader_in mediump vec4)
        32x4  %14 = @load_deref (%13) (access=none)
        16x4  %15 = f2fmp %14
        32    %16 = deref_var &const_temp#0 (function_temp float16_t)
        16    %17 = @load_deref (%16) (access=none)
        16x4  %18 = fmul %15, %17.xxxx
        32x4  %19 = f2f32 %18
                    @store_deref (%12, %19) (wrmask=xyzw, access=none)
                    // succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
",
    },
    /* a constructor whose later argument is a constructor: every argument's statements first, then the lanes in order (ast_function.cpp:1534-1626) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying float h; uniform int e; varying float d; void main() { gl_FragColor = vec4(vec4(e, e, h, d).y, h, vec2(e, d) != vec2(d, h), 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none highp vec2 vec_ctor#0
    decl_var  INTERP_MODE_NONE none mediump f16vec2 vec_ctor#1
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#2
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none vec2 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &e (uniform mediump int)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = i2f32 %4
    32x4   %6 = mov %5.xxxx
                @store_deref (%2, %6) (wrmask=x, access=none)
    32     %7 = deref_var &vec_ctor (function_temp highp vec4)
    32     %8 = deref_var &e (uniform mediump int)
    32     %9 = @load_deref (%8) (access=none)
    32    %10 = i2f32 %9
    32x4  %11 = mov %10.xxxx
                @store_deref (%7, %11) (wrmask=y, access=none)
    32    %12 = deref_var &vec_ctor (function_temp highp vec4)
    32    %13 = deref_var &h (shader_in mediump float)
    32    %14 = @load_deref (%13) (access=none)
    16    %15 = f2fmp %14
    32    %16 = f2f32 %15
    32x4  %17 = mov %16.xxxx
                @store_deref (%12, %17) (wrmask=z, access=none)
    32    %18 = deref_var &vec_ctor (function_temp highp vec4)
    32    %19 = deref_var &d (shader_in mediump float)
    32    %20 = @load_deref (%19) (access=none)
    16    %21 = f2fmp %20
    32    %22 = f2f32 %21
    32x4  %23 = mov %22.xxxx
                @store_deref (%18, %23) (wrmask=w, access=none)
    32    %24 = deref_var &vec_ctor#0 (function_temp highp vec2)
    32    %25 = deref_var &e (uniform mediump int)
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = i2f32 %26
    32x2  %28 = mov %27.xx
                @store_deref (%24, %28) (wrmask=x, access=none)
    32    %29 = deref_var &vec_ctor#0 (function_temp highp vec2)
    32    %30 = deref_var &d (shader_in mediump float)
    32    %31 = @load_deref (%30) (access=none)
    16    %32 = f2fmp %31
    32    %33 = f2f32 %32
    32x2  %34 = mov %33.xx
                @store_deref (%29, %34) (wrmask=y, access=none)
    32    %35 = deref_var &vec_ctor#1 (function_temp mediump f16vec2)
    32    %36 = deref_var &d (shader_in mediump float)
    32    %37 = @load_deref (%36) (access=none)
    16    %38 = f2fmp %37
    16x2  %39 = mov %38.xx
                @store_deref (%35, %39) (wrmask=x, access=none)
    32    %40 = deref_var &vec_ctor#1 (function_temp mediump f16vec2)
    32    %41 = deref_var &h (shader_in mediump float)
    32    %42 = @load_deref (%41) (access=none)
    16    %43 = f2fmp %42
    16x2  %44 = mov %43.xx
                @store_deref (%40, %44) (wrmask=y, access=none)
    32    %45 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %46 = deref_var &const_temp (function_temp float)
    32    %47 = @load_deref (%46) (access=none)
    32x4  %48 = mov %47.xxxx
                @store_deref (%45, %48) (wrmask=w, access=none)
    32    %49 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %50 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %51 = @load_deref (%50) (access=none)
    32    %52 = mov %51.y
    32x4  %53 = mov %52.xxxx
                @store_deref (%49, %53) (wrmask=x, access=none)
    32    %54 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %55 = deref_var &h (shader_in mediump float)
    32    %56 = @load_deref (%55) (access=none)
    16    %57 = f2fmp %56
    32    %58 = f2f32 %57
    32x4  %59 = mov %58.xxxx
                @store_deref (%54, %59) (wrmask=y, access=none)
    32    %60 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %61 = deref_var &vec_ctor#0 (function_temp highp vec2)
    32x2  %62 = @load_deref (%61) (access=none)
    32    %63 = deref_var &vec_ctor#1 (function_temp mediump f16vec2)
    16x2  %64 = @load_deref (%63) (access=none)
    32x2  %65 = f2f32 %64
    1     %66 = bany_fnequal2 %62, %65 // preserve:inf,nan
    32    %67 = b2f32 %66
    32x4  %68 = mov %67.xxxx
                @store_deref (%60, %68) (wrmask=z, access=none)
    32    %69 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %70 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32x4  %71 = @load_deref (%70) (access=none)
                @store_deref (%69, %71) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a mediump constructor's temporary read whole by a 32-bit compare in a condition: its lowerp statement */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying float q; varying float l; uniform int o; void main() { gl_FragColor = vec4(0.0); if (vec2(q, l) == vec2(l, o)) gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    decl_var  INTERP_MODE_NONE none mediump f16vec2 vec_ctor
    decl_var  INTERP_MODE_NONE none highp vec2 vec_ctor#0
    decl_var  INTERP_MODE_NONE none vec2 lowerp
    decl_var  INTERP_MODE_NONE none vec4 const_temp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
                @store_deref (%0, %1 (0.000000, 0.000000, 0.000000, 0.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp vec4)
    32x4   %3 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%2, %3 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &const_temp (function_temp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &vec_ctor (function_temp mediump f16vec2)
    32     %8 = deref_var &q (shader_in mediump float)
    32     %9 = @load_deref (%8) (access=none)
    16    %10 = f2fmp %9
    16x2  %11 = mov %10.xx
                @store_deref (%7, %11) (wrmask=x, access=none)
    32    %12 = deref_var &vec_ctor (function_temp mediump f16vec2)
    32    %13 = deref_var &l (shader_in mediump float)
    32    %14 = @load_deref (%13) (access=none)
    16    %15 = f2fmp %14
    16x2  %16 = mov %15.xx
                @store_deref (%12, %16) (wrmask=y, access=none)
    32    %17 = deref_var &vec_ctor#0 (function_temp highp vec2)
    32    %18 = deref_var &l (shader_in mediump float)
    32    %19 = @load_deref (%18) (access=none)
    16    %20 = f2fmp %19
    32    %21 = f2f32 %20
    32x2  %22 = mov %21.xx
                @store_deref (%17, %22) (wrmask=x, access=none)
    32    %23 = deref_var &vec_ctor#0 (function_temp highp vec2)
    32    %24 = deref_var &o (uniform mediump int)
    32    %25 = @load_deref (%24) (access=none)
    32    %26 = i2f32 %25
    32x2  %27 = mov %26.xx
                @store_deref (%23, %27) (wrmask=y, access=none)
    32    %28 = deref_var &lowerp (function_temp vec2)
    32    %29 = deref_var &vec_ctor (function_temp mediump f16vec2)
    16x2  %30 = @load_deref (%29) (access=none)
    32x2  %31 = f2f32 %30
                @store_deref (%28, %31) (wrmask=xy, access=none)
    32    %32 = deref_var &lowerp (function_temp vec2)
    32x2  %33 = @load_deref (%32) (access=none)
    32    %34 = deref_var &vec_ctor#0 (function_temp highp vec2)
    32x2  %35 = @load_deref (%34) (access=none)
    1     %36 = ball_fequal2 %33, %35 // preserve:inf,nan
                // succs: b1 b2
    if %36 {
        block b1:   // preds: b0
        32    %37 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %38 = deref_var &const_temp#1 (function_temp vec4)
        32x4  %39 = @load_deref (%38) (access=none)
                    @store_deref (%37, %39) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
",
    },
    /* a constructor of constants read in some lanes: the vector ir_constant whole, then the swizzle */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying float c; const int p = 7; void main() { float o = vec3(p, -17.4, 5).t - c; gl_FragColor = vec4(o); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t o
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none f16vec3 const_temp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none mediump int p
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp f16vec3)
    16x3   %1 = load_const (0x4700, 0xcc5a, 0x4500) = (7.000000, -17.406250, 5.000000)
                @store_deref (%0, %1 (7.000000, -17.406250, 5.000000)) (wrmask=xyz, access=none)
    32     %2 = deref_var &p (function_temp mediump int)
    32     %3 = load_const (0x00000007)
                @store_deref (%2, %3 (0x7)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000007)
                @store_deref (%4, %5 (0x7)) (wrmask=x, access=none)
    32     %6 = deref_var &assignment_tmp#0 (function_temp int)
    32     %7 = deref_var &const_temp#1 (function_temp int)
    32     %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=x, access=none)
    32     %9 = deref_var &p (function_temp mediump int)
    32    %10 = deref_var &assignment_tmp#0 (function_temp int)
    32    %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=x, access=none)
    32    %12 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %13 = deref_var &const_temp (function_temp f16vec3)
    16x3  %14 = @load_deref (%13) (access=none)
    16    %15 = mov %14.y
    32    %16 = deref_var &c (shader_in mediump float)
    32    %17 = @load_deref (%16) (access=none)
    16    %18 = f2fmp %17
    16    %19 = fsub %15, %18
    16x4  %20 = mov %19.xxxx
    32x4  %21 = f2f32 %20
                @store_deref (%12, %21) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constructor of constants read through a swizzle: one vector ir_constant, read whole, then the mov */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { gl_FragColor = v * vec3(1.0, 2.0, 3.0).y; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none f16vec3 const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp f16vec3)
    16x3   %1 = load_const (0x3c00, 0x4000, 0x4200) = (1.000000, 2.000000, 3.000000)
                @store_deref (%0, %1 (1.000000, 2.000000, 3.000000)) (wrmask=xyz, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    32     %6 = deref_var &const_temp (function_temp f16vec3)
    16x3   %7 = @load_deref (%6) (access=none)
    16     %8 = mov %7.y
    16x4   %9 = fmul %5, %8.xxxx
    32x4  %10 = f2f32 %9
                @store_deref (%2, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* float(b.z) of a const vec4 b: GLSL evaluates the constructor, a scalar constant (ast_function.cpp:2442-2453) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying float d; const vec4 b = vec4(-1.75, 0.25, 2.0, -1.0).abgr; void main() { float j = float(b.z); gl_FragColor = vec4(j, d, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t j
    decl_var  INTERP_MODE_NONE none float assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    decl_var  INTERP_MODE_NONE none vec4 assignment_tmp#1
    decl_var  INTERP_MODE_NONE none vec4 const_temp#2
    decl_var  INTERP_MODE_NONE none mediump f16vec4 b
    block b0:   // preds:
    32     %0 = deref_var &j (function_temp mediump float16_t)
    16     %1 = load_const (0x3400 = 0.250000)
                @store_deref (%0, %1 (0.250000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp vec2)
    32x2   %3 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%2, %3 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp float)
    32     %5 = load_const (0x3e800000 = 0.250000)
                @store_deref (%4, %5 (0.250000)) (wrmask=x, access=none)
    32     %6 = deref_var &b (function_temp mediump f16vec4)
    16x4   %7 = load_const (0xbc00, 0x4000, 0x3400, 0xbf00) = (-1.000000, 2.000000, 0.250000, -1.750000)
                @store_deref (%6, %7 (-1.000000, 2.000000, 0.250000, -1.750000)) (wrmask=xyzw, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp vec4)
    32x4   %9 = load_const (0xbf800000, 0x40000000, 0x3e800000, 0xbfe00000) = (-1.000000, 2.000000, 0.250000, -1.750000)
                @store_deref (%8, %9 (-1.000000, 2.000000, 0.250000, -1.750000)) (wrmask=xyzw, access=none)
    32    %10 = deref_var &assignment_tmp#1 (function_temp vec4)
    32    %11 = deref_var &const_temp#2 (function_temp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=xyzw, access=none)
    32    %13 = deref_var &b (function_temp mediump f16vec4)
    32    %14 = deref_var &assignment_tmp#1 (function_temp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    16x4  %16 = f2fmp %15
                @store_deref (%13, %16) (wrmask=xyzw, access=none)
    32    %17 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %18 = deref_var &const_temp (function_temp vec2)
    32x2  %19 = @load_deref (%18) (access=none)
    16x2  %20 = f2fmp %19
    16x4  %21 = mov %20.xxxy
                @store_deref (%17, %21) (wrmask=zw, access=none)
    32    %22 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %23 = deref_var &const_temp#0 (function_temp float)
    32    %24 = @load_deref (%23) (access=none)
    16    %25 = f2fmp %24
    16x4  %26 = mov %25.xxxx
                @store_deref (%22, %26) (wrmask=x, access=none)
    32    %27 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %28 = deref_var &d (shader_in mediump float)
    32    %29 = @load_deref (%28) (access=none)
    16    %30 = f2fmp %29
    16x4  %31 = mov %30.xxxx
                @store_deref (%27, %31) (wrmask=y, access=none)
    32    %32 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %33 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %34 = @load_deref (%33) (access=none)
    32x4  %35 = f2f32 %34
                @store_deref (%32, %35) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* the last lane of a constructor whose earlier lanes wait for it: its own argument made at its store, after them */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 f; varying float b; void main() { gl_FragColor = vec4(f.b, 1.0, 2.0, vec3(1.0, b, 3.0).b); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec3 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor#0
    decl_var  INTERP_MODE_NONE none vec2 const_temp#1
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x3f800000, 0x40400000) = (1.000000, 3.000000)
                @store_deref (%0, %1 (1.000000, 3.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp vec2)
    32x2   %3 = load_const (0x3f800000, 0x40000000) = (1.000000, 2.000000)
                @store_deref (%2, %3 (1.000000, 2.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &vec_ctor (function_temp mediump f16vec3)
    32     %5 = deref_var &const_temp (function_temp vec2)
    32x2   %6 = @load_deref (%5) (access=none)
    16x2   %7 = f2fmp %6
    16x3   %8 = mov %7.xxy
                @store_deref (%4, %8) (wrmask=xz, access=none)
    32     %9 = deref_var &vec_ctor (function_temp mediump f16vec3)
    32    %10 = deref_var &b (shader_in mediump float)
    32    %11 = @load_deref (%10) (access=none)
    16    %12 = f2fmp %11
    16x3  %13 = mov %12.xxx
                @store_deref (%9, %13) (wrmask=y, access=none)
    32    %14 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32    %15 = deref_var &const_temp#1 (function_temp vec2)
    32x2  %16 = @load_deref (%15) (access=none)
    16x2  %17 = f2fmp %16
    16x4  %18 = mov %17.xxyx
                @store_deref (%14, %18) (wrmask=yz, access=none)
    32    %19 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32    %20 = deref_var &f (shader_in mediump vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    16x4  %22 = f2fmp %21
    16    %23 = mov %22.z
    16x4  %24 = mov %23.xxxx
                @store_deref (%19, %24) (wrmask=x, access=none)
    32    %25 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32    %26 = deref_var &vec_ctor (function_temp mediump f16vec3)
    16x3  %27 = @load_deref (%26) (access=none)
    16    %28 = mov %27.z
    16x4  %29 = mov %28.xxxx
                @store_deref (%25, %29) (wrmask=w, access=none)
    32    %30 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %31 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    16x4  %32 = @load_deref (%31) (access=none)
    32x4  %33 = f2f32 %32
                @store_deref (%30, %33) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a local read only in the branch an if of a constant condition does not take: do_if_simplification removes the branch before dead code, which then removes the local's assignments */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; const bool j = true; varying vec4 v; void main() { vec4 a = v * 2.0; if (j) { a = v * 3.0; gl_FragColor = vec4(1.0); } else gl_FragColor = a - v; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none vec4 const_temp#0
    decl_var  INTERP_MODE_NONE none bool assignment_tmp#1
    decl_var  INTERP_MODE_NONE none bool const_temp#2
    decl_var  INTERP_MODE_NONE none bool j
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x4000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp vec4)
    32x4   %3 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%2, %3 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &j (function_temp bool)
    1      %5 = load_const (true)
                @store_deref (%4, %5 (true)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp bool)
    1      %7 = load_const (true)
                @store_deref (%6, %7 (true)) (wrmask=x, access=none)
    32     %8 = deref_var &assignment_tmp#1 (function_temp bool)
    32     %9 = deref_var &const_temp#2 (function_temp bool)
    1     %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=x, access=none)
    32    %11 = deref_var &j (function_temp bool)
    32    %12 = deref_var &assignment_tmp#1 (function_temp bool)
    1     %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=x, access=none)
    32    %14 = deref_var &assignment_tmp (function_temp mediump f16vec4)
    32    %15 = deref_var &v (shader_in mediump vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    16x4  %17 = f2fmp %16
    32    %18 = deref_var &const_temp (function_temp float16_t)
    16    %19 = @load_deref (%18) (access=none)
    16x4  %20 = fmul %17, %19.xxxx
                @store_deref (%14, %20) (wrmask=xyzw, access=none)
    32    %21 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %22 = deref_var &const_temp#0 (function_temp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
                @store_deref (%21, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* an assignment dead code removes whose right-hand side reads a mediump constructor at 32 bits: the lowerp statement of that read stays */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform highp vec4 u; varying float b; varying vec4 m; void main() { gl_FragColor = m; vec4 h = m; h = u - vec4(1.0, b, b, 2.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x3f800000, 0x40000000) = (1.000000, 2.000000)
                @store_deref (%0, %1 (1.000000, 2.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &m (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &assignment_tmp (function_temp mediump f16vec4)
    32     %6 = deref_var &m (shader_in mediump vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    16x4   %8 = f2fmp %7
                @store_deref (%5, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %10 = deref_var &const_temp (function_temp vec2)
    32x2  %11 = @load_deref (%10) (access=none)
    16x2  %12 = f2fmp %11
    16x4  %13 = mov %12.xxxy
                @store_deref (%9, %13) (wrmask=xw, access=none)
    32    %14 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %15 = deref_var &b (shader_in mediump float)
    32    %16 = @load_deref (%15) (access=none)
    16    %17 = f2fmp %16
    16x4  %18 = mov %17.xxxx
                @store_deref (%14, %18) (wrmask=y, access=none)
    32    %19 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %20 = deref_var &b (shader_in mediump float)
    32    %21 = @load_deref (%20) (access=none)
    16    %22 = f2fmp %21
    16x4  %23 = mov %22.xxxx
                @store_deref (%19, %23) (wrmask=z, access=none)
    32    %24 = deref_var &lowerp (function_temp vec4)
    32    %25 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %26 = @load_deref (%25) (access=none)
    32x4  %27 = f2f32 %26
                @store_deref (%24, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* vec4(var) of a mediump scalar varying: the constructor's ir_swizzle is lowered, f2fmp under it */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump float var; uniform bool u_false; void main() { if (u_false) gl_FragColor = vec4(var); else gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%0, %1 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &u_false (uniform bool)
    1      %3 = @load_deref (%2) (access=none)
                // succs: b1 b2
    if %3 {
        block b1:   // preds: b0
        32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
        32     %5 = deref_var &var (shader_in mediump float)
        32     %6 = @load_deref (%5) (access=none)
        16     %7 = f2fmp %6
        16x4   %8 = mov %7.xxxx
        32x4   %9 = f2f32 %8
                    @store_deref (%4, %9) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %10 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %11 = deref_var &const_temp (function_temp vec4)
        32x4  %12 = @load_deref (%11) (access=none)
                    @store_deref (%10, %12) (wrmask=xyzw, access=none)
                    // succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
",
    },
    /* if (c) if (false) discard;: the inner if is its else, empty; the outer has two empty branches and goes with its condition (opt_if_simplification.cpp:75-80) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump vec4 v_color; uniform mediump int ui_two; void main (void) { gl_FragColor = v_color; for (int i = 0; i < ui_two; i++) { if (i > 0) if (false) discard; } }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none int assignment_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp int)
    32     %5 = load_const (0x00000001)
                @store_deref (%4, %5 (0x1)) (wrmask=x, access=none)
    32     %6 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %7 = deref_var &v_color (shader_in mediump vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &i (function_temp mediump int)
    32    %10 = deref_var &const_temp (function_temp int)
    32    %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %12 = deref_var &i (function_temp mediump int)
        32    %13 = @load_deref (%12) (access=none)
        32    %14 = deref_var &ui_two (uniform mediump int)
        32    %15 = @load_deref (%14) (access=none)
        1     %16 = ilt %13, %15
        1     %17 = inot %16
                    // succs: b2 b3
        if %17 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %18 = deref_var &i (function_temp mediump int)
        32    %19 = deref_var &i (function_temp mediump int)
        32    %20 = @load_deref (%19) (access=none)
        32    %21 = deref_var &const_temp#0 (function_temp int)
        32    %22 = @load_deref (%21) (access=none)
        32    %23 = iadd %20, %22
                    @store_deref (%18, %23) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
",
    },
    /* vector and matrix globals initialized by constants: one sequence of constant initializers and global instructions, in declaration order */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform float u; float g1 = 1.5; mat2 m = mat2(0.6, 0.7, -1.0, 0.4); float g2 = 2.5; void main() { highp mat2 r = m * u; gl_Position = vec4(r[0] * g1, r[1] * g2); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 r
    decl_var  INTERP_MODE_NONE none highp mat2 assignment_tmp
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none int const_temp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none float assignment_tmp#5
    decl_var  INTERP_MODE_NONE none mat2 assignment_tmp#6
    decl_var  INTERP_MODE_NONE none float assignment_tmp#7
    decl_var  INTERP_MODE_NONE none float const_temp#8
    decl_var  INTERP_MODE_NONE none mat2 const_temp#9
    decl_var  INTERP_MODE_NONE none float const_temp#10
    decl_var  INTERP_MODE_NONE none highp float g1
    decl_var  INTERP_MODE_NONE none highp mat2 m
    decl_var  INTERP_MODE_NONE none highp float g2
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#0 (function_temp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#1 (function_temp int)
    32      %5 = load_const (0x00000001)
                 @store_deref (%4, %5 (0x1)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#2 (function_temp int)
    32      %7 = load_const (0x00000001)
                 @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#3 (function_temp int)
    32      %9 = load_const (0x00000000)
                 @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#4 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &g1 (function_temp highp float)
    32     %13 = load_const (0x3fc00000 = 1.500000)
                 @store_deref (%12, %13 (1.500000)) (wrmask=x, access=none)
    32     %14 = deref_var &m (function_temp highp mat2)
    32     %15 = load_const (0x00000000 = 0.000000)
    32     %16 = deref_array &(*%14)[0] (function_temp highp vec2)  // &m[0]
    32x2   %17 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%16, %17 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %18 = load_const (0x00000001 = 0.000000)
    32     %19 = deref_array &(*%14)[1] (function_temp highp vec2)  // &m[1]
    32x2   %20 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%19, %20 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %21 = deref_var &g2 (function_temp highp float)
    32     %22 = load_const (0x40200000 = 2.500000)
                 @store_deref (%21, %22 (2.500000)) (wrmask=x, access=none)
    32     %23 = deref_var &const_temp#8 (function_temp float)
    32     %24 = load_const (0x3fc00000 = 1.500000)
                 @store_deref (%23, %24 (1.500000)) (wrmask=x, access=none)
    32     %25 = deref_var &const_temp#9 (function_temp mat2)
    32     %26 = load_const (0x00000000 = 0.000000)
    32     %27 = deref_array &(*%25)[0] (function_temp vec2)  // &const_temp#9[0]
    32x2   %28 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%27, %28 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %29 = load_const (0x00000001 = 0.000000)
    32     %30 = deref_array &(*%25)[1] (function_temp vec2)  // &const_temp#9[1]
    32x2   %31 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%30, %31 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %32 = deref_var &const_temp#10 (function_temp float)
    32     %33 = load_const (0x40200000 = 2.500000)
                 @store_deref (%32, %33 (2.500000)) (wrmask=x, access=none)
    32     %34 = deref_var &assignment_tmp#7 (function_temp float)
    32     %35 = deref_var &const_temp#8 (function_temp float)
    32     %36 = @load_deref (%35) (access=none)
                 @store_deref (%34, %36) (wrmask=x, access=none)
    32     %37 = deref_var &g1 (function_temp highp float)
    32     %38 = deref_var &assignment_tmp#7 (function_temp float)
    32     %39 = @load_deref (%38) (access=none)
                 @store_deref (%37, %39) (wrmask=x, access=none)
    32     %40 = deref_var &assignment_tmp#6 (function_temp mat2)
    32     %41 = deref_var &const_temp#9 (function_temp mat2)
    32     %42 = load_const (0x00000000 = 0.000000)
    32     %43 = deref_array &(*%41)[0] (function_temp vec2)  // &const_temp#9[0]
    32     %44 = load_const (0x00000000 = 0.000000)
    32     %45 = deref_array &(*%40)[0] (function_temp vec2)  // &assignment_tmp#6[0]
    32x2   %46 = @load_deref (%43) (access=none)
                 @store_deref (%45, %46) (wrmask=xy, access=none)
    32     %47 = load_const (0x00000001 = 0.000000)
    32     %48 = deref_array &(*%41)[1] (function_temp vec2)  // &const_temp#9[1]
    32     %49 = load_const (0x00000001 = 0.000000)
    32     %50 = deref_array &(*%40)[1] (function_temp vec2)  // &assignment_tmp#6[1]
    32x2   %51 = @load_deref (%48) (access=none)
                 @store_deref (%50, %51) (wrmask=xy, access=none)
    32     %52 = deref_var &m (function_temp highp mat2)
    32     %53 = deref_var &assignment_tmp#6 (function_temp mat2)
    32     %54 = load_const (0x00000000 = 0.000000)
    32     %55 = deref_array &(*%53)[0] (function_temp vec2)  // &assignment_tmp#6[0]
    32     %56 = load_const (0x00000000 = 0.000000)
    32     %57 = deref_array &(*%52)[0] (function_temp highp vec2)  // &m[0]
    32x2   %58 = @load_deref (%55) (access=none)
                 @store_deref (%57, %58) (wrmask=xy, access=none)
    32     %59 = load_const (0x00000001 = 0.000000)
    32     %60 = deref_array &(*%53)[1] (function_temp vec2)  // &assignment_tmp#6[1]
    32     %61 = load_const (0x00000001 = 0.000000)
    32     %62 = deref_array &(*%52)[1] (function_temp highp vec2)  // &m[1]
    32x2   %63 = @load_deref (%60) (access=none)
                 @store_deref (%62, %63) (wrmask=xy, access=none)
    32     %64 = deref_var &assignment_tmp#5 (function_temp float)
    32     %65 = deref_var &const_temp#10 (function_temp float)
    32     %66 = @load_deref (%65) (access=none)
                 @store_deref (%64, %66) (wrmask=x, access=none)
    32     %67 = deref_var &g2 (function_temp highp float)
    32     %68 = deref_var &assignment_tmp#5 (function_temp float)
    32     %69 = @load_deref (%68) (access=none)
                 @store_deref (%67, %69) (wrmask=x, access=none)
    32     %70 = deref_var &const_temp (function_temp int)
    32     %71 = @load_deref (%70) (access=none)
    32     %72 = deref_var &flattening_tmp (function_temp mat2)
    32     %73 = deref_array &(*%72)[%71] (function_temp vec2)  // &flattening_tmp[%71]
    32     %74 = deref_var &const_temp#0 (function_temp int)
    32     %75 = @load_deref (%74) (access=none)
    32     %76 = deref_var &m (function_temp highp mat2)
    32     %77 = deref_array &(*%76)[%75] (function_temp highp vec2)  // &m[%75]
    32x2   %78 = @load_deref (%77) (access=none)
    32     %79 = deref_var &u (uniform highp float)
    32     %80 = @load_deref (%79) (access=none)
    32x2   %81 = fmul %78, %80.xx
                 @store_deref (%73, %81) (wrmask=xy, access=none)
    32     %82 = deref_var &const_temp#1 (function_temp int)
    32     %83 = @load_deref (%82) (access=none)
    32     %84 = deref_var &flattening_tmp (function_temp mat2)
    32     %85 = deref_array &(*%84)[%83] (function_temp vec2)  // &flattening_tmp[%83]
    32     %86 = deref_var &const_temp#2 (function_temp int)
    32     %87 = @load_deref (%86) (access=none)
    32     %88 = deref_var &m (function_temp highp mat2)
    32     %89 = deref_array &(*%88)[%87] (function_temp highp vec2)  // &m[%87]
    32x2   %90 = @load_deref (%89) (access=none)
    32     %91 = deref_var &u (uniform highp float)
    32     %92 = @load_deref (%91) (access=none)
    32x2   %93 = fmul %90, %92.xx
                 @store_deref (%85, %93) (wrmask=xy, access=none)
    32     %94 = deref_var &r (function_temp highp mat2)
    32     %95 = deref_var &flattening_tmp (function_temp mat2)
    32     %96 = load_const (0x00000000 = 0.000000)
    32     %97 = deref_array &(*%95)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %98 = load_const (0x00000000 = 0.000000)
    32     %99 = deref_array &(*%94)[0] (function_temp highp vec2)  // &r[0]
    32x2  %100 = @load_deref (%97) (access=none)
                 @store_deref (%99, %100) (wrmask=xy, access=none)
    32    %101 = load_const (0x00000001 = 0.000000)
    32    %102 = deref_array &(*%95)[1] (function_temp vec2)  // &flattening_tmp[1]
    32    %103 = load_const (0x00000001 = 0.000000)
    32    %104 = deref_array &(*%94)[1] (function_temp highp vec2)  // &r[1]
    32x2  %105 = @load_deref (%102) (access=none)
                 @store_deref (%104, %105) (wrmask=xy, access=none)
    32    %106 = deref_var &vec_ctor (function_temp highp vec4)
    32    %107 = deref_var &const_temp#3 (function_temp int)
    32    %108 = @load_deref (%107) (access=none)
    32    %109 = deref_var &r (function_temp highp mat2)
    32    %110 = deref_array &(*%109)[%108] (function_temp highp vec2)  // &r[%108]
    32x2  %111 = @load_deref (%110) (access=none)
    32    %112 = deref_var &g1 (function_temp highp float)
    32    %113 = @load_deref (%112) (access=none)
    32x2  %114 = fmul %111, %113.xx
    32x4  %115 = mov %114.xyxx
                 @store_deref (%106, %115) (wrmask=xy, access=none)
    32    %116 = deref_var &vec_ctor (function_temp highp vec4)
    32    %117 = deref_var &const_temp#4 (function_temp int)
    32    %118 = @load_deref (%117) (access=none)
    32    %119 = deref_var &r (function_temp highp mat2)
    32    %120 = deref_array &(*%119)[%118] (function_temp highp vec2)  // &r[%118]
    32x2  %121 = @load_deref (%120) (access=none)
    32    %122 = deref_var &g2 (function_temp highp float)
    32    %123 = @load_deref (%122) (access=none)
    32x2  %124 = fmul %121, %123.xx
    32x4  %125 = mov %124.xxxy
                 @store_deref (%116, %125) (wrmask=zw, access=none)
    32    %126 = deref_var &gl_Position (shader_out highp vec4)
    32    %127 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %128 = @load_deref (%127) (access=none)
                 @store_deref (%126, %128) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
",
    },
];

/// The translation of each case gives Mesa's NIR, after the normalisation.
#[test]
fn statement_forms_on_the_line_are_mesa_s_nir() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// The shapes met on the line that are not built are refused by name.
#[test]
fn shapes_met_on_the_line_are_refused_by_name() {
    let cases: &[(u32, &str, &str)] = &[
        (
            SHC_STAGE_FRAGMENT,
            "precision mediump float; varying float l; void main() { vec2 k = vec4(2, true, 29, true).abr.pt; k = k * \
             l; gl_FragColor = vec4(k, k); }",
            "a swizzle of a swizzle",
        ),
        (
            SHC_STAGE_FRAGMENT,
            "precision mediump float; uniform int l; const int k = 1; void main() { int j = l * int(1) * k; \
             gl_FragColor = vec4(float(j)); }",
            "a constant expression that is no literal in a sum or product with a constant",
        ),
        (
            SHC_STAGE_FRAGMENT,
            "precision mediump float; uniform float u_zero; bool correct = true; float wrong() { correct = false; \
             return 0.0; } void main() { float a = u_zero - 0.5; float green = a > 0.0 ? 1.0 : wrong(); \
             gl_FragColor = vec4(0.0, correct ? green : 0.0, 0.0, 1.0); }",
            "a call of a mediump result inside a branch",
        ),
        (
            SHC_STAGE_FRAGMENT,
            "precision mediump float; varying vec4 v; bool near(vec4 a, vec4 b) { return all(lessThan(abs(a - b), \
             vec4(0.004))); } void main() { gl_FragColor = vec4(1.0); if (!near(v, vec4(0.5))) gl_FragColor = \
             vec4(0.0); }",
            "a built-in's call a function returns bare",
        ),
    ];
    for &(stage, src, want) in cases {
        match nir_text(stage, src, Some(&hand_partner(stage, src))) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}
