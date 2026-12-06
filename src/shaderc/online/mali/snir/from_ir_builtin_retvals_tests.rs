// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The built-in calls whose `<name>_retval` GLSL keeps
//! (from_ir/builtin_retvals.rs), the locals grafted into a built-in's
//! body, atan's bodies (builtins/atan.rs) and a vector's lane at a
//! run-time index (from_ir/lanes.rs) against Mesa's own NIR, and the
//! shapes refused by name.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage at the translation's checkpoint, drawn on the drm-shim with
//! `NIR_DEBUG=print_vs` or `print_fs` (tools/mali/drm_shim_ref.sh): the
//! `ssa` print, as the translation measure compares it
//! (pipeline_tests.rs `translated_at_ssa`), with the other stage
//! from_ir_tests.rs's `hand_partner`. The texts are compared after
//! from_ir_tests.rs's normalisation.

extern crate std;
use std::string::String;

use super::from_ir_tests::{hand_partner, normalise};
use super::parse;
use crate::shaderc::online::{arena::Arena, store};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// One hand case: the stage's source and Mesa's `ssa` print of it.
struct Case {
    stage: u32,
    src: &'static str,
    /// The other stage, when not from_ir_tests.rs's `hand_partner`.
    other: Option<&'static str>,
    mesa: &'static str,
}

/// The translation of `src` at the `ssa` point, printed, or its refusal.
fn at_ssa(stage: u32, src: &str, other: &str) -> Result<String, String> {
    let fp16 = super::from_ir_tests::fp16_names(stage, src);
    let _k = store::test_keep();
    store::with_scratch(|s: &Arena<'_>| {
        let mut sh = super::pipeline_tests::translated_at_ssa(s, stage, src, other, &fp16, &[])?;
        Ok(parse::printed(&mut sh))
    })
    .expect("the scratch arena is free")
}

