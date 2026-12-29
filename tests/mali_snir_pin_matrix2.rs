// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.matrix`: a cross-section of add, sub, div,
//! mul, matrixCompMult, negation, unary plus, pre/post increment and
//! decrement and the compound assignments, over const, uniform and dynamic
//! operands at lowp, mediump and highp, in both stages: a second cross-section,
//! with no program of any tests/fixtures/mali_snir_*/ in it. They compile to
//! Mesa's words.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_matrix2/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_matrix2/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_matrix2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_matrix2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_matrix2");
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
fn add_assign_dynamic_lowp_mat3_fragment() {
    gives_mesas_words("add_assign_dynamic_lowp_mat3_fragment");
}

#[test]
fn add_assign_dynamic_mediump_mat4_vertex() {
    gives_mesas_words("add_assign_dynamic_mediump_mat4_vertex");
}

#[test]
fn add_const_highp_mat2_float_vertex() {
    gives_mesas_words("add_const_highp_mat2_float_vertex");
}

#[test]
fn add_const_highp_mat3_mat3_fragment() {
    gives_mesas_words("add_const_highp_mat3_mat3_fragment");
}

#[test]
fn add_dynamic_lowp_mat4_float_fragment() {
    gives_mesas_words("add_dynamic_lowp_mat4_float_fragment");
}

#[test]
fn add_dynamic_lowp_mat4_mat4_vertex() {
    gives_mesas_words("add_dynamic_lowp_mat4_mat4_vertex");
}

#[test]
fn add_uniform_mediump_mat3_mat3_vertex() {
    gives_mesas_words("add_uniform_mediump_mat3_mat3_vertex");
}

#[test]
fn add_uniform_mediump_mat4_mat4_fragment() {
    gives_mesas_words("add_uniform_mediump_mat4_mat4_fragment");
}

#[test]
fn div_assign_dynamic_lowp_mat2_fragment() {
    gives_mesas_words("div_assign_dynamic_lowp_mat2_fragment");
}

#[test]
fn div_assign_dynamic_mediump_mat4_vertex() {
    gives_mesas_words("div_assign_dynamic_mediump_mat4_vertex");
}

#[test]
fn div_const_highp_mat3_mat3_vertex() {
    gives_mesas_words("div_const_highp_mat3_mat3_vertex");
}

#[test]
fn div_const_lowp_mat4_mat4_fragment() {
    gives_mesas_words("div_const_lowp_mat4_mat4_fragment");
}

#[test]
fn div_dynamic_lowp_mat4_float_vertex() {
    gives_mesas_words("div_dynamic_lowp_mat4_float_vertex");
}

#[test]
fn div_dynamic_mediump_mat4_float_fragment() {
    gives_mesas_words("div_dynamic_mediump_mat4_float_fragment");
}

#[test]
fn div_uniform_highp_mat3_float_fragment() {
    gives_mesas_words("div_uniform_highp_mat3_float_fragment");
}

#[test]
fn div_uniform_mediump_mat4_mat4_vertex() {
    gives_mesas_words("div_uniform_mediump_mat4_mat4_vertex");
}

#[test]
fn matrixcompmult_dynamic_mediump_mat3_mat3_fragment() {
    gives_mesas_words("matrixcompmult_dynamic_mediump_mat3_mat3_fragment");
}

#[test]
fn matrixcompmult_dynamic_mediump_mat4_mat4_vertex() {
    gives_mesas_words("matrixcompmult_dynamic_mediump_mat4_mat4_vertex");
}

#[test]
fn mul_assign_dynamic_lowp_mat2_fragment() {
    gives_mesas_words("mul_assign_dynamic_lowp_mat2_fragment");
}

#[test]
fn mul_assign_dynamic_mediump_mat3_vertex() {
    gives_mesas_words("mul_assign_dynamic_mediump_mat3_vertex");
}

#[test]
fn mul_const_lowp_vec3_mat3_vertex() {
    gives_mesas_words("mul_const_lowp_vec3_mat3_vertex");
}

#[test]
fn mul_const_mediump_mat2_vec2_fragment() {
    gives_mesas_words("mul_const_mediump_mat2_vec2_fragment");
}

#[test]
fn mul_dynamic_highp_vec4_mat4_vertex() {
    gives_mesas_words("mul_dynamic_highp_vec4_mat4_vertex");
}

#[test]
fn mul_dynamic_lowp_vec2_mat2_fragment() {
    gives_mesas_words("mul_dynamic_lowp_vec2_mat2_fragment");
}

#[test]
fn mul_dynamic_mediump_vec3_mat3_fragment() {
    gives_mesas_words("mul_dynamic_mediump_vec3_mat3_fragment");
}

