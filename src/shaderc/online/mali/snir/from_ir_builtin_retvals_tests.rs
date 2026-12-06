// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The built-in calls whose `<name>_retval` GLSL keeps
//! (from_ir/builtin_retvals.rs) against Mesa's own NIR, and the shapes it
//! refuses by name.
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
    /* a bare `return all(...)` of mediump operands: `all_retval` stored, read by the return (one mov more than a grafted call) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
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
];

/// Each case's translation is Mesa's at the `ssa` point.
#[test]
fn builtin_retvals_match_mesa_at_the_ssa_point() {
    for c in CASES {
        let ours = match at_ssa(c.stage, c.src, &hand_partner(c.stage, c.src)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(&parse::impl_of(c.mesa)), "{}\n{ours}", c.src);
    }
}

/// The returned built-ins the translation does not build are refused by
/// name.
#[test]
fn returned_builtins_outside_the_rules_are_refused_by_name() {
    let cases: &[(&str, &str)] = &[
        /* lower_precision's 16-bit `_retval` of a mediump float call */
        (
            "precision mediump float; varying vec4 v; uniform vec4 u; float f(vec4 a) { return dot(a, u); } void main() { gl_FragColor = vec4(f(v)); }",
            "a mediump float built-in's call a function returns bare",
        ),
    ];
    for (src, want) in cases {
        match at_ssa(SHC_STAGE_FRAGMENT, src, &hand_partner(SHC_STAGE_FRAGMENT, src)) {
            Ok(t) => panic!("{src}: translated, not refused:\n{t}"),
            Err(e) => assert!(e.contains(want), "{src}: refused for another reason: {e}"),
        }
    }
}
