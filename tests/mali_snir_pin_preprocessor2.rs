// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.preprocessor` (macros, conditionals,
//! operator precedence, function-like macros, predefined macros, pragmas,
//! extensions). They compile to Mesa's words in the stage named; these
//! are further programs the first pin (mali_snir_pin_preprocessor) left out. Programs that must fail to compile are not pinned.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_preprocessor2/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_preprocessor2/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_preprocessor2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_preprocessor2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_preprocessor2");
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
fn operator_precedence_add_vs_div_fragment() {
    gives_mesas_words("operator_precedence_add_vs_div_fragment");
}

#[test]
fn operator_precedence_bitwise_and_vs_not_equal_vertex() {
    gives_mesas_words("operator_precedence_bitwise_and_vs_not_equal_vertex");
}

#[test]
fn operator_precedence_equal_vs_less_or_equal_fragment() {
    gives_mesas_words("operator_precedence_equal_vs_less_or_equal_fragment");
}

#[test]
fn operator_precedence_greater_vs_lshift_vertex() {
    gives_mesas_words("operator_precedence_greater_vs_lshift_vertex");
}

#[test]
fn operator_precedence_logical_or_vs_logical_and_vertex() {
    gives_mesas_words("operator_precedence_logical_or_vs_logical_and_vertex");
}

#[test]
fn operator_precedence_not_equal_vs_greater_vertex() {
    gives_mesas_words("operator_precedence_not_equal_vs_greater_vertex");
}

#[test]
fn expressions_and_fragment() {
    gives_mesas_words("expressions_and_fragment");
}

#[test]
fn expressions_defined_1_fragment() {
    gives_mesas_words("expressions_defined_1_fragment");
}

#[test]
fn expressions_defined_4_fragment() {
    gives_mesas_words("expressions_defined_4_fragment");
}

#[test]
fn expressions_defined_6_fragment() {
    gives_mesas_words("expressions_defined_6_fragment");
}

#[test]
fn expressions_eval_basic_1_vertex() {
    gives_mesas_words("expressions_eval_basic_1_vertex");
}

#[test]
fn expressions_parenthesis_if_fragment() {
    gives_mesas_words("expressions_parenthesis_if_fragment");
}

#[test]
fn expressions_parenthesis_ifelse_false_vertex() {
    gives_mesas_words("expressions_parenthesis_ifelse_false_vertex");
}

#[test]
fn expressions_parenthesis_multi_if_vertex() {
    gives_mesas_words("expressions_parenthesis_multi_if_vertex");
}

#[test]
fn object_redefinitions_redefine_object_1_fragment() {
    gives_mesas_words("object_redefinitions_redefine_object_1_fragment");
}

#[test]
fn object_redefinitions_redefine_object_defined_2_fragment() {
    gives_mesas_words("object_redefinitions_redefine_object_defined_2_fragment");
}

#[test]
fn object_redefinitions_redefine_object_ifdef_vertex() {
    gives_mesas_words("object_redefinitions_redefine_object_ifdef_vertex");
}

#[test]
fn object_redefinitions_redefine_object_multiline_comment_fragment() {
    gives_mesas_words("object_redefinitions_redefine_object_multiline_comment_fragment");
}

#[test]
fn conditionals_ifdef_1_vertex() {
    gives_mesas_words("conditionals_ifdef_1_vertex");
}

#[test]
fn conditionals_ifdef_3_fragment() {
    gives_mesas_words("conditionals_ifdef_3_fragment");
}

#[test]
fn conditionals_ifndef_1_vertex() {
    gives_mesas_words("conditionals_ifndef_1_vertex");
}

#[test]
fn conditionals_mixed_conditional_inclusion_vertex() {
    gives_mesas_words("conditionals_mixed_conditional_inclusion_vertex");
}

#[test]
fn conditionals_nested_if_2_fragment() {
    gives_mesas_words("conditionals_nested_if_2_fragment");
}

#[test]
fn conditional_inclusion_basic_1_vertex() {
    gives_mesas_words("conditional_inclusion_basic_1_vertex");
}

#[test]
fn conditional_inclusion_basic_3_vertex() {
    gives_mesas_words("conditional_inclusion_basic_3_vertex");
}

#[test]
fn conditional_inclusion_basic_5_fragment() {
    gives_mesas_words("conditional_inclusion_basic_5_fragment");
}

#[test]
fn conditional_inclusion_unary_ops_1_vertex() {
    gives_mesas_words("conditional_inclusion_unary_ops_1_vertex");
}

