// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pass counter of a loop the Mali shader NIR path keeps
//! (`src/shaderc/online/mali/snir/loop_cap.rs`; feature `mali-shader-nir`,
//! issue #11251): the DELIBERATE deviation from Mesa 26.2.1 that every back
//! end of this project makes (docs/notes/mali-loop-board-failures.md). A
//! loop whose bound is read at run time ends after 4096 passes; a loop the
//! program bounds itself gets its own count of tests as the limit, so the
//! counter never ends it; and the program without the counter is the one
//! the host measures compare with Mesa's.
//!
//! The words of a kept loop with the counter are pinned against Mesa's
//! references by the loop targets (`CapEdit`: tests/mali_fs_lone16_phi.rs,
//! tests/mali_deqp_loops2.rs, tests/mali_int_loops.rs and the others).
//! This target pins the limit's rule, which no reference shows.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_loop_cap
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

const VS: &str = "attribute highp vec4 a_position;
void main()
{
    gl_Position = a_position;
}
";

/// A highp fragment shader whose `main` is `body`.
fn fs(body: &str) -> String {
    format!(
        "precision highp float;
uniform highp int ui_n;
uniform highp float uf_n;
void main()
{{
    highp float res = 0.0;
{body}
    gl_FragColor = vec4(res);
}}
"
    )
}

/// The fragment program's instructions, with and without the counter.
fn programs(body: &str) -> (Vec<String>, Vec<String>) {
    let text = |p: &mali_ref::Pair| -> Vec<String> {
        p.fs.code
            .iter()
            .filter(|&&w| w != 0)
            .map(|&w| {
                let mut s = String::new();
                isa::describe_word(w, &mut s).expect("a word");
                s
            })
            .collect()
    };
    let src = fs(body);
    let with = mali_ref::compile_pair(VS, &src).unwrap_or_else(|e| panic!("refused: {e}\n{src}"));
    let without = mali_ref::route_without_loop_cap(VS, &src)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("refused without the counter: {}\n{src}", e.log));
    (text(&with), text(&without))
}

/// The limits the counters of `words` start from: the immediates of the
/// `IADD_IMM.i32 rN, 0x0, #limit` whose register an `IADD_IMM.i32 rN, rN^,
/// #0xFFFFFFFF` counts down.
fn limits(words: &[String]) -> Vec<u32> {
    let reg = |t: &str| t.split_whitespace().nth(1).map(|r| r.trim_end_matches(',').to_string());
    let counters: Vec<String> = words
        .iter()
        .filter(|t| t.starts_with("IADD_IMM.i32 ") && t.ends_with("^, #0xFFFFFFFF"))
        .filter_map(|t| reg(t))
        .collect();
    words
        .iter()
        .filter(|t| t.starts_with("IADD_IMM.i32") && t.contains(", 0x0, #"))
        .filter(|t| reg(t).is_some_and(|r| counters.contains(&r)))
        .filter_map(|t| u32::from_str_radix(t.rsplit("#0x").next()?, 16).ok())
        .collect()
}

/// A bound read at run time: the cap, three words (the start, the step,
/// the compare with 0, which the integer test takes as its third source).
#[test]
fn a_run_time_bound_gets_the_cap() {
    let (with, without) = programs("    for (int i = 0; i < ui_n; i++) res += 1.0;");
    assert_eq!(limits(&with), [4096], "{with:#?}");
    assert_eq!(limits(&without), [0u32; 0], "{without:#?}");
    assert_eq!(with.len(), without.len() + 3, "{with:#?}\n{without:#?}");
    assert!(with.iter().any(|t| t.starts_with("ICMP_OR.s32.lt.m1 ") && t.ends_with(", 0x0, 0x0")), "{with:#?}");
}

/// A float test cannot take the counter's compare as a source: one more
/// word, the `LSHIFT_OR` of the two masks.
#[test]
fn a_float_test_takes_one_more_word() {
    let (with, without) = programs("    for (float f = 0.0; f < uf_n; f += 1.0) res += 1.0;");
    assert_eq!(limits(&with), [4096], "{with:#?}");
    assert_eq!(with.len(), without.len() + 4, "{with:#?}\n{without:#?}");
}

/// A constant `for` too long for Mesa to unroll is kept; its limit is its
/// own count of tests, so the counter never ends it: the passes when the
/// test stands after the step (Mesa turns such a `for` into a do-while,
/// whose test fails in the last pass), one more when it stands at the head.
#[test]
fn a_constant_loop_gets_its_own_count() {
    let own = |body: &str, passes: u32| {
        let (with, _) = programs(body);
        let l = limits(&with);
        assert!(l == [passes] || l == [passes + 1], "{body}: {passes} passes, limits {l:?}\n{with:#?}");
    };
    own("    for (int i = 0; i < 5000; i++) res += 1.0;", 5000);
    own("    for (int i = 10; i >= -9000; i -= 3) res += 1.0;", 3004);
    own("    for (float f = 0.0; f < 200.0; f += 1.0) res += 1.0;", 200);
}

/// A constant loop past the longest exact count (65536 passes,
/// `loop_count::EXACT_PASSES_MAX`) gets the cap, as on the other back
/// ends.
#[test]
fn a_constant_loop_past_the_exact_count_gets_the_cap() {
    let (with, _) = programs("    for (int i = 0; i < 100000; i++) res += 1.0;");
    assert_eq!(limits(&with), [4096], "{with:#?}");
}

/// Every kept loop has its own counter; a nested loop's starts again at
/// each entry (its start stands in the outer body).
#[test]
fn nested_loops_each_get_a_counter() {
    let (with, without) = programs(
        "    for (int i = 0; i < ui_n; i++)
        for (int j = 0; j < ui_n; j++) res += 1.0;",
    );
    assert_eq!(limits(&with), [4096, 4096], "{with:#?}");
    assert_eq!(with.len(), without.len() + 6, "{with:#?}\n{without:#?}");
}
