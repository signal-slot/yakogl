// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 terrain's (scene 22) fragment shaders c549 (the normal from the
//! height map) and 4d26 (the lit terrain) on the Mali, TEX_MULTI's route
//! (`nir_fs::multi16`, plan #508 fix-tex-terrain; docs/notes/
//! mali-tilt-shift.md section 4), against the Mesa 26.2.1 drm-shim
//! references `tools/mali/testdata/gm2_terrtex_*`, byte for byte.
//!
//! - c549's taps at `v + vec2(1.0 / u.x, 0.0)` and `v + vec2(0.0, 1.0 /
//!   u.y)`: the reciprocal of a uniform lane is a tilt-shift step
//!   (`FRCP.f16 r3, u2.w1.h00`, rule 1);
//! - c549's colour `0.5 * normalize(n) + 0.5`: the dot chain, `frsq`, the
//!   constant moved up the product (nir_opt_algebraic.py:2394) and the x
//!   and y lanes one `FMA.v2f16` each (rule 3);
//! - 4d26's coordinate `u_tile * v + u_shift`: the two uniform words, one
//!   `FMA.v2f16 r2, u2.w0, r2^, u2.w1` shared by its look-ups (rule 2), and
//!   its `mix` of two look-ups by a third over the texel words.
//!
//! 4d26 as a whole (gm2_terrtex_4: the tangent frame; _5: the point light,
//! its fp32 vector, `pow`, the range select) stays refused: its lit colour
//! is the gap bump 77c5 has (docs/notes/mali-tex-multi.md section 5).
//!
//! glmark2's own text is GPL-3.0 and never committed; the references are
//! original reductions drawn with `--uniform-values`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_tex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const MULTI: &str = "a fragment shader texture look-up beside another";

/// c549's three taps of one map, two stepped by `1.0 / u_texels`: both
/// `FRCP.f16` of the FAU word's halves at the top, `U16_TO_U32` and
/// `MKVEC.v2i16 0x0.h0, t.h0` the step vectors.
#[test]
fn gm2_terrtex_1_reciprocal_step_matches_its_reference() {
    mali_ref::assert_matches("gm2_terrtex_1");
}

/// c549 whole: the taps and `0.5 * normalize(vec3(dx, dy, h)) + 0.5`.
#[test]
fn gm2_terrtex_2_normal_from_height_matches_its_reference() {
    mali_ref::assert_matches("gm2_terrtex_2");
}

/// 4d26's overlay coordinate and its blend: `vec4(vec3(1.0), alpha) *
/// mix(g, r, 1.0 - t)`, the `(1.0, alpha)` pair a `MKVEC.v2i16` of the
/// constant word's half and the uniform's.
#[test]
fn gm2_terrtex_3_affine_coordinate_matches_its_reference() {
    mali_ref::assert_matches("gm2_terrtex_3");
}

/// The tangent frame and the light of 4d26 stay refused (TEX_MULTI) until
/// bump 77c5's lit colour has its lowering.
#[test]
fn the_lit_terrain_stays_refused() {
    let pins = [("gm2_terrtex_4", MULTI), ("gm2_terrtex_5", MULTI)];
    let moved: Vec<String> = pins.iter().filter_map(|(n, t)| mali_ref::refusal_change(n, t)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

const VS: &str = "attribute vec4 a_pos; attribute vec2 a_uv; varying vec2 v_uv; \
                  void main() { v_uv = a_uv; gl_Position = a_pos; }";

/// Neighbours of the admitted forms that no reference draws stay refused:
/// a step of a reciprocal of a computed value, an affine coordinate whose
/// factor is not one uniform word, a `vec4` uniform read by the colour.
#[test]
fn forms_without_a_reference_stay_refused() {
    let head = "precision mediump float; varying vec2 v_uv; uniform sampler2D s; uniform vec4 u; \
                uniform vec2 w; uniform float k; void main() {";
    let bodies = [
        "gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + vec2(1.0 / (u.x + 1.0), 0.0));",
        "gl_FragColor = texture2D(s, v_uv) + texture2D(s, vec2(k, k) * v_uv + w);",
        "gl_FragColor = texture2D(s, v_uv) * u + texture2D(s, w * v_uv + w);",
    ];
    for b in bodies {
        let fs = format!("{head} {b} }}");
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles, but no reference draws it"),
            Err(e) => assert!(e.contains("Valhall:"), "`{b}`: {e}"),
        }
    }
}
