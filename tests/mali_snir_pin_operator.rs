// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! 60 more dEQP-GLES2 `shaders.operator` programs (unary and binary
//! operators, angle, exponential, common and geometric functions,
//! comparisons, selection and sequence) across precisions and both stages,
//! none of them in another `mali_snir_pin_*` fixture directory. Each
//! compiles to Mesa's words; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_operator/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_operator/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_operator
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_operator/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_operator");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn minus_lowp_ivec4_fragment() {
    gives_mesas_words("minus_lowp_ivec4_fragment");
}

#[test]
fn plus_lowp_ivec3_fragment() {
    gives_mesas_words("plus_lowp_ivec3_fragment");
}

#[test]
fn post_decrement_effect_lowp_ivec3_fragment() {
    gives_mesas_words("post_decrement_effect_lowp_ivec3_fragment");
}

#[test]
fn post_decrement_result_lowp_ivec3_fragment() {
    gives_mesas_words("post_decrement_result_lowp_ivec3_fragment");
}

#[test]
fn post_increment_effect_lowp_ivec3_fragment() {
    gives_mesas_words("post_increment_effect_lowp_ivec3_fragment");
}

#[test]
fn post_increment_result_lowp_ivec3_vertex() {
    gives_mesas_words("post_increment_result_lowp_ivec3_vertex");
}

#[test]
fn pre_decrement_effect_lowp_ivec3_vertex() {
    gives_mesas_words("pre_decrement_effect_lowp_ivec3_vertex");
}

#[test]
fn pre_decrement_result_lowp_ivec3_vertex() {
    gives_mesas_words("pre_decrement_result_lowp_ivec3_vertex");
}

#[test]
fn pre_increment_effect_lowp_ivec3_vertex() {
    gives_mesas_words("pre_increment_effect_lowp_ivec3_vertex");
}

#[test]
fn pre_increment_result_lowp_ivec3_vertex() {
    gives_mesas_words("pre_increment_result_lowp_ivec3_vertex");
}

#[test]
fn add_lowp_int_ivec4_vertex() {
    gives_mesas_words("add_lowp_int_ivec4_vertex");
}

#[test]
fn add_assign_effect_lowp_ivec4_int_vertex() {
    gives_mesas_words("add_assign_effect_lowp_ivec4_int_vertex");
}

#[test]
fn add_assign_result_mediump_ivec3_int_vertex() {
    gives_mesas_words("add_assign_result_mediump_ivec3_int_vertex");
}

#[test]
fn div_mediump_ivec2_int_fragment() {
    gives_mesas_words("div_mediump_ivec2_int_fragment");
}

#[test]
fn div_assign_result_highp_ivec2_int_fragment() {
    gives_mesas_words("div_assign_result_highp_ivec2_int_fragment");
}

#[test]
fn equal_lowp_vec2_vertex() {
    gives_mesas_words("equal_lowp_vec2_vertex");
}

#[test]
fn mul_highp_vec3_fragment() {
    gives_mesas_words("mul_highp_vec3_fragment");
}

#[test]
fn mul_assign_effect_highp_vec3_fragment() {
    gives_mesas_words("mul_assign_effect_highp_vec3_fragment");
}

#[test]
fn mul_assign_result_lowp_vec2_fragment() {
    gives_mesas_words("mul_assign_result_lowp_vec2_fragment");
}

#[test]
fn sub_highp_ivec2_int_vertex() {
    gives_mesas_words("sub_highp_ivec2_int_vertex");
}

#[test]
fn sub_assign_effect_highp_ivec2_int_vertex() {
    gives_mesas_words("sub_assign_effect_highp_ivec2_int_vertex");
}

#[test]
fn sub_assign_result_lowp_int_fragment() {
    gives_mesas_words("sub_assign_result_lowp_int_fragment");
}

#[test]
fn acos_mediump_vec4_fragment() {
    gives_mesas_words("acos_mediump_vec4_fragment");
}

#[test]
fn cos_highp_float_vertex() {
    gives_mesas_words("cos_highp_float_vertex");
}

#[test]
fn sin_highp_vec3_vertex() {
    gives_mesas_words("sin_highp_vec3_vertex");
}

#[test]
fn tan_lowp_float_vertex() {
    gives_mesas_words("tan_lowp_float_vertex");
}

#[test]
fn exp_mediump_vec3_vertex() {
    gives_mesas_words("exp_mediump_vec3_vertex");
}

