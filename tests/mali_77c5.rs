// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! TEX_MULTI at a highp computed coordinate on the Mali (plan #367
//! proto-scene11-77c5): glmark2 bump fs 77c5 (scene 11, bump-render=height)
//! samples its height map three times in a mediump shader, at a highp
//! varying and at the varying plus a constant step in x and in y. Checked
//! against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_hpmulti_*` byte for byte
//! (docs/notes/mali-tex-multi.md section 5).
//!
//! Mesa keeps the coordinate fp32 (lower_precision lowers nothing that
//! reads a highp varying): each tap's moved lane one `FADD_IMM.f32` of the
//! load's word, the other lane's `+ 0.0` folded to the load's word (NIR's
//! 32-bit vectors are scalars by then), the look-up reading the words as
//! they are; the texels are fp16 and the colour is fp16 pairs over them.
//! The lit arithmetic of 77c5 beside its look-ups (the colour reading other
//! varyings) has no lowering yet and stays refused (TEX_MULTI).
//!
//! Each pair is built as glCompileShader and glLinkProgram build it
//! (`tests/mali_ref/mod.rs`) and compared in every region. The references
//! were drawn with `--uniform-values`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_77c5
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const MULTI: &str = "a fragment shader texture look-up beside another";

/// `texture2D(s, v) + texture2D(s, v + vec2(0.25, 0.0))` with `v` highp:
/// the first look-up at the load (`TEX_SINGLE ... @r0:r1`), then
/// `FADD_IMM.f32 r0, r0, #0x3E800000` and the second look-up at `r0:r1`,
/// the texels summed as `FADD.v2f16` of their words.
#[test]
fn gm2_hpmulti_1_highp_varying_beside_offset_matches_its_reference() {
    mali_ref::assert_matches("gm2_hpmulti_1");
}

/// A height map's three taps (77c5's first lines): at the varying, at
/// `x + 0.125` (`FADD_IMM.f32` of the load's x, staged beside the load's
/// y) and at `y + 0.125`, one lane of each texel, the differences
/// `FADD.v2f16 .h00, .neg.h00` and the colour one `MKVEC.v2i16`.
#[test]
fn gm2_hpmulti_2_height_map_taps_match_their_reference() {
    mali_ref::assert_matches("gm2_hpmulti_2");
}

const VS: &str = "attribute vec4 a_pos; attribute vec2 a_uv; attribute vec3 a_n; attribute vec3 a_t; \
                  varying vec2 v_uv; varying vec3 n; varying vec3 t; \
                  void main() { v_uv = a_uv; n = a_n; t = a_t; gl_Position = a_pos; }";

/// Forms beside a highp coordinate that no reference draws stay refused:
/// the colour reading another varying (77c5's `NormalEye - height_factor *
/// dh.x * TangentEye`, the next refusal of scene 11), a highp coordinate of
/// a product, and a highp coordinate whose sum reads a uniform.
#[test]
fn forms_without_a_reference_stay_refused() {
    let head = "precision mediump float; uniform sampler2D s; uniform highp vec2 u; varying highp vec2 v_uv; \
                varying vec3 n; varying vec3 t; void main() {";
    let bodies = [
        "float h = texture2D(s, v_uv).x; float hx = texture2D(s, v_uv + vec2(0.125, 0.0)).x; \
         gl_FragColor = vec4(n - 5.0 * (hx - h) * t, 1.0);",
        "gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv * 0.5);",
        "gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + u);",
    ];
    for (k, b) in bodies.iter().enumerate() {
        let fs = format!("{head} {b} }}");
        let want = if k == 0 { MULTI } else { "Valhall:" };
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles, but no reference draws it"),
            Err(e) => assert!(e.contains(want), "`{b}`: {e}"),
        }
    }
}
