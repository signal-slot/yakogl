// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the 18 `uniform_struct*` programs of dEQP-GLES2 `shaders.linkage` that
//! `mali_snir_pin_linkage` left out. They compile to Mesa's words in the
//! stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_linkage_struct/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_linkage_struct/<name> --instrument shim --zero-uniforms`
//! (the harness cannot set a structure uniform's members, so every uniform
//! word is 0 on both sides).
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_linkage_struct
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_linkage_struct/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_linkage_struct");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: false,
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
/// deliberate deviation, docs/notes/mali-loop-board-failures.md). A
/// structure uniform's members are set in every draw (`members_set`).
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
    let d = mali_ref::differences_members(&r, &plain, true);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members_but_cap(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference but for the loop cap:\n{}", d.join("\n"));
}

#[test]
fn linkage_uniform_struct_partial_vec4_float() {
    gives_mesas_words("linkage_uniform_struct_partial_vec4_float");
}

#[test]
fn linkage_uniform_struct_partial_vec4_vec3() {
    gives_mesas_words("linkage_uniform_struct_partial_vec4_vec3");
}

#[test]
fn linkage_uniform_struct_fragment_only_vec4_float() {
    gives_mesas_words("linkage_uniform_struct_fragment_only_vec4_float");
}

#[test]
fn linkage_uniform_struct_vec4_float() {
    gives_mesas_words("linkage_uniform_struct_vec4_float");
}

#[test]
fn linkage_uniform_struct_vertex_only_vec4_vec3() {
    gives_mesas_words("linkage_uniform_struct_vertex_only_vec4_vec3");
}

#[test]
fn linkage_uniform_struct_partial_ivec2_vec2() {
    gives_mesas_words("linkage_uniform_struct_partial_ivec2_vec2");
}

#[test]
fn linkage_uniform_struct_partial_vec2_vec3() {
    gives_mesas_words("linkage_uniform_struct_partial_vec2_vec3");
}

#[test]
fn linkage_uniform_struct_fragment_only_vec4() {
    gives_mesas_words("linkage_uniform_struct_fragment_only_vec4");
}

#[test]
fn linkage_uniform_struct_vec4_vec3() {
    gives_mesas_words("linkage_uniform_struct_vec4_vec3");
}

#[test]
fn linkage_uniform_struct_vec4() {
    gives_mesas_words("linkage_uniform_struct_vec4");
}

#[test]
fn linkage_uniform_struct_vertex_only_vec4_float() {
    gives_mesas_words("linkage_uniform_struct_vertex_only_vec4_float");
}

#[test]
fn linkage_uniform_struct_fragment_only_vec4_vec3() {
    gives_mesas_words("linkage_uniform_struct_fragment_only_vec4_vec3");
}

#[test]
fn linkage_uniform_struct_partial_int_float() {
    gives_mesas_words("linkage_uniform_struct_partial_int_float");
}

#[test]
fn linkage_uniform_struct_vertex_only_vec4() {
    gives_mesas_words("linkage_uniform_struct_vertex_only_vec4");
}

#[test]
fn linkage_uniform_struct_partial_vec4() {
    gives_mesas_words("linkage_uniform_struct_partial_vec4");
}

#[test]
fn linkage_uniform_struct_partial_ivec2_ivec2() {
    gives_mesas_words("linkage_uniform_struct_partial_ivec2_ivec2");
}

#[test]
fn linkage_uniform_struct_partial_vec2_int() {
    gives_mesas_words("linkage_uniform_struct_partial_vec2_int");
}

#[test]
fn linkage_uniform_struct_partial_vec4_vec3_struct() {
    gives_mesas_words("linkage_uniform_struct_partial_vec4_vec3_struct");
}