#[test]
fn inversesqrt_mediump_float_vertex() {
    gives_mesas_words("inversesqrt_mediump_float_vertex");
}

#[test]
fn log2_highp_vec3_vertex() {
    gives_mesas_words("log2_highp_vec3_vertex");
}

#[test]
fn sqrt_highp_vec2_fragment() {
    gives_mesas_words("sqrt_highp_vec2_fragment");
}

#[test]
fn ceil_highp_float_fragment() {
    gives_mesas_words("ceil_highp_float_fragment");
}

#[test]
fn clamp_lowp_vec4_vertex() {
    gives_mesas_words("clamp_lowp_vec4_vertex");
}

#[test]
fn fract_lowp_vec2_vertex() {
    gives_mesas_words("fract_lowp_vec2_vertex");
}

#[test]
fn max_mediump_vec3_vertex() {
    gives_mesas_words("max_mediump_vec3_vertex");
}

#[test]
fn mix_highp_vec2_float_vertex() {
    gives_mesas_words("mix_highp_vec2_float_vertex");
}

#[test]
fn mod_highp_vec4_float_vertex() {
    gives_mesas_words("mod_highp_vec4_float_vertex");
}

#[test]
fn smoothstep_highp_vec2_vertex() {
    gives_mesas_words("smoothstep_highp_vec2_vertex");
}

#[test]
fn step_lowp_float_vec3_fragment() {
    gives_mesas_words("step_lowp_float_vec3_fragment");
}

#[test]
fn distance_highp_vec4_vertex() {
    gives_mesas_words("distance_highp_vec4_vertex");
}

#[test]
fn dot_mediump_vec4_fragment() {
    gives_mesas_words("dot_mediump_vec4_fragment");
}

#[test]
fn length_highp_vec3_vertex() {
    gives_mesas_words("length_highp_vec3_vertex");
}

#[test]
fn normalize_mediump_vec3_vertex() {
    gives_mesas_words("normalize_mediump_vec3_vertex");
}

#[test]
fn refract_highp_vec3_float_fragment() {
    gives_mesas_words("refract_highp_vec3_float_fragment");
}

#[test]
fn equal_mediump_ivec2_vertex() {
    gives_mesas_words("equal_mediump_ivec2_vertex");
}

#[test]
fn greater_than_equal_highp_ivec4_fragment() {
    gives_mesas_words("greater_than_equal_highp_ivec4_fragment");
}

#[test]
fn less_than_mediump_ivec2_vertex() {
    gives_mesas_words("less_than_mediump_ivec2_vertex");
}

#[test]
fn not_equal_highp_ivec4_fragment() {
    gives_mesas_words("not_equal_highp_ivec4_fragment");
}

#[test]
fn equal_mediump_vec2_vertex() {
    gives_mesas_words("equal_mediump_vec2_vertex");
}

#[test]
fn greater_than_equal_highp_vec4_fragment() {
    gives_mesas_words("greater_than_equal_highp_vec4_fragment");
}

#[test]
fn less_than_mediump_vec2_vertex() {
    gives_mesas_words("less_than_mediump_vec2_vertex");
}

#[test]
fn not_equal_highp_vec4_fragment() {
    gives_mesas_words("not_equal_highp_vec4_fragment");
}

#[test]
fn all_bvec4_fragment() {
    gives_mesas_words("all_bvec4_fragment");
}

#[test]
fn equal_bvec2_vertex() {
    gives_mesas_words("equal_bvec2_vertex");
}

#[test]
fn selection_highp_int_vertex() {
    gives_mesas_words("selection_highp_int_vertex");
}

#[test]
fn selection_lowp_float_fragment() {
    gives_mesas_words("selection_lowp_float_fragment");
}

#[test]
fn selection_lowp_vec3_fragment() {
    gives_mesas_words("selection_lowp_vec3_fragment");
}

#[test]
fn selection_mediump_ivec4_vertex() {
    gives_mesas_words("selection_mediump_ivec4_vertex");
}

#[test]
fn sequence_no_side_effects_highp_vec4_vertex() {
    gives_mesas_words("sequence_no_side_effects_highp_vec4_vertex");
}

#[test]
fn sequence_no_side_effects_mediump_vec4_ivec4_bvec4_vertex() {
    gives_mesas_words("sequence_no_side_effects_mediump_vec4_ivec4_bvec4_vertex");
}

#[test]
fn sequence_side_effects_lowp_vec4_fragment() {
    gives_mesas_words("sequence_side_effects_lowp_vec4_fragment");
}
