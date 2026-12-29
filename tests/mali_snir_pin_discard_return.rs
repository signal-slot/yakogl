// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.discard` and `shaders.return` that hold
//! no loop. They compile to Mesa's words in the stage named; no test pinned
//! them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_discard_return/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_discard_return/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_discard_return
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_discard_return/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_discard_return");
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
fn return_output_write_in_func_always_fragment() {
    gives_mesas_words("return_output_write_in_func_always_fragment");
}

#[test]
fn discard_function_always() {
    gives_mesas_words("discard_function_always");
}

#[test]
fn return_output_write_in_func_dynamic_vertex() {
    gives_mesas_words("return_output_write_in_func_dynamic_vertex");
}

#[test]
fn return_output_write_in_func_never_fragment() {
    gives_mesas_words("return_output_write_in_func_never_fragment");
}

#[test]
fn discard_basic_dynamic() {
    gives_mesas_words("discard_basic_dynamic");
}

#[test]
fn return_output_write_never_vertex() {
    gives_mesas_words("return_output_write_never_vertex");
}

#[test]
fn discard_function_texture() {
    gives_mesas_words("discard_function_texture");
}

#[test]
fn return_output_write_never_fragment() {
    gives_mesas_words("return_output_write_never_fragment");
}

#[test]
fn return_double_return_fragment() {
    gives_mesas_words("return_double_return_fragment");
}

#[test]
fn return_output_write_always_fragment() {
    gives_mesas_words("return_output_write_always_fragment");
}

#[test]
fn return_output_write_always_vertex() {
    gives_mesas_words("return_output_write_always_vertex");
}

#[test]
fn return_last_statement_in_main_fragment() {
    gives_mesas_words("return_last_statement_in_main_fragment");
}

#[test]
fn return_conditional_return_dynamic_vertex() {
    gives_mesas_words("return_conditional_return_dynamic_vertex");
}

#[test]
fn return_conditional_return_dynamic_fragment() {
    gives_mesas_words("return_conditional_return_dynamic_fragment");
}

#[test]
fn return_output_write_dynamic_fragment() {
    gives_mesas_words("return_output_write_dynamic_fragment");
}

#[test]
fn return_output_write_in_func_dynamic_fragment() {
    gives_mesas_words("return_output_write_in_func_dynamic_fragment");
}

#[test]
fn return_conditional_return_always_fragment() {
    gives_mesas_words("return_conditional_return_always_fragment");
}

#[test]
fn discard_basic_uniform() {
    gives_mesas_words("discard_basic_uniform");
}

#[test]
fn return_conditional_return_never_fragment() {
    gives_mesas_words("return_conditional_return_never_fragment");
}

#[test]
fn return_last_statement_in_main_vertex() {
    gives_mesas_words("return_last_statement_in_main_vertex");
}

#[test]
fn return_conditional_return_always_vertex() {
    gives_mesas_words("return_conditional_return_always_vertex");
}

#[test]
fn discard_basic_always() {
    gives_mesas_words("discard_basic_always");
}

#[test]
fn discard_function_uniform() {
    gives_mesas_words("discard_function_uniform");
}

#[test]
fn return_output_write_dynamic_vertex() {
    gives_mesas_words("return_output_write_dynamic_vertex");
}

#[test]
fn discard_function_never() {
    gives_mesas_words("discard_function_never");
}

#[test]
fn discard_basic_never() {
    gives_mesas_words("discard_basic_never");
}

#[test]
fn discard_basic_texture() {
    gives_mesas_words("discard_basic_texture");
}

#[test]
fn return_output_write_in_func_never_vertex() {
    gives_mesas_words("return_output_write_in_func_never_vertex");
}

#[test]
fn return_single_return_vertex() {
    gives_mesas_words("return_single_return_vertex");
}

#[test]
fn return_double_return_vertex() {
    gives_mesas_words("return_double_return_vertex");
}

#[test]
fn return_output_write_in_func_always_vertex() {
    gives_mesas_words("return_output_write_in_func_always_vertex");
}

#[test]
fn return_conditional_return_never_vertex() {
    gives_mesas_words("return_conditional_return_never_vertex");
}

#[test]
fn return_single_return_fragment() {
    gives_mesas_words("return_single_return_fragment");
}

#[test]
fn discard_function_dynamic() {
    gives_mesas_words("discard_function_dynamic");
}
