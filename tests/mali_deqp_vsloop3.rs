// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsloop3_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-vsloop3`,
//! `docs/notes/mali-deqp-vsloop3.md`) against the Mali online compiler: the
//! two vertex-shader loop shapes of the refusal "Valhall: a loop in a vertex
//! shader is not lowered yet" that neither the unrolling design
//! (`docs/notes/mali-deqp-vsloop.md`) nor the kept-loop design
//! (`docs/notes/mali-deqp-vsloop2.md`) holds: `sequence` (two kept loops one
//! after the other on one counter) and `function_call_inout` (one kept loop
//! whose body is an inlined `inout` call). The ones a lowering takes run
//! ([`MATCHED`]); the rest are `#[ignore]`d. `contract` checks every
//! `deqp_vsloop3_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`MATCHED`] keeps compiling, and every other one compiles or is refused
//! as a gap, never a back-end defect or a panic.
//!
//! `lower-vsloop3` takes `function_call_inout` (all three here, Mesa's words
//! with the kept-loop cap's): the inlined `inout` parameter's widened lanes
//! go back into the carried fp16 pair unchanged, and `while (i++ < n)`'s
//! counter is split as `opt_split_alu_of_phi` splits it. `lower-vsloop-seq`
//! takes `sequence` (all three here, Mesa's words with each loop's cap):
//! the second loop enters on the first loop's fp16 pairs, a counter
//! declared without an initialiser is registered at its first store, and
//! the `while` step stands after the head test (`bi_iterator_schedule`).
//!
//! Neither shape is in the 196 VS loop cases of
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`: at
//! `8ff01055` all 12 cases (`loops.{for,while,do_while}_{uniform,dynamic}_iterations.{sequence,function_call_inout}_vertex`,
//! 12 Fail on the board; the `constant` twins pass) stopped earlier at a
//! vertex uniform refusal ("a uniform other than a float, ..." for the
//! dynamic ones, "a vertex shader uniform that is not highp ..." for the
//! uniform ones). Since `lower-vsunif` they reach the loop walk: HOST-ONLY
//! at `c28470db`, each of the 12 programs gives the VS loop refusal (the
//! six `function_call_return` twins compile). Six of the 12 already have
//! references in `tests/mali_deqp_loops2.rs` (LP6 and LP7 of
//! `docs/notes/mali-loops2-lowering.md`); the six here are the other loop
//! type and bound combinations, so the 12 cases are all drawn.
//!
//! | shape | references here | earlier references | cases | Mesa (varying program) |
//! |---|---|---|---:|---|
//! | `sequence` | `for_uni_sequence`, `wh_dyn_sequence`, `do_uni_sequence` | `deqp_loops2_vs_{for_dyn,wh_uni,do_dyn}_sequence` | 6 Fail | **kept**, 2 loops in sequence, 32-38 instrs |
//! | `function_call_inout` | `for_dyn_function_call_inout`, `wh_uni_function_call_inout`, `do_dyn_function_call_inout` | `deqp_loops2_vs_{for_uni,wh_dyn,do_uni}_function_call_inout` | 6 Fail | `func` **inlined**, 1 loop **kept**, 24-32 instrs |
//!
//! Each source is rebuilt from `es2fShaderLoopTests.cpp`'s
//! `createSpecialLoopCase` (VK-GL-CTS 05ca62d); the same rebuild gives the
//! six `deqp_loops2_vs_*` sources above byte for byte (each `.license`
//! sibling names its case).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsloop3
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) every one of [`MATCHED`] is compiled by that path to
//! Mesa's words exactly: it gives a kept loop no pass counter (plan #185
//! loop-cap, the DELIBERATE deviation above) yet, so `matched` pins them
//! byte-equal there (issue #11251).
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the vertex walk lowers (plan #402 `lower-vsloop3`, nir.rs
/// `vs_kept_end`'s `inout` copy-back and `vs_split_alu_of_phi`;
/// `lower-vsloop-seq`, nir.rs `vs_pair_groups`): each with
/// the words of its `vs.varying`, ours and Mesa's. Ours are Mesa's
/// instructions in Mesa's order with the kept-loop cap's 3 words a loop, compared
/// word by word in the unit tests
/// `deqp_vsloop3_<name>_is_mesa_26_2_1_with_the_loop_cap`
/// (src/shaderc/online/mali/tests.rs, `CapEdit`).
const MATCHED: &[(&str, usize, usize)] = &[
    ("do_dyn_function_call_inout", 32, 29),
    ("do_uni_sequence", 38, 32),
    ("for_dyn_function_call_inout", 32, 29),
    ("for_uni_sequence", 39, 33),
    ("wh_dyn_sequence", 44, 38),
    ("wh_uni_function_call_inout", 30, 27),
];

/// Each of [`MATCHED`] compiles, and its `vs.varying` is the one region
/// that differs from Mesa's, by the cap's words.
#[test]
fn matched() {
    let mut moved = Vec::new();
    for &(name, ours, mesa) in MATCHED {
        let full = format!("deqp_vsloop3_{name}");
        let r = mali_ref::Reference::load(&full);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                if cfg!(feature = "mali-shader-nir") {
                    /* the shader NIR path's kept loop: Mesa's words, no cap */
                    if !d.is_empty() {
                        moved.push(format!("{full}: expected Mesa's words, got:\n{}", d.join("\n")));
                    }
                } else {
                    let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                    if d.len() != 1 || !d[0].starts_with(&want) {
                        moved.push(format!("{full}: expected only `{want}`, got:\n{}", d.join("\n")));
                    }
                }
            }
            Err(e) => moved.push(format!("{full}: refused with: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// The contract of every `deqp_vsloop3_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let compiled: Vec<&str> = MATCHED.iter().map(|(n, _, _)| *n).collect();
    mali_ref::assert_contract("deqp_vsloop3_", &[], &compiled);
}
