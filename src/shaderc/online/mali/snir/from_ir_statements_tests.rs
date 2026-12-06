// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Statement forms GLSL's ast_to_hir rewrites before glsl_to_nir, in the
//! translation (from_ir/statements.rs).
//!
//! Each case's `mesa` text is Mesa 26.2.1's print of the stage, drawn on
//! the drm-shim with the case's `partner` as the program's other stage:
//! the last dump before the stage's first `nir_lower_vars_to_ssa`, the
//! `decl_var` lines left out (the normalisation drops them,
//! from_ir_tests.rs [`normalise`]).

extern crate std;

use super::from_ir_tests::{nir_text, normalise};
use super::PassError;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

struct Case {
    stage: u32,
    src: &'static str,
    partner: &'static str,
    mesa: &'static str,
}

const CASES: &[Case] = &[
    Case {
        /* A `const` global initialized from an operation of constants (pair `deqp_colourpair_rnd_vs_vecop_fs_uniform`): its folded value, 3.5, at the top and in the global instruction; the read in main is the variable's. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 p; const float h = (4.0 - 0.5); void main() { gl_Position = p * h; }",
        partner: "precision mediump float; void main() { gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &h (function_temp highp float)
    32     %1 = load_const (0x40600000 = 3.500000)
                @store_deref (%0, %1 (3.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp float)
    32     %3 = load_const (0x40600000 = 3.500000)
                @store_deref (%2, %3 (3.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &assignment_tmp (function_temp float)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=x, access=none)
    32     %7 = deref_var &h (function_temp highp float)
    32     %8 = deref_var &assignment_tmp (function_temp float)
    32     %9 = @load_deref (%8) (access=none)
                @store_deref (%7, %9) (wrmask=x, access=none)
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
    32    %11 = deref_var &p (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &h (function_temp highp float)
    32    %14 = @load_deref (%13) (access=none)
    32x4  %15 = fmul %12, %14.xxxx
                @store_deref (%10, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A global initialized from a constant expression and a `const` global: each one's folded value stored at the top after main's `const_temp`s, then the global instructions (`assignment_tmp`); `float(d)` of the `const` is a constant. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; varying float b; float e = float(float(-3.5)); const int d = int(-4); void main() { gl_Position = a_pos; b = e - float(d); }",
        partner: "precision highp float; varying float b; void main() { gl_FragColor = vec4(b); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0xc0800000 = -4.000000)
                @store_deref (%0, %1 (-4.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &e (function_temp highp float)
    32     %3 = load_const (0xc0600000 = -3.500000)
                @store_deref (%2, %3 (-3.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &d (function_temp highp int)
    32     %5 = load_const (0xfffffffc = -4 = 4294967292)
                @store_deref (%4, %5 (0xfffffffc)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp float)
    32     %7 = load_const (0xc0600000 = -3.500000)
                @store_deref (%6, %7 (-3.500000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp int)
    32     %9 = load_const (0xfffffffc = -4 = 4294967292)
                @store_deref (%8, %9 (0xfffffffc)) (wrmask=x, access=none)
    32    %10 = deref_var &assignment_tmp#0 (function_temp float)
    32    %11 = deref_var &const_temp#1 (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=x, access=none)
    32    %13 = deref_var &e (function_temp highp float)
    32    %14 = deref_var &assignment_tmp#0 (function_temp float)
    32    %15 = @load_deref (%14) (access=none)
                @store_deref (%13, %15) (wrmask=x, access=none)
    32    %16 = deref_var &assignment_tmp (function_temp int)
    32    %17 = deref_var &const_temp#2 (function_temp int)
    32    %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=x, access=none)
    32    %19 = deref_var &d (function_temp highp int)
    32    %20 = deref_var &assignment_tmp (function_temp int)
    32    %21 = @load_deref (%20) (access=none)
                @store_deref (%19, %21) (wrmask=x, access=none)
    32    %22 = deref_var &gl_Position (shader_out highp vec4)
    32    %23 = deref_var &a_pos (shader_in highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
                @store_deref (%22, %24) (wrmask=xyzw, access=none)
    32    %25 = deref_var &b (shader_out highp float)
    32    %26 = deref_var &e (function_temp highp float)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &const_temp (function_temp float)
    32    %29 = @load_deref (%28) (access=none)
    32    %30 = fsub %27, %29
                @store_deref (%25, %30) (wrmask=x, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A mediump global and a mediump `const` global: both `float16_t`, their constant initializers fp16, the global instructions' `f2fmp`. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump float a; float g = 2.5; const float k = 1.5; void main() { gl_FragColor = vec4(a * g, k * a, 0.0, 1.0); }",
        partner: "attribute vec4 a_pos; varying mediump float a; void main() { gl_Position = a_pos; a = a_pos.x; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%0, %1 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &g (function_temp mediump float16_t)
    16     %3 = load_const (0x4100 = 2.500000)
                @store_deref (%2, %3 (2.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &k (function_temp mediump float16_t)
    16     %5 = load_const (0x3e00 = 1.500000)
                @store_deref (%4, %5 (1.500000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp float)
    32     %7 = load_const (0x40200000 = 2.500000)
                @store_deref (%6, %7 (2.500000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float)
    32     %9 = load_const (0x3fc00000 = 1.500000)
                @store_deref (%8, %9 (1.500000)) (wrmask=x, access=none)
    32    %10 = deref_var &assignment_tmp#0 (function_temp float)
    32    %11 = deref_var &const_temp#1 (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=x, access=none)
    32    %13 = deref_var &g (function_temp mediump float16_t)
    32    %14 = deref_var &assignment_tmp#0 (function_temp float)
    32    %15 = @load_deref (%14) (access=none)
    16    %16 = f2fmp %15
                @store_deref (%13, %16) (wrmask=x, access=none)
    32    %17 = deref_var &assignment_tmp (function_temp float)
    32    %18 = deref_var &const_temp#2 (function_temp float)
    32    %19 = @load_deref (%18) (access=none)
                @store_deref (%17, %19) (wrmask=x, access=none)
    32    %20 = deref_var &k (function_temp mediump float16_t)
    32    %21 = deref_var &assignment_tmp (function_temp float)
    32    %22 = @load_deref (%21) (access=none)
    16    %23 = f2fmp %22
                @store_deref (%20, %23) (wrmask=x, access=none)
    32    %24 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %25 = deref_var &const_temp (function_temp vec2)
    32x2  %26 = @load_deref (%25) (access=none)
    16x2  %27 = f2fmp %26
    16x4  %28 = mov %27.xxxy
                @store_deref (%24, %28) (wrmask=zw, access=none)
    32    %29 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %30 = deref_var &a (shader_in mediump float)
    32    %31 = @load_deref (%30) (access=none)
    16    %32 = f2fmp %31
    32    %33 = deref_var &g (function_temp mediump float16_t)
    16    %34 = @load_deref (%33) (access=none)
    16    %35 = fmul %32, %34
    16x4  %36 = mov %35.xxxx
                @store_deref (%29, %36) (wrmask=x, access=none)
    32    %37 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %38 = deref_var &k (function_temp mediump float16_t)
    16    %39 = @load_deref (%38) (access=none)
    32    %40 = deref_var &a (shader_in mediump float)
    32    %41 = @load_deref (%40) (access=none)
    16    %42 = f2fmp %41
    16    %43 = fmul %39, %42
    16x4  %44 = mov %43.xxxx
                @store_deref (%37, %44) (wrmask=y, access=none)
    32    %45 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %46 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %47 = @load_deref (%46) (access=none)
    32x4  %48 = f2f32 %47
                @store_deref (%45, %48) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A mediump input read alone as an argument of a 32-bit vector constructor: the constructor's `ir_swizzle` is lowered (`f2fmp`, `f2f32`). */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump float c; uniform int a; void main() { gl_FragColor = vec4(c, true, 1, a).tqps; }",
        partner: "attribute vec4 a_pos; varying mediump float c; void main() { gl_Position = a_pos; c = a_pos.x; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec2)
    32x2   %1 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
                @store_deref (%0, %1 (1.000000, 1.000000)) (wrmask=xy, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp vec2)
    32x2   %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxyx
                @store_deref (%2, %5) (wrmask=yz, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &c (shader_in mediump float)
    32     %8 = @load_deref (%7) (access=none)
    16     %9 = f2fmp %8
    32    %10 = f2f32 %9
    32x4  %11 = mov %10.xxxx
                @store_deref (%6, %11) (wrmask=x, access=none)
    32    %12 = deref_var &vec_ctor (function_temp highp vec4)
    32    %13 = deref_var &a (uniform mediump int)
    32    %14 = @load_deref (%13) (access=none)
    32    %15 = i2f32 %14
    32x4  %16 = mov %15.xxxx
                @store_deref (%12, %16) (wrmask=w, access=none)
    32    %17 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %18 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32x4  %20 = mov %19.ywzx
                @store_deref (%17, %20) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A comma's left side (pair `vsattr_comma`): no instruction of it, and its attribute is not read. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute highp vec4 p; attribute highp vec4 a; attribute highp vec4 b; varying mediump vec4 v; void main() { gl_Position = p; v = b * (a.x, 2.0); }",
        partner: "precision mediump float; varying mediump vec4 v; void main() { gl_FragColor = v; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &p (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &v (shader_out mediump vec4)
    32     %6 = deref_var &b (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &const_temp (function_temp float)
    32     %9 = @load_deref (%8) (access=none)
    32x4  %10 = fmul %7, %9.xxxx
                @store_deref (%5, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* Expression statements of a constructor, a call, a look-up and an operation, and a comma's left side: GLSL makes nothing of them. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec4 v; uniform sampler2D s; uniform vec4 u; void main() { vec4(v.x, u.y, 1.0, 2.0); sin(v.x); texture2D(s, v.xy); v.x + u.y; gl_FragColor = (u * 2.0, v.zwxy); }",
        partner: "attribute vec4 a_pos; varying vec4 v; void main() { gl_Position = a_pos; v = a_pos; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32x4  %3 = mov %2.zwxy
               @store_deref (%0, %3) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    Case {
        /* Locals nothing reads: their assignments go, and each initializer's `assignment_tmp` stays (mediump for a lowered tree, no precision for a constant); the `const` keeps its constant initializer at the top. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump vec4 v; uniform mediump vec4 u; void main() { vec4 h = v * u; h = v + u; float k = 2.5; const float c = 1.5; int i = 3; gl_FragColor = v * c; }",
        partner: "attribute vec4 a_pos; varying mediump vec4 v; void main() { gl_Position = a_pos; v = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &c (function_temp mediump float16_t)
    16     %1 = load_const (0x3e00 = 1.500000)
                @store_deref (%0, %1 (1.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp float)
    32     %3 = load_const (0x40200000 = 2.500000)
                @store_deref (%2, %3 (2.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#3 (function_temp int)
    32     %5 = load_const (0x00000003)
                @store_deref (%4, %5 (0x3)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#4 (function_temp float)
    32     %7 = load_const (0x3fc00000 = 1.500000)
                @store_deref (%6, %7 (1.500000)) (wrmask=x, access=none)
    32     %8 = deref_var &assignment_tmp (function_temp mediump f16vec4)
    32     %9 = deref_var &v (shader_in mediump vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    16x4  %11 = f2fmp %10
    32    %12 = deref_var &u (uniform mediump f16vec4)
    16x4  %13 = @load_deref (%12) (access=none)
    16x4  %14 = fmul %11, %13
                @store_deref (%8, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &assignment_tmp#0 (function_temp float)
    32    %16 = deref_var &const_temp (function_temp float)
    32    %17 = @load_deref (%16) (access=none)
                @store_deref (%15, %17) (wrmask=x, access=none)
    32    %18 = deref_var &assignment_tmp#2 (function_temp int)
    32    %19 = deref_var &const_temp#3 (function_temp int)
    32    %20 = @load_deref (%19) (access=none)
                @store_deref (%18, %20) (wrmask=x, access=none)
    32    %21 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %22 = deref_var &v (shader_in mediump vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    16x4  %24 = f2fmp %23
    32    %25 = deref_var &const_temp#4 (function_temp float)
    32    %26 = @load_deref (%25) (access=none)
    16    %27 = f2fmp %26
    16x4  %28 = fmul %24, %27.xxxx
    32x4  %29 = f2f32 %28
                @store_deref (%21, %29) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A local nothing reads, initialized from an operation: a highp `assignment_tmp` of it. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform mat4 u_m; void main() { vec4 t = a + u; gl_Position = a; }",
        partner: "precision highp float; void main() { gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &assignment_tmp (function_temp highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fadd %2, %4
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
    32    %6 = deref_var &gl_Position (shader_out highp vec4)
    32    %7 = deref_var &a (shader_in highp vec4)
    32x4  %8 = @load_deref (%7) (access=none)
               @store_deref (%6, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    Case {
        /* A compound assignment used as a value (`r = a += u`): `assignment_tmp = a + u` (mediump, 16 bits), `a = assignment_tmp`, and the value is the temporary. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying mediump vec4 v; uniform mediump vec4 u; void main() { vec4 a = v; vec4 r = a += u; gl_FragColor = r * a; }",
        partner: "attribute vec4 a_pos; varying mediump vec4 v; void main() { gl_Position = a_pos; v = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a (function_temp mediump f16vec4)
    32     %1 = deref_var &v (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
                @store_deref (%0, %3) (wrmask=xyzw, access=none)
    32     %4 = deref_var &assignment_tmp#0 (function_temp mediump f16vec4)
    32     %5 = deref_var &a (function_temp mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &u (uniform mediump f16vec4)
    16x4   %8 = @load_deref (%7) (access=none)
    16x4   %9 = fadd %6, %8
                @store_deref (%4, %9) (wrmask=xyzw, access=none)
    32    %10 = deref_var &a (function_temp mediump f16vec4)
    32    %11 = deref_var &assignment_tmp#0 (function_temp mediump f16vec4)
    16x4  %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=xyzw, access=none)
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %14 = deref_var &assignment_tmp#0 (function_temp mediump f16vec4)
    16x4  %15 = @load_deref (%14) (access=none)
    32    %16 = deref_var &a (function_temp mediump f16vec4)
    16x4  %17 = @load_deref (%16) (access=none)
    16x4  %18 = fmul %15, %17
    32x4  %19 = f2f32 %18
                @store_deref (%13, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* An assignment used as an operand (`(x = a * u) + u`): the sum reads the highp `assignment_tmp`. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; varying vec4 w; void main() { vec4 x = a; vec4 y = (x = a * u) + u; gl_Position = a; w = x * y; }",
        partner: "precision highp float; varying vec4 w; void main() { gl_FragColor = w; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &x (function_temp highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &assignment_tmp#0 (function_temp highp vec4)
    32     %4 = deref_var &a (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &u (uniform highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = fmul %5, %7
                @store_deref (%3, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &x (function_temp highp vec4)
    32    %10 = deref_var &assignment_tmp#0 (function_temp highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &gl_Position (shader_out highp vec4)
    32    %13 = deref_var &a (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &w (shader_out highp vec4)
    32    %16 = deref_var &x (function_temp highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &assignment_tmp#0 (function_temp highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &u (uniform highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32x4  %22 = fadd %19, %21
    32x4  %23 = fmul %17, %22
                @store_deref (%15, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
];

#[test]
fn the_statement_forms_are_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(c.partner)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\nours:\n{ours}", c.src);
    }
}

/// What the IR does not keep is refused by name.
#[test]
fn statement_shapes_outside_the_rules_are_refused_by_name() {
    let vs = "attribute vec4 a_pos; varying mediump float b; varying mediump vec3 d; varying vec4 v; void main() { \
              gl_Position = a_pos; b = a_pos.x; d = a_pos.xyz; v = a_pos; }";
    let cases: &[(&str, &str)] = &[
        (
            "precision highp float; varying vec4 v; void main() { gl_FragColor = vec4(v.wzyx.xy, 0.0, 1.0); }",
            "a swizzle of a swizzle",
        ),
        (
            "precision mediump float; varying mediump float b; varying mediump vec3 d; uniform samplerCube a; void \
             main() { gl_FragColor = textureCube(a, d, float(b)); }",
            "a mediump variable of one lane read alone at 32 bits",
        ),
        (
            "precision mediump float; varying mediump float b; const vec4 p = vec4(0.5, 1.5, 2.0, 3.0); void main() \
             { vec4 f = vec4(4.0, -3.0, 1.0, 2.0) * p * vec4(0.5, -1.5, 2.0, 1.0); gl_FragColor = f + vec4(b); }",
            "a literal times or plus a constant expression of the same operation",
        ),
        (
            "precision highp float; varying vec4 v; void main() { vec4 t = v; float r = (t.x = v.y) * 2.0; gl_FragColor \
             = t * r; }",
            "an assignment used as a value, of some lanes",
        ),
        (
            "precision highp float; varying vec4 v; void main() { float h = 1.0; h = sin(v.x); gl_FragColor = v; }",
            "an assignment to a variable nothing reads, of a call",
        ),
    ];
    for (src, want) in cases {
        match nir_text(SHC_STAGE_FRAGMENT, src, Some(vs)) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}
