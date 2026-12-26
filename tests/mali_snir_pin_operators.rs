// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `shaders.operator` programs (binary and unary operators,
//! trigonometry, exponential, common and geometric functions, relational
//! and selection) across precisions and both stages. Each compiles to
//! Mesa's words; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_operators/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_operators/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_operators
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_operators/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_operators");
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
fn atan_highp_vec2_vertex() {
    gives_mesas_words("atan_highp_vec2_vertex");
}

#[test]
fn ceil_mediump_vec2_fragment() {
    gives_mesas_words("ceil_mediump_vec2_fragment");
}

#[test]
fn distance_mediump_vec4_fragment() {
    gives_mesas_words("distance_mediump_vec4_fragment");
}

#[test]
fn div_assign_effect_mediump_vec4_fragment() {
    gives_mesas_words("div_assign_effect_mediump_vec4_fragment");
}

#[test]
fn div_assign_result_highp_vec4_vertex() {
    gives_mesas_words("div_assign_result_highp_vec4_vertex");
}

#[test]
fn equal_highp_ivec4_fragment() {
    gives_mesas_words("equal_highp_ivec4_fragment");
}

#[test]
fn length_mediump_vec4_vertex() {
    gives_mesas_words("length_mediump_vec4_vertex");
}

#[test]
fn log_mediump_float_fragment() {
    gives_mesas_words("log_mediump_float_fragment");
}

#[test]
fn mul_highp_float_vec3_fragment() {
    gives_mesas_words("mul_highp_float_vec3_fragment");
}

#[test]
fn post_increment_result_highp_ivec2_vertex() {
    gives_mesas_words("post_increment_result_highp_ivec2_vertex");
}

#[test]
fn reflect_highp_vec2_fragment() {
    gives_mesas_words("reflect_highp_vec2_fragment");
}

#[test]
fn selection_highp_float_vertex() {
    gives_mesas_words("selection_highp_float_vertex");
}

#[test]
fn sqrt_highp_float_vertex() {
    gives_mesas_words("sqrt_highp_float_vertex");
}
