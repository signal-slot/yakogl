// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 `shaders.loops` programs with uniform and dynamic
//! iteration counts (`for`, `while` and `do`-`while`, vertex and fragment):
//! each program is Mesa's words but for the kept loops' pass counter.
//!
//! The product's program of such a pair differs from Mesa's: a loop whose
//! count is not known at compile time keeps a hidden pass counter, the back
//! end's one deliberate deviation from Mesa
//! (docs/notes/mali-loop-board-failures.md, "The fix: a pass counter on
//! every kept loop"). Its register is live across the loop, so the words
//! differ in their registers too. Without the counter
//! ([`mali_ref::route_without_loop_cap`]) the program is Mesa's in every
//! region. Each test pins both: the program without the counter is
//! byte-equal to the reference, and the product's is longer by the
//! counters' words only (3 or 4 per kept loop, as [`mali_ref::assert_capped`]
//! counts them); a program with no kept loop is byte-equal as it is.
//!
//! The fixtures are `tests/fixtures/mali_snir_loop_words/<name>.{vert,frag,
//! expect.json}`: one program of each of the 35 loop shapes, and
//! `for_dynamic_iterations.101_iterations_vertex` and
//! `while_dynamic_iterations.function_call_return_vertex`; each pair
//! verbatim from the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml; the
//! case and the program are named in each `.license`), the `expect.json`
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_loop_words/<name> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_loop_words
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_loop_words/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_loop_words");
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

/// The words of both stages that are not padding.
fn words(p: &mali_ref::Pair) -> usize {
    p.vs.code.iter().chain(&p.fs.code).filter(|&&w| w != 0).count()
}

