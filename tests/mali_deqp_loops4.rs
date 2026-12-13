// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mesa 26.2.1 references for the sibling dEQP-GLES2 shapes of step S8
//! of `docs/notes/mali-loops-lowering.md` (vertex kept loops with float
//! counters, `LOOP_CAP`) that had none (plan #387 item arith-lower-1). The
//! sources are the vertex shaders of `functional.shaders.loops.*_vertex` as
//! dEQP writes them (`docs/notes/mali-deqp-loops4.md`), drawn on Mesa's
//! drm-shim with `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! Every pair compiles since spike-vsloop-rest ([`CAPPED`]). `contract` checks
//! every `deqp_loops4_*` reference on disk (`mali_ref::assert_contract`): each
//! of [`MATCHED`] stays byte-equal, each of [`CAPPED`] keeps compiling, and
//! every other one compiles or is refused as a gap, never a back-end defect or
//! a panic. A kept loop carries the pass counter the walk adds, which the
//! shared compare does not edit: compare it with `CapEdit` as
//! `tests/mali_deqp_loops.rs` says.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_loops4
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Kept loops whose pair compiles: Mesa's words with the loop cap's,
/// compared in `src/shaderc/online/mali/tests.rs` (spike-vsloop-rest: `res`
/// carried as 16-bit pairs, an fp16 counter one 16-bit phi).
const CAPPED: &[&str] = &[
    "vs_do_uni_basic_lowp_float",
    "vs_for_dyn_basic_highp_float",
    "vs_for_dyn_basic_lowp_float",
    "vs_for_uni_basic_mediump_float",
    "vs_wh_dyn_basic_lowp_float",
    "vs_wh_dyn_basic_mediump_float",
    "vs_wh_uni_basic_highp_float",
    "vs_wh_uni_basic_lowp_float",
    "vs_wh_uni_basic_mediump_float",
];

/// References whose pair compiles and matches Mesa's words byte for byte
/// (`mali_ref::assert_matches`). Empty: every kept loop carries the cap.
const MATCHED: &[&str] = &[];

fn refusal(name: &str) -> Result<(), String> {
    let r = mali_ref::Reference::load(&format!("deqp_loops4_{name}"));
    mali_ref::compile_pair(&r.vs, &r.fs).map(|_| ())
}

#[test]
fn matched_compile() {
    for name in MATCHED.iter().chain(CAPPED) {
        refusal(name).unwrap_or_else(|e| panic!("{name} is MATCHED but is refused: {e}"));
    }
}

/// The contract of every `deqp_loops4_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_loops4_", MATCHED, CAPPED);
}
