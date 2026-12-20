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

/// A reciprocal step of a varying's lane (a form of
/// [`forms_without_a_reference_stay_refused`]).
const RCP_VARYING: &str = "gl_FragColor = texture2D(m0, v_uv) + texture2D(m0, v_uv + vec2(1.0 / v_n.x, 0.0));";

/// The forms of [`forms_without_a_reference_stay_refused`] that the
/// shader NIR path takes since a look-up beside a read of the uniform
/// block translates there (snir from_ir/tex.rs `look_ups`, plan #494
/// snir-s1-bcd), each with its Mesa reference: a step's uniform lane the
/// colour reads too, a coordinate that is a product by a uniform alone or
/// by one lane of a uniform twice, and one lane of a varying the colour
/// reads beside the look-ups.
const SNIR_FORMS: &[(&str, &str)] = &[
    (
        "gm2snir_terrtex_rcp_uniform_read",
        "gl_FragColor = texture2D(m0, v_uv) + texture2D(m0, v_uv + vec2(1.0 / u.x, 0.0)) * u.x;",
    ),
    ("gm2snir_terrtex_uniform_product", "vec2 st = u * v_uv; gl_FragColor = texture2D(m0, st) + texture2D(m1, st);"),
    ("gm2snir_terrtex_scalar_affine", "vec2 st = s * v_uv + w; gl_FragColor = texture2D(m0, st) + texture2D(m1, st);"),
    (
        "gm2snir_terrtex_varying_lane",
        "vec2 st = u * v_uv + w; gl_FragColor = (texture2D(m0, st) + texture2D(m1, st)) * v_n.x;",
    ),
];

/// Two lanes of a varying the colour reads beside the look-ups, in a
/// constructor with constants (gm2snir_terrtex_varying_pair): the shader
/// NIR path compiles it, not to Mesa's words. Its first differing word is
/// fs.fragment [2]: the path converts `v_n.xy` (`V2F32_TO_V2F16 r1, r2^,
/// r3^`) before the coordinate's `FMA.v2f16 r0, u2.w0, r0^, u2.w1`, Mesa
/// after it, and the two look-ups then come in the other order.
const VARYING_PAIR: &str =
    "vec2 st = u * v_uv + w; gl_FragColor = (texture2D(m0, st) + texture2D(m1, st)) * vec4(v_n.xy, 1.0, 1.0);";

/// Forms beside these that no `gm2_terrtex_` reference draws stay refused
/// on the old walks (the shader NIR path takes them, each against a
/// `gm2snir_terrtex_` reference: the tests below): a step's
/// uniform lane the colour reads too, a reciprocal step of a varying's
/// lane, a coordinate that is a product by a uniform alone or by one lane
/// of a uniform twice, and one lane or two of a varying the colour reads
/// beside the look-ups (the tangent frame's and the eye vector's are `vec3`s
/// read whole).
#[test]
fn forms_without_a_reference_stay_refused() {
    let _one = one_at_a_time();
    let mut bodies = vec![RCP_VARYING, VARYING_PAIR];
    bodies.extend(SNIR_FORMS.iter().map(|&(_, b)| b));
    for b in bodies {
        /* the shader NIR path takes these forms, each byte-equal to its
         * reference (the tests below) */
        if cfg!(feature = "mali-shader-nir") {
            continue;
        }
        let fs = format!("{HEAD} {b} }}");
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles, but no reference draws it"),
            Err(e) => assert!(mali_ref::is_gap(&e), "`{b}`: {e}"),
        }
    }
}

/// The reciprocal step of a varying's lane on the shader NIR path: the
/// pair of [`RCP_VARYING`] (gm2snir_terrtex_rcp_varying), byte-equal to
/// its Mesa reference. The old walks refuse it (the test above).
#[cfg(feature = "mali-shader-nir")]
#[test]
fn a_reciprocal_step_of_a_varying_lane_matches_mesa_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    let r = mali_ref::Reference::load("gm2snir_terrtex_rcp_varying");
    assert_eq!(r.fs.trim(), format!("{HEAD} {RCP_VARYING} }}"), "the reference is the form's pair");
    mali_ref::assert_matches("gm2snir_terrtex_rcp_varying");
}

/// The forms of [`SNIR_FORMS`] on the shader NIR path: each pair
/// byte-equal to its Mesa reference. The old walks refuse them (the test
/// above).
#[cfg(feature = "mali-shader-nir")]
#[test]
fn the_forms_beside_a_uniform_read_match_mesa_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    for &(name, b) in SNIR_FORMS {
        let r = mali_ref::Reference::load(name);
        assert_eq!(r.fs.trim(), format!("{HEAD} {b} }}"), "{name}: the reference is the form's pair");
        mali_ref::assert_matches(name);
    }
}

/// [`VARYING_PAIR`] on the shader NIR path: it compiles, and its words
/// still differ from its reference (the first at fs.fragment [2]). When
/// they are Mesa's, the form moves to [`SNIR_FORMS`].
#[cfg(feature = "mali-shader-nir")]
#[test]
fn two_lanes_of_a_varying_beside_the_look_ups_compile_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    let name = "gm2snir_terrtex_varying_pair";
    let r = mali_ref::Reference::load(name);
    assert_eq!(r.fs.trim(), format!("{HEAD} {VARYING_PAIR} }}"), "{name}: the reference is the form's pair");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(!d.is_empty(), "{name}: the words are Mesa's now; move the form to SNIR_FORMS");
    println!("{name}:\n{}", d.join("\n"));
}
