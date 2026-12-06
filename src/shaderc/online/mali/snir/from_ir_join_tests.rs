// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Shapes that met when control flow (from_ir/cf.rs), 16-bit compares
//! (from_ir/precision.rs) and the aggregates (from_ir/aggregates.rs) came
//! together, against Mesa's own NIR: a mediump `?:`, increments of
//! mediump values, an initializer's `assignment_tmp`, a mediump input
//! read through a swizzle, GLSL's `reassociate_constant` through a
//! grafted local (from_ir/reassoc.rs), a fragment shader's int local; and
//! the shapes refused by name.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage, drawn on the drm-shim with `NIR_DEBUG=print_vs` or `print_fs`
//! (tools/mali/drm_shim_ref.sh): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, with the other stage from_ir_tests.rs's
//! `hand_partner`. The texts are compared after from_ir_tests.rs's
//! normalisation.

extern crate std;

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const CASES: &[Case] = &[
    /* a ?: of two mediump locals: conditional_tmp is mediump (find_lowerable_rvalues, lower_precision.cpp:585-608) and so 16-bit (lower_variables_visitor, :1018-1060) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float a = v.x; float b = v.y; float r = v.z > 0.5 ? a : b; gl_FragColor = vec4(r); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t r
    decl_var  INTERP_MODE_NONE none mediump float16_t b
    decl_var  INTERP_MODE_NONE none mediump float16_t a
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#0
    decl_var  INTERP_MODE_NONE none mediump float16_t conditional_tmp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3800 = 0.500000)
                @store_deref (%0, %1 (0.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &a (function_temp mediump float16_t)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    16     %6 = mov %5.x
                @store_deref (%2, %6) (wrmask=x, access=none)
    32     %7 = deref_var &b (function_temp mediump float16_t)
    32     %8 = deref_var &v (shader_in mediump vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    16x4  %10 = f2fmp %9
    16    %11 = mov %10.y
                @store_deref (%7, %11) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp (function_temp float16_t)
    16    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &v (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    16x4  %16 = f2fmp %15
    16    %17 = mov %16.z
    1     %18 = flt %13, %17 // preserve:inf
                // succs: b1 b2
    if %18 {
        block b1:   // preds: b0
        32    %19 = deref_var &conditional_tmp (function_temp mediump float16_t)
        32    %20 = deref_var &a (function_temp mediump float16_t)
        16    %21 = @load_deref (%20) (access=none)
                    @store_deref (%19, %21) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %22 = deref_var &conditional_tmp (function_temp mediump float16_t)
        32    %23 = deref_var &b (function_temp mediump float16_t)
        16    %24 = @load_deref (%23) (access=none)
                    @store_deref (%22, %24) (wrmask=x, access=none)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %25 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %26 = deref_var &conditional_tmp (function_temp mediump float16_t)
    16    %27 = @load_deref (%26) (access=none)
    16x4  %28 = mov %27.xxxx
    32x4  %29 = f2f32 %28
                @store_deref (%25, %29) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* a fragment shader's int local has the default word in force, mediump (ast_to_hir.cpp:2764-2800), at 32 bits */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform vec4 u; void main() { float acc = u.y; for (int i = 0; i < 2; i++) { acc = acc + u.x; } gl_FragColor = vec4(acc); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none mediump float16_t acc
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &acc (function_temp mediump float16_t)
    32     %9 = deref_var &u (uniform mediump f16vec4)
    16x4  %10 = @load_deref (%9) (access=none)
    16    %11 = mov %10.y
                @store_deref (%8, %11) (wrmask=x, access=none)
    32    %12 = deref_var &i (function_temp mediump int)
    32    %13 = deref_var &const_temp (function_temp int)
    32    %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %15 = deref_var &i (function_temp mediump int)
        32    %16 = @load_deref (%15) (access=none)
        32    %17 = deref_var &const_temp#1 (function_temp int)
        32    %18 = @load_deref (%17) (access=none)
        1     %19 = ilt %16, %18
        1     %20 = inot %19
                    // succs: b2 b3
        if %20 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %21 = deref_var &acc (function_temp mediump float16_t)
        32    %22 = deref_var &acc (function_temp mediump float16_t)
        16    %23 = @load_deref (%22) (access=none)
        32    %24 = deref_var &u (uniform mediump f16vec4)
        16x4  %25 = @load_deref (%24) (access=none)
        16    %26 = mov %25.x
        16    %27 = fadd %23, %26
                    @store_deref (%21, %27) (wrmask=x, access=none)
        32    %28 = deref_var &i (function_temp mediump int)
        32    %29 = deref_var &i (function_temp mediump int)
        32    %30 = @load_deref (%29) (access=none)
        32    %31 = deref_var &const_temp#2 (function_temp int)
        32    %32 = @load_deref (%31) (access=none)
        32    %33 = iadd %30, %32
                    @store_deref (%28, %33) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %34 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %35 = deref_var &acc (function_temp mediump float16_t)
    16    %36 = @load_deref (%35) (access=none)
    16x4  %37 = mov %36.xxxx
    32x4  %38 = f2f32 %37
                @store_deref (%34, %38) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
",
    },
    /* `(x * 2.0) * 0.5` through a grafted local: reassociate_constant makes it `(0.5 * 2.0) * x` (opt_algebraic.cpp:175-216), not folded before glsl_to_nir */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; void main() { float t = a.x * 2.0; gl_Position = vec4(t * 0.5); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float t
    decl_var  INTERP_MODE_NONE none highp float assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f000000 = 0.500000)
                @store_deref (%0, %1 (0.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_Position (shader_out highp vec4)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &const_temp#0 (function_temp float)
    32     %8 = @load_deref (%7) (access=none)
    32     %9 = fmul %6, %8
    32    %10 = deref_var &a (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.x
    32    %13 = fmul %9, %12
    32x4  %14 = mov %13.xxxx
                @store_deref (%4, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* the same at 16 bits in a loop's body; the loop's int counter has the fragment shader's default word, mediump */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform vec4 u; void main() { float acc = u.y; for (int i = 0; i < 2; i++) { float t = acc * 2.0; acc = t * 0.5; } gl_FragColor = vec4(acc); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none mediump float16_t acc
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none mediump float16_t t
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#2
    decl_var  INTERP_MODE_NONE none float16_t const_temp#3
    decl_var  INTERP_MODE_NONE none float16_t const_temp#4
    decl_var  INTERP_MODE_NONE none int const_temp#5
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#3 (function_temp float16_t)
    16     %7 = load_const (0x3800 = 0.500000)
                @store_deref (%6, %7 (0.500000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp float16_t)
    16     %9 = load_const (0x4000 = 2.000000)
                @store_deref (%8, %9 (2.000000)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#5 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &acc (function_temp mediump float16_t)
    32    %13 = deref_var &u (uniform mediump f16vec4)
    16x4  %14 = @load_deref (%13) (access=none)
    16    %15 = mov %14.y
                @store_deref (%12, %15) (wrmask=x, access=none)
    32    %16 = deref_var &i (function_temp mediump int)
    32    %17 = deref_var &const_temp (function_temp int)
    32    %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %19 = deref_var &i (function_temp mediump int)
        32    %20 = @load_deref (%19) (access=none)
        32    %21 = deref_var &const_temp#1 (function_temp int)
        32    %22 = @load_deref (%21) (access=none)
        1     %23 = ilt %20, %22
        1     %24 = inot %23
                    // succs: b2 b3
        if %24 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %25 = deref_var &acc (function_temp mediump float16_t)
        32    %26 = deref_var &const_temp#3 (function_temp float16_t)
        16    %27 = @load_deref (%26) (access=none)
        32    %28 = deref_var &const_temp#4 (function_temp float16_t)
        16    %29 = @load_deref (%28) (access=none)
        16    %30 = fmul %27, %29
        32    %31 = deref_var &acc (function_temp mediump float16_t)
        16    %32 = @load_deref (%31) (access=none)
        16    %33 = fmul %30, %32
                    @store_deref (%25, %33) (wrmask=x, access=none)
        32    %34 = deref_var &i (function_temp mediump int)
        32    %35 = deref_var &i (function_temp mediump int)
        32    %36 = @load_deref (%35) (access=none)
        32    %37 = deref_var &const_temp#5 (function_temp int)
        32    %38 = @load_deref (%37) (access=none)
        32    %39 = iadd %36, %38
                    @store_deref (%34, %39) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %40 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %41 = deref_var &acc (function_temp mediump float16_t)
    16    %42 = @load_deref (%41) (access=none)
    16x4  %43 = mov %42.xxxx
    32x4  %44 = f2f32 %43
                @store_deref (%40, %44) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
",
    },
    /* a mediump `k++`: the add is lowered and its one is the fp16 1.0 (lower_precision.cpp:156-169, :743-747) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float k = v.x; k++; gl_FragColor = vec4(k); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t k
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3c00 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &k (function_temp mediump float16_t)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    16     %6 = mov %5.x
                @store_deref (%2, %6) (wrmask=x, access=none)
    32     %7 = deref_var &k (function_temp mediump float16_t)
    32     %8 = deref_var &k (function_temp mediump float16_t)
    16     %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &const_temp (function_temp float16_t)
    16    %11 = @load_deref (%10) (access=none)
    16    %12 = fadd %9, %11
                @store_deref (%7, %12) (wrmask=x, access=none)
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %14 = deref_var &k (function_temp mediump float16_t)
    16    %15 = @load_deref (%14) (access=none)
    16x4  %16 = mov %15.xxxx
    32x4  %17 = f2f32 %16
                @store_deref (%13, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a mediump vector's `k--`: `fsub` of the scalar fp16 one */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { vec2 k = v.xy; k--; gl_FragColor = vec4(k, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec2 k
    decl_var  INTERP_MODE_NONE none mediump f16vec2 assignment_tmp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp#0
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3c00 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp vec2)
    32x2   %3 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%2, %3 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &k (function_temp mediump f16vec2)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    16x2   %8 = mov %7.xy
                @store_deref (%4, %8) (wrmask=xy, access=none)
    32     %9 = deref_var &k (function_temp mediump f16vec2)
    32    %10 = deref_var &k (function_temp mediump f16vec2)
    16x2  %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &const_temp (function_temp float16_t)
    16    %13 = @load_deref (%12) (access=none)
    16x2  %14 = fsub %11, %13.xx
                @store_deref (%9, %14) (wrmask=xy, access=none)
    32    %15 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %16 = deref_var &const_temp#0 (function_temp vec2)
    32x2  %17 = @load_deref (%16) (access=none)
    16x2  %18 = f2fmp %17
    16x4  %19 = mov %18.xxxy
                @store_deref (%15, %19) (wrmask=zw, access=none)
    32    %20 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %21 = deref_var &k (function_temp mediump f16vec2)
    16x2  %22 = @load_deref (%21) (access=none)
    16x4  %23 = mov %22.xyxx
                @store_deref (%20, %23) (wrmask=xy, access=none)
    32    %24 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %25 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %26 = @load_deref (%25) (access=none)
    32x4  %27 = f2f32 %26
                @store_deref (%24, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a mediump float loop counter's `f++` */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float s = 0.0; for (float f = 0.0; f < 3.0; f++) { s += v.x; } gl_FragColor = vec4(s); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t f
    decl_var  INTERP_MODE_NONE none mediump float16_t s
    decl_var  INTERP_MODE_NONE none float assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float assignment_tmp#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none float16_t const_temp#2
    decl_var  INTERP_MODE_NONE none float16_t const_temp#3
    block b0:   // preds:
    32     %0 = deref_var &f (function_temp mediump float16_t)
    16     %1 = load_const (0x0000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &s (function_temp mediump float16_t)
    16     %3 = load_const (0x0000 = 0.000000)
                @store_deref (%2, %3 (0.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp (function_temp float)
    32     %5 = load_const (0x00000000 = 0.000000)
                @store_deref (%4, %5 (0.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp float)
    32     %7 = load_const (0x00000000 = 0.000000)
                @store_deref (%6, %7 (0.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float16_t)
    16     %9 = load_const (0x4200 = 3.000000)
                @store_deref (%8, %9 (3.000000)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#3 (function_temp float16_t)
    16    %11 = load_const (0x3c00 = 1.000000)
                @store_deref (%10, %11 (1.000000)) (wrmask=x, access=none)
    32    %12 = deref_var &s (function_temp mediump float16_t)
    32    %13 = deref_var &const_temp (function_temp float)
    32    %14 = @load_deref (%13) (access=none)
    16    %15 = f2fmp %14
                @store_deref (%12, %15) (wrmask=x, access=none)
    32    %16 = deref_var &f (function_temp mediump float16_t)
    32    %17 = deref_var &const_temp#1 (function_temp float)
    32    %18 = @load_deref (%17) (access=none)
    16    %19 = f2fmp %18
                @store_deref (%16, %19) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %20 = deref_var &f (function_temp mediump float16_t)
        16    %21 = @load_deref (%20) (access=none)
        32    %22 = deref_var &const_temp#2 (function_temp float16_t)
        16    %23 = @load_deref (%22) (access=none)
        1     %24 = flt %21, %23 // preserve:inf
        1     %25 = inot %24
                    // succs: b2 b3
        if %25 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %26 = deref_var &s (function_temp mediump float16_t)
        32    %27 = deref_var &s (function_temp mediump float16_t)
        16    %28 = @load_deref (%27) (access=none)
        32    %29 = deref_var &v (shader_in mediump vec4)
        32x4  %30 = @load_deref (%29) (access=none)
        16x4  %31 = f2fmp %30
        16    %32 = mov %31.x
        16    %33 = fadd %28, %32
                    @store_deref (%26, %33) (wrmask=x, access=none)
        32    %34 = deref_var &f (function_temp mediump float16_t)
        32    %35 = deref_var &f (function_temp mediump float16_t)
        16    %36 = @load_deref (%35) (access=none)
        32    %37 = deref_var &const_temp#3 (function_temp float16_t)
        16    %38 = @load_deref (%37) (access=none)
        16    %39 = fadd %36, %38
                    @store_deref (%34, %39) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %40 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %41 = deref_var &s (function_temp mediump float16_t)
    16    %42 = @load_deref (%41) (access=none)
    16x4  %43 = mov %42.xxxx
    32x4  %44 = f2f32 %43
                @store_deref (%40, %44) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
",
    },
    /* `++k` read as a value: assignment_tmp is mediump, as its right-hand side is lowerable (:585-608) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float k = v.x; float j = ++k; gl_FragColor = vec4(j, k, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t j
    decl_var  INTERP_MODE_NONE none mediump float16_t k
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#0
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#1
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp#2
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3c00 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#2 (function_temp vec2)
    32x2   %3 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%2, %3 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &k (function_temp mediump float16_t)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    16     %8 = mov %7.x
                @store_deref (%4, %8) (wrmask=x, access=none)
    32     %9 = deref_var &assignment_tmp#0 (function_temp mediump float16_t)
    32    %10 = deref_var &k (function_temp mediump float16_t)
    16    %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &const_temp (function_temp float16_t)
    16    %13 = @load_deref (%12) (access=none)
    16    %14 = fadd %11, %13
                @store_deref (%9, %14) (wrmask=x, access=none)
    32    %15 = deref_var &k (function_temp mediump float16_t)
    32    %16 = deref_var &assignment_tmp#0 (function_temp mediump float16_t)
    16    %17 = @load_deref (%16) (access=none)
                @store_deref (%15, %17) (wrmask=x, access=none)
    32    %18 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %19 = deref_var &const_temp#2 (function_temp vec2)
    32x2  %20 = @load_deref (%19) (access=none)
    16x2  %21 = f2fmp %20
    16x4  %22 = mov %21.xxxy
                @store_deref (%18, %22) (wrmask=zw, access=none)
    32    %23 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %24 = deref_var &assignment_tmp#0 (function_temp mediump float16_t)
    16    %25 = @load_deref (%24) (access=none)
    16x4  %26 = mov %25.xxxx
                @store_deref (%23, %26) (wrmask=x, access=none)
    32    %27 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %28 = deref_var &k (function_temp mediump float16_t)
    16    %29 = @load_deref (%28) (access=none)
    16x4  %30 = mov %29.xxxx
                @store_deref (%27, %30) (wrmask=y, access=none)
    32    %31 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %32 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %33 = @load_deref (%32) (access=none)
    32x4  %34 = f2f32 %33
                @store_deref (%31, %34) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* `k++` read as a value: _post_incdec_tmp is mediump, a read of a mediump variable */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float k = v.x; float j = k++; gl_FragColor = vec4(j, k, 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t j
    decl_var  INTERP_MODE_NONE none mediump float16_t k
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump float16_t _post_incdec_tmp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#0
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp#1
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3c00 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp vec2)
    32x2   %3 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%2, %3 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &k (function_temp mediump float16_t)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x4   %7 = f2fmp %6
    16     %8 = mov %7.x
                @store_deref (%4, %8) (wrmask=x, access=none)
    32     %9 = deref_var &_post_incdec_tmp (function_temp mediump float16_t)
    32    %10 = deref_var &k (function_temp mediump float16_t)
    16    %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=x, access=none)
    32    %12 = deref_var &k (function_temp mediump float16_t)
    32    %13 = deref_var &k (function_temp mediump float16_t)
    16    %14 = @load_deref (%13) (access=none)
    32    %15 = deref_var &const_temp (function_temp float16_t)
    16    %16 = @load_deref (%15) (access=none)
    16    %17 = fadd %14, %16
                @store_deref (%12, %17) (wrmask=x, access=none)
    32    %18 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %19 = deref_var &const_temp#1 (function_temp vec2)
    32x2  %20 = @load_deref (%19) (access=none)
    16x2  %21 = f2fmp %20
    16x4  %22 = mov %21.xxxy
                @store_deref (%18, %22) (wrmask=zw, access=none)
    32    %23 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %24 = deref_var &_post_incdec_tmp (function_temp mediump float16_t)
    16    %25 = @load_deref (%24) (access=none)
    16x4  %26 = mov %25.xxxx
                @store_deref (%23, %26) (wrmask=x, access=none)
    32    %27 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %28 = deref_var &k (function_temp mediump float16_t)
    16    %29 = @load_deref (%28) (access=none)
    16x4  %30 = mov %29.xxxx
                @store_deref (%27, %30) (wrmask=y, access=none)
    32    %31 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %32 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %33 = @load_deref (%32) (access=none)
    32x4  %34 = f2f32 %33
                @store_deref (%31, %34) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* `highp vec4 c = v;` of a mediump input: the initializer goes through a mediump assignment_tmp (ast_to_hir.cpp:1081-1096, lower_precision.cpp:585-608, :1018-1060), so `f2fmp` then `f2f32` */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { highp vec4 c = v; gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none mediump f16vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in mediump vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    16x4  %3 = f2fmp %2
    32x4  %4 = f2f32 %3
               @store_deref (%0, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* the same of a mediump attribute */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute mediump vec4 a; void main() { highp vec4 p = a; gl_Position = p; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 p
    decl_var  INTERP_MODE_NONE none mediump f16vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in mediump vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    16x4  %3 = f2fmp %2
    32x4  %4 = f2f32 %3
               @store_deref (%0, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* the same grafted into its one read */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying mediump vec4 v; void main() { vec4 c = v; gl_FragColor = c * 2.0; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none mediump f16vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    32x4   %6 = f2f32 %5
    32     %7 = deref_var &const_temp (function_temp float)
    32     %8 = @load_deref (%7) (access=none)
    32x4   %9 = fmul %6, %8.xxxx
                @store_deref (%2, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* an assignment statement has no assignment_tmp: no conversion */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { highp vec4 c; c = v; gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in mediump vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* `vec3(v)` of a mediump input to a mediump local: the constructor's swizzle is the lowered right-hand side, the read converted under it (lower_precision.cpp:723-735, :835-843) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { vec3 c = vec3(v); gl_FragColor = vec4(c, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec3 c
    decl_var  INTERP_MODE_NONE none mediump f16vec3 vec_ctor
    decl_var  INTERP_MODE_NONE none mediump f16vec3 assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor#0
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32     %3 = deref_var &const_temp (function_temp float)
    32     %4 = @load_deref (%3) (access=none)
    16     %5 = f2fmp %4
    16x4   %6 = mov %5.xxxx
                @store_deref (%2, %6) (wrmask=w, access=none)
    32     %7 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32     %8 = deref_var &v (shader_in mediump vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    16x4  %10 = f2fmp %9
    16x3  %11 = mov %10.xyz
    16x4  %12 = mov %11.xyzx
                @store_deref (%7, %12) (wrmask=xyz, access=none)
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %14 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    16x4  %15 = @load_deref (%14) (access=none)
    32x4  %16 = f2f32 %15
                @store_deref (%13, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* the same to a highp local */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { highp vec3 c = vec3(v); gl_FragColor = vec4(c, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec3 c
    decl_var  INTERP_MODE_NONE none mediump f16vec3 vec_ctor
    decl_var  INTERP_MODE_NONE none mediump f16vec3 assignment_tmp
    decl_var  INTERP_MODE_NONE none vec3 lowerp
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#0
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp float)
    32     %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxx
                @store_deref (%2, %5) (wrmask=w, access=none)
    32     %6 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32     %7 = deref_var &v (shader_in mediump vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    16x4   %9 = f2fmp %8
    16x3  %10 = mov %9.xyz
    32x3  %11 = f2f32 %10
    32x4  %12 = mov %11.xyzx
                @store_deref (%6, %12) (wrmask=xyz, access=none)
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %14 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
                @store_deref (%13, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a swizzled read of a mediump input stored to an output */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { gl_FragColor = v.zyxw; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in mediump vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    16x4  %3 = f2fmp %2
    16x4  %4 = mov %3.zyxw
    32x4  %5 = f2f32 %4
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
];

/// The translation of each case gives Mesa's NIR, after the normalisation.
#[test]
fn joined_shapes_are_mesa_s_nir() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// What the translation does not build of GLSL's `reassociate_constant`
/// is refused by name.
#[test]
fn reassociations_outside_the_rules_are_refused_by_name() {
    let cases: &[(u32, &str, &str)] = &[
        /* Mesa: `(0.5 * 2.0) * a` with a float product (update_type) */
        (
            SHC_STAGE_VERTEX,
            "attribute vec4 a; void main() { vec4 t = a * 2.0; gl_Position = t * 0.5; }",
            "into a vector operation that becomes a scalar",
        ),
        /* the same inside one tree (glsl.rs, MaliError::ArithConstant) */
        (
            SHC_STAGE_VERTEX,
            "attribute vec4 a; void main() { gl_Position = (a * 2.0) * 0.5; }",
            "a constant product in a shape",
        ),
        /* Mesa: `(0.5 * 2.0) * (a.x + u.x)`, the sum read after the constants */
        (
            SHC_STAGE_VERTEX,
            "attribute vec4 a; uniform vec4 u; void main() { float t = (a.x + u.x) * 2.0; gl_Position = vec4(t * 0.5); }",
            "past an operand that is no variable's read",
        ),
    ];
    for &(stage, src, why) in cases {
        let e = nir_text(stage, src, Some(&hand_partner(stage, src))).expect_err(src);
        let text = std::format!("{e:?}");
        assert!(text.contains(why), "{src}: {text}");
    }
}

/// A mediump matrix written by column is refused by name (aggregates.rs):
/// its column stores meet `vecN(v.yzwx)`, whose two swizzles GLSL keeps
/// and the IR merges.
#[test]
fn a_mediump_matrix_written_by_column_is_refused_by_name() {
    let src =
        "attribute vec4 a; void main() { mediump mat2 t; t[0] = a.xy; t[1] = a.zw; gl_Position = vec4(t[0], t[1]); }";
    let e = nir_text(SHC_STAGE_VERTEX, src, Some(&hand_partner(SHC_STAGE_VERTEX, src))).expect_err(src);
    let text = std::format!("{e:?}");
    assert!(text.contains("a mediump or lowp matrix written by column"), "{text}");
}
