// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Arrays and structures of the source in the translation
//! (from_ir/aggregates.rs): array locals and varyings, structure locals
//! and matrices written by column, read and written at constant and
//! run-time indices, structures assigned whole.
//!
//! Each case's `mesa` text is Mesa 26.2.1's print of the stage, drawn on
//! the drm-shim with the case's `partner` as the program's other stage:
//! the last dump before the stage's first `nir_lower_vars_to_ssa`, the
//! `decl_var` lines left out (the normalisation drops them,
//! from_ir_tests.rs [`normalise`]).

extern crate std;

use super::from_ir_tests::{nir_text, nir_texts, normalise};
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
        /* Constant indices: each index a `const_temp` read before `deref_var` and `deref_array` (glsl_to_nir.cpp:2916-2929), the left-hand side"s chain first. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec4 a_in; varying vec4 v_c; void main() { float arr[3]; arr[0] = a_in.x; arr[1] = a_in.y; arr[2] = a_in.z; v_c = vec4(arr[0] + arr[2], arr[1], 0.0, 1.0); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp vec2)
    32x2   %7 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%6, %7 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %8 = deref_var &const_temp#3 (function_temp int)
    32     %9 = load_const (0x00000000)
                @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#4 (function_temp int)
    32    %11 = load_const (0x00000002)
                @store_deref (%10, %11 (0x2)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp#5 (function_temp int)
    32    %13 = load_const (0x00000001)
                @store_deref (%12, %13 (0x1)) (wrmask=x, access=none)
    32    %14 = deref_var &const_temp (function_temp int)
    32    %15 = @load_deref (%14) (access=none)
    32    %16 = deref_var &arr (function_temp highp float[3])
    32    %17 = deref_array &(*%16)[%15] (function_temp highp float)  // &arr[%15]
    32    %18 = deref_var &a_in (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = mov %19.x
                @store_deref (%17, %20) (wrmask=x, access=none)
    32    %21 = deref_var &const_temp#0 (function_temp int)
    32    %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &arr (function_temp highp float[3])
    32    %24 = deref_array &(*%23)[%22] (function_temp highp float)  // &arr[%22]
    32    %25 = deref_var &a_in (shader_in highp vec4)
    32x4  %26 = @load_deref (%25) (access=none)
    32    %27 = mov %26.y
                @store_deref (%24, %27) (wrmask=x, access=none)
    32    %28 = deref_var &const_temp#1 (function_temp int)
    32    %29 = @load_deref (%28) (access=none)
    32    %30 = deref_var &arr (function_temp highp float[3])
    32    %31 = deref_array &(*%30)[%29] (function_temp highp float)  // &arr[%29]
    32    %32 = deref_var &a_in (shader_in highp vec4)
    32x4  %33 = @load_deref (%32) (access=none)
    32    %34 = mov %33.z
                @store_deref (%31, %34) (wrmask=x, access=none)
    32    %35 = deref_var &vec_ctor (function_temp highp vec4)
    32    %36 = deref_var &const_temp#2 (function_temp vec2)
    32x2  %37 = @load_deref (%36) (access=none)
    32x4  %38 = mov %37.xxxy
                @store_deref (%35, %38) (wrmask=zw, access=none)
    32    %39 = deref_var &vec_ctor (function_temp highp vec4)
    32    %40 = deref_var &const_temp#3 (function_temp int)
    32    %41 = @load_deref (%40) (access=none)
    32    %42 = deref_var &arr (function_temp highp float[3])
    32    %43 = deref_array &(*%42)[%41] (function_temp highp float)  // &arr[%41]
    32    %44 = @load_deref (%43) (access=none)
    32    %45 = deref_var &const_temp#4 (function_temp int)
    32    %46 = @load_deref (%45) (access=none)
    32    %47 = deref_var &arr (function_temp highp float[3])
    32    %48 = deref_array &(*%47)[%46] (function_temp highp float)  // &arr[%46]
    32    %49 = @load_deref (%48) (access=none)
    32    %50 = fadd %44, %49
    32x4  %51 = mov %50.xxxx
                @store_deref (%39, %51) (wrmask=x, access=none)
    32    %52 = deref_var &vec_ctor (function_temp highp vec4)
    32    %53 = deref_var &const_temp#5 (function_temp int)
    32    %54 = @load_deref (%53) (access=none)
    32    %55 = deref_var &arr (function_temp highp float[3])
    32    %56 = deref_array &(*%55)[%54] (function_temp highp float)  // &arr[%54]
    32    %57 = @load_deref (%56) (access=none)
    32x4  %58 = mov %57.xxxx
                @store_deref (%52, %58) (wrmask=y, access=none)
    32    %59 = deref_var &v_c (shader_out highp vec4)
    32    %60 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %61 = @load_deref (%60) (access=none)
                @store_deref (%59, %61) (wrmask=xyzw, access=none)
    32    %62 = deref_var &gl_Position (shader_out highp vec4)
    32    %63 = deref_var &a_pos (shader_in highp vec4)
    32x4  %64 = @load_deref (%63) (access=none)
                @store_deref (%62, %64) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A write and a read at a run-time index: the index"s read, then the element"s chain; the written value after the left-hand side. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec4 a_in; uniform int u_i; uniform int u_j; varying vec4 v_c; void main() { vec4 arr[2]; arr[0] = a_in; arr[1] = a_pos; arr[u_i] = a_in * 2.0; v_c = arr[u_j] + a_pos; gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
                @store_deref (%4, %5 (2.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp (function_temp int)
    32     %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &arr (function_temp highp vec4[2])
    32     %9 = deref_array &(*%8)[%7] (function_temp highp vec4)  // &arr[%7]
    32    %10 = deref_var &a_in (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &const_temp#0 (function_temp int)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &arr (function_temp highp vec4[2])
    32    %15 = deref_array &(*%14)[%13] (function_temp highp vec4)  // &arr[%13]
    32    %16 = deref_var &a_pos (shader_in highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
                @store_deref (%15, %17) (wrmask=xyzw, access=none)
    32    %18 = deref_var &u_i (uniform highp int)
    32    %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &arr (function_temp highp vec4[2])
    32    %21 = deref_array &(*%20)[%19] (function_temp highp vec4)  // &arr[%19]
    32    %22 = deref_var &a_in (shader_in highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = deref_var &const_temp#1 (function_temp float)
    32    %25 = @load_deref (%24) (access=none)
    32x4  %26 = fmul %23, %25.xxxx
                @store_deref (%21, %26) (wrmask=xyzw, access=none)
    32    %27 = deref_var &v_c (shader_out highp vec4)
    32    %28 = deref_var &u_j (uniform highp int)
    32    %29 = @load_deref (%28) (access=none)
    32    %30 = deref_var &arr (function_temp highp vec4[2])
    32    %31 = deref_array &(*%30)[%29] (function_temp highp vec4)  // &arr[%29]
    32x4  %32 = @load_deref (%31) (access=none)
    32    %33 = deref_var &a_pos (shader_in highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
    32x4  %35 = fadd %32, %34
                @store_deref (%27, %35) (wrmask=xyzw, access=none)
    32    %36 = deref_var &gl_Position (shader_out highp vec4)
    32    %37 = deref_var &a_pos (shader_in highp vec4)
    32x4  %38 = @load_deref (%37) (access=none)
                @store_deref (%36, %38) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* An array varying written element by element: one `shader_out` variable of the array type. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; varying vec2 v[3]; void main() { gl_Position = a_pos; v[0] = a_pos.xy; v[1] = a_pos.zw; v[2] = a_pos.xz; }",
        partner: "precision highp float; varying vec2 v[3]; uniform int u_k; void main() { gl_FragColor = vec4(v[1], v[u_k]); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &gl_Position (shader_out highp vec4)
    32     %7 = deref_var &a_pos (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &const_temp (function_temp int)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &v (shader_out highp vec2[3])
    32    %12 = deref_array &(*%11)[%10] (shader_out highp vec2)  // &v[%10]
    32    %13 = deref_var &a_pos (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32x2  %15 = mov %14.xy
                @store_deref (%12, %15) (wrmask=xy, access=none)
    32    %16 = deref_var &const_temp#0 (function_temp int)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &v (shader_out highp vec2[3])
    32    %19 = deref_array &(*%18)[%17] (shader_out highp vec2)  // &v[%17]
    32    %20 = deref_var &a_pos (shader_in highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32x2  %22 = mov %21.zw
                @store_deref (%19, %22) (wrmask=xy, access=none)
    32    %23 = deref_var &const_temp#1 (function_temp int)
    32    %24 = @load_deref (%23) (access=none)
    32    %25 = deref_var &v (shader_out highp vec2[3])
    32    %26 = deref_array &(*%25)[%24] (shader_out highp vec2)  // &v[%24]
    32    %27 = deref_var &a_pos (shader_in highp vec4)
    32x4  %28 = @load_deref (%27) (access=none)
    32x2  %29 = mov %28.xz
                @store_deref (%26, %29) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* An array varying read at a constant and at a run-time index: one `shader_in` variable of the array type, the element read once. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec2 v[3]; uniform int u_k; void main() { gl_FragColor = vec4(v[1], v[u_k]); }",
        partner: "attribute vec4 a_pos; varying vec2 v[3]; void main() { gl_Position = a_pos; v[0] = a_pos.xy; v[1] = a_pos.zw; v[2] = a_pos.xz; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000001)
                @store_deref (%0, %1 (0x1)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp int)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &v (shader_in highp vec2[3])
    32     %6 = deref_array &(*%5)[%4] (shader_in highp vec2)  // &v[%4]
    32x2   %7 = @load_deref (%6) (access=none)
    32x4   %8 = mov %7.xyxx
                @store_deref (%2, %8) (wrmask=xy, access=none)
    32     %9 = deref_var &vec_ctor (function_temp highp vec4)
    32    %10 = deref_var &u_k (uniform mediump int)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &v (shader_in highp vec2[3])
    32    %13 = deref_array &(*%12)[%11] (shader_in highp vec2)  // &v[%11]
    32x2  %14 = @load_deref (%13) (access=none)
    32x4  %15 = mov %14.xxxy
                @store_deref (%9, %15) (wrmask=zw, access=none)
    32    %16 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %17 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A mediump array: `float16_t[2]` (lower_precision.cpp:1023-1060), read at a run-time index by a 16-bit tree. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v_c; uniform mediump int u_i; void main() { float arr[2]; arr[0] = v_c.x * 2.0; arr[1] = v_c.y; gl_FragColor = vec4(arr[u_i]); }",
        partner: "attribute vec4 a_pos; varying vec4 v_c; void main() { gl_Position = a_pos; v_c = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float16_t)
    16     %3 = load_const (0x4000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000001)
                @store_deref (%4, %5 (0x1)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp (function_temp int)
    32     %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &arr (function_temp mediump float16_t[2])
    32     %9 = deref_array &(*%8)[%7] (function_temp mediump float16_t)  // &arr[%7]
    32    %10 = deref_var &v_c (shader_in mediump vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    16x4  %12 = f2fmp %11
    16    %13 = mov %12.x
    32    %14 = deref_var &const_temp#0 (function_temp float16_t)
    16    %15 = @load_deref (%14) (access=none)
    16    %16 = fmul %13, %15
                @store_deref (%9, %16) (wrmask=x, access=none)
    32    %17 = deref_var &const_temp#1 (function_temp int)
    32    %18 = @load_deref (%17) (access=none)
    32    %19 = deref_var &arr (function_temp mediump float16_t[2])
    32    %20 = deref_array &(*%19)[%18] (function_temp mediump float16_t)  // &arr[%18]
    32    %21 = deref_var &v_c (shader_in mediump vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    16x4  %23 = f2fmp %22
    16    %24 = mov %23.y
                @store_deref (%20, %24) (wrmask=x, access=none)
    32    %25 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %26 = deref_var &u_i (uniform mediump int)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &arr (function_temp mediump float16_t[2])
    32    %29 = deref_array &(*%28)[%27] (function_temp mediump float16_t)  // &arr[%27]
    16    %30 = @load_deref (%29) (access=none)
    16x4  %31 = mov %30.xxxx
    32x4  %32 = f2f32 %31
                @store_deref (%25, %32) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* Members written and read alone: `deref_var` then `deref_struct` (glsl_to_nir.cpp:2878-2913); a structure variable has no precision. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec4 a_in; uniform int u_i; varying vec4 v_c; struct S { float a; vec2 b; int c; }; void main() { S s; s.a = a_in.x; s.b = a_in.yz; s.c = u_i; v_c = vec4(s.a, s.b, float(s.c)); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &s (function_temp S)
    32     %1 = deref_struct &%0->a (function_temp float)  // &s.a
    32     %2 = deref_var &a_in (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
                @store_deref (%1, %4) (wrmask=x, access=none)
    32     %5 = deref_var &s (function_temp S)
    32     %6 = deref_struct &%5->b (function_temp vec2)  // &s.b
    32     %7 = deref_var &a_in (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.yz
                @store_deref (%6, %9) (wrmask=xy, access=none)
    32    %10 = deref_var &s (function_temp S)
    32    %11 = deref_struct &%10->c (function_temp int)  // &s.c
    32    %12 = deref_var &u_i (uniform highp int)
    32    %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=x, access=none)
    32    %14 = deref_var &vec_ctor (function_temp highp vec4)
    32    %15 = deref_var &s (function_temp S)
    32    %16 = deref_struct &%15->a (function_temp float)  // &s.a
    32    %17 = @load_deref (%16) (access=none)
    32x4  %18 = mov %17.xxxx
                @store_deref (%14, %18) (wrmask=x, access=none)
    32    %19 = deref_var &vec_ctor (function_temp highp vec4)
    32    %20 = deref_var &s (function_temp S)
    32    %21 = deref_struct &%20->b (function_temp vec2)  // &s.b
    32x2  %22 = @load_deref (%21) (access=none)
    32x4  %23 = mov %22.xxyx
                @store_deref (%19, %23) (wrmask=yz, access=none)
    32    %24 = deref_var &vec_ctor (function_temp highp vec4)
    32    %25 = deref_var &s (function_temp S)
    32    %26 = deref_struct &%25->c (function_temp int)  // &s.c
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = i2f32 %27
    32x4  %29 = mov %28.xxxx
                @store_deref (%24, %29) (wrmask=w, access=none)
    32    %30 = deref_var &v_c (shader_out highp vec4)
    32    %31 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
                @store_deref (%30, %32) (wrmask=xyzw, access=none)
    32    %33 = deref_var &gl_Position (shader_out highp vec4)
    32    %34 = deref_var &a_pos (shader_in highp vec4)
    32x4  %35 = @load_deref (%34) (access=none)
                @store_deref (%33, %35) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A declaration with a constructor: one assignment per field to `record_ctor` (ast_function.cpp:1965-1992), highp, then the copy split per field, the source"s member first (nir_split_var_copies.c:61-82). */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec4 a_in; uniform int u_i; varying vec4 v_c; struct S { float a; vec2 b; int c; }; void main() { S s = S(a_in.x, a_in.yz * 2.0, u_i); v_c = vec4(s.a, s.b, float(s.c)); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &record_ctor (function_temp highp S)
    32     %3 = deref_struct &%2->a (function_temp highp float)  // &record_ctor.a
    32     %4 = deref_var &a_in (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = mov %5.x
                @store_deref (%3, %6) (wrmask=x, access=none)
    32     %7 = deref_var &record_ctor (function_temp highp S)
    32     %8 = deref_struct &%7->b (function_temp highp vec2)  // &record_ctor.b
    32     %9 = deref_var &a_in (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.yz
    32    %12 = deref_var &const_temp (function_temp float)
    32    %13 = @load_deref (%12) (access=none)
    32x2  %14 = fmul %11, %13.xx
                @store_deref (%8, %14) (wrmask=xy, access=none)
    32    %15 = deref_var &record_ctor (function_temp highp S)
    32    %16 = deref_struct &%15->c (function_temp highp int)  // &record_ctor.c
    32    %17 = deref_var &u_i (uniform highp int)
    32    %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=x, access=none)
    32    %19 = deref_var &s (function_temp S)
    32    %20 = deref_var &record_ctor (function_temp highp S)
    32    %21 = deref_struct &%20->a (function_temp highp float)  // &record_ctor.a
    32    %22 = deref_struct &%19->a (function_temp float)  // &s.a
    32    %23 = @load_deref (%21) (access=none)
                @store_deref (%22, %23) (wrmask=x, access=none)
    32    %24 = deref_struct &%20->b (function_temp highp vec2)  // &record_ctor.b
    32    %25 = deref_struct &%19->b (function_temp vec2)  // &s.b
    32x2  %26 = @load_deref (%24) (access=none)
                @store_deref (%25, %26) (wrmask=xy, access=none)
    32    %27 = deref_struct &%20->c (function_temp highp int)  // &record_ctor.c
    32    %28 = deref_struct &%19->c (function_temp int)  // &s.c
    32    %29 = @load_deref (%27) (access=none)
                @store_deref (%28, %29) (wrmask=x, access=none)
    32    %30 = deref_var &vec_ctor (function_temp highp vec4)
    32    %31 = deref_var &s (function_temp S)
    32    %32 = deref_struct &%31->a (function_temp float)  // &s.a
    32    %33 = @load_deref (%32) (access=none)
    32x4  %34 = mov %33.xxxx
                @store_deref (%30, %34) (wrmask=x, access=none)
    32    %35 = deref_var &vec_ctor (function_temp highp vec4)
    32    %36 = deref_var &s (function_temp S)
    32    %37 = deref_struct &%36->b (function_temp vec2)  // &s.b
    32x2  %38 = @load_deref (%37) (access=none)
    32x4  %39 = mov %38.xxyx
                @store_deref (%35, %39) (wrmask=yz, access=none)
    32    %40 = deref_var &vec_ctor (function_temp highp vec4)
    32    %41 = deref_var &s (function_temp S)
    32    %42 = deref_struct &%41->c (function_temp int)  // &s.c
    32    %43 = @load_deref (%42) (access=none)
    32    %44 = i2f32 %43
    32x4  %45 = mov %44.xxxx
                @store_deref (%40, %45) (wrmask=w, access=none)
    32    %46 = deref_var &v_c (shader_out highp vec4)
    32    %47 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %48 = @load_deref (%47) (access=none)
                @store_deref (%46, %48) (wrmask=xyzw, access=none)
    32    %49 = deref_var &gl_Position (shader_out highp vec4)
    32    %50 = deref_var &a_pos (shader_in highp vec4)
    32x4  %51 = @load_deref (%50) (access=none)
                @store_deref (%49, %51) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* An array of structures: constructors to elements (one of a constant argument), a copy of an element, a member read at a run-time index. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec4 a_in; uniform int u_i; varying vec4 v_c; struct P { float x; vec3 y; }; void main() { P p[2]; p[0] = P(1.0, a_in.xyz); p[1] = P(a_in.w, vec3(2.0)); P q = p[1]; v_c = vec4(q.y, p[u_i].x + q.x); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#2 (function_temp vec3)
    32x3   %5 = load_const (0x40000000, 0x40000000, 0x40000000) = (2.000000, 2.000000, 2.000000)
                @store_deref (%4, %5 (2.000000, 2.000000, 2.000000)) (wrmask=xyz, access=none)
    32     %6 = deref_var &const_temp#3 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0x00000001)
                @store_deref (%8, %9 (0x1)) (wrmask=x, access=none)
    32    %10 = deref_var &record_ctor (function_temp highp P)
    32    %11 = deref_struct &%10->x (function_temp highp float)  // &record_ctor.x
    32    %12 = deref_var &const_temp (function_temp float)
    32    %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=x, access=none)
    32    %14 = deref_var &record_ctor (function_temp highp P)
    32    %15 = deref_struct &%14->y (function_temp highp vec3)  // &record_ctor.y
    32    %16 = deref_var &a_in (shader_in highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    32x3  %18 = mov %17.xyz
                @store_deref (%15, %18) (wrmask=xyz, access=none)
    32    %19 = deref_var &const_temp#0 (function_temp int)
    32    %20 = @load_deref (%19) (access=none)
    32    %21 = deref_var &p (function_temp P[2])
    32    %22 = deref_array &(*%21)[%20] (function_temp P)  // &p[%20]
    32    %23 = deref_var &record_ctor (function_temp highp P)
    32    %24 = deref_struct &%23->x (function_temp highp float)  // &record_ctor.x
    32    %25 = deref_struct &%22->x (function_temp float)  // &p[%20].x
    32    %26 = @load_deref (%24) (access=none)
                @store_deref (%25, %26) (wrmask=x, access=none)
    32    %27 = deref_struct &%23->y (function_temp highp vec3)  // &record_ctor.y
    32    %28 = deref_struct &%22->y (function_temp vec3)  // &p[%20].y
    32x3  %29 = @load_deref (%27) (access=none)
                @store_deref (%28, %29) (wrmask=xyz, access=none)
    32    %30 = deref_var &record_ctor#1 (function_temp highp P)
    32    %31 = deref_struct &%30->x (function_temp highp float)  // &record_ctor#1.x
    32    %32 = deref_var &a_in (shader_in highp vec4)
    32x4  %33 = @load_deref (%32) (access=none)
    32    %34 = mov %33.w
                @store_deref (%31, %34) (wrmask=x, access=none)
    32    %35 = deref_var &record_ctor#1 (function_temp highp P)
    32    %36 = deref_struct &%35->y (function_temp highp vec3)  // &record_ctor#1.y
    32    %37 = deref_var &const_temp#2 (function_temp vec3)
    32x3  %38 = @load_deref (%37) (access=none)
                @store_deref (%36, %38) (wrmask=xyz, access=none)
    32    %39 = deref_var &const_temp#3 (function_temp int)
    32    %40 = @load_deref (%39) (access=none)
    32    %41 = deref_var &p (function_temp P[2])
    32    %42 = deref_array &(*%41)[%40] (function_temp P)  // &p[%40]
    32    %43 = deref_var &record_ctor#1 (function_temp highp P)
    32    %44 = deref_struct &%43->x (function_temp highp float)  // &record_ctor#1.x
    32    %45 = deref_struct &%42->x (function_temp float)  // &p[%40].x
    32    %46 = @load_deref (%44) (access=none)
                @store_deref (%45, %46) (wrmask=x, access=none)
    32    %47 = deref_struct &%43->y (function_temp highp vec3)  // &record_ctor#1.y
    32    %48 = deref_struct &%42->y (function_temp vec3)  // &p[%40].y
    32x3  %49 = @load_deref (%47) (access=none)
                @store_deref (%48, %49) (wrmask=xyz, access=none)
    32    %50 = deref_var &q (function_temp P)
    32    %51 = deref_var &const_temp#4 (function_temp int)
    32    %52 = @load_deref (%51) (access=none)
    32    %53 = deref_var &p (function_temp P[2])
    32    %54 = deref_array &(*%53)[%52] (function_temp P)  // &p[%52]
    32    %55 = deref_struct &%54->x (function_temp float)  // &p[%52].x
    32    %56 = deref_struct &%50->x (function_temp float)  // &q.x
    32    %57 = @load_deref (%55) (access=none)
                @store_deref (%56, %57) (wrmask=x, access=none)
    32    %58 = deref_struct &%54->y (function_temp vec3)  // &p[%52].y
    32    %59 = deref_struct &%50->y (function_temp vec3)  // &q.y
    32x3  %60 = @load_deref (%58) (access=none)
                @store_deref (%59, %60) (wrmask=xyz, access=none)
    32    %61 = deref_var &vec_ctor (function_temp highp vec4)
    32    %62 = deref_var &q (function_temp P)
    32    %63 = deref_struct &%62->y (function_temp vec3)  // &q.y
    32x3  %64 = @load_deref (%63) (access=none)
    32x4  %65 = mov %64.xyzx
                @store_deref (%61, %65) (wrmask=xyz, access=none)
    32    %66 = deref_var &vec_ctor (function_temp highp vec4)
    32    %67 = deref_var &u_i (uniform highp int)
    32    %68 = @load_deref (%67) (access=none)
    32    %69 = deref_var &p (function_temp P[2])
    32    %70 = deref_array &(*%69)[%68] (function_temp P)  // &p[%68]
    32    %71 = deref_struct &%70->x (function_temp float)  // &p[%68].x
    32    %72 = @load_deref (%71) (access=none)
    32    %73 = deref_var &q (function_temp P)
    32    %74 = deref_struct &%73->x (function_temp float)  // &q.x
    32    %75 = @load_deref (%74) (access=none)
    32    %76 = fadd %72, %75
    32x4  %77 = mov %76.xxxx
                @store_deref (%66, %77) (wrmask=w, access=none)
    32    %78 = deref_var &v_c (shader_out highp vec4)
    32    %79 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %80 = @load_deref (%79) (access=none)
                @store_deref (%78, %80) (wrmask=xyzw, access=none)
    32    %81 = deref_var &gl_Position (shader_out highp vec4)
    32    %82 = deref_var &a_pos (shader_in highp vec4)
    32x4  %83 = @load_deref (%82) (access=none)
                @store_deref (%81, %83) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A structure with an array member in an array: an element copied whole (the member"s elements by `deref_array` of a `load_const`, nir_lower_var_copies.c:51-91), a write at a run-time index under a constant one, reads at run-time indices. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute vec4 a_in; uniform int u_i; varying vec4 v_c; struct T { float f[2]; vec2 v; }; void main() { T t[2]; t[0].f[0] = a_in.x; t[0].f[1] = a_in.y; t[0].v = a_in.zw; t[1] = t[0]; t[1].f[u_i] = a_pos.x; v_c = vec4(t[u_i].v, t[1].f[0], t[0].f[u_i]); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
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
    32      %7 = load_const (0x00000000)
                 @store_deref (%6, %7 (0x0)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#3 (function_temp int)
    32      %9 = load_const (0x00000000)
                 @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#4 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#5 (function_temp int)
    32     %13 = load_const (0x00000000)
                 @store_deref (%12, %13 (0x0)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#6 (function_temp int)
    32     %15 = load_const (0x00000001)
                 @store_deref (%14, %15 (0x1)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#7 (function_temp int)
    32     %17 = load_const (0x00000000)
                 @store_deref (%16, %17 (0x0)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#8 (function_temp int)
    32     %19 = load_const (0x00000001)
                 @store_deref (%18, %19 (0x1)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#9 (function_temp int)
    32     %21 = load_const (0x00000000)
                 @store_deref (%20, %21 (0x0)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp (function_temp int)
    32     %23 = @load_deref (%22) (access=none)
    32     %24 = deref_var &const_temp#0 (function_temp int)
    32     %25 = @load_deref (%24) (access=none)
    32     %26 = deref_var &t (function_temp T[2])
    32     %27 = deref_array &(*%26)[%25] (function_temp T)  // &t[%25]
    32     %28 = deref_struct &%27->f (function_temp float[2])  // &t[%25].f
    32     %29 = deref_array &(*%28)[%23] (function_temp float)  // &t[%25].f[%23]
    32     %30 = deref_var &a_in (shader_in highp vec4)
    32x4   %31 = @load_deref (%30) (access=none)
    32     %32 = mov %31.x
                 @store_deref (%29, %32) (wrmask=x, access=none)
    32     %33 = deref_var &const_temp#1 (function_temp int)
    32     %34 = @load_deref (%33) (access=none)
    32     %35 = deref_var &const_temp#2 (function_temp int)
    32     %36 = @load_deref (%35) (access=none)
    32     %37 = deref_var &t (function_temp T[2])
    32     %38 = deref_array &(*%37)[%36] (function_temp T)  // &t[%36]
    32     %39 = deref_struct &%38->f (function_temp float[2])  // &t[%36].f
    32     %40 = deref_array &(*%39)[%34] (function_temp float)  // &t[%36].f[%34]
    32     %41 = deref_var &a_in (shader_in highp vec4)
    32x4   %42 = @load_deref (%41) (access=none)
    32     %43 = mov %42.y
                 @store_deref (%40, %43) (wrmask=x, access=none)
    32     %44 = deref_var &const_temp#3 (function_temp int)
    32     %45 = @load_deref (%44) (access=none)
    32     %46 = deref_var &t (function_temp T[2])
    32     %47 = deref_array &(*%46)[%45] (function_temp T)  // &t[%45]
    32     %48 = deref_struct &%47->v (function_temp vec2)  // &t[%45].v
    32     %49 = deref_var &a_in (shader_in highp vec4)
    32x4   %50 = @load_deref (%49) (access=none)
    32x2   %51 = mov %50.zw
                 @store_deref (%48, %51) (wrmask=xy, access=none)
    32     %52 = deref_var &const_temp#4 (function_temp int)
    32     %53 = @load_deref (%52) (access=none)
    32     %54 = deref_var &t (function_temp T[2])
    32     %55 = deref_array &(*%54)[%53] (function_temp T)  // &t[%53]
    32     %56 = deref_var &const_temp#5 (function_temp int)
    32     %57 = @load_deref (%56) (access=none)
    32     %58 = deref_var &t (function_temp T[2])
    32     %59 = deref_array &(*%58)[%57] (function_temp T)  // &t[%57]
    32     %60 = deref_struct &%59->f (function_temp float[2])  // &t[%57].f
    32     %61 = deref_struct &%55->f (function_temp float[2])  // &t[%53].f
    32     %62 = load_const (0x00000000 = 0.000000)
    32     %63 = deref_array &(*%60)[0] (function_temp float)  // &t[%57].f[0]
    32     %64 = load_const (0x00000000 = 0.000000)
    32     %65 = deref_array &(*%61)[0] (function_temp float)  // &t[%53].f[0]
    32     %66 = @load_deref (%63) (access=none)
                 @store_deref (%65, %66) (wrmask=x, access=none)
    32     %67 = load_const (0x00000001 = 0.000000)
    32     %68 = deref_array &(*%60)[1] (function_temp float)  // &t[%57].f[1]
    32     %69 = load_const (0x00000001 = 0.000000)
    32     %70 = deref_array &(*%61)[1] (function_temp float)  // &t[%53].f[1]
    32     %71 = @load_deref (%68) (access=none)
                 @store_deref (%70, %71) (wrmask=x, access=none)
    32     %72 = deref_struct &%59->v (function_temp vec2)  // &t[%57].v
    32     %73 = deref_struct &%55->v (function_temp vec2)  // &t[%53].v
    32x2   %74 = @load_deref (%72) (access=none)
                 @store_deref (%73, %74) (wrmask=xy, access=none)
    32     %75 = deref_var &u_i (uniform highp int)
    32     %76 = @load_deref (%75) (access=none)
    32     %77 = deref_var &const_temp#6 (function_temp int)
    32     %78 = @load_deref (%77) (access=none)
    32     %79 = deref_var &t (function_temp T[2])
    32     %80 = deref_array &(*%79)[%78] (function_temp T)  // &t[%78]
    32     %81 = deref_struct &%80->f (function_temp float[2])  // &t[%78].f
    32     %82 = deref_array &(*%81)[%76] (function_temp float)  // &t[%78].f[%76]
    32     %83 = deref_var &a_pos (shader_in highp vec4)
    32x4   %84 = @load_deref (%83) (access=none)
    32     %85 = mov %84.x
                 @store_deref (%82, %85) (wrmask=x, access=none)
    32     %86 = deref_var &vec_ctor (function_temp highp vec4)
    32     %87 = deref_var &u_i (uniform highp int)
    32     %88 = @load_deref (%87) (access=none)
    32     %89 = deref_var &t (function_temp T[2])
    32     %90 = deref_array &(*%89)[%88] (function_temp T)  // &t[%88]
    32     %91 = deref_struct &%90->v (function_temp vec2)  // &t[%88].v
    32x2   %92 = @load_deref (%91) (access=none)
    32x4   %93 = mov %92.xyxx
                 @store_deref (%86, %93) (wrmask=xy, access=none)
    32     %94 = deref_var &vec_ctor (function_temp highp vec4)
    32     %95 = deref_var &const_temp#7 (function_temp int)
    32     %96 = @load_deref (%95) (access=none)
    32     %97 = deref_var &const_temp#8 (function_temp int)
    32     %98 = @load_deref (%97) (access=none)
    32     %99 = deref_var &t (function_temp T[2])
    32    %100 = deref_array &(*%99)[%98] (function_temp T)  // &t[%98]
    32    %101 = deref_struct &%100->f (function_temp float[2])  // &t[%98].f
    32    %102 = deref_array &(*%101)[%96] (function_temp float)  // &t[%98].f[%96]
    32    %103 = @load_deref (%102) (access=none)
    32x4  %104 = mov %103.xxxx
                 @store_deref (%94, %104) (wrmask=z, access=none)
    32    %105 = deref_var &vec_ctor (function_temp highp vec4)
    32    %106 = deref_var &u_i (uniform highp int)
    32    %107 = @load_deref (%106) (access=none)
    32    %108 = deref_var &const_temp#9 (function_temp int)
    32    %109 = @load_deref (%108) (access=none)
    32    %110 = deref_var &t (function_temp T[2])
    32    %111 = deref_array &(*%110)[%109] (function_temp T)  // &t[%109]
    32    %112 = deref_struct &%111->f (function_temp float[2])  // &t[%109].f
    32    %113 = deref_array &(*%112)[%107] (function_temp float)  // &t[%109].f[%107]
    32    %114 = @load_deref (%113) (access=none)
    32x4  %115 = mov %114.xxxx
                 @store_deref (%105, %115) (wrmask=w, access=none)
    32    %116 = deref_var &v_c (shader_out highp vec4)
    32    %117 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %118 = @load_deref (%117) (access=none)
                 @store_deref (%116, %118) (wrmask=xyzw, access=none)
    32    %119 = deref_var &gl_Position (shader_out highp vec4)
    32    %120 = deref_var &a_pos (shader_in highp vec4)
    32x4  %121 = @load_deref (%120) (access=none)
                 @store_deref (%119, %121) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
",
    },
    Case {
        /* A highp matrix written by column, read at a run-time and a constant index. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform int u_i; varying vec4 v_c; void main() { mat2 m; m[0] = a_pos.xy; m[1] = a_pos.zw * 2.0; v_c = vec4(m[u_i], m[1]); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
                @store_deref (%4, %5 (2.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp (function_temp int)
    32     %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &m (function_temp highp mat2)
    32    %11 = deref_array &(*%10)[%9] (function_temp highp vec2)  // &m[%9]
    32    %12 = deref_var &a_pos (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x2  %14 = mov %13.xy
                @store_deref (%11, %14) (wrmask=xy, access=none)
    32    %15 = deref_var &const_temp#0 (function_temp int)
    32    %16 = @load_deref (%15) (access=none)
    32    %17 = deref_var &m (function_temp highp mat2)
    32    %18 = deref_array &(*%17)[%16] (function_temp highp vec2)  // &m[%16]
    32    %19 = deref_var &a_pos (shader_in highp vec4)
    32x4  %20 = @load_deref (%19) (access=none)
    32x2  %21 = mov %20.zw
    32    %22 = deref_var &const_temp#1 (function_temp float)
    32    %23 = @load_deref (%22) (access=none)
    32x2  %24 = fmul %21, %23.xx
                @store_deref (%18, %24) (wrmask=xy, access=none)
    32    %25 = deref_var &vec_ctor (function_temp highp vec4)
    32    %26 = deref_var &u_i (uniform highp int)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &m (function_temp highp mat2)
    32    %29 = deref_array &(*%28)[%27] (function_temp highp vec2)  // &m[%27]
    32x2  %30 = @load_deref (%29) (access=none)
    32x4  %31 = mov %30.xyxx
                @store_deref (%25, %31) (wrmask=xy, access=none)
    32    %32 = deref_var &vec_ctor (function_temp highp vec4)
    32    %33 = deref_var &const_temp#2 (function_temp int)
    32    %34 = @load_deref (%33) (access=none)
    32    %35 = deref_var &m (function_temp highp mat2)
    32    %36 = deref_array &(*%35)[%34] (function_temp highp vec2)  // &m[%34]
    32x2  %37 = @load_deref (%36) (access=none)
    32x4  %38 = mov %37.xxxy
                @store_deref (%32, %38) (wrmask=zw, access=none)
    32    %39 = deref_var &v_c (shader_out highp vec4)
    32    %40 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %41 = @load_deref (%40) (access=none)
                @store_deref (%39, %41) (wrmask=xyzw, access=none)
    32    %42 = deref_var &gl_Position (shader_out highp vec4)
    32    %43 = deref_var &a_pos (shader_in highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
                @store_deref (%42, %44) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A matrix local declared with an operation of `const` global matrices: the operation is a constant
         * expression (the globals' constant values, `Origin::Column { konst }`), so the local's constant
         * initializer is the folded matrix, stored first, column by column, with main's own locals'
         * (mat_ctor.rs); the operation itself is built in the body. Mesa 26.2.1 print_fs, the dump before
         * nir_lower_vars_to_ssa. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; const highp mat2 in0 = mat2(0.6, 0.7, -1.0, 0.4); const highp mat2 in1 = mat2(-0.5, 0.7, -0.4, -0.8); uniform float u_s; void main() { highp mat2 r = in0 / in1; gl_FragColor = vec4(r[0], r[1]); }",
        partner: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
    block b0:    // preds:
    32      %0 = deref_var &r (function_temp highp mat2)
    32      %1 = load_const (0x00000000 = 0.000000)
    32      %2 = deref_array &(*%0)[0] (function_temp highp vec2)  // &r[0]
    32x2    %3 = load_const (0xbf99999a, 0x3f800000) = (-1.200000, 1.000000)
                 @store_deref (%2, %3 (-1.200000, 1.000000)) (wrmask=xy, access=none)
    32      %4 = load_const (0x00000001 = 0.000000)
    32      %5 = deref_array &(*%0)[1] (function_temp highp vec2)  // &r[1]
    32x2    %6 = load_const (0x40200000, 0xbf000000) = (2.500000, -0.500000)
                 @store_deref (%5, %6 (2.500000, -0.500000)) (wrmask=xy, access=none)
    32      %7 = deref_var &const_temp (function_temp int)
    32      %8 = load_const (0x00000000)
                 @store_deref (%7, %8 (0x0)) (wrmask=x, access=none)
    32      %9 = deref_var &const_temp#0 (function_temp int)
    32     %10 = load_const (0x00000000)
                 @store_deref (%9, %10 (0x0)) (wrmask=x, access=none)
    32     %11 = deref_var &const_temp#1 (function_temp int)
    32     %12 = load_const (0x00000000)
                 @store_deref (%11, %12 (0x0)) (wrmask=x, access=none)
    32     %13 = deref_var &const_temp#2 (function_temp int)
    32     %14 = load_const (0x00000001)
                 @store_deref (%13, %14 (0x1)) (wrmask=x, access=none)
    32     %15 = deref_var &const_temp#3 (function_temp int)
    32     %16 = load_const (0x00000001)
                 @store_deref (%15, %16 (0x1)) (wrmask=x, access=none)
    32     %17 = deref_var &const_temp#4 (function_temp int)
    32     %18 = load_const (0x00000001)
                 @store_deref (%17, %18 (0x1)) (wrmask=x, access=none)
    32     %19 = deref_var &const_temp#5 (function_temp int)
    32     %20 = load_const (0x00000000)
                 @store_deref (%19, %20 (0x0)) (wrmask=x, access=none)
    32     %21 = deref_var &const_temp#6 (function_temp int)
    32     %22 = load_const (0x00000001)
                 @store_deref (%21, %22 (0x1)) (wrmask=x, access=none)
    32     %23 = deref_var &in0 (function_temp highp mat2)
    32     %24 = load_const (0x00000000 = 0.000000)
    32     %25 = deref_array &(*%23)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %26 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%25, %26 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %27 = load_const (0x00000001 = 0.000000)
    32     %28 = deref_array &(*%23)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %29 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%28, %29 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %30 = deref_var &in1 (function_temp highp mat2)
    32     %31 = load_const (0x00000000 = 0.000000)
    32     %32 = deref_array &(*%30)[0] (function_temp highp vec2)  // &in1[0]
    32x2   %33 = load_const (0xbf000000, 0x3f333333) = (-0.500000, 0.700000)
                 @store_deref (%32, %33 (-0.500000, 0.700000)) (wrmask=xy, access=none)
    32     %34 = load_const (0x00000001 = 0.000000)
    32     %35 = deref_array &(*%30)[1] (function_temp highp vec2)  // &in1[1]
    32x2   %36 = load_const (0xbecccccd, 0xbf4ccccd) = (-0.400000, -0.800000)
                 @store_deref (%35, %36 (-0.400000, -0.800000)) (wrmask=xy, access=none)
    32     %37 = deref_var &const_temp#9 (function_temp mat2)
    32     %38 = load_const (0x00000000 = 0.000000)
    32     %39 = deref_array &(*%37)[0] (function_temp vec2)  // &const_temp#9[0]
    32x2   %40 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%39, %40 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %41 = load_const (0x00000001 = 0.000000)
    32     %42 = deref_array &(*%37)[1] (function_temp vec2)  // &const_temp#9[1]
    32x2   %43 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%42, %43 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %44 = deref_var &const_temp#10 (function_temp mat2)
    32     %45 = load_const (0x00000000 = 0.000000)
    32     %46 = deref_array &(*%44)[0] (function_temp vec2)  // &const_temp#10[0]
    32x2   %47 = load_const (0xbf000000, 0x3f333333) = (-0.500000, 0.700000)
                 @store_deref (%46, %47 (-0.500000, 0.700000)) (wrmask=xy, access=none)
    32     %48 = load_const (0x00000001 = 0.000000)
    32     %49 = deref_array &(*%44)[1] (function_temp vec2)  // &const_temp#10[1]
    32x2   %50 = load_const (0xbecccccd, 0xbf4ccccd) = (-0.400000, -0.800000)
                 @store_deref (%49, %50 (-0.400000, -0.800000)) (wrmask=xy, access=none)
    32     %51 = deref_var &assignment_tmp#8 (function_temp mat2)
    32     %52 = deref_var &const_temp#9 (function_temp mat2)
    32     %53 = load_const (0x00000000 = 0.000000)
    32     %54 = deref_array &(*%52)[0] (function_temp vec2)  // &const_temp#9[0]
    32     %55 = load_const (0x00000000 = 0.000000)
    32     %56 = deref_array &(*%51)[0] (function_temp vec2)  // &assignment_tmp#8[0]
    32x2   %57 = @load_deref (%54) (access=none)
                 @store_deref (%56, %57) (wrmask=xy, access=none)
    32     %58 = load_const (0x00000001 = 0.000000)
    32     %59 = deref_array &(*%52)[1] (function_temp vec2)  // &const_temp#9[1]
    32     %60 = load_const (0x00000001 = 0.000000)
    32     %61 = deref_array &(*%51)[1] (function_temp vec2)  // &assignment_tmp#8[1]
    32x2   %62 = @load_deref (%59) (access=none)
                 @store_deref (%61, %62) (wrmask=xy, access=none)
    32     %63 = deref_var &in0 (function_temp highp mat2)
    32     %64 = deref_var &assignment_tmp#8 (function_temp mat2)
    32     %65 = load_const (0x00000000 = 0.000000)
    32     %66 = deref_array &(*%64)[0] (function_temp vec2)  // &assignment_tmp#8[0]
    32     %67 = load_const (0x00000000 = 0.000000)
    32     %68 = deref_array &(*%63)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %69 = @load_deref (%66) (access=none)
                 @store_deref (%68, %69) (wrmask=xy, access=none)
    32     %70 = load_const (0x00000001 = 0.000000)
    32     %71 = deref_array &(*%64)[1] (function_temp vec2)  // &assignment_tmp#8[1]
    32     %72 = load_const (0x00000001 = 0.000000)
    32     %73 = deref_array &(*%63)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %74 = @load_deref (%71) (access=none)
                 @store_deref (%73, %74) (wrmask=xy, access=none)
    32     %75 = deref_var &assignment_tmp#7 (function_temp mat2)
    32     %76 = deref_var &const_temp#10 (function_temp mat2)
    32     %77 = load_const (0x00000000 = 0.000000)
    32     %78 = deref_array &(*%76)[0] (function_temp vec2)  // &const_temp#10[0]
    32     %79 = load_const (0x00000000 = 0.000000)
    32     %80 = deref_array &(*%75)[0] (function_temp vec2)  // &assignment_tmp#7[0]
    32x2   %81 = @load_deref (%78) (access=none)
                 @store_deref (%80, %81) (wrmask=xy, access=none)
    32     %82 = load_const (0x00000001 = 0.000000)
    32     %83 = deref_array &(*%76)[1] (function_temp vec2)  // &const_temp#10[1]
    32     %84 = load_const (0x00000001 = 0.000000)
    32     %85 = deref_array &(*%75)[1] (function_temp vec2)  // &assignment_tmp#7[1]
    32x2   %86 = @load_deref (%83) (access=none)
                 @store_deref (%85, %86) (wrmask=xy, access=none)
    32     %87 = deref_var &in1 (function_temp highp mat2)
    32     %88 = deref_var &assignment_tmp#7 (function_temp mat2)
    32     %89 = load_const (0x00000000 = 0.000000)
    32     %90 = deref_array &(*%88)[0] (function_temp vec2)  // &assignment_tmp#7[0]
    32     %91 = load_const (0x00000000 = 0.000000)
    32     %92 = deref_array &(*%87)[0] (function_temp highp vec2)  // &in1[0]
    32x2   %93 = @load_deref (%90) (access=none)
                 @store_deref (%92, %93) (wrmask=xy, access=none)
    32     %94 = load_const (0x00000001 = 0.000000)
    32     %95 = deref_array &(*%88)[1] (function_temp vec2)  // &assignment_tmp#7[1]
    32     %96 = load_const (0x00000001 = 0.000000)
    32     %97 = deref_array &(*%87)[1] (function_temp highp vec2)  // &in1[1]
    32x2   %98 = @load_deref (%95) (access=none)
                 @store_deref (%97, %98) (wrmask=xy, access=none)
    32     %99 = deref_var &const_temp (function_temp int)
    32    %100 = @load_deref (%99) (access=none)
    32    %101 = deref_var &flattening_tmp (function_temp mat2)
    32    %102 = deref_array &(*%101)[%100] (function_temp vec2)  // &flattening_tmp[%100]
    32    %103 = deref_var &const_temp#0 (function_temp int)
    32    %104 = @load_deref (%103) (access=none)
    32    %105 = deref_var &in0 (function_temp highp mat2)
    32    %106 = deref_array &(*%105)[%104] (function_temp highp vec2)  // &in0[%104]
    32x2  %107 = @load_deref (%106) (access=none)
    32    %108 = deref_var &const_temp#1 (function_temp int)
    32    %109 = @load_deref (%108) (access=none)
    32    %110 = deref_var &in1 (function_temp highp mat2)
    32    %111 = deref_array &(*%110)[%109] (function_temp highp vec2)  // &in1[%109]
    32x2  %112 = @load_deref (%111) (access=none)
    32x2  %113 = fdiv %107, %112
                 @store_deref (%102, %113) (wrmask=xy, access=none)
    32    %114 = deref_var &const_temp#2 (function_temp int)
    32    %115 = @load_deref (%114) (access=none)
    32    %116 = deref_var &flattening_tmp (function_temp mat2)
    32    %117 = deref_array &(*%116)[%115] (function_temp vec2)  // &flattening_tmp[%115]
    32    %118 = deref_var &const_temp#3 (function_temp int)
    32    %119 = @load_deref (%118) (access=none)
    32    %120 = deref_var &in0 (function_temp highp mat2)
    32    %121 = deref_array &(*%120)[%119] (function_temp highp vec2)  // &in0[%119]
    32x2  %122 = @load_deref (%121) (access=none)
    32    %123 = deref_var &const_temp#4 (function_temp int)
    32    %124 = @load_deref (%123) (access=none)
    32    %125 = deref_var &in1 (function_temp highp mat2)
    32    %126 = deref_array &(*%125)[%124] (function_temp highp vec2)  // &in1[%124]
    32x2  %127 = @load_deref (%126) (access=none)
    32x2  %128 = fdiv %122, %127
                 @store_deref (%117, %128) (wrmask=xy, access=none)
    32    %129 = deref_var &r (function_temp highp mat2)
    32    %130 = deref_var &flattening_tmp (function_temp mat2)
    32    %131 = load_const (0x00000000 = 0.000000)
    32    %132 = deref_array &(*%130)[0] (function_temp vec2)  // &flattening_tmp[0]
    32    %133 = load_const (0x00000000 = 0.000000)
    32    %134 = deref_array &(*%129)[0] (function_temp highp vec2)  // &r[0]
    32x2  %135 = @load_deref (%132) (access=none)
                 @store_deref (%134, %135) (wrmask=xy, access=none)
    32    %136 = load_const (0x00000001 = 0.000000)
    32    %137 = deref_array &(*%130)[1] (function_temp vec2)  // &flattening_tmp[1]
    32    %138 = load_const (0x00000001 = 0.000000)
    32    %139 = deref_array &(*%129)[1] (function_temp highp vec2)  // &r[1]
    32x2  %140 = @load_deref (%137) (access=none)
                 @store_deref (%139, %140) (wrmask=xy, access=none)
    32    %141 = deref_var &vec_ctor (function_temp highp vec4)
    32    %142 = deref_var &const_temp#5 (function_temp int)
    32    %143 = @load_deref (%142) (access=none)
    32    %144 = deref_var &r (function_temp highp mat2)
    32    %145 = deref_array &(*%144)[%143] (function_temp highp vec2)  // &r[%143]
    32x2  %146 = @load_deref (%145) (access=none)
    32x4  %147 = mov %146.xyxx
                 @store_deref (%141, %147) (wrmask=xy, access=none)
    32    %148 = deref_var &vec_ctor (function_temp highp vec4)
    32    %149 = deref_var &const_temp#6 (function_temp int)
    32    %150 = @load_deref (%149) (access=none)
    32    %151 = deref_var &r (function_temp highp mat2)
    32    %152 = deref_array &(*%151)[%150] (function_temp highp vec2)  // &r[%150]
    32x2  %153 = @load_deref (%152) (access=none)
    32x4  %154 = mov %153.xxxy
                 @store_deref (%148, %154) (wrmask=zw, access=none)
    32    %155 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %156 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %157 = @load_deref (%156) (access=none)
                 @store_deref (%155, %157) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}

",
    },
    Case {
        /* Global matrices of constants: their constant initializers after main"s own, then each one"s
         * `const_temp` initializer and the copies `assignment_tmp = const_temp; g = assignment_tmp`, column by
         * column (mat_ctor.rs). */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; const highp mat2 in0 = mat2(0.6, 0.7, -1.0, 0.4); uniform highp float u_s; const highp mat2 in1 = mat2(-0.5, 0.7, -0.4, -0.8); void main() { highp mat2 r = in0 * u_s; highp mat2 q = in1 + r; gl_FragColor = vec4(r[0] + q[1], q[0]); }",
        partner: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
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
    32      %8 = deref_var &const_temp#5 (function_temp int)
    32      %9 = load_const (0x00000000)
                 @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#6 (function_temp int)
    32     %11 = load_const (0x00000000)
                 @store_deref (%10, %11 (0x0)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#7 (function_temp int)
    32     %13 = load_const (0x00000000)
                 @store_deref (%12, %13 (0x0)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#8 (function_temp int)
    32     %15 = load_const (0x00000001)
                 @store_deref (%14, %15 (0x1)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#9 (function_temp int)
    32     %17 = load_const (0x00000001)
                 @store_deref (%16, %17 (0x1)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#10 (function_temp int)
    32     %19 = load_const (0x00000001)
                 @store_deref (%18, %19 (0x1)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#11 (function_temp int)
    32     %21 = load_const (0x00000000)
                 @store_deref (%20, %21 (0x0)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#12 (function_temp int)
    32     %23 = load_const (0x00000001)
                 @store_deref (%22, %23 (0x1)) (wrmask=x, access=none)
    32     %24 = deref_var &const_temp#13 (function_temp int)
    32     %25 = load_const (0x00000000)
                 @store_deref (%24, %25 (0x0)) (wrmask=x, access=none)
    32     %26 = deref_var &in0 (function_temp highp mat2)
    32     %27 = load_const (0x00000000 = 0.000000)
    32     %28 = deref_array &(*%26)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %29 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%28, %29 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %30 = load_const (0x00000001 = 0.000000)
    32     %31 = deref_array &(*%26)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %32 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%31, %32 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %33 = deref_var &in1 (function_temp highp mat2)
    32     %34 = load_const (0x00000000 = 0.000000)
    32     %35 = deref_array &(*%33)[0] (function_temp highp vec2)  // &in1[0]
    32x2   %36 = load_const (0xbf000000, 0x3f333333) = (-0.500000, 0.700000)
                 @store_deref (%35, %36 (-0.500000, 0.700000)) (wrmask=xy, access=none)
    32     %37 = load_const (0x00000001 = 0.000000)
    32     %38 = deref_array &(*%33)[1] (function_temp highp vec2)  // &in1[1]
    32x2   %39 = load_const (0xbecccccd, 0xbf4ccccd) = (-0.400000, -0.800000)
                 @store_deref (%38, %39 (-0.400000, -0.800000)) (wrmask=xy, access=none)
    32     %40 = deref_var &const_temp#16 (function_temp mat2)
    32     %41 = load_const (0x00000000 = 0.000000)
    32     %42 = deref_array &(*%40)[0] (function_temp vec2)  // &const_temp#16[0]
    32x2   %43 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%42, %43 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %44 = load_const (0x00000001 = 0.000000)
    32     %45 = deref_array &(*%40)[1] (function_temp vec2)  // &const_temp#16[1]
    32x2   %46 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%45, %46 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %47 = deref_var &const_temp#17 (function_temp mat2)
    32     %48 = load_const (0x00000000 = 0.000000)
    32     %49 = deref_array &(*%47)[0] (function_temp vec2)  // &const_temp#17[0]
    32x2   %50 = load_const (0xbf000000, 0x3f333333) = (-0.500000, 0.700000)
                 @store_deref (%49, %50 (-0.500000, 0.700000)) (wrmask=xy, access=none)
    32     %51 = load_const (0x00000001 = 0.000000)
    32     %52 = deref_array &(*%47)[1] (function_temp vec2)  // &const_temp#17[1]
    32x2   %53 = load_const (0xbecccccd, 0xbf4ccccd) = (-0.400000, -0.800000)
                 @store_deref (%52, %53 (-0.400000, -0.800000)) (wrmask=xy, access=none)
    32     %54 = deref_var &assignment_tmp#15 (function_temp mat2)
    32     %55 = deref_var &const_temp#16 (function_temp mat2)
    32     %56 = load_const (0x00000000 = 0.000000)
    32     %57 = deref_array &(*%55)[0] (function_temp vec2)  // &const_temp#16[0]
    32     %58 = load_const (0x00000000 = 0.000000)
    32     %59 = deref_array &(*%54)[0] (function_temp vec2)  // &assignment_tmp#15[0]
    32x2   %60 = @load_deref (%57) (access=none)
                 @store_deref (%59, %60) (wrmask=xy, access=none)
    32     %61 = load_const (0x00000001 = 0.000000)
    32     %62 = deref_array &(*%55)[1] (function_temp vec2)  // &const_temp#16[1]
    32     %63 = load_const (0x00000001 = 0.000000)
    32     %64 = deref_array &(*%54)[1] (function_temp vec2)  // &assignment_tmp#15[1]
    32x2   %65 = @load_deref (%62) (access=none)
                 @store_deref (%64, %65) (wrmask=xy, access=none)
    32     %66 = deref_var &in0 (function_temp highp mat2)
    32     %67 = deref_var &assignment_tmp#15 (function_temp mat2)
    32     %68 = load_const (0x00000000 = 0.000000)
    32     %69 = deref_array &(*%67)[0] (function_temp vec2)  // &assignment_tmp#15[0]
    32     %70 = load_const (0x00000000 = 0.000000)
    32     %71 = deref_array &(*%66)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %72 = @load_deref (%69) (access=none)
                 @store_deref (%71, %72) (wrmask=xy, access=none)
    32     %73 = load_const (0x00000001 = 0.000000)
    32     %74 = deref_array &(*%67)[1] (function_temp vec2)  // &assignment_tmp#15[1]
    32     %75 = load_const (0x00000001 = 0.000000)
    32     %76 = deref_array &(*%66)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %77 = @load_deref (%74) (access=none)
                 @store_deref (%76, %77) (wrmask=xy, access=none)
    32     %78 = deref_var &assignment_tmp#14 (function_temp mat2)
    32     %79 = deref_var &const_temp#17 (function_temp mat2)
    32     %80 = load_const (0x00000000 = 0.000000)
    32     %81 = deref_array &(*%79)[0] (function_temp vec2)  // &const_temp#17[0]
    32     %82 = load_const (0x00000000 = 0.000000)
    32     %83 = deref_array &(*%78)[0] (function_temp vec2)  // &assignment_tmp#14[0]
    32x2   %84 = @load_deref (%81) (access=none)
                 @store_deref (%83, %84) (wrmask=xy, access=none)
    32     %85 = load_const (0x00000001 = 0.000000)
    32     %86 = deref_array &(*%79)[1] (function_temp vec2)  // &const_temp#17[1]
    32     %87 = load_const (0x00000001 = 0.000000)
    32     %88 = deref_array &(*%78)[1] (function_temp vec2)  // &assignment_tmp#14[1]
    32x2   %89 = @load_deref (%86) (access=none)
                 @store_deref (%88, %89) (wrmask=xy, access=none)
    32     %90 = deref_var &in1 (function_temp highp mat2)
    32     %91 = deref_var &assignment_tmp#14 (function_temp mat2)
    32     %92 = load_const (0x00000000 = 0.000000)
    32     %93 = deref_array &(*%91)[0] (function_temp vec2)  // &assignment_tmp#14[0]
    32     %94 = load_const (0x00000000 = 0.000000)
    32     %95 = deref_array &(*%90)[0] (function_temp highp vec2)  // &in1[0]
    32x2   %96 = @load_deref (%93) (access=none)
                 @store_deref (%95, %96) (wrmask=xy, access=none)
    32     %97 = load_const (0x00000001 = 0.000000)
    32     %98 = deref_array &(*%91)[1] (function_temp vec2)  // &assignment_tmp#14[1]
    32     %99 = load_const (0x00000001 = 0.000000)
    32    %100 = deref_array &(*%90)[1] (function_temp highp vec2)  // &in1[1]
    32x2  %101 = @load_deref (%98) (access=none)
                 @store_deref (%100, %101) (wrmask=xy, access=none)
    32    %102 = deref_var &const_temp (function_temp int)
    32    %103 = @load_deref (%102) (access=none)
    32    %104 = deref_var &flattening_tmp (function_temp mat2)
    32    %105 = deref_array &(*%104)[%103] (function_temp vec2)  // &flattening_tmp[%103]
    32    %106 = deref_var &const_temp#0 (function_temp int)
    32    %107 = @load_deref (%106) (access=none)
    32    %108 = deref_var &in0 (function_temp highp mat2)
    32    %109 = deref_array &(*%108)[%107] (function_temp highp vec2)  // &in0[%107]
    32x2  %110 = @load_deref (%109) (access=none)
    32    %111 = deref_var &u_s (uniform highp float)
    32    %112 = @load_deref (%111) (access=none)
    32x2  %113 = fmul %110, %112.xx
                 @store_deref (%105, %113) (wrmask=xy, access=none)
    32    %114 = deref_var &const_temp#1 (function_temp int)
    32    %115 = @load_deref (%114) (access=none)
    32    %116 = deref_var &flattening_tmp (function_temp mat2)
    32    %117 = deref_array &(*%116)[%115] (function_temp vec2)  // &flattening_tmp[%115]
    32    %118 = deref_var &const_temp#2 (function_temp int)
    32    %119 = @load_deref (%118) (access=none)
    32    %120 = deref_var &in0 (function_temp highp mat2)
    32    %121 = deref_array &(*%120)[%119] (function_temp highp vec2)  // &in0[%119]
    32x2  %122 = @load_deref (%121) (access=none)
    32    %123 = deref_var &u_s (uniform highp float)
    32    %124 = @load_deref (%123) (access=none)
    32x2  %125 = fmul %122, %124.xx
                 @store_deref (%117, %125) (wrmask=xy, access=none)
    32    %126 = deref_var &r (function_temp highp mat2)
    32    %127 = deref_var &flattening_tmp (function_temp mat2)
    32    %128 = load_const (0x00000000 = 0.000000)
    32    %129 = deref_array &(*%127)[0] (function_temp vec2)  // &flattening_tmp[0]
    32    %130 = load_const (0x00000000 = 0.000000)
    32    %131 = deref_array &(*%126)[0] (function_temp highp vec2)  // &r[0]
    32x2  %132 = @load_deref (%129) (access=none)
                 @store_deref (%131, %132) (wrmask=xy, access=none)
    32    %133 = load_const (0x00000001 = 0.000000)
    32    %134 = deref_array &(*%127)[1] (function_temp vec2)  // &flattening_tmp[1]
    32    %135 = load_const (0x00000001 = 0.000000)
    32    %136 = deref_array &(*%126)[1] (function_temp highp vec2)  // &r[1]
    32x2  %137 = @load_deref (%134) (access=none)
                 @store_deref (%136, %137) (wrmask=xy, access=none)
    32    %138 = deref_var &const_temp#5 (function_temp int)
    32    %139 = @load_deref (%138) (access=none)
    32    %140 = deref_var &flattening_tmp#4 (function_temp mat2)
    32    %141 = deref_array &(*%140)[%139] (function_temp vec2)  // &flattening_tmp#4[%139]
    32    %142 = deref_var &const_temp#6 (function_temp int)
    32    %143 = @load_deref (%142) (access=none)
    32    %144 = deref_var &in1 (function_temp highp mat2)
    32    %145 = deref_array &(*%144)[%143] (function_temp highp vec2)  // &in1[%143]
    32x2  %146 = @load_deref (%145) (access=none)
    32    %147 = deref_var &const_temp#7 (function_temp int)
    32    %148 = @load_deref (%147) (access=none)
    32    %149 = deref_var &r (function_temp highp mat2)
    32    %150 = deref_array &(*%149)[%148] (function_temp highp vec2)  // &r[%148]
    32x2  %151 = @load_deref (%150) (access=none)
    32x2  %152 = fadd %146, %151
                 @store_deref (%141, %152) (wrmask=xy, access=none)
    32    %153 = deref_var &const_temp#8 (function_temp int)
    32    %154 = @load_deref (%153) (access=none)
    32    %155 = deref_var &flattening_tmp#4 (function_temp mat2)
    32    %156 = deref_array &(*%155)[%154] (function_temp vec2)  // &flattening_tmp#4[%154]
    32    %157 = deref_var &const_temp#9 (function_temp int)
    32    %158 = @load_deref (%157) (access=none)
    32    %159 = deref_var &in1 (function_temp highp mat2)
    32    %160 = deref_array &(*%159)[%158] (function_temp highp vec2)  // &in1[%158]
    32x2  %161 = @load_deref (%160) (access=none)
    32    %162 = deref_var &const_temp#10 (function_temp int)
    32    %163 = @load_deref (%162) (access=none)
    32    %164 = deref_var &r (function_temp highp mat2)
    32    %165 = deref_array &(*%164)[%163] (function_temp highp vec2)  // &r[%163]
    32x2  %166 = @load_deref (%165) (access=none)
    32x2  %167 = fadd %161, %166
                 @store_deref (%156, %167) (wrmask=xy, access=none)
    32    %168 = deref_var &q (function_temp highp mat2)
    32    %169 = deref_var &flattening_tmp#4 (function_temp mat2)
    32    %170 = load_const (0x00000000 = 0.000000)
    32    %171 = deref_array &(*%169)[0] (function_temp vec2)  // &flattening_tmp#4[0]
    32    %172 = load_const (0x00000000 = 0.000000)
    32    %173 = deref_array &(*%168)[0] (function_temp highp vec2)  // &q[0]
    32x2  %174 = @load_deref (%171) (access=none)
                 @store_deref (%173, %174) (wrmask=xy, access=none)
    32    %175 = load_const (0x00000001 = 0.000000)
    32    %176 = deref_array &(*%169)[1] (function_temp vec2)  // &flattening_tmp#4[1]
    32    %177 = load_const (0x00000001 = 0.000000)
    32    %178 = deref_array &(*%168)[1] (function_temp highp vec2)  // &q[1]
    32x2  %179 = @load_deref (%176) (access=none)
                 @store_deref (%178, %179) (wrmask=xy, access=none)
    32    %180 = deref_var &vec_ctor (function_temp highp vec4)
    32    %181 = deref_var &const_temp#11 (function_temp int)
    32    %182 = @load_deref (%181) (access=none)
    32    %183 = deref_var &r (function_temp highp mat2)
    32    %184 = deref_array &(*%183)[%182] (function_temp highp vec2)  // &r[%182]
    32x2  %185 = @load_deref (%184) (access=none)
    32    %186 = deref_var &const_temp#12 (function_temp int)
    32    %187 = @load_deref (%186) (access=none)
    32    %188 = deref_var &q (function_temp highp mat2)
    32    %189 = deref_array &(*%188)[%187] (function_temp highp vec2)  // &q[%187]
    32x2  %190 = @load_deref (%189) (access=none)
    32x2  %191 = fadd %185, %190
    32x4  %192 = mov %191.xyxx
                 @store_deref (%180, %192) (wrmask=xy, access=none)
    32    %193 = deref_var &vec_ctor (function_temp highp vec4)
    32    %194 = deref_var &const_temp#13 (function_temp int)
    32    %195 = @load_deref (%194) (access=none)
    32    %196 = deref_var &q (function_temp highp mat2)
    32    %197 = deref_array &(*%196)[%195] (function_temp highp vec2)  // &q[%195]
    32x2  %198 = @load_deref (%197) (access=none)
    32x4  %199 = mov %198.xxxy
                 @store_deref (%193, %199) (wrmask=zw, access=none)
    32    %200 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %201 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %202 = @load_deref (%201) (access=none)
                 @store_deref (%200, %202) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
",
    },
];

#[test]
fn arrays_and_structures_are_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(c.partner)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// An array varying is one variable of the array type in both stages,
/// as Mesa's `ssa` print declares it (nir_print.c:1014-1028 names the
/// element's components).
#[test]
fn an_array_varying_is_one_variable() {
    let (vs, fs) = (CASES[2].src, CASES[3].src);
    let (decls, _) = nir_texts(SHC_STAGE_VERTEX, vs, Some(fs)).expect("translated");
    assert!(
        decls.contains("decl_var shader_out INTERP_MODE_NONE none highp vec2[3] v (VARYING_SLOT_VAR0.xy, 0, 0)\n"),
        "{decls}"
    );
    let (decls, _) = nir_texts(SHC_STAGE_FRAGMENT, fs, Some(vs)).expect("translated");
    assert!(
        decls.contains("decl_var shader_in INTERP_MODE_NONE none highp vec2[3] v (VARYING_SLOT_VAR0.xy, 0, 0)\n"),
        "{decls}"
    );
}

/// What the module does not say, or what is not built, is refused by
/// name.
#[test]
fn array_shapes_outside_the_rules_are_refused_by_name() {
    let vs = |body: &str| {
        std::format!(
            "attribute vec4 a_pos; uniform int u_i; varying vec4 v_c; void main() {{ float arr[2]; {body} gl_Position = a_pos; }}"
        )
    };
    let cases: &[(&str, &str)] = &[
        (
            "arr[0] = a_pos.x; arr[1] = a_pos.y; v_c = vec4(arr[int(floor(a_pos.z))]);",
            "a run-time index that is an expression of a form not built",
        ),
        ("arr[0] = a_pos.x; arr[1] = a_pos.y; v_c = a_pos;", "an array or structure local never read"),
    ];
    for (body, want) in cases {
        let src = vs(body);
        match nir_text(SHC_STAGE_VERTEX, &src, Some(CASES[0].partner)) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}
/// A global matrix of constants read where GLSL folds a `const` one and
/// the value is not computed here is refused by name.
#[test]
fn global_matrix_reads_glsl_folds_are_refused_by_name() {
    let fs = |body: &str| {
        std::format!(
            "precision highp float; const highp mat2 in0 = mat2(0.6, 0.7, -1.0, 0.4); \
             const highp mat2 in1 = mat2(-0.5, 0.7, -0.4, -0.8); uniform float u_s; void main() {{ {body} }}"
        )
    };
    let cases: &[(&str, &str)] = &[
        /* a product of two `const` globals and a vector as a declaration's initializer: its constant
         * initializer is GLSL's `(in0 * in1) * v`, which the IR computes as `in0 * (in1 * v)`
         * (glsl_const.rs `mat_term`) */
        ("highp vec2 r = in0 * in1 * vec2(0.5, 0.25); gl_FragColor = vec4(r, r);", "a matrix product"),
        (
            "highp mat2 r = in1 * u_s; gl_FragColor = vec4(in0[1], r[0] + r[1]);",
            /* `vec4(in0[1], ..)`: the column of a `const` global is a
             * constant expression GLSL evaluates (glsl_const.rs), so
             * nothing reads `in0` any more and GLSL's dead code removes
             * its assignments */
            "a matrix local never read",
        ),
    ];
    for (body, want) in cases {
        let src = fs(body);
        match nir_text(SHC_STAGE_FRAGMENT, &src, Some("attribute vec4 a_pos; void main() { gl_Position = a_pos; }")) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}

/// The structure shapes not built are refused by name. (A constructor of
/// constants, `S s = S(1.0, vec2(2.0));`, is taken:
/// tests/mali_snir_aggconst.rs.)
#[test]
fn structure_shapes_outside_the_rules_are_refused_by_name() {
    let vs = |body: &str| {
        std::format!(
            "attribute vec4 a_pos; uniform int u_i; varying vec4 v_c; struct S {{ float a; vec2 b; }}; \
             struct N {{ float c; S s; }}; void main() {{ {body} gl_Position = a_pos; }}"
        )
    };
    let cases: &[(&str, &str)] = &[
        (
            "S r = S(a_pos.x, a_pos.yz); S s = r; S t; t = s; v_c = vec4(t.a, r.a, 0.0, 0.0);",
            "a structure assigned whole once from a variable or an expression and copied whole once",
        ),
        (
            "S s = S(a_pos.x, a_pos.yz); float k = 0.0; if (u_i > 0) k = 1.0; S t; t = s; v_c = vec4(t.a, k, 0.0, 0.0);",
            "a structure assigned whole once and copied whole once after control flow",
        ),
    ];
    for (body, want) in cases {
        let src = vs(body);
        match nir_text(SHC_STAGE_VERTEX, &src, Some(CASES[0].partner)) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}

/// A structure constructor whose last argument is a structure's
/// constructor, and one whose argument is a structure variable: GLSL
/// assigns the argument's own `record_ctor` first, then every field of the
/// outer one in order, a structure field as a copy of the argument's
/// `record_ctor` or of the variable (ast_function.cpp:1965-1992).
#[test]
fn a_structure_argument_is_copied_into_its_field() {
    let vs = |body: &str| {
        std::format!(
            "attribute vec4 a_pos; varying vec4 v_c; struct S {{ float a; vec2 b; }}; \
             struct N {{ float c; S s; }}; struct M {{ S s; float c; }}; void main() {{ {body} gl_Position = a_pos; }}"
        )
    };
    let text = |body: &str| nir_text(SHC_STAGE_VERTEX, &vs(body), Some(CASES[0].partner)).expect("the path takes it");
    let order = |t: &str, xs: &[&str]| {
        let mut at = 0;
        for x in xs {
            at += t[at..].find(x).unwrap_or_else(|| panic!("`{x}` in its order:\n{t}"));
        }
    };
    /* the argument's constructor, then the plain field with its value,
     * then the copy of the argument's record_ctor, then the variable's */
    let t = text("N n = N(a_pos.w * 2.0, S(a_pos.x, a_pos.yz)); v_c = vec4(n.c, n.s.a, n.s.b);");
    order(
        &t,
        &[
            "&record_ctor.a",
            "&record_ctor.b",
            "&record_ctor#0.c",
            "fmul",
            "&record_ctor#0.s",
            "&record_ctor.a",
            "&record_ctor#0.s.a",
            "&record_ctor.b",
            "&record_ctor#0.s.b",
            "deref_var &n ",
            "&n.c",
            "&n.s.b",
        ],
    );
    /* a structure variable as the argument: copied into the field */
    let t = text("S s = S(a_pos.x, a_pos.yz); M k = M(s, a_pos.w * 2.0); v_c = vec4(k.c, k.s.a, k.s.b);");
    order(
        &t,
        &["&record_ctor#0.s", "&s.a", "&record_ctor#0.s.a", "&s.b", "&record_ctor#0.s.b", "&record_ctor#0.c", "&k.c"],
    );
    let t = text("S s = S(a_pos.x, a_pos.yz); N n = N(a_pos.w * 2.0, s); v_c = vec4(n.c, n.s.a, n.s.b);");
    order(&t, &["&record_ctor#0.c", "fmul", "&record_ctor#0.s", "&s.a", "&record_ctor#0.s.a", "&s.b", "deref_var &n "]);
}

/// A structure assigned whole once by a constructor and copied whole once
/// in the same block is grafted as GLSL's tree grafting does
/// (aggregate_select.rs): no `s`, and `t` is copied from the
/// constructor's `record_ctor` at `t = s`'s place, field by field.
#[test]
fn a_grafted_structure_is_copied_from_its_record_ctor() {
    let src = "attribute vec4 a_pos; varying vec4 v_c; struct S { float a; vec2 b; }; \
               void main() { S s = S(a_pos.x, a_pos.yz); S t; t = s; v_c = vec4(t.a, t.b, 1.0); gl_Position = a_pos; }";
    let text = nir_text(SHC_STAGE_VERTEX, src, Some(CASES[0].partner)).expect("the path takes it");
    assert!(!text.contains("&s "), "{text}");
    assert!(!text.contains("&s."), "{text}");
    let copy = ["deref_var &t ", "deref_var &record_ctor ", "&record_ctor.a", "&t.a", "&record_ctor.b", "&t.b"];
    let mut at = text.find("&record_ctor.b").expect("the constructor's last field");
    for x in copy {
        at += text[at..].find(x).unwrap_or_else(|| panic!("`{x}` after the constructor's fields:\n{text}"));
    }
}
