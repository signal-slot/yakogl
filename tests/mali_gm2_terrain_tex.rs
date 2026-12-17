// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 terrain (22) fs c549's and fs 4d26's look-ups on the Mali (plan
//! #508 fix-tex-terrain, TEX_MULTI), against the Mesa 26.2.1 drm-shim
//! references `tools/mali/testdata/gm2_terrtex_*`, byte for byte
//! (docs/notes/mali-tilt-shift.md section 4):
//!
//! - a step that is the reciprocal of a uniform's lane (`v + vec2(1.0 /
//!   u.x, 0.0)`): `FRCP.f16 r3, u2.w1.h00`, then the tilt form's vector and
//!   `FADD.v2f16` (gm2_terrtex_1);
//! - c549's colour `0.5 * normalize(vec3(dx, dy, h)) + 0.5`: the dot
//!   product a chain of `FMA.v2f16` from the uniform's lane, `FRSQ.f16`,
//!   the constant moved up the product (`(n * 0.5) * rsq`), x and y one
//!   operation of two lanes over `MKVEC.v2i16 r0, r1^.h0, r0^.h0`
//!   (gm2_terrtex_2);
//! - 4d26's coordinate `u_tile * v + u_shift`: one `FMA.v2f16 r2, u2.w0,
//!   r2^, u2.w1` of two words of the uniform block, widened once, for every
//!   look-up that reads it, and the colour's `vec4(vec3(1.0), alpha) *
//!   mix(..)` with `MKVEC.v2i16 r2, u5.w0.h0, r2^.h0` (gm2_terrtex_3).
//!
//! 4d26's tangent frame and its light (gm2_terrtex_4, _5) are not look-up
//! forms: three `vec3` varyings read by the colour beside the look-ups,
//! bump fs 77c5's lit colour (docs/notes/mali-tex-multi.md section 5).
//! They stay refused, so 4d26 does.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_tex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

const TEX_MULTI: &str = "texture look-up beside another in a form only a lone look-up takes";

const VS: &str = "attribute highp vec4 a_pos; attribute highp vec3 a_n; varying vec2 v_uv; varying vec3 v_n; \
                  void main() { gl_Position = a_pos; v_uv = a_pos.xy * 0.5; v_n = a_n; }";
const HEAD: &str = "precision mediump float; uniform sampler2D m0; uniform sampler2D m1; uniform vec2 u; \
                    uniform vec2 w; uniform float s; varying vec2 v_uv; varying vec3 v_n; void main() {";

/// Three taps of one map, two stepped by `1.0 / u.x` and `1.0 / u.y`: both
/// `FRCP.f16` of the uniform word's halves at the top, each step vector
/// the tilt form's (`U16_TO_U32 r1, r3^.h0`, `MKVEC.v2i16 r3, 0x0.h0,
/// r4^.h0`).
#[test]
fn gm2_terrtex_1_reciprocal_steps_match_their_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrtex_1");
}

/// c549 whole: those taps and the normalised vector mapped to [0, 1].
#[test]
fn gm2_terrtex_2_the_normal_from_height_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrtex_2");
}

/// Two look-ups at `u_tile * v + u_shift`, one at the varying: the
/// coordinate made and widened once, the second look-up's staging words
/// `MOV.i32` copies; the `(1.0, alpha)` pair of the blend's product.
#[test]
fn gm2_terrtex_3_the_affine_coordinate_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrtex_3");
}

/// 4d26's tangent frame (gm2_terrtex_4) and its whole shape with the
/// light (gm2_terrtex_5) keep the look-up family's refusal: the colour
/// reads varyings beside the look-ups. The three lowered references stay
/// byte-equal and none of the five is a back-end defect.
#[test]
fn the_tangent_frame_and_the_light_stay_refused() {
    let _one = one_at_a_time();
    let moved: Vec<String> =
        ["gm2_terrtex_4", "gm2_terrtex_5"].iter().filter_map(|n| mali_ref::refusal_change(n, TEX_MULTI)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
    mali_ref::assert_contract("gm2_terrtex_", &["gm2_terrtex_1", "gm2_terrtex_2", "gm2_terrtex_3"], &[]);
}

/// Forms beside these that no reference draws stay refused: a step's
/// uniform lane the colour reads too, a reciprocal step of a varying's
/// lane, a coordinate that is a product by a uniform alone or by one lane
/// of a uniform twice, and a varying the colour reads beside the look-ups.
#[test]
fn forms_without_a_reference_stay_refused() {
    let _one = one_at_a_time();
    let bodies = [
        "gl_FragColor = texture2D(m0, v_uv) + texture2D(m0, v_uv + vec2(1.0 / u.x, 0.0)) * u.x;",
        "gl_FragColor = texture2D(m0, v_uv) + texture2D(m0, v_uv + vec2(1.0 / v_n.x, 0.0));",
        "vec2 st = u * v_uv; gl_FragColor = texture2D(m0, st) + texture2D(m1, st);",
        "vec2 st = s * v_uv + w; gl_FragColor = texture2D(m0, st) + texture2D(m1, st);",
        "vec2 st = u * v_uv + w; gl_FragColor = (texture2D(m0, st) + texture2D(m1, st)) * v_n.x;",
    ];
    for b in bodies {
        let fs = format!("{HEAD} {b} }}");
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles, but no reference draws it"),
            Err(e) => assert!(mali_ref::is_gap(&e), "`{b}`: {e}"),
        }
    }
}