#[test]
fn mul_uniform_lowp_vec4_mat4_fragment() {
    gives_mesas_words("mul_uniform_lowp_vec4_mat4_fragment");
}

#[test]
fn mul_uniform_mediump_vec2_mat2_vertex() {
    gives_mesas_words("mul_uniform_mediump_vec2_mat2_vertex");
}

#[test]
fn negation_dynamic_lowp_mat2_vertex() {
    gives_mesas_words("negation_dynamic_lowp_mat2_vertex");
}

#[test]
fn negation_dynamic_mediump_mat3_fragment() {
    gives_mesas_words("negation_dynamic_mediump_mat3_fragment");
}

#[test]
fn post_decrement_dynamic_lowp_mat4_vertex() {
    gives_mesas_words("post_decrement_dynamic_lowp_mat4_vertex");
}

#[test]
fn post_decrement_dynamic_mediump_mat3_fragment() {
    gives_mesas_words("post_decrement_dynamic_mediump_mat3_fragment");
}

#[test]
fn post_increment_dynamic_highp_mat3_vertex() {
    gives_mesas_words("post_increment_dynamic_highp_mat3_vertex");
}

#[test]
fn post_increment_dynamic_mediump_mat4_fragment() {
    gives_mesas_words("post_increment_dynamic_mediump_mat4_fragment");
}

#[test]
fn pre_decrement_dynamic_lowp_mat2_vertex() {
    gives_mesas_words("pre_decrement_dynamic_lowp_mat2_vertex");
}

#[test]
fn pre_decrement_dynamic_mediump_mat3_fragment() {
    gives_mesas_words("pre_decrement_dynamic_mediump_mat3_fragment");
}

#[test]
fn pre_increment_dynamic_highp_mat2_fragment() {
    gives_mesas_words("pre_increment_dynamic_highp_mat2_fragment");
}

#[test]
fn pre_increment_dynamic_mediump_mat4_vertex() {
    gives_mesas_words("pre_increment_dynamic_mediump_mat4_vertex");
}

#[test]
fn sub_assign_dynamic_highp_mat2_fragment() {
    gives_mesas_words("sub_assign_dynamic_highp_mat2_fragment");
}

#[test]
fn sub_assign_dynamic_mediump_mat4_fragment() {
    gives_mesas_words("sub_assign_dynamic_mediump_mat4_fragment");
}

#[test]
fn sub_assign_dynamic_mediump_mat4_vertex() {
    gives_mesas_words("sub_assign_dynamic_mediump_mat4_vertex");
}

#[test]
fn sub_const_highp_mat4_float_fragment() {
    gives_mesas_words("sub_const_highp_mat4_float_fragment");
}

#[test]
fn sub_const_highp_mat4_mat4_vertex() {
    gives_mesas_words("sub_const_highp_mat4_mat4_vertex");
}

#[test]
fn sub_dynamic_lowp_mat3_mat3_fragment() {
    gives_mesas_words("sub_dynamic_lowp_mat3_mat3_fragment");
}

#[test]
fn sub_dynamic_mediump_mat3_float_vertex() {
    gives_mesas_words("sub_dynamic_mediump_mat3_float_vertex");
}

#[test]
fn sub_uniform_lowp_mat4_float_vertex() {
    gives_mesas_words("sub_uniform_lowp_mat4_float_vertex");
}

#[test]
fn sub_uniform_mediump_mat4_mat4_fragment() {
    gives_mesas_words("sub_uniform_mediump_mat4_mat4_fragment");
}

#[test]
fn unary_addition_dynamic_highp_mat3_fragment() {
    gives_mesas_words("unary_addition_dynamic_highp_mat3_fragment");
}

#[test]
fn unary_addition_dynamic_highp_mat3_vertex() {
    gives_mesas_words("unary_addition_dynamic_highp_mat3_vertex");
}

#[test]
fn unary_addition_dynamic_lowp_mat2_fragment() {
    gives_mesas_words("unary_addition_dynamic_lowp_mat2_fragment");
}

#[test]
fn unary_addition_dynamic_lowp_mat2_vertex() {
    gives_mesas_words("unary_addition_dynamic_lowp_mat2_vertex");
}

#[test]
fn unary_addition_dynamic_mediump_mat4_fragment() {
    gives_mesas_words("unary_addition_dynamic_mediump_mat4_fragment");
}

#[test]
fn unary_addition_dynamic_mediump_mat4_vertex() {
    gives_mesas_words("unary_addition_dynamic_mediump_mat4_vertex");
}
