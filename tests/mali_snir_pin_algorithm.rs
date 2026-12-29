// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.algorithm` (hsl_to_rgb, rgb_to_hsl) and
//! `shaders.conversions` (scalar, vector and matrix constructors). They
//! compile to Mesa's words in the stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_algorithm/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_algorithm/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_algorithm
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_algorithm/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_algorithm");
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
fn vector_combine_bvec3_float_to_vec4_vertex() {
    gives_mesas_words("vector_combine_bvec3_float_to_vec4_vertex");
}

#[test]
fn vector_combine_float_int_to_bvec2_vertex() {
    gives_mesas_words("vector_combine_float_int_to_bvec2_vertex");
}

#[test]
fn vector_combine_vec2_bvec2_to_ivec4_vertex() {
    gives_mesas_words("vector_combine_vec2_bvec2_to_ivec4_vertex");
}

#[test]
fn vector_combine_bool_bool_bool_to_bvec3_vertex() {
    gives_mesas_words("vector_combine_bool_bool_bool_to_bvec3_vertex");
}

#[test]
fn scalar_to_vector_int_to_vec4_vertex() {
    gives_mesas_words("scalar_to_vector_int_to_vec4_vertex");
}

#[test]
fn scalar_to_vector_float_to_ivec4_vertex() {
    gives_mesas_words("scalar_to_vector_float_to_ivec4_vertex");
}

#[test]
fn scalar_to_vector_int_to_vec2_vertex() {
    gives_mesas_words("scalar_to_vector_int_to_vec2_vertex");
}

#[test]
fn scalar_to_vector_bool_to_vec3_vertex() {
    gives_mesas_words("scalar_to_vector_bool_to_vec3_vertex");
}

#[test]
fn matrix_to_matrix_mat2_to_mat2_vertex() {
    gives_mesas_words("matrix_to_matrix_mat2_to_mat2_vertex");
}

#[test]
fn matrix_to_matrix_mat2_to_mat4_vertex() {
    gives_mesas_words("matrix_to_matrix_mat2_to_mat4_vertex");
}

#[test]
fn matrix_to_matrix_mat2_to_mat3_vertex() {
    gives_mesas_words("matrix_to_matrix_mat2_to_mat3_vertex");
}

#[test]
fn scalar_to_matrix_float_to_mat4_vertex() {
    gives_mesas_words("scalar_to_matrix_float_to_mat4_vertex");
}

#[test]
fn scalar_to_matrix_int_to_mat3_vertex() {
    gives_mesas_words("scalar_to_matrix_int_to_mat3_vertex");
}

#[test]
fn scalar_to_matrix_float_to_mat2_vertex() {
    gives_mesas_words("scalar_to_matrix_float_to_mat2_vertex");
}

#[test]
fn vector_to_scalar_ivec3_to_bool_fragment() {
    gives_mesas_words("vector_to_scalar_ivec3_to_bool_fragment");
}

#[test]
fn vector_to_scalar_ivec4_to_int_fragment() {
    gives_mesas_words("vector_to_scalar_ivec4_to_int_fragment");
}

#[test]
fn vector_to_scalar_bvec3_to_bool_fragment() {
    gives_mesas_words("vector_to_scalar_bvec3_to_bool_fragment");
}

#[test]
fn vector_to_scalar_vec2_to_bool_fragment() {
    gives_mesas_words("vector_to_scalar_vec2_to_bool_fragment");
}

#[test]
fn vector_to_vector_bvec4_to_vec2_vertex() {
    gives_mesas_words("vector_to_vector_bvec4_to_vec2_vertex");
}

#[test]
fn vector_to_vector_bvec2_to_bvec2_vertex() {
    gives_mesas_words("vector_to_vector_bvec2_to_bvec2_vertex");
}

#[test]
fn vector_to_vector_vec4_to_bvec3_vertex() {
    gives_mesas_words("vector_to_vector_vec4_to_bvec3_vertex");
}

#[test]
fn matrix_combine_bvec3_float_to_mat2_vertex() {
    gives_mesas_words("matrix_combine_bvec3_float_to_mat2_vertex");
}

#[test]
fn matrix_combine_ivec3_ivec3_ivec3_to_mat3_fragment() {
    gives_mesas_words("matrix_combine_ivec3_ivec3_ivec3_to_mat3_fragment");
}

#[test]
fn matrix_combine_float_bvec4_ivec2_bool_bool_to_mat3_vertex() {
    gives_mesas_words("matrix_combine_float_bvec4_ivec2_bool_bool_to_mat3_vertex");
}

#[test]
fn matrix_combine_bvec2_bvec2_to_mat2_vertex() {
    gives_mesas_words("matrix_combine_bvec2_bvec2_to_mat2_vertex");
}

#[test]
fn scalar_to_scalar_int_to_bool_fragment() {
    gives_mesas_words("scalar_to_scalar_int_to_bool_fragment");
}

#[test]
fn scalar_to_scalar_bool_to_int_vertex() {
    gives_mesas_words("scalar_to_scalar_bool_to_int_vertex");
}

#[test]
fn scalar_to_scalar_bool_to_float_fragment() {
    gives_mesas_words("scalar_to_scalar_bool_to_float_fragment");
}

#[test]
fn hsl_to_rgb_fragment() {
    gives_mesas_words("hsl_to_rgb_fragment");
}

#[test]
fn hsl_to_rgb_vertex() {
    gives_mesas_words("hsl_to_rgb_vertex");
}

#[test]
fn rgb_to_hsl_fragment() {
    gives_mesas_words("rgb_to_hsl_fragment");
}

#[test]
fn rgb_to_hsl_vertex() {
    gives_mesas_words("rgb_to_hsl_vertex");
}