/// A look at one stage while building a case: `SNIR_RETVAL_SRC` names a
/// file with the stage's source (`.vert` or `.frag`), printed at the `ssa`
/// point. Nothing is checked.
#[test]
fn print_one_stage() {
    let Ok(path) = std::env::var("SNIR_RETVAL_SRC") else { return };
    let src = std::fs::read_to_string(&path).expect("the source");
    let stage = if path.ends_with(".vert") { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
    let other = match std::fs::read_to_string(std::format!("{}.partner", path)) {
        Ok(p) => p,
        Err(_) => hand_partner(stage, &src),
    };
    match at_ssa(stage, &src, &other) {
        Ok(t) => std::println!("{t}"),
        Err(e) => std::println!("refused: {e}"),
    }
}

const CASES: &[Case] = &[
    /* a bare `return all(...)` of mediump operands: `all_retval` stored, read by
     * the return (one mov more than a grafted call) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); } varying vec4 out0; uniform vec4 ref_out0; uniform float e; void main() { bool RES = isOk(out0, ref_out0, e); gl_FragColor = vec4(RES, RES, RES, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = deref_var &out0 (shader_in mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = deref_var &ref_out0 (uniform mediump f16vec4)
    16x4   %5 = @load_deref (%4) (access=none)
    32x4   %6 = f2f32 %5
    32     %7 = deref_var &e (uniform mediump float16_t)
    16     %8 = @load_deref (%7) (access=none)
    32     %9 = f2f32 %8
    1x4   %10 = load_const (true, true, true, true)
    32    %11 = mov %9
    16    %12 = f2fmp %11
    32x4  %13 = mov %6
    16x4  %14 = f2fmp %13
    16x4  %15 = fabs %14 // preserve:inf
    16x4  %16 = fmul %12.xxxx, %15
    32    %17 = mov %9
    16    %18 = f2fmp %17
    16x4  %19 = fadd %16, %18.xxxx
    32x4  %20 = f2f32 %19
    16x4  %21 = f2fmp %20
    32x4  %22 = mov %3
    16x4  %23 = f2fmp %22
    32x4  %24 = mov %6
    16x4  %25 = f2fmp %24
    16x4  %26 = fsub %23, %25
    32x4  %27 = f2f32 %26
    16x4  %28 = f2fmp %27
    16x4  %29 = fabs %28 // preserve:inf
    1x4   %30 = fge %21, %29 // preserve:inf
    1x4   %31 = mov %10 (true, true, true, true)
    1     %32 = ball_iequal4 %30, %31
    1     %33 = mov %32
    1     %34 = mov %33
    1     %35 = mov %34
    32    %36 = mov %1 (0x3f800000)
    32x4  %37 = mov %36.xxxx
    32x4  %38 = vec4 %0.x, %0.y, %0.z, %37.w
    1     %39 = mov %35
    32    %40 = b2f32 %39
    32x4  %41 = mov %40.xxxx
    32x4  %42 = vec4 %41.x, %38.y, %38.z, %38.w
    1     %43 = mov %35
    32    %44 = b2f32 %43
    32x4  %45 = mov %44.xxxx
    32x4  %46 = vec4 %42.x, %45.y, %42.z, %42.w
    1     %47 = mov %35
    32    %48 = b2f32 %47
    32x4  %49 = mov %48.xxxx
    32x4  %50 = vec4 %46.x, %46.y, %49.z, %46.w
    32    %51 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %52 = mov %50
                @store_deref (%51, %52) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* highp float built-ins returned bare: a one-opcode one (dot) and a built body (normalize) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; varying vec4 out0; uniform vec4 u; float f(vec4 a) { return dot(a, u); } vec3 g(vec3 a) { return normalize(a); } void main() { gl_FragColor = vec4(f(out0), g(out0.xyz)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = deref_var &out0 (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32x4   %3 = mov %2
    32     %4 = deref_var &u (uniform highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = fdot4 %3, %5
    32     %7 = mov %6
    32     %8 = mov %7
    32     %9 = deref_var &out0 (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x3  %11 = mov %10.xyz
    32x3  %12 = mov %11
    32x3  %13 = mov %11
    32x3  %14 = mov %11
    32    %15 = fdot3 %13, %14
    32    %16 = frsq %15
    32x3  %17 = fmul %12, %16.xxx
    32x3  %18 = mov %17
    32x3  %19 = mov %18
    32    %20 = mov %8
    32x4  %21 = mov %20.xxxx
    32x4  %22 = vec4 %21.x, %0.y, %0.z, %0.w
    32x3  %23 = mov %19
    32x4  %24 = mov %23.xxyz
    32x4  %25 = vec4 %22.x, %24.y, %24.z, %24.w
    32    %26 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %27 = mov %25
                @store_deref (%26, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* `all_retval` of a function read in an if's condition (the case join2 refused) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; bool near(vec4 a, vec4 b) { return all(lessThan(abs(a - b), vec4(0.004))); } void main() { gl_FragColor = vec4(1.0); if (!near(v, vec4(0.5))) gl_FragColor = vec4(0.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32x4   %1 = load_const (0x3f000000, 0x3f000000, 0x3f000000, 0x3f000000) = (0.500000, 0.500000, 0.500000, 0.500000)
    32x4   %2 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32     %3 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4   %4 = mov %0 (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000)
                @store_deref (%3, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &v (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = mov %1 (0x3f000000, 0x3f000000, 0x3f000000, 0x3f000000)
    32x4   %8 = load_const (0x3b83126f, 0x3b83126f, 0x3b83126f, 0x3b83126f) = (0.004000, 0.004000, 0.004000, 0.004000)
    1x4    %9 = load_const (true, true, true, true)
    32x4  %10 = mov %6
    16x4  %11 = f2fmp %10
    32x4  %12 = mov %7
    16x4  %13 = f2fmp %12
    16x4  %14 = fsub %11, %13
    32x4  %15 = f2f32 %14
    16x4  %16 = f2fmp %15
    16x4  %17 = fabs %16 // preserve:inf
    32x4  %18 = mov %8 (0x3b83126f, 0x3b83126f, 0x3b83126f, 0x3b83126f)
    16x4  %19 = f2fmp %18
    1x4   %20 = flt %17, %19 // preserve:inf
    1x4   %21 = mov %9 (true, true, true, true)
    1     %22 = ball_iequal4 %20, %21
    1     %23 = mov %22
    1     %24 = mov %23
    1     %25 = mov %24
    1     %26 = inot %25
                // succs: b1 b2
    if %26 {
        block b1:   // preds: b0
        32    %27 = deref_var &gl_FragColor (shader_out mediump vec4)
        32x4  %28 = mov %2 (0x0, 0x0, 0x0, 0x0)
                    @store_deref (%27, %28) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
"#,
    },
    /* dEQP's isOk with a constant `eps`: the front end's splat table has
     * the forms of the constant argument's reads (lower.rs `set_splat`),
     * a scalar operand here (`%11.xxxx`) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); } varying vec4 out0; uniform vec4 ref_out0; void main() { bool RES = isOk(out0, ref_out0, 0.05); gl_FragColor = vec4(RES, RES, RES, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x3d4ccccd = 0.050000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = deref_var &out0 (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &ref_out0 (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = f2f32 %6
    32     %8 = mov %1 (0x3d4ccccd)
    1x4    %9 = load_const (true, true, true, true)
    32    %10 = mov %8
    16    %11 = f2fmp %10
    32x4  %12 = mov %7
    16x4  %13 = f2fmp %12
    16x4  %14 = fabs %13 // preserve:inf
    16x4  %15 = fmul %11.xxxx, %14
    32    %16 = mov %8
    16    %17 = f2fmp %16
    16x4  %18 = fadd %15, %17.xxxx
    32x4  %19 = f2f32 %18
    16x4  %20 = f2fmp %19
    32x4  %21 = mov %4
    16x4  %22 = f2fmp %21
    32x4  %23 = mov %7
    16x4  %24 = f2fmp %23
    16x4  %25 = fsub %22, %24
    32x4  %26 = f2f32 %25
    16x4  %27 = f2fmp %26
    16x4  %28 = fabs %27 // preserve:inf
    1x4   %29 = fge %20, %28 // preserve:inf
    1x4   %30 = mov %9 (true, true, true, true)
    1     %31 = ball_iequal4 %29, %30
    1     %32 = mov %31
    1     %33 = mov %32
    1     %34 = mov %33
    32    %35 = mov %2 (0x3f800000)
    32x4  %36 = mov %35.xxxx
    32x4  %37 = vec4 %0.x, %0.y, %0.z, %36.w
    1     %38 = mov %34
    32    %39 = b2f32 %38
    32x4  %40 = mov %39.xxxx
    32x4  %41 = vec4 %40.x, %37.y, %37.z, %37.w
    1     %42 = mov %34
    32    %43 = b2f32 %42
    32x4  %44 = mov %43.xxxx
    32x4  %45 = vec4 %41.x, %44.y, %41.z, %41.w
    1     %46 = mov %34
    32    %47 = b2f32 %46
    32x4  %48 = mov %47.xxxx
    32x4  %49 = vec4 %45.x, %45.y, %48.z, %45.w
    32    %50 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %51 = mov %49
                @store_deref (%50, %51) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* `?:` of a mediump `abs` in its condition (dEQP's compare_float):
     * `abs_retval`, a 16-bit temporary, stored before the `if`, read by the
     * condition */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; uniform float u; mediump float compare_float(mediump float a, mediump float b) { return abs(a - b) < 0.05 ? 1.0 : 0.0; } void main() { gl_FragColor = vec4(compare_float(v.x, u)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &v (shader_in mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    16x4   %2 = f2fmp %1
    16     %3 = mov %2.x
    32     %4 = f2f32 %3
    32     %5 = deref_var &u (uniform mediump float16_t)
    16     %6 = @load_deref (%5) (access=none)
    32     %7 = f2f32 %6
    16     %8 = load_const (0x2a66 = 0.049988)
    32     %9 = load_const (0x3f800000 = 1.000000)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = mov %4
    16    %12 = f2fmp %11
    32    %13 = mov %7
    16    %14 = f2fmp %13
    16    %15 = fsub %12, %14
    32    %16 = f2f32 %15
    16    %17 = f2fmp %16
    16    %18 = fabs %17 // preserve:inf
    16    %19 = mov %18
    16    %20 = mov %8 (0x2a66)
    1     %21 = flt %19, %20 // preserve:inf
                // succs: b1 b2
    if %21 {
        block b1:   // preds: b0
        32    %22 = mov %9 (0x3f800000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %23 = mov %10 (0x0)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %24 = phi b1: %22, b2: %23
    32    %25 = mov %24
    32    %26 = mov %25
    32    %27 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %28 = mov %26
    16    %29 = f2fmp %28
    16x4  %30 = mov %29.xxxx
    32x4  %31 = f2f32 %30
                @store_deref (%27, %31) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* the condition's other operand made after the call's statement: `u.x * u.y`
     * follows `abs_retval` in Mesa, though the source has it first */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; varying vec4 v; uniform vec4 u; void main() { vec4 c = v; if (u.x * u.y < abs(v.z)) c.x = 0.0; gl_FragColor = c; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = deref_var &v (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = mov %4.z
    32     %6 = fabs %5 // preserve:inf
    32     %7 = deref_var &u (uniform highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = mov %8.x
    32    %10 = deref_var &u (uniform highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.y
    32    %13 = fmul %9, %12
    32    %14 = mov %6
    1     %15 = flt %13, %14 // preserve:inf
                // succs: b1 b2
    if %15 {
        block b1:   // preds: b0
        32    %16 = mov %0 (0x0)
        32x4  %17 = mov %16.xxxx
        32    %18 = mov %17.x
        32x4  %19 = mov %18.xxxx
        32x4  %20 = vec4 %19.x, %2.y, %2.z, %2.w
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32x4  %21 = phi b1: %20, b2: %2
    32    %22 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %23 = mov %21
                @store_deref (%22, %23) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* `!any(...)`: a call under `logic_not` keeps its `_retval`; a call in
     * another's argument (`length` in `abs`) is grafted into that call's statement */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; varying vec4 v; uniform vec4 u; void main() { vec4 c = v; if (!any(lessThan(v, u))) c.y = 1.0; if (abs(length(v.xy)) > u.w) c.x = 0.0; gl_FragColor = c; }",
        mesa: r#"impl main {
    block b0:   // preds:
    1x4    %0 = load_const (false, false, false, false)
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &v (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &u (uniform highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    1x4    %9 = flt %6, %8 // preserve:inf
    1x4   %10 = mov %0 (false, false, false, false)
    1     %11 = bany_inequal4 %9, %10
    1     %12 = mov %11
    1     %13 = inot %12
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        32    %14 = mov %1 (0x3f800000)
        32x4  %15 = mov %14.xxxx
        32    %16 = mov %15.y
        32x4  %17 = mov %16.xxxx
        32x4  %18 = vec4 %4.x, %17.y, %4.z, %4.w
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32x4  %19 = phi b1: %18, b2: %4
    32    %20 = deref_var &v (shader_in highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32x2  %22 = mov %21.xy
    32    %23 = deref_var &v (shader_in highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
    32x2  %25 = mov %24.xy
    32    %26 = fdot2 %22, %25
    32    %27 = fsqrt %26
    32    %28 = fabs %27 // preserve:inf
    32    %29 = deref_var &u (uniform highp vec4)
    32x4  %30 = @load_deref (%29) (access=none)
    32    %31 = mov %30.w
    32    %32 = mov %28
    1     %33 = flt %31, %32 // preserve:inf
                // succs: b4 b5
    if %33 {
        block b4:   // preds: b3
        32    %34 = mov %2 (0x0)
        32x4  %35 = mov %34.xxxx
        32    %36 = mov %35.x
        32x4  %37 = mov %36.xxxx
        32x4  %38 = vec4 %37.x, %19.y, %19.z, %19.w
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32x4  %39 = phi b4: %38, b5: %19
    32    %40 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %41 = mov %39
                @store_deref (%40, %41) (wrmask=xyzw, access=none)
                // succs: b7
    block b7:
}
"#,
    },
    /* a look-up in a condition: `texture2D_retval`, its lane read by the condition */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; uniform sampler2D s; void main() { if (texture2D(s, v.xy * 0.25 + 0.5).x < 0.7) discard; gl_FragColor = v; }",
        mesa: r#"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3400 = 0.250000)
    16     %1 = load_const (0x3800 = 0.500000)
    16     %2 = load_const (0x399a = 0.700195)
    32     %3 = deref_var &s (uniform lowp sampler2D)
    32     %4 = deref_var &v (shader_in mediump vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = f2fmp %5
    16x2   %7 = mov %6.xy
    16     %8 = mov %0 (0x3400)
    16x2   %9 = fmul %7, %8.xx
    16    %10 = mov %1 (0x3800)
    16x2  %11 = fadd %9, %10.xx
    32x2  %12 = f2f32 %11
    16x4  %13 = (float16)tex %3 (texture_deref), %3 (sampler_deref), %12 (coord), 2D
    16x4  %14 = mov %13
    16    %15 = mov %14.x
    16    %16 = mov %2 (0x399a)
    1     %17 = flt %15, %16 // preserve:inf
                // succs: b1 b2
    if %17 {
        block b1:// preds: b0
        @demote
        // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %18 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %19 = deref_var &v (shader_in mediump vec4)
    32x4  %20 = @load_deref (%19) (access=none)
                @store_deref (%18, %20) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* `if (length(c.xy) > u)`: the shape the control-flow tests refused before */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; varying vec4 v; uniform float u; void main() { vec4 c = v; if (length(c.xy) > u) c.x = 0.0; gl_FragColor = c; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = deref_var &v (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32x4   %3 = mov %2
    32x2   %4 = mov %3.xy
    32x4   %5 = mov %2
    32x2   %6 = mov %5.xy
    32     %7 = fdot2 %4, %6
    32     %8 = fsqrt %7
    32     %9 = deref_var &u (uniform highp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = mov %8
    1     %12 = flt %10, %11 // preserve:inf
                // succs: b1 b2
    if %12 {
        block b1:   // preds: b0
        32    %13 = mov %0 (0x0)
        32x4  %14 = mov %13.xxxx
        32    %15 = mov %14.x
        32x4  %16 = mov %15.xxxx
        32x4  %17 = vec4 %16.x, %2.y, %2.z, %2.w
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32x4  %18 = phi b1: %17, b2: %2
    32    %19 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %20 = mov %18
                @store_deref (%19, %20) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* vertex `?:`s: a call of a local's value (the local is grafted into the
     * call's statement), a dot product's */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: Some("precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }"),
        src: "attribute vec4 a_pos; uniform vec4 u; varying vec4 v; void main() { float t = a_pos.x * 2.0; v = vec4(abs(t) < u.x ? 1.0 : 0.0, dot(a_pos, u) > 0.5 ? u.y : u.z, 0.0, 1.0); gl_Position = a_pos; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x40000000 = 2.000000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x3f000000 = 0.500000)
    32x2   %5 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %6 = deref_var &a_pos (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = mov %7.x
    32     %9 = mov %1 (0x40000000)
    32    %10 = fmul %8, %9
    32    %11 = fabs %10 // preserve:inf
    32    %12 = mov %11
    32    %13 = deref_var &u (uniform highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %14.x
    1     %16 = flt %12, %15 // preserve:inf
                // succs: b1 b2
    if %16 {
        block b1:   // preds: b0
        32    %17 = mov %2 (0x3f800000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %18 = mov %3 (0x0)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %19 = phi b1: %17, b2: %18
    32    %20 = deref_var &a_pos (shader_in highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = deref_var &u (uniform highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = fdot4 %21, %23
    32    %25 = mov %4 (0x3f000000)
    32    %26 = mov %24
    1     %27 = flt %25, %26 // preserve:inf
                // succs: b4 b5
    if %27 {
        block b4:   // preds: b3
        32    %28 = deref_var &u (uniform highp vec4)
        32x4  %29 = @load_deref (%28) (access=none)
        32    %30 = mov %29.y
                    // succs: b6
    } else {
        block b5:   // preds: b3
        32    %31 = deref_var &u (uniform highp vec4)
        32x4  %32 = @load_deref (%31) (access=none)
        32    %33 = mov %32.z
                    // succs: b6
    }
    block b6:   // preds: b4 b5
    32    %34 = phi b4: %30, b5: %33
    32x2  %35 = mov %5 (0x0, 0x3f800000)
    32x4  %36 = mov %35.xxxy
    32x4  %37 = vec4 %0.x, %0.y, %36.z, %36.w
    32    %38 = mov %19
    32x4  %39 = mov %38.xxxx
    32x4  %40 = vec4 %39.x, %37.y, %37.z, %37.w
    32    %41 = mov %34
    32x4  %42 = mov %41.xxxx
    32x4  %43 = vec4 %40.x, %42.y, %40.z, %40.w
    32    %44 = deref_var &v (shader_out highp vec4)
    32x4  %45 = mov %43
                @store_deref (%44, %45) (wrmask=xyzw, access=none)
    32    %46 = deref_var &gl_Position (shader_out highp vec4)
    32    %47 = deref_var &a_pos (shader_in highp vec4)
    32x4  %48 = @load_deref (%47) (access=none)
                @store_deref (%46, %48) (wrmask=xyzw, access=none)
                // succs: b7
    block b7:
}
"#,
    },
    /* dEQP's clamp of three locals, each read once in its argument and
     * once by the body: grafted into the body's copy */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: Some("varying mediump vec4 v_color; void main() { gl_FragColor = v_color; }"),
        src: "attribute highp vec4 a_position; attribute highp vec4 a_in0; attribute highp vec4 a_in1; attribute highp vec4 a_in2; varying mediump vec4 v_color; void main() { gl_Position = a_position; highp float in0 = a_in0.z; highp float in1 = a_in1.x; highp float in2 = a_in2.y; highp float res = float(0.0); res = clamp(in0, in1, in2); mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0); color.x = res; color = color * 0.50 + 0.50; v_color = color; }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000) = (0, 0, 0, 15360)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    32x4   %3 = load_const (0x00000000, 0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 0.000000, 1.000000)
    16     %4 = load_const (0x3800 = 0.500000)
    16     %5 = load_const (0x3800 = 0.500000)
    32     %6 = deref_var &gl_Position (shader_out highp vec4)
    32     %7 = deref_var &a_position (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = mov %2 (0x0)
    32    %10 = deref_var &a_in0 (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.z
    32    %13 = deref_var &a_in1 (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %14.x
    32    %16 = fmax %12, %15 // preserve:inf,nan
    32    %17 = deref_var &a_in2 (shader_in highp vec4)
    32x4  %18 = @load_deref (%17) (access=none)
    32    %19 = mov %18.y
    32    %20 = fmin %16, %19 // preserve:inf,nan
    32x4  %21 = mov %3 (0x0, 0x0, 0x0, 0x3f800000)
    16x4  %22 = f2fmp %21
    32    %23 = mov %20
    32x4  %24 = mov %23.xxxx
    32    %25 = mov %24.x
    16    %26 = f2fmp %25
    16x4  %27 = mov %26.xxxx
    16x4  %28 = vec4 %27.x, %22.y, %22.z, %22.w
    16x4  %29 = mov %28
    16    %30 = mov %4 (0x3800)
    16x4  %31 = fmul %29, %30.xxxx
    16    %32 = mov %5 (0x3800)
    16x4  %33 = fadd %31, %32.xxxx
    32    %34 = deref_var &v_color (shader_out mediump vec4)
    16x4  %35 = mov %33
    32x4  %36 = f2f32 %35
                @store_deref (%34, %36) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* smoothstep reads `x` once (grafted) and `e0` twice (two loads of the
     * variable); normalize reads `n` three times */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; uniform vec4 u; void main() { float e0 = u.x; float e1 = u.y * 2.0; float x = v.z - u.w; vec3 n = v.xyz * 0.5; gl_FragColor = vec4(smoothstep(e0, e1, x), normalize(n)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    16     %1 = load_const (0x3800 = 0.500000)
    16     %2 = load_const (0x4000 = 2.000000)
    16     %3 = load_const (0x0000 = 0.000000)
    16     %4 = load_const (0x3c00 = 1.000000)
    16     %5 = load_const (0x4200 = 3.000000)
    16     %6 = load_const (0x4000 = 2.000000)
    32     %7 = deref_var &u (uniform mediump f16vec4)
    16x4   %8 = @load_deref (%7) (access=none)
    16     %9 = mov %8.x
    32    %10 = deref_var &v (shader_in mediump vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    16x4  %12 = f2fmp %11
    16x3  %13 = mov %12.xyz
    16    %14 = mov %1 (0x3800)
    16x3  %15 = fmul %13, %14.xxx
    32    %16 = deref_var &v (shader_in mediump vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    16x4  %18 = f2fmp %17
    16    %19 = mov %18.z
    32    %20 = deref_var &u (uniform mediump f16vec4)
    16x4  %21 = @load_deref (%20) (access=none)
    16    %22 = mov %21.w
    16    %23 = fsub %19, %22
    16    %24 = mov %9
    16    %25 = fsub %23, %24
    32    %26 = deref_var &u (uniform mediump f16vec4)
    16x4  %27 = @load_deref (%26) (access=none)
    16    %28 = mov %27.y
    16    %29 = mov %2 (0x4000)
    16    %30 = fmul %28, %29
    16    %31 = mov %9
    16    %32 = fsub %30, %31
    16    %33 = fdiv %25, %32
    16    %34 = mov %3 (0x0)
    16    %35 = fmax %33, %34 // preserve:inf,nan
    16    %36 = mov %4 (0x3c00)
    16    %37 = fmin %35, %36 // preserve:inf,nan
    16    %38 = mov %37
    16    %39 = mov %37
    16    %40 = mov %5 (0x4200)
    16    %41 = mov %6 (0x4000)
    16    %42 = mov %37
    16    %43 = fmul %41, %42
    16    %44 = fsub %40, %43
    16    %45 = fmul %39, %44
    16    %46 = fmul %38, %45
    16x4  %47 = mov %46.xxxx
    16x4  %48 = vec4 %47.x, %0.y, %0.z, %0.w
    16x3  %49 = mov %15
    16x3  %50 = mov %15
    16x3  %51 = mov %15
    16    %52 = fdot3 %50, %51
    16    %53 = frsq %52
    16x3  %54 = fmul %49, %53.xxx
    16x4  %55 = mov %54.xxyz
    16x4  %56 = vec4 %48.x, %55.y, %55.z, %55.w
    32    %57 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %58 = mov %56
    32x4  %59 = f2f32 %58
                @store_deref (%57, %59) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a look-up's coordinate in a local, grafted into `texture2D_retval`'s statement */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; uniform sampler2D s; void main() { vec2 uv = v.xy * 0.5 + 0.25; gl_FragColor = texture2D(s, uv); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &s (uniform lowp sampler2D)
    32     %4 = deref_var &v (shader_in mediump vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = f2fmp %5
    16x2   %7 = mov %6.xy
    16     %8 = mov %0 (0x3800)
    16x2   %9 = fmul %7, %8.xx
    16    %10 = mov %1 (0x3400)
    16x2  %11 = fadd %9, %10.xx
    32x2  %12 = f2f32 %11
    16x4  %13 = (float16)tex %3 (texture_deref), %3 (sampler_deref), %12 (coord), 2D
    32x4  %14 = f2f32 %13
                @store_deref (%2, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* mix of locals, each read once (flrp) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; varying vec4 v; uniform vec4 u; void main() { vec4 a = v * u; float t = u.x + v.w; gl_FragColor = mix(a, u, t); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &v (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &u (uniform highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32x4   %5 = fmul %2, %4
    32     %6 = deref_var &u (uniform highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &u (uniform highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = mov %9.x
    32    %11 = deref_var &v (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = mov %12.w
    32    %14 = fadd %10, %13
    32x4  %15 = flrp %5, %7, %14.xxxx
                @store_deref (%0, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* the shape from_ir_tests.rs refused before: `t` grafted into pow's body */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: None,
        src: "attribute vec4 a; uniform vec4 u; uniform mat4 u_m; void main() { vec4 t = a * u; gl_Position = pow(t, u); }",
        mesa: r#"impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fmul %2, %4
    32    %6 = deref_var &u (uniform highp vec4)
    32x4  %7 = @load_deref (%6) (access=none)
    32x4  %8 = fpow %5, %7
               @store_deref (%0, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
"#,
    },
    /* atan of a float and atan(y, x) of vectors at 32 bits: nir_atan and
     * nir_atan2's instructions (builtins/atan.rs) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; varying vec4 v; uniform vec4 u; void main() { gl_FragColor = vec4(atan(v.x), atan(v.yz, u.xy), 1.0); }",
        mesa: r#"impl main {
    block b0:    // preds:
    32x4    %0 = undefined
    32      %1 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32      %2 = mov %1 (0x3f800000)
    32x4    %3 = mov %2.xxxx
    32x4    %4 = vec4 %0.x, %0.y, %0.z, %3.w
    32      %5 = deref_var &v (shader_in highp vec4)
    32x4    %6 = @load_deref (%5) (access=none)
    32      %7 = mov %6.x
    32      %8 = fabs %7
    32      %9 = load_const (0x3f800000 = 1.000000)
    1      %10 = fge %9 (1.000000), %8
    32     %11 = frcp %7
    32     %12 = bcsel %10, %7, %11
    32     %13 = fmul %12, %12
    32     %14 = load_const (0xbc46c6a5 = -0.012132)
    32     %15 = load_const (0x3d5be101 = 0.053681)
    32     %16 = ffma_weak %14 (-0.012132), %13, %15 (0.053681)
    32     %17 = load_const (0xbdf0555d = -0.117350)
    32     %18 = ffma_weak %16, %13, %17 (-0.117350)
    32     %19 = load_const (0x3e468bc1 = 0.193892)
    32     %20 = ffma_weak %18, %13, %19 (0.193892)
    32     %21 = load_const (0xbeaa5476 = -0.332676)
    32     %22 = ffma_weak %20, %13, %21 (-0.332676)
    32     %23 = load_const (0x3f7ffea5 = 0.999979)
    32     %24 = ffma_weak %22, %13, %23 (0.999979)
    32     %25 = load_const (0xbfc90fdb = -1.570796)
    32     %26 = load_const (0x00000000 = 0.000000)
    32     %27 = bcsel %10, %26 (0x0), %25 (0xbfc90fdb)
    32     %28 = fabs %12
    32     %29 = ffma_weak %28, %24, %27
    32     %30 = load_const (0x80000000 = -2147483648 = 2147483648)
    32     %31 = load_const (0x7fffffff = 2147483647)
    32     %32 = iand %7, %30 (0x80000000)
    32     %33 = iand %29, %31 (0x7fffffff)
    32     %34 = ior %33, %32
    32x4   %35 = mov %34.xxxx
    32x4   %36 = vec4 %35.x, %4.y, %4.z, %4.w
    32     %37 = deref_var &v (shader_in highp vec4)
    32x4   %38 = @load_deref (%37) (access=none)
    32x2   %39 = mov %38.yz
    32     %40 = deref_var &u (uniform highp vec4)
    32x4   %41 = @load_deref (%40) (access=none)
    32x2   %42 = mov %41.xy
    32     %43 = load_const (0x00000000 = 0.000000)
    32     %44 = load_const (0x3f800000 = 1.000000 = 1065353216)
    1x2    %45 = fge %43 (0.000000).xx, %42 // preserve:inf
    32x2   %46 = fabs %42 // preserve:sz,inf
    32x2   %47 = bcsel %45, %46, %39
    32x2   %48 = fabs %42 // preserve:sz,inf
    32x2   %49 = bcsel %45, %39, %48
    32     %50 = load_const (0x3e800000 = 0.250000)
    32x2   %51 = fabs %49 // preserve:sz,inf
    32     %52 = load_const (0x5d5e0b6b = 1.000000e+18)
    1x2    %53 = fge %51, %52 (1.000000e+18).xx // preserve:inf
    32x2   %54 = bcsel %53, %50 (0x3e800000).xx, %44 (0x3f800000).xx
    32x2   %55 = fmul %49, %54 // preserve:sz,inf
    32x2   %56 = frcp %55 // preserve:sz,inf
    32x2   %57 = fabs %56 // preserve:sz,inf
    32x2   %58 = fmul %47, %54 // preserve:sz,inf
    32x2   %59 = fabs %58 // preserve:sz,inf
    32x2   %60 = fmul %59, %57 // preserve:sz,inf
    32x2   %61 = fabs %39 // preserve:sz,inf
    32x2   %62 = fabs %42 // preserve:sz,inf
    1x2    %63 = feq %62, %61 // preserve:inf
    32x2   %64 = bcsel %63, %44 (0x3f800000).xx, %60
    32x2   %65 = fabs %64 // preserve:sz,inf
    32     %66 = load_const (0x3f800000 = 1.000000)
    1x2    %67 = fge %66 (1.000000).xx, %65 // preserve:inf
    32x2   %68 = frcp %64 // preserve:sz,inf
    32x2   %69 = bcsel %67, %64, %68
    32x2   %70 = fmul %69, %69 // preserve:sz,inf
    32     %71 = load_const (0xbc46c6a5 = -0.012132)
    32     %72 = load_const (0x3d5be101 = 0.053681)
    32x2   %73 = ffma_weak %71 (-0.012132).xx, %70, %72 (0.053681).xx // preserve:sz,inf
    32     %74 = load_const (0xbdf0555d = -0.117350)
    32x2   %75 = ffma_weak %73, %70, %74 (-0.117350).xx // preserve:sz,inf
    32     %76 = load_const (0x3e468bc1 = 0.193892)
    32x2   %77 = ffma_weak %75, %70, %76 (0.193892).xx // preserve:sz,inf
    32     %78 = load_const (0xbeaa5476 = -0.332676)
    32x2   %79 = ffma_weak %77, %70, %78 (-0.332676).xx // preserve:sz,inf
    32     %80 = load_const (0x3f7ffea5 = 0.999979)
    32x2   %81 = ffma_weak %79, %70, %80 (0.999979).xx // preserve:sz,inf
    32     %82 = load_const (0xbfc90fdb = -1.570796)
    32     %83 = load_const (0x00000000 = 0.000000)
    32x2   %84 = bcsel %67, %83 (0x0).xx, %82 (0xbfc90fdb).xx
    32x2   %85 = fabs %69 // preserve:sz,inf
    32x2   %86 = ffma_weak %85, %81, %84 // preserve:sz,inf
    32     %87 = load_const (0x80000000 = -2147483648 = 2147483648)
    32     %88 = load_const (0x7fffffff = 2147483647)
    32x2   %89 = iand %64, %87 (0x80000000).xx
    32x2   %90 = iand %86, %88 (0x7fffffff).xx
    32x2   %91 = ior %90, %89
    32x2   %92 = b2f32 %45 // preserve:sz
    32     %93 = load_const (0x3fc90fdb = 1.570796)
    32x2   %94 = ffma_weak %92, %93 (1.570796).xx, %91 // preserve:sz,inf
    32x2   %95 = fneg %94 // preserve:sz,inf
    32x2   %96 = fmin %39, %56 // preserve:sz,inf
    1x2    %97 = flt %96, %43 (0.000000).xx // preserve:inf
    32x2   %98 = bcsel %97, %95, %94
    32x4   %99 = mov %98.xxyx
    32x4  %100 = vec4 %36.x, %99.y, %99.z, %36.w
    32    %101 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %102 = mov %100
                 @store_deref (%101, %102) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
"#,
    },
    /* the same lowered to 16 bits: fp16 constants, 16384 for `huge`, 16-bit sign masks */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; uniform vec4 u; void main() { gl_FragColor = vec4(atan(v.xyz * u.w), atan(u.x, v.w)); }",
        mesa: r#"impl main {
    block b0:    // preds:
    16x4    %0 = undefined
    32      %1 = deref_var &v (shader_in mediump vec4)
    32x4    %2 = @load_deref (%1) (access=none)
    16x4    %3 = f2fmp %2
    16x3    %4 = mov %3.xyz
    32      %5 = deref_var &u (uniform mediump f16vec4)
    16x4    %6 = @load_deref (%5) (access=none)
    16      %7 = mov %6.w
    16x3    %8 = fmul %4, %7.xxx
    32x3    %9 = f2f32 %8
    16x3   %10 = f2fmp %9
    16x3   %11 = fabs %10
    16     %12 = load_const (0x3c00 = 1.000000)
    1x3    %13 = fge %12 (1.000000).xxx, %11
    16x3   %14 = frcp %10
    16x3   %15 = bcsel %13, %10, %14
    16x3   %16 = fmul %15, %15
    16     %17 = load_const (0xa236 = -0.012131)
    16     %18 = load_const (0x2adf = 0.053680)
    16x3   %19 = ffma_weak %17 (-0.012131).xxx, %16, %18 (0.053680).xxx
    16     %20 = load_const (0xaf83 = -0.117371)
    16x3   %21 = ffma_weak %19, %16, %20 (-0.117371).xxx
    16     %22 = load_const (0x3234 = 0.193848)
    16x3   %23 = ffma_weak %21, %16, %22 (0.193848).xxx
    16     %24 = load_const (0xb553 = -0.332764)
    16x3   %25 = ffma_weak %23, %16, %24 (-0.332764).xxx
    16     %26 = load_const (0x3c00 = 1.000000)
    16x3   %27 = ffma_weak %25, %16, %26 (1.000000).xxx
    16     %28 = load_const (0xbe48 = -1.570312)
    16     %29 = load_const (0x0000 = 0.000000)
    16x3   %30 = bcsel %13, %29 (0x0).xxx, %28 (0xbe48).xxx
    16x3   %31 = fabs %15
    16x3   %32 = ffma_weak %31, %27, %30
    16     %33 = load_const (0x8000 = -32768 = 32768)
    16     %34 = load_const (0x7fff = 32767)
    16x3   %35 = iand %10, %33 (0x8000).xxx
    16x3   %36 = iand %32, %34 (0x7fff).xxx
    16x3   %37 = ior %36, %35
    16x4   %38 = mov %37.xyzx
    16x4   %39 = vec4 %38.x, %38.y, %38.z, %0.w
    32     %40 = deref_var &u (uniform mediump f16vec4)
    16x4   %41 = @load_deref (%40) (access=none)
    16     %42 = mov %41.x
    32     %43 = f2f32 %42
    16     %44 = f2fmp %43
    32     %45 = deref_var &v (shader_in mediump vec4)
    32x4   %46 = @load_deref (%45) (access=none)
    16x4   %47 = f2fmp %46
    16     %48 = mov %47.w
    32     %49 = f2f32 %48
    16     %50 = f2fmp %49
    16     %51 = load_const (0x0000 = 0.000000)
    16     %52 = load_const (0x3c00 = 1.000000 = 15360)
    1      %53 = fge %51 (0.000000), %50 // preserve:inf
    16     %54 = fabs %50 // preserve:sz,inf
    16     %55 = bcsel %53, %54, %44
    16     %56 = fabs %50 // preserve:sz,inf
    16     %57 = bcsel %53, %44, %56
    16     %58 = load_const (0x3400 = 0.250000)
    16     %59 = fabs %57 // preserve:sz,inf
    16     %60 = load_const (0x7400 = 16384.000000)
    1      %61 = fge %59, %60 (16384.000000) // preserve:inf
    16     %62 = bcsel %61, %58 (0x3400), %52 (0x3c00)
    16     %63 = fmul %57, %62 // preserve:sz,inf
    16     %64 = frcp %63 // preserve:sz,inf
    16     %65 = fabs %64 // preserve:sz,inf
    16     %66 = fmul %55, %62 // preserve:sz,inf
    16     %67 = fabs %66 // preserve:sz,inf
    16     %68 = fmul %67, %65 // preserve:sz,inf
    16     %69 = fabs %44 // preserve:sz,inf
    16     %70 = fabs %50 // preserve:sz,inf
    1      %71 = feq %70, %69 // preserve:inf
    16     %72 = bcsel %71, %52 (0x3c00), %68
    16     %73 = fabs %72 // preserve:sz,inf
    16     %74 = load_const (0x3c00 = 1.000000)
    1      %75 = fge %74 (1.000000), %73 // preserve:inf
    16     %76 = frcp %72 // preserve:sz,inf
    16     %77 = bcsel %75, %72, %76
    16     %78 = fmul %77, %77 // preserve:sz,inf
    16     %79 = load_const (0xa236 = -0.012131)
    16     %80 = load_const (0x2adf = 0.053680)
    16     %81 = ffma_weak %79 (-0.012131), %78, %80 (0.053680) // preserve:sz,inf
    16     %82 = load_const (0xaf83 = -0.117371)
    16     %83 = ffma_weak %81, %78, %82 (-0.117371) // preserve:sz,inf
    16     %84 = load_const (0x3234 = 0.193848)
    16     %85 = ffma_weak %83, %78, %84 (0.193848) // preserve:sz,inf
    16     %86 = load_const (0xb553 = -0.332764)
    16     %87 = ffma_weak %85, %78, %86 (-0.332764) // preserve:sz,inf
    16     %88 = load_const (0x3c00 = 1.000000)
    16     %89 = ffma_weak %87, %78, %88 (1.000000) // preserve:sz,inf
    16     %90 = load_const (0xbe48 = -1.570312)
    16     %91 = load_const (0x0000 = 0.000000)
    16     %92 = bcsel %75, %91 (0x0), %90 (0xbe48)
    16     %93 = fabs %77 // preserve:sz,inf
    16     %94 = ffma_weak %93, %89, %92 // preserve:sz,inf
    16     %95 = load_const (0x8000 = -32768 = 32768)
    16     %96 = load_const (0x7fff = 32767)
    16     %97 = iand %72, %95 (0x8000)
    16     %98 = iand %94, %96 (0x7fff)
    16     %99 = ior %98, %97
    16    %100 = b2f16 %53 // preserve:sz
    16    %101 = load_const (0x3e48 = 1.570312)
    16    %102 = ffma_weak %100, %101 (1.570312), %99 // preserve:sz,inf
    16    %103 = fneg %102 // preserve:sz,inf
    16    %104 = fmin %44, %64 // preserve:sz,inf
    1     %105 = flt %104, %51 (0.000000) // preserve:inf
    16    %106 = bcsel %105, %103, %102
    16x4  %107 = mov %106.xxxx
    16x4  %108 = vec4 %39.x, %39.y, %39.z, %107.w
    32    %109 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %110 = mov %108
    32x4  %111 = f2f32 %110
                 @store_deref (%109, %111) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
"#,
    },
    /* a lane of a vector at a run-time index, written (nir_vector_insert) and read
     * (nir_vector_extract's mov per lane and bcsel tree), mediump (lanes.rs) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; varying vec4 v; uniform int i; uniform int j; void main() { vec3 t = v.xyz; t[i] = v.w; gl_FragColor = vec4(t, v[j]); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32     %1 = deref_var &v (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
    16x3   %4 = mov %3.xyz
    16x3   %5 = mov %4
    32     %6 = deref_var &v (shader_in mediump vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    16x4   %8 = f2fmp %7
    16     %9 = mov %8.w
    32    %10 = deref_var &i (uniform mediump int)
    32    %11 = @load_deref (%10) (access=none)
    32x3  %12 = load_const (0x00000000, 0x00000001, 0x00000002)
    1x3   %13 = ieq %11.xxx, %12 (0x0, 0x1, 0x2)
    16x3  %14 = bcsel %13, %9.xxx, %5
    16x3  %15 = mov %14
    16x4  %16 = mov %15.xyzx
    16x4  %17 = vec4 %16.x, %16.y, %16.z, %0.w
    32    %18 = deref_var &v (shader_in mediump vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &j (uniform mediump int)
    32    %21 = @load_deref (%20) (access=none)
    32    %22 = mov %19.x
    32    %23 = mov %19.y
    32    %24 = mov %19.z
    32    %25 = mov %19.w
    32    %26 = load_const (0x00000003)
    1     %27 = ilt %21, %26 (0x3)
    32    %28 = bcsel %27, %24, %25
    32    %29 = load_const (0x00000001)
    1     %30 = ilt %21, %29 (0x1)
    32    %31 = bcsel %30, %22, %23
    32    %32 = load_const (0x00000002)
    1     %33 = ilt %21, %32 (0x2)
    32    %34 = bcsel %33, %31, %28
    16    %35 = f2fmp %34
    16x4  %36 = mov %35.xxxx
    16x4  %37 = vec4 %17.x, %17.y, %17.z, %36.w
    32    %38 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %39 = mov %37
    32x4  %40 = f2f32 %39
                @store_deref (%38, %40) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* the same of a vec2 in a vertex shader at 32 bits */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: Some("precision mediump float; varying vec4 v; void main() { gl_FragColor = v; }"),
        src: "attribute vec4 a_pos; uniform int k; varying vec4 v; void main() { vec2 t = a_pos.xy; t[k] = a_pos.z * 2.0; v = vec4(t, t[k], a_pos.w); gl_Position = a_pos; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x40000000 = 2.000000)
    32     %2 = deref_var &a_pos (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32x2   %4 = mov %3.xy
    32x2   %5 = mov %4
    32     %6 = deref_var &a_pos (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = mov %7.z
    32     %9 = mov %1 (0x40000000)
    32    %10 = fmul %8, %9
    32    %11 = deref_var &k (uniform highp int)
    32    %12 = @load_deref (%11) (access=none)
    32x2  %13 = load_const (0x00000000, 0x00000001)
    1x2   %14 = ieq %12.xx, %13 (0x0, 0x1)
    32x2  %15 = bcsel %14, %10.xx, %5
    32x2  %16 = mov %15
    32x4  %17 = mov %16.xyxx
    32x4  %18 = vec4 %17.x, %17.y, %0.z, %0.w
    32x2  %19 = mov %15
    32    %20 = deref_var &k (uniform highp int)
    32    %21 = @load_deref (%20) (access=none)
    32    %22 = mov %19.x
    32    %23 = mov %19.y
    32    %24 = load_const (0x00000001)
    1     %25 = ilt %21, %24 (0x1)
    32    %26 = bcsel %25, %22, %23
    32x4  %27 = mov %26.xxxx
    32x4  %28 = vec4 %18.x, %18.y, %27.z, %18.w
    32    %29 = deref_var &a_pos (shader_in highp vec4)
    32x4  %30 = @load_deref (%29) (access=none)
    32    %31 = mov %30.w
    32x4  %32 = mov %31.xxxx
    32x4  %33 = vec4 %28.x, %28.y, %28.z, %32.w
    32    %34 = deref_var &v (shader_out highp vec4)
    32x4  %35 = mov %33
                @store_deref (%34, %35) (wrmask=xyzw, access=none)
    32    %36 = deref_var &gl_Position (shader_out highp vec4)
    32    %37 = deref_var &a_pos (shader_in highp vec4)
    32x4  %38 = @load_deref (%37) (access=none)
                @store_deref (%36, %38) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* `tmp[k] = x` at constant indices: a write mask alone, no swizzle of the
     * left-hand side; `tmp[i]` read in a loop (dEQP) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: Some("attribute highp vec4 a_position; attribute highp vec4 a_coords; varying mediump vec4 v_coords; void main() { gl_Position = a_position; v_coords = a_coords; }"),
        src: "varying mediump vec4 v_coords; void main() { mediump vec4 coords = vec4(v_coords); mediump vec4 tmp; tmp[0] = coords.x; tmp[1] = coords.y * 0.5; tmp[2] = coords.z * 0.25; tmp[3] = coords.w * 0.125; mediump float res = 0.0; for (int i = 0; i < 4; i++) res += tmp[i]; gl_FragColor = vec4(vec3(res), 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    16x4   %1 = undefined
    32     %2 = load_const (0x00000000 = 0.000000)
    16     %3 = load_const (0x0000 = 0.000000)
    16     %4 = load_const (0x3800 = 0.500000)
    16     %5 = load_const (0x3400 = 0.250000)
    16     %6 = load_const (0x3000 = 0.125000)
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = load_const (0x00000000)
    32     %9 = load_const (0x00000004)
    32    %10 = load_const (0x00000001)
    32    %11 = load_const (0x3f800000 = 1.000000)
    32    %12 = deref_var &v_coords (shader_in mediump vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    16x4  %14 = f2fmp %13
    16x4  %15 = mov %14
    16    %16 = mov %15.x
    16x4  %17 = mov %16.xxxx
    16x4  %18 = vec4 %17.x, %1.y, %1.z, %1.w
    16x4  %19 = mov %14
    16    %20 = mov %19.y
    16    %21 = mov %4 (0x3800)
    16    %22 = fmul %20, %21
    16x4  %23 = mov %22.xxxx
    16x4  %24 = vec4 %18.x, %23.y, %18.z, %18.w
    16x4  %25 = mov %14
    16    %26 = mov %25.z
    16    %27 = mov %5 (0x3400)
    16    %28 = fmul %26, %27
    16x4  %29 = mov %28.xxxx
    16x4  %30 = vec4 %24.x, %24.y, %29.z, %24.w
    16x4  %31 = mov %14
    16    %32 = mov %31.w
    16    %33 = mov %6 (0x3000)
    16    %34 = fmul %32, %33
    16x4  %35 = mov %34.xxxx
    16x4  %36 = vec4 %30.x, %30.y, %30.z, %35.w
    32    %37 = mov %7 (0x0)
    16    %38 = f2fmp %37
    32    %39 = mov %8 (0x0)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16    %40 = phi b0: %38, b4: %62
        32    %41 = phi b0: %39, b4: %65
        32    %42 = mov %41
        32    %43 = mov %9 (0x4)
        1     %44 = ilt %42, %43
        1     %45 = inot %44
                    // succs: b2 b3
        if %45 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        16    %46 = mov %40
        16x4  %47 = mov %36
        32    %48 = mov %41
        16    %49 = mov %47.x
        16    %50 = mov %47.y
        16    %51 = mov %47.z
        16    %52 = mov %47.w
        32    %53 = load_const (0x00000003)
        1     %54 = ilt %48, %53 (0x3)
        16    %55 = bcsel %54, %51, %52
        32    %56 = load_const (0x00000001)
        1     %57 = ilt %48, %56 (0x1)
        16    %58 = bcsel %57, %49, %50
        32    %59 = load_const (0x00000002)
        1     %60 = ilt %48, %59 (0x2)
        16    %61 = bcsel %60, %58, %55
        16    %62 = fadd %46, %61
        32    %63 = mov %41
        32    %64 = mov %10 (0x1)
        32    %65 = iadd %63, %64
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %66 = mov %11 (0x3f800000)
    16    %67 = f2fmp %66
    16x4  %68 = mov %67.xxxx
    16x4  %69 = vec4 %0.x, %0.y, %0.z, %68.w
    16    %70 = mov %40
    16x3  %71 = mov %70.xxx
    16x4  %72 = mov %71.xyzx
    16x4  %73 = vec4 %72.x, %72.y, %72.z, %69.w
    32    %74 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %75 = mov %73
    32x4  %76 = f2f32 %75
                @store_deref (%74, %76) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
"#,
    },
    /* normalize of a constructor of fewer lanes (glmark2's normal): ast_to_hir's
     * `vec_ctor`, read once for each of the body's three reads (lower.rs
     * `narrowing_ctor_arg`) */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: Some("precision mediump float; varying vec4 Color; void main() { gl_FragColor = Color; }"),
        src: "attribute vec3 normal; attribute vec4 p; uniform mat4 NormalMatrix; varying vec4 Color; void main(void) { vec3 N = normalize(vec3(NormalMatrix * vec4(normal, 1.0))); Color = vec4(N, 1.0); gl_Position = p; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x4   %1 = undefined
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x00000001 = 0.000000)
    32     %5 = load_const (0x00000002 = 0.000000)
    32     %6 = load_const (0x00000003 = 0.000000)
    32     %7 = load_const (0x3f800000 = 1.000000)
    32     %8 = mov %2 (0x3f800000)
    32x4   %9 = mov %8.xxxx
    32x4  %10 = vec4 %1.x, %1.y, %1.z, %9.w
    32    %11 = deref_var &normal (shader_in highp vec3)
    32x3  %12 = @load_deref (%11) (access=none)
    32x4  %13 = mov %12.xyzx
    32x4  %14 = vec4 %13.x, %13.y, %13.z, %10.w
    32    %15 = mov %3 (0x0)
    32    %16 = deref_var &NormalMatrix (uniform highp mat4)
    32    %17 = deref_array &(*%16)[%15] (uniform highp vec4)  // &NormalMatrix[%15]
    32x4  %18 = @load_deref (%17) (access=none)
    32x4  %19 = mov %14
    32    %20 = mov %19.x
    32x4  %21 = fmul %18, %20.xxxx
    32    %22 = mov %4 (0x1)
    32    %23 = deref_var &NormalMatrix (uniform highp mat4)
    32    %24 = deref_array &(*%23)[%22] (uniform highp vec4)  // &NormalMatrix[%22]
    32x4  %25 = @load_deref (%24) (access=none)
    32x4  %26 = mov %14
    32    %27 = mov %26.y
    32x4  %28 = fmul %25, %27.xxxx
    32x4  %29 = fadd %21, %28
    32    %30 = mov %5 (0x2)
    32    %31 = deref_var &NormalMatrix (uniform highp mat4)
    32    %32 = deref_array &(*%31)[%30] (uniform highp vec4)  // &NormalMatrix[%30]
    32x4  %33 = @load_deref (%32) (access=none)
    32x4  %34 = mov %14
    32    %35 = mov %34.z
    32x4  %36 = fmul %33, %35.xxxx
    32x4  %37 = fadd %29, %36
    32    %38 = mov %6 (0x3)
    32    %39 = deref_var &NormalMatrix (uniform highp mat4)
    32    %40 = deref_array &(*%39)[%38] (uniform highp vec4)  // &NormalMatrix[%38]
    32x4  %41 = @load_deref (%40) (access=none)
    32x4  %42 = mov %14
    32    %43 = mov %42.w
    32x4  %44 = fmul %41, %43.xxxx
    32x4  %45 = fadd %37, %44
    32x4  %46 = mov %45
    32x3  %47 = mov %46.xyz
    32    %48 = mov %7 (0x3f800000)
    32x4  %49 = mov %48.xxxx
    32x4  %50 = vec4 %0.x, %0.y, %0.z, %49.w
    32x3  %51 = mov %47
    32x3  %52 = mov %47
    32x3  %53 = mov %47
    32    %54 = fdot3 %52, %53
    32    %55 = frsq %54
    32x3  %56 = fmul %51, %55.xxx
    32x4  %57 = mov %56.xyzx
    32x4  %58 = vec4 %57.x, %57.y, %57.z, %50.w
    32    %59 = deref_var &Color (shader_out highp vec4)
    32x4  %60 = mov %58
                @store_deref (%59, %60) (wrmask=xyzw, access=none)
    32    %61 = deref_var &gl_Position (shader_out highp vec4)
    32    %62 = deref_var &p (shader_in highp vec4)
    32x4  %63 = @load_deref (%62) (access=none)
                @store_deref (%61, %63) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a call that is the condition itself (from_ir_call_tests.rs refused it): its
     * `vec_ctor` argument is grafted into `any_retval`'s statement, which the
     * condition takes whole */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision highp float; precision highp int; uniform vec4 u; varying vec4 v;  void main() { if (any(bvec2(v))) gl_FragColor = u; else gl_FragColor = v; }",
        mesa: r#"impl main {
    block b0:   // preds:
    1x2    %0 = load_const (false, false)
    32     %1 = deref_var &v (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32x4   %3 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    1x4    %4 = fneu %2, %3 (0.000000, 0.000000, 0.000000, 0.000000)
    1x2    %5 = mov %4.xy
    1x2    %6 = mov %0 (false, false)
    1      %7 = bany_inequal2 %5, %6
                // succs: b1 b2
    if %7 {
        block b1:   // preds: b0
        32     %8 = deref_var &gl_FragColor (shader_out mediump vec4)
        32     %9 = deref_var &u (uniform highp vec4)
        32x4  %10 = @load_deref (%9) (access=none)
                    @store_deref (%8, %10) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %11 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %12 = deref_var &v (shader_in highp vec4)
        32x4  %13 = @load_deref (%12) (access=none)
                    @store_deref (%11, %13) (wrmask=xyzw, access=none)
                    // succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
"#,
    },
    /* normalize of a matrix product narrowed (from_ir_tests.rs refused it) */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: None,
        src: "attribute vec4 a; uniform vec4 u; uniform mat4 u_m; void main() { gl_Position = vec4(normalize(vec3(u_m * a)), 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = load_const (0x00000003 = 0.000000)
    32     %5 = load_const (0x3f800000 = 1.000000)
    32     %6 = mov %1 (0x0)
    32     %7 = deref_var &u_m (uniform highp mat4)
    32     %8 = deref_array &(*%7)[%6] (uniform highp vec4)  // &u_m[%6]
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &a (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.x
    32x4  %13 = fmul %9, %12.xxxx
    32    %14 = mov %2 (0x1)
    32    %15 = deref_var &u_m (uniform highp mat4)
    32    %16 = deref_array &(*%15)[%14] (uniform highp vec4)  // &u_m[%14]
    32x4  %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &a (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = mov %19.y
    32x4  %21 = fmul %17, %20.xxxx
    32x4  %22 = fadd %13, %21
    32    %23 = mov %3 (0x2)
    32    %24 = deref_var &u_m (uniform highp mat4)
    32    %25 = deref_array &(*%24)[%23] (uniform highp vec4)  // &u_m[%23]
    32x4  %26 = @load_deref (%25) (access=none)
    32    %27 = deref_var &a (shader_in highp vec4)
    32x4  %28 = @load_deref (%27) (access=none)
    32    %29 = mov %28.z
    32x4  %30 = fmul %26, %29.xxxx
    32x4  %31 = fadd %22, %30
    32    %32 = mov %4 (0x3)
    32    %33 = deref_var &u_m (uniform highp mat4)
    32    %34 = deref_array &(*%33)[%32] (uniform highp vec4)  // &u_m[%32]
    32x4  %35 = @load_deref (%34) (access=none)
    32    %36 = deref_var &a (shader_in highp vec4)
    32x4  %37 = @load_deref (%36) (access=none)
    32    %38 = mov %37.w
    32x4  %39 = fmul %35, %38.xxxx
    32x4  %40 = fadd %31, %39
    32x4  %41 = mov %40
    32x3  %42 = mov %41.xyz
    32    %43 = mov %5 (0x3f800000)
    32x4  %44 = mov %43.xxxx
    32x4  %45 = vec4 %0.x, %0.y, %0.z, %44.w
    32x3  %46 = mov %42
    32x3  %47 = mov %42
    32x3  %48 = mov %42
    32    %49 = fdot3 %47, %48
    32    %50 = frsq %49
    32x3  %51 = fmul %46, %50.xxx
    32x4  %52 = mov %51.xyzx
    32x4  %53 = vec4 %52.x, %52.y, %52.z, %45.w
    32    %54 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %55 = mov %53
                @store_deref (%54, %55) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* `N` grafted into `d`'s right-hand side, then `d` into the output's: the
     * nested graft (glsl_ir.rs `grafts`, Chain::GraftIn) */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: Some("precision mediump float; varying vec4 Color; void main() { gl_FragColor = Color; }"),
        src: "attribute vec3 normal; attribute vec4 p; uniform mat4 NormalMatrix; uniform vec3 u; varying vec4 Color; void main(void) { vec3 N = normalize(vec3(NormalMatrix * vec4(normal, 1.0))); float d = max(dot(N, u), 0.0); Color = vec4(d); gl_Position = p; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000001 = 0.000000)
    32     %4 = load_const (0x00000002 = 0.000000)
    32     %5 = load_const (0x00000003 = 0.000000)
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = mov %1 (0x3f800000)
    32x4   %8 = mov %7.xxxx
    32x4   %9 = vec4 %0.x, %0.y, %0.z, %8.w
    32    %10 = deref_var &normal (shader_in highp vec3)
    32x3  %11 = @load_deref (%10) (access=none)
    32x4  %12 = mov %11.xyzx
    32x4  %13 = vec4 %12.x, %12.y, %12.z, %9.w
    32    %14 = mov %2 (0x0)
    32    %15 = deref_var &NormalMatrix (uniform highp mat4)
    32    %16 = deref_array &(*%15)[%14] (uniform highp vec4)  // &NormalMatrix[%14]
    32x4  %17 = @load_deref (%16) (access=none)
    32x4  %18 = mov %13
    32    %19 = mov %18.x
    32x4  %20 = fmul %17, %19.xxxx
    32    %21 = mov %3 (0x1)
    32    %22 = deref_var &NormalMatrix (uniform highp mat4)
    32    %23 = deref_array &(*%22)[%21] (uniform highp vec4)  // &NormalMatrix[%21]
    32x4  %24 = @load_deref (%23) (access=none)
    32x4  %25 = mov %13
    32    %26 = mov %25.y
    32x4  %27 = fmul %24, %26.xxxx
    32x4  %28 = fadd %20, %27
    32    %29 = mov %4 (0x2)
    32    %30 = deref_var &NormalMatrix (uniform highp mat4)
    32    %31 = deref_array &(*%30)[%29] (uniform highp vec4)  // &NormalMatrix[%29]
    32x4  %32 = @load_deref (%31) (access=none)
    32x4  %33 = mov %13
    32    %34 = mov %33.z
    32x4  %35 = fmul %32, %34.xxxx
    32x4  %36 = fadd %28, %35
    32    %37 = mov %5 (0x3)
    32    %38 = deref_var &NormalMatrix (uniform highp mat4)
    32    %39 = deref_array &(*%38)[%37] (uniform highp vec4)  // &NormalMatrix[%37]
    32x4  %40 = @load_deref (%39) (access=none)
    32x4  %41 = mov %13
    32    %42 = mov %41.w
    32x4  %43 = fmul %40, %42.xxxx
    32x4  %44 = fadd %36, %43
    32x4  %45 = mov %44
    32x3  %46 = mov %45.xyz
    32    %47 = deref_var &Color (shader_out highp vec4)
    32x3  %48 = mov %46
    32x3  %49 = mov %46
    32x3  %50 = mov %46
    32    %51 = fdot3 %49, %50
    32    %52 = frsq %51
    32x3  %53 = fmul %48, %52.xxx
    32    %54 = deref_var &u (uniform highp vec3)
    32x3  %55 = @load_deref (%54) (access=none)
    32    %56 = fdot3 %53, %55
    32    %57 = mov %6 (0x0)
    32    %58 = fmax %56, %57 // preserve:inf,nan
    32x4  %59 = mov %58.xxxx
                @store_deref (%47, %59) (wrmask=xyzw, access=none)
    32    %60 = deref_var &gl_Position (shader_out highp vec4)
    32    %61 = deref_var &p (shader_in highp vec4)
    32x4  %62 = @load_deref (%61) (access=none)
                @store_deref (%60, %62) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* the same of a plain argument */
    Case {
        stage: SHC_STAGE_VERTEX,
        other: Some("precision mediump float; varying vec4 Color; void main() { gl_FragColor = Color; }"),
        src: "attribute vec3 normal; attribute vec4 p; uniform vec3 u; varying vec4 Color; void main(void) { vec3 N = normalize(normal * 2.0); float d = max(dot(N, u), 0.0); Color = vec4(d); gl_Position = p; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x40000000 = 2.000000)
    32     %1 = load_const (0x40000000 = 2.000000)
    32     %2 = load_const (0x40000000 = 2.000000)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = deref_var &Color (shader_out highp vec4)
    32     %5 = deref_var &normal (shader_in highp vec3)
    32x3   %6 = @load_deref (%5) (access=none)
    32     %7 = mov %0 (0x40000000)
    32x3   %8 = fmul %6, %7.xxx
    32     %9 = deref_var &normal (shader_in highp vec3)
    32x3  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %1 (0x40000000)
    32x3  %12 = fmul %10, %11.xxx
    32    %13 = deref_var &normal (shader_in highp vec3)
    32x3  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %2 (0x40000000)
    32x3  %16 = fmul %14, %15.xxx
    32    %17 = fdot3 %12, %16
    32    %18 = frsq %17
    32x3  %19 = fmul %8, %18.xxx
    32    %20 = deref_var &u (uniform highp vec3)
    32x3  %21 = @load_deref (%20) (access=none)
    32    %22 = fdot3 %19, %21
    32    %23 = mov %3 (0x0)
    32    %24 = fmax %22, %23 // preserve:inf,nan
    32x4  %25 = mov %24.xxxx
                @store_deref (%4, %25) (wrmask=xyzw, access=none)
    32    %26 = deref_var &gl_Position (shader_out highp vec4)
    32    %27 = deref_var &p (shader_in highp vec4)
    32x4  %28 = @load_deref (%27) (access=none)
                @store_deref (%26, %28) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* glmark2's shadow fragment shader: a look-up's result grafted, its coordinate
     * a local's read */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: Some("const vec4 MaterialDiffuse = vec4(0.300000, 0.300000, 0.300000, 1.000000); attribute vec2 position; uniform mat4 LightMatrix; uniform mat4 ModelViewProjectionMatrix; varying vec4 ShadowCoord; varying vec4 Color; void main() { Color = MaterialDiffuse; vec4 pos4 = vec4(position, 0.0, 1.0); ShadowCoord = LightMatrix * pos4; gl_Position = ModelViewProjectionMatrix * pos4; }"),
        src: "precision mediump float; uniform sampler2D ShadowMap; varying vec4 Color; varying vec4 ShadowCoord; void main() { vec4 sc_perspective = ShadowCoord / ShadowCoord.w; sc_perspective.z += 0.1505; vec4 shadow_value = texture2D(ShadowMap, sc_perspective.st); float light_distance = shadow_value.x; float shadow = 1.0; if (ShadowCoord.w > 0.0 && light_distance < sc_perspective.z) { shadow = 0.5; } gl_FragColor = vec4(shadow * Color.rgb, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    16     %1 = load_const (0x3c00 = 1.000000 = 15360)
    16     %2 = load_const (0x30d1 = 0.150513)
    32     %3 = load_const (0x3f800000 = 1.000000)
    16     %4 = load_const (0x0000 = 0.000000)
    32     %5 = load_const (0x3f000000 = 0.500000)
    32     %6 = load_const (0x3f800000 = 1.000000)
    32     %7 = deref_var &ShadowCoord (shader_in mediump vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    16x4   %9 = f2fmp %8
    32    %10 = deref_var &ShadowCoord (shader_in mediump vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    16x4  %12 = f2fmp %11
    16    %13 = mov %12.w
    16x4  %14 = fdiv %9, %13.xxxx
    16x4  %15 = mov %14
    16    %16 = mov %15.z
    16    %17 = mov %2 (0x30d1)
    16    %18 = fadd %16, %17
    16x4  %19 = mov %18.xxxx
    16    %20 = mov %19.z
    16x4  %21 = mov %20.xxxx
    16x4  %22 = vec4 %14.x, %14.y, %21.z, %14.w
    32    %23 = deref_var &ShadowMap (uniform lowp sampler2D)
    16x4  %24 = mov %22
    16x2  %25 = mov %24.xy
    32x2  %26 = f2f32 %25
    16x4  %27 = (float16)tex %23 (texture_deref), %23 (sampler_deref), %26 (coord), 2D
    16    %28 = mov %27.x
    32    %29 = mov %3 (0x3f800000)
    16    %30 = f2fmp %29
    16    %31 = mov %4 (0x0)
    32    %32 = deref_var &ShadowCoord (shader_in mediump vec4)
    32x4  %33 = @load_deref (%32) (access=none)
    16x4  %34 = f2fmp %33
    16    %35 = mov %34.w
    1     %36 = flt %31, %35 // preserve:inf
    16    %37 = mov %28
    16x4  %38 = mov %22
    16    %39 = mov %38.z
    1     %40 = flt %37, %39 // preserve:inf
    1     %41 = iand %36, %40
                // succs: b1 b2
    if %41 {
        block b1:   // preds: b0
        32    %42 = mov %5 (0x3f000000)
        16    %43 = f2fmp %42
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    16    %44 = phi b1: %43, b2: %30
    32    %45 = mov %6 (0x3f800000)
    16    %46 = f2fmp %45
    16x4  %47 = mov %46.xxxx
    16x4  %48 = vec4 %0.x, %0.y, %0.z, %47.w
    16    %49 = mov %44
    32    %50 = deref_var &Color (shader_in mediump vec4)
    32x4  %51 = @load_deref (%50) (access=none)
    16x4  %52 = f2fmp %51
    16x3  %53 = mov %52.xyz
    16x3  %54 = fmul %49.xxx, %53
    16x4  %55 = mov %54.xyzx
    16x4  %56 = vec4 %55.x, %55.y, %55.z, %48.w
    32    %57 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %58 = mov %56
    32x4  %59 = f2f32 %58
                @store_deref (%57, %59) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* a store to the look-up's local between the graft's store and its read: no
     * graft (the kill check walks into the look-up's arguments) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; uniform sampler2D s; varying vec4 v; void main() { vec2 c = v.xy * 0.5; vec4 t = texture2D(s, c); c.x = 1.0; gl_FragColor = t * c.x; }",
        mesa: r#"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = deref_var &v (shader_in mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    16x4   %4 = f2fmp %3
    16x2   %5 = mov %4.xy
    16     %6 = mov %0 (0x3800)
    16x2   %7 = fmul %5, %6.xx
    32     %8 = deref_var &s (uniform lowp sampler2D)
    16x2   %9 = mov %7
    32x2  %10 = f2f32 %9
    16x4  %11 = (float16)tex %8 (texture_deref), %8 (sampler_deref), %10 (coord), 2D
    32    %12 = mov %1 (0x3f800000)
    32x2  %13 = mov %12.xx
    32    %14 = mov %13.x
    16    %15 = f2fmp %14
    16x2  %16 = mov %15.xx
    16x2  %17 = vec2 %16.x, %7.y
    32    %18 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %19 = mov %11
    16x2  %20 = mov %17
    16    %21 = mov %20.x
    16x4  %22 = fmul %19, %21.xxxx
    32x4  %23 = f2f32 %22
                @store_deref (%18, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a mediump vector constructor of fewer lanes returned before the end: its
     * 16-bit `vec_ctor` returned through a 32-bit `lowerp`, grafted into its
     * assignment (glmark2's ideas) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; uniform vec4 u; varying vec4 v; vec3 f(vec4 a, vec4 b) { if (a.w == 0.0) return vec3(-a); return b.xyz - a.xyz; } void main() { gl_FragColor = vec4(normalize(f(v, u)), 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = deref_var &v (shader_in mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = deref_var &u (uniform mediump f16vec4)
    16x4   %5 = @load_deref (%4) (access=none)
    32x4   %6 = f2f32 %5
    1      %7 = load_const (false)
    16     %8 = load_const (0x0000 = 0.000000)
    32x4   %9 = mov %3
    16x4  %10 = f2fmp %9
    16    %11 = mov %10.w
    16    %12 = mov %8 (0x0)
    1     %13 = feq %11, %12 // preserve:inf,nan
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        32x4  %14 = mov %3
        16x4  %15 = f2fmp %14
        16x4  %16 = fneg %15 // preserve:inf
        16x3  %17 = mov %16.xyz
        32x3  %18 = f2f32 %17
        32x3  %19 = mov %18
        1     %20 = load_const (true)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32x4  %21 = mov %6
        16x4  %22 = f2fmp %21
        16x3  %23 = mov %22.xyz
        32x4  %24 = mov %3
        16x4  %25 = f2fmp %24
        16x3  %26 = mov %25.xyz
        16x3  %27 = fsub %23, %26
        32x3  %28 = f2f32 %27
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32x3  %29 = phi b1: %19, b2: %28
    32x3  %30 = mov %29
    32x3  %31 = mov %30
    16x3  %32 = f2fmp %31
    32    %33 = mov %1 (0x3f800000)
    16    %34 = f2fmp %33
    16x4  %35 = mov %34.xxxx
    16x4  %36 = vec4 %0.x, %0.y, %0.z, %35.w
    16x3  %37 = mov %32
    16x3  %38 = mov %32
    16x3  %39 = mov %32
    16    %40 = fdot3 %38, %39
    16    %41 = frsq %40
    16x3  %42 = fmul %37, %41.xxx
    16x4  %43 = mov %42.xyzx
    16x4  %44 = vec4 %43.x, %43.y, %43.z, %36.w
    32    %45 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %46 = mov %44
    32x4  %47 = f2f32 %46
                @store_deref (%45, %47) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* the same returned at the end */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        other: None,
        src: "precision mediump float; uniform vec4 u; varying vec4 v; vec3 f(vec4 a) { return vec3(a * u); } void main() { gl_FragColor = vec4(f(v), 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = deref_var &v (shader_in mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32x4   %4 = mov %3
    16x4   %5 = f2fmp %4
    32     %6 = deref_var &u (uniform mediump f16vec4)
    16x4   %7 = @load_deref (%6) (access=none)
    16x4   %8 = fmul %5, %7
    16x3   %9 = mov %8.xyz
    32x3  %10 = f2f32 %9
    32x3  %11 = mov %10
    32x3  %12 = mov %11
    32    %13 = mov %1 (0x3f800000)
    16    %14 = f2fmp %13
    16x4  %15 = mov %14.xxxx
    16x4  %16 = vec4 %0.x, %0.y, %0.z, %15.w
    32x3  %17 = mov %12
    16x3  %18 = f2fmp %17
    16x4  %19 = mov %18.xyzx
    16x4  %20 = vec4 %19.x, %19.y, %19.z, %16.w
    32    %21 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %22 = mov %20
    32x4  %23 = f2f32 %22
                @store_deref (%21, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
];

/// Each case's translation is Mesa's at the `ssa` point.
#[test]
fn builtin_retvals_match_mesa_at_the_ssa_point() {
    for c in CASES {
        let other = c.other.map_or_else(|| hand_partner(c.stage, c.src), String::from);
        let ours = match at_ssa(c.stage, c.src, &other) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(&parse::impl_of(c.mesa)), "{}\n{ours}", c.src);
    }
}

/// The returns the translation does not build are refused by name.
#[test]
fn returned_builtins_outside_the_rules_are_refused_by_name() {
    let cases: &[(&str, &str)] = &[
        /* lower_precision's 16-bit `_retval` of a mediump float call */
        (
            "precision mediump float; varying vec4 v; uniform vec4 u; float f(vec4 a) { return dot(a, u); } void main() { gl_FragColor = vec4(f(v)); }",
            "a mediump float built-in's call a function returns bare",
        ),
        /* lower_precision's conversion of a lone read into a 16-bit
         * vec_ctor */
        (
            "precision mediump float; uniform vec4 u; varying vec4 v; vec3 f(vec4 a, vec4 b) { if (a.w == 0.0) return vec3(b); return a.xyz; } void main() { gl_FragColor = vec4(f(v, u), 1.0); }",
            "a mediump vector constructor of fewer lanes of a variable's read returned",
        ),
    ];
    for (src, want) in cases {
        match at_ssa(SHC_STAGE_FRAGMENT, src, &hand_partner(SHC_STAGE_FRAGMENT, src)) {
            Ok(t) => panic!("{src}: translated, not refused:\n{t}"),
            Err(e) => assert!(e.contains(want), "{src}: refused for another reason: {e}"),
        }
    }
}