/// The shader NIR path takes the program; without the pass counters it is
/// Mesa's words in every region, and the product's program has `loops`
/// kept loops' counters more (none: it is Mesa's words as it is).
fn pinned(name: &str, loops: usize) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path has the loop cap's switch")
        .program
        .unwrap_or_else(|e| panic!("the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let more = words(&pair) - words(&plain);
    if loops == 0 {
        let d = mali_ref::differences(&r, &pair);
        assert!(d.is_empty(), "no kept loop, yet differs from its reference:\n{}", d.join("\n"));
    } else {
        assert!(!mali_ref::differences(&r, &pair).is_empty(), "byte-equal to its reference: no loop cap in it");
    }
    assert!(
        (3 * loops..=4 * loops).contains(&more),
        "{more} words more than without the loop cap, {loops} kept loop(s)"
    );
}

#[test]
fn do_while_dynamic_iterations_basic_mediump_float_fragment() {
    pinned("do_while_dynamic_iterations_basic_mediump_float_fragment", 1);
}

#[test]
fn do_while_dynamic_iterations_double_continue_fragment() {
    pinned("do_while_dynamic_iterations_double_continue_fragment", 1);
}

#[test]
fn do_while_dynamic_iterations_infinite_with_unconditional_break_last_fragment() {
    pinned("do_while_dynamic_iterations_infinite_with_unconditional_break_last_fragment", 0);
}

#[test]
fn do_while_dynamic_iterations_sequence_statement_fragment() {
    pinned("do_while_dynamic_iterations_sequence_statement_fragment", 1);
}

#[test]
fn do_while_uniform_iterations_basic_highp_int_vertex() {
    pinned("do_while_uniform_iterations_basic_highp_int_vertex", 1);
}

#[test]
fn do_while_uniform_iterations_conditional_body_vertex() {
    pinned("do_while_uniform_iterations_conditional_body_vertex", 1);
}

#[test]
fn do_while_uniform_iterations_function_call_return_vertex() {
    pinned("do_while_uniform_iterations_function_call_return_vertex", 1);
}

#[test]
fn do_while_uniform_iterations_nested_sequence_vertex() {
    pinned("do_while_uniform_iterations_nested_sequence_vertex", 3);
}

#[test]
fn do_while_uniform_iterations_pre_increment_vertex() {
    pinned("do_while_uniform_iterations_pre_increment_vertex", 1);
}

#[test]
fn do_while_uniform_iterations_unconditional_break_vertex() {
    pinned("do_while_uniform_iterations_unconditional_break_vertex", 0);
}

#[test]
fn for_dynamic_iterations_101_iterations_vertex() {
    pinned("for_dynamic_iterations_101_iterations_vertex", 1);
}

#[test]
fn for_dynamic_iterations_basic_lowp_float_fragment() {
    pinned("for_dynamic_iterations_basic_lowp_float_fragment", 1);
}

#[test]
fn for_dynamic_iterations_conditional_break_fragment() {
    pinned("for_dynamic_iterations_conditional_break_fragment", 1);
}

#[test]
fn for_dynamic_iterations_infinite_with_conditional_break_fragment() {
    pinned("for_dynamic_iterations_infinite_with_conditional_break_fragment", 1);
}

#[test]
fn for_dynamic_iterations_nested_tricky_dataflow_1_fragment() {
    pinned("for_dynamic_iterations_nested_tricky_dataflow_1_fragment", 2);
}

#[test]
fn for_dynamic_iterations_no_iterations_fragment() {
    pinned("for_dynamic_iterations_no_iterations_fragment", 1);
}

#[test]
fn for_dynamic_iterations_select_iteration_count_fragment() {
    pinned("for_dynamic_iterations_select_iteration_count_fragment", 1);
}

#[test]
fn for_dynamic_iterations_unconditional_continue_fragment() {
    pinned("for_dynamic_iterations_unconditional_continue_fragment", 1);
}

#[test]
fn for_uniform_iterations_101_iterations_vertex() {
    pinned("for_uniform_iterations_101_iterations_vertex", 1);
}

#[test]
fn for_uniform_iterations_basic_mediump_int_vertex() {
    pinned("for_uniform_iterations_basic_mediump_int_vertex", 1);
}

#[test]
fn for_uniform_iterations_empty_body_vertex() {
    pinned("for_uniform_iterations_empty_body_vertex", 0);
}

#[test]
fn for_uniform_iterations_mixed_break_continue_vertex() {
    pinned("for_uniform_iterations_mixed_break_continue_vertex", 1);
}

#[test]
fn for_uniform_iterations_only_continue_vertex() {
    pinned("for_uniform_iterations_only_continue_vertex", 0);
}

#[test]
fn for_uniform_iterations_single_iteration_vertex() {
    pinned("for_uniform_iterations_single_iteration_vertex", 1);
}

#[test]
fn while_dynamic_iterations_basic_lowp_int_vertex() {
    pinned("while_dynamic_iterations_basic_lowp_int_vertex", 1);
}

#[test]
fn while_dynamic_iterations_conditional_continue_vertex() {
    pinned("while_dynamic_iterations_conditional_continue_vertex", 1);
}

#[test]
fn while_dynamic_iterations_function_call_return_vertex() {
    pinned("while_dynamic_iterations_function_call_return_vertex", 1);
}

#[test]
fn while_dynamic_iterations_infinite_with_unconditional_break_first_vertex() {
    pinned("while_dynamic_iterations_infinite_with_unconditional_break_first_vertex", 0);
}

#[test]
fn while_dynamic_iterations_nested_tricky_dataflow_2_vertex() {
    pinned("while_dynamic_iterations_nested_tricky_dataflow_2_vertex", 2);
}

#[test]
fn while_dynamic_iterations_sequence_vertex() {
    pinned("while_dynamic_iterations_sequence_vertex", 2);
}

#[test]
fn while_dynamic_iterations_vector_counter_vertex() {
    pinned("while_dynamic_iterations_vector_counter_vertex", 1);
}

#[test]
fn while_uniform_iterations_basic_highp_float_fragment() {
    pinned("while_uniform_iterations_basic_highp_float_fragment", 1);
}

#[test]
fn while_uniform_iterations_compound_statement_fragment() {
    pinned("while_uniform_iterations_compound_statement_fragment", 1);
}

#[test]
fn while_uniform_iterations_function_call_inout_fragment() {
    pinned("while_uniform_iterations_function_call_inout_fragment", 1);
}

#[test]
fn while_uniform_iterations_nested_fragment() {
    pinned("while_uniform_iterations_nested_fragment", 2);
}

#[test]
fn while_uniform_iterations_post_increment_fragment() {
    pinned("while_uniform_iterations_post_increment_fragment", 1);
}

#[test]
fn while_uniform_iterations_single_statement_fragment() {
    pinned("while_uniform_iterations_single_statement_fragment", 1);
}
