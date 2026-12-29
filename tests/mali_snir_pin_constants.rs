// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.constants` and
//! `shaders.scoping.valid`. They compile to Mesa's words in the
//! stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_constants/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_constants/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_constants
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_constants/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_constants");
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
fn float_4_fragment() {
    gives_mesas_words("float_4_fragment");
}

#[test]
fn bool_1_fragment() {
    gives_mesas_words("bool_1_fragment");
}

#[test]
fn const_float_assignment_3_vertex() {
    gives_mesas_words("const_float_assignment_3_vertex");
}

#[test]
fn const_float_scope_shawdowing_2_fragment() {
    gives_mesas_words("const_float_scope_shawdowing_2_fragment");
}

#[test]
fn const_float_from_vec3_fragment() {
    gives_mesas_words("const_float_from_vec3_fragment");
}

#[test]
fn while_condition_variable_hides_global_variable_vertex() {
    gives_mesas_words("while_condition_variable_hides_global_variable_vertex");
}

#[test]
fn function_parameter_hides_function_vertex() {
    gives_mesas_words("function_parameter_hides_function_vertex");
}

#[test]
fn const_float_function_vertex() {
    gives_mesas_words("const_float_function_vertex");
}

#[test]
fn block_variable_hides_local_variable_fragment() {
    gives_mesas_words("block_variable_hides_local_variable_fragment");
}

#[test]
fn float_uniform_vertex() {
    gives_mesas_words("float_uniform_vertex");
}

#[test]
fn int_3_vertex() {
    gives_mesas_words("int_3_vertex");
}

#[test]
fn local_struct_variable_hides_struct_type_fragment() {
    gives_mesas_words("local_struct_variable_hides_struct_type_fragment");
}
