// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.preprocessor` (macros, conditionals,
//! operator precedence, function-like macros, predefined macros, pragmas,
//! extensions). They compile to Mesa's words in the stage named; no test
//! pinned them. Programs that must fail to compile are not pinned.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_preprocessor/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_preprocessor/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_preprocessor
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_preprocessor/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_preprocessor");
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
fn basic_empty_directive_fragment() {
    gives_mesas_words("basic_empty_directive_fragment");
}

#[test]
fn basic_empty_function_vertex() {
    gives_mesas_words("basic_empty_function_vertex");
}

#[test]
fn basic_empty_object_fragment() {
    gives_mesas_words("basic_empty_object_fragment");
}

#[test]
fn builtin_line_and_file_fragment() {
    gives_mesas_words("builtin_line_and_file_fragment");
}

#[test]
fn builtin_line_defined_2_vertex() {
    gives_mesas_words("builtin_line_defined_2_vertex");
}

#[test]
fn comments_comment_trick_1_fragment() {
    gives_mesas_words("comments_comment_trick_1_fragment");
}

#[test]
fn comments_multiline_comment_define_vertex() {
    gives_mesas_words("comments_multiline_comment_define_vertex");
}

#[test]
fn conditional_inclusion_basic_1_fragment() {
    gives_mesas_words("conditional_inclusion_basic_1_fragment");
}

#[test]
fn conditional_inclusion_basic_4_vertex() {
    gives_mesas_words("conditional_inclusion_basic_4_vertex");
}

#[test]
fn conditional_inclusion_unary_ops_1_fragment() {
    gives_mesas_words("conditional_inclusion_unary_ops_1_fragment");
}

#[test]
fn conditionals_ifdef_1_fragment() {
    gives_mesas_words("conditionals_ifdef_1_fragment");
}

#[test]
fn conditionals_mixed_conditional_inclusion_fragment() {
    gives_mesas_words("conditionals_mixed_conditional_inclusion_fragment");
}

#[test]
fn conditionals_nested_if_2_vertex() {
    gives_mesas_words("conditionals_nested_if_2_vertex");
}

#[test]
fn definitions_define_value_and_function_fragment() {
    gives_mesas_words("definitions_define_value_and_function_fragment");
}

#[test]
fn directive_version_fragment() {
    gives_mesas_words("directive_version_fragment");
}

#[test]
fn expressions_defined_3_fragment() {
    gives_mesas_words("expressions_defined_3_fragment");
}

#[test]
fn expressions_eval_simple_precedence_1_vertex() {
    gives_mesas_words("expressions_eval_simple_precedence_1_vertex");
}

#[test]
fn expressions_mod_fragment() {
    gives_mesas_words("expressions_mod_fragment");
}

#[test]
fn expressions_parenthesis_tricky_vertex() {
    gives_mesas_words("expressions_parenthesis_tricky_vertex");
}

#[test]
fn extensions_basic_fragment() {
    gives_mesas_words("extensions_basic_fragment");
}

#[test]
fn extensions_macro_exp_vertex() {
    gives_mesas_words("extensions_macro_exp_vertex");
}

#[test]
fn function_definitions_complex_func_fragment() {
    gives_mesas_words("function_definitions_complex_func_fragment");
}

#[test]
fn function_definitions_same_object_and_function_param_vertex() {
    gives_mesas_words("function_definitions_same_object_and_function_param_vertex");
}

#[test]
fn object_redefinitions_redefine_object_undef_ifdef_fragment() {
    gives_mesas_words("object_redefinitions_redefine_object_undef_ifdef_fragment");
}

#[test]
fn operator_precedence_add_vs_mul_fragment() {
    gives_mesas_words("operator_precedence_add_vs_mul_fragment");
}

#[test]
fn predefined_macros_gl_es_2_fragment() {
    gives_mesas_words("predefined_macros_gl_es_2_fragment");
}

#[test]
fn predefined_macros_line_1_vertex() {
    gives_mesas_words("predefined_macros_line_1_vertex");
}

#[test]
fn predefined_macros_version_fragment() {
    gives_mesas_words("predefined_macros_version_fragment");
}

#[test]
fn pragmas_pragma_macro_exp_vertex() {
    gives_mesas_words("pragmas_pragma_macro_exp_vertex");
}

#[test]
fn pragmas_pragma_unrecognized_debug_fragment() {
    gives_mesas_words("pragmas_pragma_unrecognized_debug_fragment");
}
