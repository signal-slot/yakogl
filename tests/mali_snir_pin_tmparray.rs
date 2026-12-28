// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.indexing.tmp_array` (a local array written
//! and read at constant, loop-index or run-time indices, in plain and in
//! loops; float, vec2, vec3, vec4; both stages). They compile to Mesa's words
//! in the stage named; no test pinned them (`mali_snir_tmpdyn` and
//! `mali_snir_tmploop` pin others).
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_tmparray/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_tmparray/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_tmparray
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_tmparray/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_tmparray");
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

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The shader NIR path takes the program; without a kept loop's pass
/// counter (`mali_ref::route_without_loop_cap`) it is Mesa's words, and the
/// product's program is Mesa's but for that counter (the back end's one
/// deliberate deviation, docs/notes/mali-loop-board-failures.md).
fn gives_mesas_words(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_but_cap(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference but for the loop cap:\n{}", d.join("\n"));
}

#[test]
fn tmp_array_float_dynamic_loop_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_float_dynamic_loop_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_float_dynamic_loop_write_static_loop_read_fragment() {
    gives_mesas_words("tmp_array_float_dynamic_loop_write_static_loop_read_fragment");
}

#[test]
fn tmp_array_float_dynamic_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_float_dynamic_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_float_static_loop_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_float_static_loop_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_float_static_loop_write_static_loop_read_fragment() {
    gives_mesas_words("tmp_array_float_static_loop_write_static_loop_read_fragment");
}

#[test]
fn tmp_array_float_static_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_float_static_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_float_static_write_static_read_fragment() {
    gives_mesas_words("tmp_array_float_static_write_static_read_fragment");
}

#[test]
fn tmp_array_float_const_write_dynamic_read_vertex() {
    gives_mesas_words("tmp_array_float_const_write_dynamic_read_vertex");
}

#[test]
fn tmp_array_float_dynamic_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_float_dynamic_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_float_dynamic_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_float_dynamic_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_float_dynamic_write_static_read_vertex() {
    gives_mesas_words("tmp_array_float_dynamic_write_static_read_vertex");
}

#[test]
fn tmp_array_float_static_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_float_static_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_float_static_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_float_static_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_float_static_write_static_read_vertex() {
    gives_mesas_words("tmp_array_float_static_write_static_read_vertex");
}

#[test]
fn tmp_array_vec2_dynamic_loop_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec2_dynamic_loop_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec2_dynamic_loop_write_static_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec2_dynamic_loop_write_static_loop_read_fragment");
}

#[test]
fn tmp_array_vec2_dynamic_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_vec2_dynamic_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_vec2_static_loop_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec2_static_loop_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec2_static_loop_write_static_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec2_static_loop_write_static_loop_read_fragment");
}

#[test]
fn tmp_array_vec2_static_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec2_static_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec2_static_write_static_read_fragment() {
    gives_mesas_words("tmp_array_vec2_static_write_static_read_fragment");
}

#[test]
fn tmp_array_vec2_const_write_dynamic_read_vertex() {
    gives_mesas_words("tmp_array_vec2_const_write_dynamic_read_vertex");
}

#[test]
fn tmp_array_vec2_dynamic_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec2_dynamic_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_vec2_dynamic_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec2_dynamic_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec2_dynamic_write_static_read_vertex() {
    gives_mesas_words("tmp_array_vec2_dynamic_write_static_read_vertex");
}

#[test]
fn tmp_array_vec2_static_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec2_static_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_vec2_static_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec2_static_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec2_static_write_static_read_vertex() {
    gives_mesas_words("tmp_array_vec2_static_write_static_read_vertex");
}

#[test]
fn tmp_array_vec3_dynamic_loop_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec3_dynamic_loop_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec3_dynamic_loop_write_static_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec3_dynamic_loop_write_static_loop_read_fragment");
}

#[test]
fn tmp_array_vec3_dynamic_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_vec3_dynamic_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_vec3_dynamic_write_static_read_fragment() {
    gives_mesas_words("tmp_array_vec3_dynamic_write_static_read_fragment");
}

#[test]
fn tmp_array_vec3_static_loop_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_vec3_static_loop_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_vec3_static_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec3_static_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec3_static_write_static_read_fragment() {
    gives_mesas_words("tmp_array_vec3_static_write_static_read_fragment");
}

#[test]
fn tmp_array_vec3_const_write_dynamic_read_vertex() {
    gives_mesas_words("tmp_array_vec3_const_write_dynamic_read_vertex");
}

#[test]
fn tmp_array_vec3_dynamic_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec3_dynamic_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_vec3_dynamic_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec3_dynamic_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec3_dynamic_write_static_read_vertex() {
    gives_mesas_words("tmp_array_vec3_dynamic_write_static_read_vertex");
}

#[test]
fn tmp_array_vec3_static_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec3_static_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_vec3_static_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec3_static_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec3_static_write_static_read_vertex() {
    gives_mesas_words("tmp_array_vec3_static_write_static_read_vertex");
}

#[test]
fn tmp_array_vec4_const_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_vec4_const_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_vec4_dynamic_loop_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_vec4_dynamic_loop_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_vec4_dynamic_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec4_dynamic_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec4_dynamic_write_static_read_fragment() {
    gives_mesas_words("tmp_array_vec4_dynamic_write_static_read_fragment");
}

#[test]
fn tmp_array_vec4_static_loop_write_dynamic_read_fragment() {
    gives_mesas_words("tmp_array_vec4_static_loop_write_dynamic_read_fragment");
}

#[test]
fn tmp_array_vec4_static_write_dynamic_loop_read_fragment() {
    gives_mesas_words("tmp_array_vec4_static_write_dynamic_loop_read_fragment");
}

#[test]
fn tmp_array_vec4_static_write_static_read_fragment() {
    gives_mesas_words("tmp_array_vec4_static_write_static_read_fragment");
}

#[test]
fn tmp_array_vec4_dynamic_loop_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec4_dynamic_loop_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec4_dynamic_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec4_dynamic_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_vec4_dynamic_write_dynamic_read_vertex() {
    gives_mesas_words("tmp_array_vec4_dynamic_write_dynamic_read_vertex");
}

#[test]
fn tmp_array_vec4_static_loop_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec4_static_loop_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec4_static_loop_write_static_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec4_static_loop_write_static_loop_read_vertex");
}

#[test]
fn tmp_array_vec4_static_write_dynamic_loop_read_vertex() {
    gives_mesas_words("tmp_array_vec4_static_write_dynamic_loop_read_vertex");
}

#[test]
fn tmp_array_vec4_static_write_static_read_vertex() {
    gives_mesas_words("tmp_array_vec4_static_write_static_read_vertex");
}
