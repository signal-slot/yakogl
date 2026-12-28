// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.constant_expressions` (built-in functions of
//! every subgroup, `trivial`, `operators`, `complex_types`). They compile to
//! Mesa's words in the stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_constexpr/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_constexpr/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_constexpr
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_constexpr/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_constexpr");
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
fn abs_vec4_fragment() {
    gives_mesas_words("abs_vec4_fragment");
}

#[test]
fn ceil_vec2_vertex() {
    gives_mesas_words("ceil_vec2_vertex");
}

#[test]
fn clamp_vec3_float_vertex() {
    gives_mesas_words("clamp_vec3_float_vertex");
}

#[test]
fn floor_vec2_vertex() {
    gives_mesas_words("floor_vec2_vertex");
}

#[test]
fn fract_vec4_fragment() {
    gives_mesas_words("fract_vec4_fragment");
}

#[test]
fn max_vec3_fragment() {
    gives_mesas_words("max_vec3_fragment");
}

#[test]
fn min_vec2_float_vertex() {
    gives_mesas_words("min_vec2_float_vertex");
}

#[test]
fn mod_vec3_float_vertex() {
    gives_mesas_words("mod_vec3_float_vertex");
}

#[test]
fn sign_vec4_fragment() {
    gives_mesas_words("sign_vec4_fragment");
}

#[test]
fn exp_vec2_fragment() {
    gives_mesas_words("exp_vec2_fragment");
}

#[test]
fn exp2_vec3_vertex() {
    gives_mesas_words("exp2_vec3_vertex");
}

#[test]
fn pow_vec2_fragment() {
    gives_mesas_words("pow_vec2_fragment");
}

#[test]
fn sqrt_float_vertex() {
    gives_mesas_words("sqrt_float_vertex");
}

#[test]
fn inversesqrt_float_vertex() {
    gives_mesas_words("inversesqrt_float_vertex");
}

#[test]
fn dot_vec3_fragment() {
    gives_mesas_words("dot_vec3_fragment");
}

#[test]
fn distance_vec4_vertex() {
    gives_mesas_words("distance_vec4_vertex");
}

#[test]
fn faceforward_vec2_fragment() {
    gives_mesas_words("faceforward_vec2_fragment");
}

#[test]
fn length_float_fragment() {
    gives_mesas_words("length_float_fragment");
}

#[test]
fn normalize_vec4_fragment() {
    gives_mesas_words("normalize_vec4_fragment");
}

#[test]
fn refract_vec2_fragment() {
    gives_mesas_words("refract_vec2_fragment");
}

#[test]
fn cos_vec3_vertex() {
    gives_mesas_words("cos_vec3_vertex");
}

#[test]
fn acos_vec4_fragment() {
    gives_mesas_words("acos_vec4_fragment");
}

#[test]
fn asin_vec3_vertex() {
    gives_mesas_words("asin_vec3_vertex");
}

#[test]
fn atan_combined_float_fragment() {
    gives_mesas_words("atan_combined_float_fragment");
}

#[test]
fn tan_float_vertex() {
    gives_mesas_words("tan_float_vertex");
}

#[test]
fn equal_bvec2_vertex() {
    gives_mesas_words("equal_bvec2_vertex");
}

#[test]
fn lessThanEqual_ivec3_vertex() {
    gives_mesas_words("lessThanEqual_ivec3_vertex");
}

#[test]
fn greaterThan_vec4_fragment() {
    gives_mesas_words("greaterThan_vec4_fragment");
}

#[test]
fn not_bvec4_fragment() {
    gives_mesas_words("not_bvec4_fragment");
}

#[test]
fn all_bvec4_vertex() {
    gives_mesas_words("all_bvec4_vertex");
}

#[test]
fn trivial_int_vertex() {
    gives_mesas_words("trivial_int_vertex");
}

#[test]
fn trivial_float_fragment() {
    gives_mesas_words("trivial_float_fragment");
}

#[test]
fn operators_math_vec_vertex() {
    gives_mesas_words("operators_math_vec_vertex");
}

#[test]
fn struct_fragment() {
    gives_mesas_words("struct_fragment");
}
