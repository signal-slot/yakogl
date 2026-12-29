// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.indexing.varying_array` (static and
//! dynamic reads, plain and in loops) and `shaders.indexing.uniform_array`.
//! They compile to Mesa's words; `tmp_array` programs are covered by
//! `mali_snir_tmpdyn` and `mali_snir_tmploop`.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_indexing/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_indexing/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_indexing
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_indexing/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_indexing");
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
fn indexing_varying_array_float_static_write_static_read() {
    gives_mesas_words("indexing_varying_array_float_static_write_static_read");
}

#[test]
fn indexing_varying_array_vec2_static_write_static_read() {
    gives_mesas_words("indexing_varying_array_vec2_static_write_static_read");
}

#[test]
fn indexing_varying_array_vec4_static_write_static_read() {
    gives_mesas_words("indexing_varying_array_vec4_static_write_static_read");
}

#[test]
fn indexing_varying_array_float_static_loop_write_static_loop_read() {
    gives_mesas_words("indexing_varying_array_float_static_loop_write_static_loop_read");
}

#[test]
fn indexing_varying_array_vec2_static_loop_write_static_loop_read() {
    gives_mesas_words("indexing_varying_array_vec2_static_loop_write_static_loop_read");
}

#[test]
fn indexing_varying_array_vec3_static_loop_write_static_loop_read() {
    gives_mesas_words("indexing_varying_array_vec3_static_loop_write_static_loop_read");
}

#[test]
fn indexing_varying_array_float_dynamic_write_static_read() {
    gives_mesas_words("indexing_varying_array_float_dynamic_write_static_read");
}

#[test]
fn indexing_varying_array_vec3_dynamic_write_static_read() {
    gives_mesas_words("indexing_varying_array_vec3_dynamic_write_static_read");
}

#[test]
fn indexing_varying_array_vec4_dynamic_write_static_read() {
    gives_mesas_words("indexing_varying_array_vec4_dynamic_write_static_read");
}

#[test]
fn indexing_varying_array_float_static_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_float_static_write_dynamic_read");
}

#[test]
fn indexing_varying_array_vec2_static_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_vec2_static_write_dynamic_read");
}

#[test]
fn indexing_varying_array_vec3_static_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_vec3_static_write_dynamic_read");
}

#[test]
fn indexing_varying_array_vec4_static_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_vec4_static_write_dynamic_read");
}

#[test]
fn indexing_varying_array_float_static_loop_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_float_static_loop_write_dynamic_read");
}

#[test]
fn indexing_varying_array_vec4_static_loop_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_vec4_static_loop_write_dynamic_read");
}

#[test]
fn indexing_varying_array_vec2_static_write_dynamic_loop_read() {
    gives_mesas_words("indexing_varying_array_vec2_static_write_dynamic_loop_read");
}

#[test]
fn indexing_varying_array_vec3_static_write_dynamic_loop_read() {
    gives_mesas_words("indexing_varying_array_vec3_static_write_dynamic_loop_read");
}

#[test]
fn indexing_varying_array_float_dynamic_write_dynamic_read() {
    gives_mesas_words("indexing_varying_array_float_dynamic_write_dynamic_read");
}

#[test]
fn indexing_varying_array_vec4_dynamic_loop_write_dynamic_loop_read() {
    gives_mesas_words("indexing_varying_array_vec4_dynamic_loop_write_dynamic_loop_read");
}

#[test]
fn indexing_varying_array_vec2_dynamic_loop_write_static_read() {
    gives_mesas_words("indexing_varying_array_vec2_dynamic_loop_write_static_read");
}

#[test]
fn indexing_uniform_array_float_static_read_vertex() {
    gives_mesas_words("indexing_uniform_array_float_static_read_vertex");
}

#[test]
fn indexing_uniform_array_float_static_read_fragment() {
    gives_mesas_words("indexing_uniform_array_float_static_read_fragment");
}

#[test]
fn indexing_uniform_array_vec2_static_read_vertex() {
    gives_mesas_words("indexing_uniform_array_vec2_static_read_vertex");
}

#[test]
fn indexing_uniform_array_vec3_static_read_fragment() {
    gives_mesas_words("indexing_uniform_array_vec3_static_read_fragment");
}

#[test]
fn indexing_uniform_array_vec4_static_read_vertex() {
    gives_mesas_words("indexing_uniform_array_vec4_static_read_vertex");
}

#[test]
fn indexing_uniform_array_vec4_static_read_fragment() {
    gives_mesas_words("indexing_uniform_array_vec4_static_read_fragment");
}

#[test]
fn indexing_uniform_array_float_dynamic_read_vertex() {
    gives_mesas_words("indexing_uniform_array_float_dynamic_read_vertex");
}

#[test]
fn indexing_uniform_array_float_dynamic_read_fragment() {
    gives_mesas_words("indexing_uniform_array_float_dynamic_read_fragment");
}

#[test]
fn indexing_uniform_array_vec2_dynamic_read_fragment() {
    gives_mesas_words("indexing_uniform_array_vec2_dynamic_read_fragment");
}

#[test]
fn indexing_uniform_array_vec3_dynamic_read_vertex() {
    gives_mesas_words("indexing_uniform_array_vec3_dynamic_read_vertex");
}

#[test]
fn indexing_uniform_array_vec4_dynamic_read_fragment() {
    gives_mesas_words("indexing_uniform_array_vec4_dynamic_read_fragment");
}

#[test]
fn indexing_uniform_array_vec4_dynamic_read_vertex() {
    gives_mesas_words("indexing_uniform_array_vec4_dynamic_read_vertex");
}

#[test]
fn indexing_uniform_array_float_static_loop_read_vertex() {
    gives_mesas_words("indexing_uniform_array_float_static_loop_read_vertex");
}

#[test]
fn indexing_uniform_array_vec3_static_loop_read_fragment() {
    gives_mesas_words("indexing_uniform_array_vec3_static_loop_read_fragment");
}

#[test]
fn indexing_uniform_array_vec4_static_loop_read_vertex() {
    gives_mesas_words("indexing_uniform_array_vec4_static_loop_read_vertex");
}

#[test]
fn indexing_uniform_array_vec2_dynamic_loop_read_vertex() {
    gives_mesas_words("indexing_uniform_array_vec2_dynamic_loop_read_vertex");
}

#[test]
fn indexing_uniform_array_vec4_dynamic_loop_read_fragment() {
    gives_mesas_words("indexing_uniform_array_vec4_dynamic_loop_read_fragment");
}
