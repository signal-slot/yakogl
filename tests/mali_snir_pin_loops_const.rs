// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! 60 dEQP-GLES2 `shaders.loops` `*_constant_iterations` programs (`for`,
//! `while` and `do`-`while` loops over a constant count, vertex and fragment
//! shaders; none is pinned in another mali_snir_* directory). The path takes each program and gives
//! Mesa's words; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_loops_const/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_loops_const/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_loops_const
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_loops_const/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_loops_const");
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
fn do_while_constant_iterations_basic_highp_float_fragment() {
    gives_mesas_words("do_while_constant_iterations_basic_highp_float_fragment");
}

#[test]
fn do_while_constant_iterations_basic_highp_int_fragment() {
    gives_mesas_words("do_while_constant_iterations_basic_highp_int_fragment");
}

#[test]
fn do_while_constant_iterations_basic_lowp_float_vertex() {
    gives_mesas_words("do_while_constant_iterations_basic_lowp_float_vertex");
}

#[test]
fn do_while_constant_iterations_basic_mediump_float_fragment() {
    gives_mesas_words("do_while_constant_iterations_basic_mediump_float_fragment");
}

#[test]
fn do_while_constant_iterations_basic_mediump_int_vertex() {
    gives_mesas_words("do_while_constant_iterations_basic_mediump_int_vertex");
}

#[test]
fn do_while_constant_iterations_compound_statement_vertex() {
    gives_mesas_words("do_while_constant_iterations_compound_statement_vertex");
}

#[test]
fn do_while_constant_iterations_conditional_break_fragment() {
    gives_mesas_words("do_while_constant_iterations_conditional_break_fragment");
}

#[test]
fn do_while_constant_iterations_conditional_continue_vertex() {
    gives_mesas_words("do_while_constant_iterations_conditional_continue_vertex");
}

#[test]
fn do_while_constant_iterations_empty_body_fragment() {
    gives_mesas_words("do_while_constant_iterations_empty_body_fragment");
}

#[test]
fn do_while_constant_iterations_function_call_inout_fragment() {
    gives_mesas_words("do_while_constant_iterations_function_call_inout_fragment");
}

#[test]
fn do_while_constant_iterations_function_call_return_vertex() {
    gives_mesas_words("do_while_constant_iterations_function_call_return_vertex");
}

#[test]
fn do_while_constant_iterations_mixed_break_continue_fragment() {
    gives_mesas_words("do_while_constant_iterations_mixed_break_continue_fragment");
}

#[test]
fn do_while_constant_iterations_nested_sequence_vertex() {
    gives_mesas_words("do_while_constant_iterations_nested_sequence_vertex");
}

#[test]
fn do_while_constant_iterations_nested_tricky_dataflow_1_vertex() {
    gives_mesas_words("do_while_constant_iterations_nested_tricky_dataflow_1_vertex");
}

#[test]
fn do_while_constant_iterations_nested_vertex() {
    gives_mesas_words("do_while_constant_iterations_nested_vertex");
}

#[test]
fn do_while_constant_iterations_post_increment_fragment() {
    gives_mesas_words("do_while_constant_iterations_post_increment_fragment");
}

#[test]
fn do_while_constant_iterations_pre_increment_vertex() {
    gives_mesas_words("do_while_constant_iterations_pre_increment_vertex");
}

#[test]
fn do_while_constant_iterations_sequence_statement_fragment() {
    gives_mesas_words("do_while_constant_iterations_sequence_statement_fragment");
}

#[test]
fn do_while_constant_iterations_single_iteration_fragment() {
    gives_mesas_words("do_while_constant_iterations_single_iteration_fragment");
}

#[test]
fn do_while_constant_iterations_single_statement_vertex() {
    gives_mesas_words("do_while_constant_iterations_single_statement_vertex");
}

#[test]
fn for_constant_iterations_basic_highp_float_fragment() {
    gives_mesas_words("for_constant_iterations_basic_highp_float_fragment");
}

#[test]
fn for_constant_iterations_basic_highp_int_fragment() {
    gives_mesas_words("for_constant_iterations_basic_highp_int_fragment");
}

#[test]
fn for_constant_iterations_basic_lowp_float_vertex() {
    gives_mesas_words("for_constant_iterations_basic_lowp_float_vertex");
}

#[test]
fn for_constant_iterations_basic_mediump_float_fragment() {
    gives_mesas_words("for_constant_iterations_basic_mediump_float_fragment");
}

#[test]
fn for_constant_iterations_basic_mediump_int_vertex() {
    gives_mesas_words("for_constant_iterations_basic_mediump_int_vertex");
}

#[test]
fn for_constant_iterations_conditional_body_fragment() {
    gives_mesas_words("for_constant_iterations_conditional_body_fragment");
}

#[test]
fn for_constant_iterations_conditional_break_vertex() {
    gives_mesas_words("for_constant_iterations_conditional_break_vertex");
}

