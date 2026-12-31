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
//! - 4d26's tangent frame, `normalize(mat3(v_t, v_b, v_n) * bump)`: the
//!   three `vec3` varyings converted where the constructor names them, by
//!   the aligned pairs of the slots the link packed them into
//!   (`V2F32_TO_V2F16 r3, r8^, r9^`, `V2F32_TO_V2F16 r4, r10^, r11^`), a
//!   varying's x and y of two conversions one `vec2` (`MKVEC.v2i16 r9,
//!   r3.h1, r4.h0`) under an operation of two lanes (gm2_terrtex_4);
//! - 4d26 whole: the light. The local declared `highp` takes the fp16 sum
//!   widened (`F16_TO_F32`) and is an fp32 island (`FMA.f32`, `FRSQ.f32`,
//!   `FRCP.f32`, `FMIN.f32`) that widens the mediump locals it reads in a
//!   statement of their own and is narrowed where a mediump variable takes
//!   it (`FADD.f32 r5.h0, r5^, 0x0.neg`); `pow` of two fp16 lanes at fp32
//!   (`FREXPE.f32.log` .. `FMA_RSCALE.f32` .. `FEXP.f32`); the pass of the
//!   light loop in GLSL's order, the locals read once grafted into the
//!   statement that reads them (gm2_terrtex_5, its fragment program).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_tex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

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

/// 4d26 without the light: the tangent frame's three `vec3` varyings
/// beside the look-ups, the normal map's vector turned by them.
#[test]
fn gm2_terrtex_4_the_tangent_frame_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrtex_4");
}

/// 4d26 whole (five look-ups, the tangent frame, the light loop of one,
/// the `highp` light vector, `pow`, the ambient term): the pair compiles
/// and its fragment program, its work registers, its preload and its FAU
/// words are Mesa's, byte for byte. The vertex stage of this pair is not
/// this test's: its varying program reads `u_mv` for `v_eye`, and Mesa
/// keeps each column's fourth word in the FAU table there where the
/// vertex compiler keeps three (the same vertex shader is byte-equal in
/// gm2_terrtex_3 and _4, which do not read `v_eye`).
#[test]
fn gm2_terrtex_5_the_lit_fragment_program_matches_its_reference() {
    let _one = one_at_a_time();
    let r = mali_ref::Reference::load("gm2_terrtex_5");
    let pair =
        mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("gm2_terrtex_5: the pair is refused: {e}"));
    let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|d| d.starts_with("fs")).collect();
    assert!(d.is_empty(), "gm2_terrtex_5: the fragment stage differs from its reference:\n{}", d.join("\n"));
}

/// The five references of the family: four byte-equal, the fifth compiles
/// (its fragment stage is the test above), none a back-end defect.
#[test]
fn the_family_keeps_its_contract() {
    let _one = one_at_a_time();
    mali_ref::assert_contract(
        "gm2_terrtex_",
        &["gm2_terrtex_1", "gm2_terrtex_2", "gm2_terrtex_3", "gm2_terrtex_4"],
        &["gm2_terrtex_5"],
    );
}

/// Forms beside the five references that glmark2 does not draw, each
/// with the name of its Mesa 26.2.1 reference on the shader NIR path
/// (`tools/mali/testdata/gm2snir_terrtex_<name>`, drawn with
/// tools/mali/deqp_ref.sh --instrument shim): a step's uniform lane the
/// colour reads too, a reciprocal step of a varying's lane, a coordinate
/// that is a product by a uniform alone or by one lane of a uniform twice,
/// and one lane or two of a varying the colour reads beside the look-ups
/// (the tangent frame's and the eye vector's are `vec3`s read whole).
const FORMS: &[(&str, &str)] = &[
    ("rcp_uniform_read", "gl_FragColor = texture2D(m0, v_uv) + texture2D(m0, v_uv + vec2(1.0 / u.x, 0.0)) * u.x;"),
    ("rcp_varying", "gl_FragColor = texture2D(m0, v_uv) + texture2D(m0, v_uv + vec2(1.0 / v_n.x, 0.0));"),
    ("uniform_scale", "vec2 st = u * v_uv; gl_FragColor = texture2D(m0, st) + texture2D(m1, st);"),
    ("lane_twice", "vec2 st = s * v_uv + w; gl_FragColor = texture2D(m0, st) + texture2D(m1, st);"),
    ("varying_lane", "vec2 st = u * v_uv + w; gl_FragColor = (texture2D(m0, st) + texture2D(m1, st)) * v_n.x;"),
    (
        "varying_lanes",
        "vec2 st = u * v_uv + w; gl_FragColor = (texture2D(m0, st) + texture2D(m1, st)) * vec4(v_n.xy, 1.0, 1.0);",
    ),
];

/// The old walks hold the [`FORMS`] back: each is its Mesa reference's
/// pair (`gm2snir_terrtex_<name>`), refused as a gap or byte-equal to it
/// (printed); admitted with other words than Mesa's, it fails
/// (`mali_ref::held_change`).
#[cfg(not(mali_snir))]
#[test]
fn forms_without_a_reference_stay_refused() {
    let _one = one_at_a_time();
    let mut bad = Vec::new();
    for (name, b) in FORMS {
        let full = format!("gm2snir_terrtex_{name}");
        let r = mali_ref::Reference::load(&full);
        assert_eq!(r.vs.trim(), VS, "{name}: the reference is the form's pair");
        assert_eq!(r.fs.trim(), format!("{HEAD} {b} }}"), "{name}: the reference is the form's pair");
        bad.extend(mali_ref::held_change(&full, ""));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The [`FORMS`] on the shader NIR path, against their Mesa references:
/// the path takes a look-up beside a uniform of the block
/// (src/shaderc/online/nir/from_ir/tex.rs, its head), and every form compiles. Five are Mesa's words, byte
/// for byte. `varying_lanes` is not yet: the path converts `v_n.xy`
/// before the coordinate's `FMA.v2f16` where Mesa converts it after, and
/// stages the two look-ups in the other order (the same operations, the
/// sum the same). It is held to compiling; byte-equal is printed as an
/// improvement.
#[cfg(mali_snir)]
#[test]
fn the_forms_keep_their_contract_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    for (name, b) in FORMS {
        let r = mali_ref::Reference::load(&format!("gm2snir_terrtex_{name}"));
        assert_eq!(r.vs.trim(), VS, "{name}: the reference is the form's pair");
        assert_eq!(r.fs.trim(), format!("{HEAD} {b} }}"), "{name}: the reference is the form's pair");
    }
    mali_ref::assert_contract(
        "gm2snir_terrtex_",
        &["rcp_uniform_read", "rcp_varying", "uniform_scale", "lane_twice", "varying_lane"],
        &["varying_lanes"],
    );
}