#[test]
fn predefined_macros_file_fragment() {
    gives_mesas_words("predefined_macros_file_fragment");
}

#[test]
fn predefined_macros_gl_es_1_fragment() {
    gives_mesas_words("predefined_macros_gl_es_1_fragment");
}

#[test]
fn predefined_macros_if_gl_es_fragment() {
    gives_mesas_words("predefined_macros_if_gl_es_fragment");
}

#[test]
fn pragmas_pragma_fragment() {
    gives_mesas_words("pragmas_pragma_fragment");
}

#[test]
fn pragmas_pragma_macro_exp_fragment() {
    gives_mesas_words("pragmas_pragma_macro_exp_fragment");
}

#[test]
fn pragmas_pragma_unrecognized_token_fragment() {
    gives_mesas_words("pragmas_pragma_unrecognized_token_fragment");
}

#[test]
fn pragmas_pragma_unrecognized_token_vertex() {
    gives_mesas_words("pragmas_pragma_unrecognized_token_vertex");
}

#[test]
fn function_redefinitions_function_redefinition_1_fragment() {
    gives_mesas_words("function_redefinitions_function_redefinition_1_fragment");
}

#[test]
fn function_redefinitions_function_redefinition_2_fragment() {
    gives_mesas_words("function_redefinitions_function_redefinition_2_fragment");
}

#[test]
fn function_redefinitions_function_redefinition_3_fragment() {
    gives_mesas_words("function_redefinitions_function_redefinition_3_fragment");
}

#[test]
fn comments_comment_trick_1_vertex() {
    gives_mesas_words("comments_comment_trick_1_vertex");
}

#[test]
fn comments_comment_trick_2_vertex() {
    gives_mesas_words("comments_comment_trick_2_vertex");
}

#[test]
fn comments_nested_comment_fragment() {
    gives_mesas_words("comments_nested_comment_fragment");
}

#[test]
fn semantic_correct_order_fragment() {
    gives_mesas_words("semantic_correct_order_fragment");
}

#[test]
fn semantic_correct_order_vertex() {
    gives_mesas_words("semantic_correct_order_vertex");
}

#[test]
fn semantic_ops_as_arguments_fragment() {
    gives_mesas_words("semantic_ops_as_arguments_fragment");
}

#[test]
fn definitions_define_value_and_function_vertex() {
    gives_mesas_words("definitions_define_value_and_function_vertex");
}

#[test]
fn definitions_undefine_function_fragment() {
    gives_mesas_words("definitions_undefine_function_fragment");
}

#[test]
fn definitions_undefine_function_vertex() {
    gives_mesas_words("definitions_undefine_function_vertex");
}

#[test]
fn basic_empty_directive_vertex() {
    gives_mesas_words("basic_empty_directive_vertex");
}

#[test]
fn basic_empty_function_fragment() {
    gives_mesas_words("basic_empty_function_fragment");
}

#[test]
fn basic_null_directive_fragment() {
    gives_mesas_words("basic_null_directive_fragment");
}

#[test]
fn function_definitions_complex_func_vertex() {
    gives_mesas_words("function_definitions_complex_func_vertex");
}

#[test]
fn function_definitions_function_definition_with_comments_fragment() {
    gives_mesas_words("function_definitions_function_definition_with_comments_fragment");
}

#[test]
fn function_definitions_function_definition_with_comments_vertex() {
    gives_mesas_words("function_definitions_function_definition_with_comments_vertex");
}

#[test]
fn extensions_basic_vertex() {
    gives_mesas_words("extensions_basic_vertex");
}

#[test]
fn extensions_macro_exp_fragment() {
    gives_mesas_words("extensions_macro_exp_fragment");
}

#[test]
fn builtin_line_and_file_vertex() {
    gives_mesas_words("builtin_line_and_file_vertex");
}

#[test]
fn builtin_line_defined_2_fragment() {
    gives_mesas_words("builtin_line_defined_2_fragment");
}

#[test]
fn undefined_identifiers_valid_undefined_identifier_1_fragment() {
    gives_mesas_words("undefined_identifiers_valid_undefined_identifier_1_fragment");
}

#[test]
fn undefined_identifiers_valid_undefined_identifier_2_fragment() {
    gives_mesas_words("undefined_identifiers_valid_undefined_identifier_2_fragment");
}

#[test]
fn invalid_ops_defined_define_fragment() {
    gives_mesas_words("invalid_ops_defined_define_fragment");
}

#[test]
fn directive_version_vertex() {
    gives_mesas_words("directive_version_vertex");
}
