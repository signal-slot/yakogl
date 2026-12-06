// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Arrays and structures of the source in the translation
//! (from_ir/aggregates.rs): array locals and varyings, read and written
//! at constant and run-time indices.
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
];

#[test]
fn arrays_are_mesa_s_nir_before_lower_vars_to_ssa() {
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
            "arr[0] = a_pos.x; arr[1] = a_pos.y; v_c = vec4(arr[u_i + 1]);",
            "a run-time index that is no variable's read",
        ),
        ("arr[0] = a_pos.x; arr[1] = a_pos.y; v_c = a_pos;", "an array local never read"),
    ];
    for (body, want) in cases {
        let src = vs(body);
        match nir_text(SHC_STAGE_VERTEX, &src, Some(CASES[0].partner)) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}