#[test]
fn for_constant_iterations_double_continue_vertex() {
    gives_mesas_words("for_constant_iterations_double_continue_vertex");
}

#[test]
fn for_constant_iterations_function_call_inout_fragment() {
    gives_mesas_words("for_constant_iterations_function_call_inout_fragment");
}

#[test]
fn for_constant_iterations_function_call_return_vertex() {
    gives_mesas_words("for_constant_iterations_function_call_return_vertex");
}

#[test]
fn for_constant_iterations_mixed_break_continue_fragment() {
    gives_mesas_words("for_constant_iterations_mixed_break_continue_fragment");
}

#[test]
fn for_constant_iterations_nested_sequence_fragment() {
    gives_mesas_words("for_constant_iterations_nested_sequence_fragment");
}

#[test]
fn for_constant_iterations_nested_tricky_dataflow_1_vertex() {
    gives_mesas_words("for_constant_iterations_nested_tricky_dataflow_1_vertex");
}

#[test]
fn for_constant_iterations_nested_vertex() {
    gives_mesas_words("for_constant_iterations_nested_vertex");
}

#[test]
fn for_constant_iterations_only_continue_fragment() {
    gives_mesas_words("for_constant_iterations_only_continue_fragment");
}

#[test]
fn for_constant_iterations_post_increment_vertex() {
    gives_mesas_words("for_constant_iterations_post_increment_vertex");
}

#[test]
fn for_constant_iterations_sequence_fragment() {
    gives_mesas_words("for_constant_iterations_sequence_fragment");
}

#[test]
fn for_constant_iterations_sequence_vertex() {
    gives_mesas_words("for_constant_iterations_sequence_vertex");
}

#[test]
fn for_constant_iterations_single_statement_fragment() {
    gives_mesas_words("for_constant_iterations_single_statement_fragment");
}

#[test]
fn for_constant_iterations_unconditional_continue_vertex() {
    gives_mesas_words("for_constant_iterations_unconditional_continue_vertex");
}

#[test]
fn while_constant_iterations_basic_highp_float_fragment() {
    gives_mesas_words("while_constant_iterations_basic_highp_float_fragment");
}

#[test]
fn while_constant_iterations_basic_highp_int_fragment() {
    gives_mesas_words("while_constant_iterations_basic_highp_int_fragment");
}

#[test]
fn while_constant_iterations_basic_lowp_float_vertex() {
    gives_mesas_words("while_constant_iterations_basic_lowp_float_vertex");
}

#[test]
fn while_constant_iterations_basic_mediump_float_vertex() {
    gives_mesas_words("while_constant_iterations_basic_mediump_float_vertex");
}

#[test]
fn while_constant_iterations_compound_statement_fragment() {
    gives_mesas_words("while_constant_iterations_compound_statement_fragment");
}

#[test]
fn while_constant_iterations_conditional_body_vertex() {
    gives_mesas_words("while_constant_iterations_conditional_body_vertex");
}

#[test]
fn while_constant_iterations_conditional_continue_fragment() {
    gives_mesas_words("while_constant_iterations_conditional_continue_fragment");
}

#[test]
fn while_constant_iterations_double_continue_vertex() {
    gives_mesas_words("while_constant_iterations_double_continue_vertex");
}

#[test]
fn while_constant_iterations_function_call_inout_fragment() {
    gives_mesas_words("while_constant_iterations_function_call_inout_fragment");
}

#[test]
fn while_constant_iterations_function_call_return_vertex() {
    gives_mesas_words("while_constant_iterations_function_call_return_vertex");
}

#[test]
fn while_constant_iterations_mixed_break_continue_fragment() {
    gives_mesas_words("while_constant_iterations_mixed_break_continue_fragment");
}

#[test]
fn while_constant_iterations_nested_fragment() {
    gives_mesas_words("while_constant_iterations_nested_fragment");
}

#[test]
fn while_constant_iterations_nested_tricky_dataflow_1_vertex() {
    gives_mesas_words("while_constant_iterations_nested_tricky_dataflow_1_vertex");
}

#[test]
fn while_constant_iterations_nested_vertex() {
    gives_mesas_words("while_constant_iterations_nested_vertex");
}

#[test]
fn while_constant_iterations_only_continue_fragment() {
    gives_mesas_words("while_constant_iterations_only_continue_fragment");
}

#[test]
fn while_constant_iterations_post_increment_vertex() {
    gives_mesas_words("while_constant_iterations_post_increment_vertex");
}

#[test]
fn while_constant_iterations_sequence_fragment() {
    gives_mesas_words("while_constant_iterations_sequence_fragment");
}

#[test]
fn while_constant_iterations_sequence_vertex() {
    gives_mesas_words("while_constant_iterations_sequence_vertex");
}

#[test]
fn while_constant_iterations_single_statement_fragment() {
    gives_mesas_words("while_constant_iterations_single_statement_fragment");
}

#[test]
fn while_constant_iterations_unconditional_continue_vertex() {
    gives_mesas_words("while_constant_iterations_unconditional_continue_vertex");
}
