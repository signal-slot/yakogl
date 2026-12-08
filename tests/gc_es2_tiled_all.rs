// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vivante ES 2.0 answer comparison of tests/es2_invariance.rs (dEQP
//! invariance common_subexpression_{0..3} at three precisions, the GC7000
//! cases) with all three tiled test knobs on: `gc_tiled_rt`,
//! `gc_tiled_sample` and `gc_tiled_chain` (plan #355, W6's input).
//!
//! The file includes es2_invariance.rs unchanged through `#[path]`, so its
//! cases run as `inv::gc7000::*`. The knobs are set before `main` (an
//! `.init_array` entry), so every case, whatever order the harness runs them
//! in, sees them on; `knobs_are_on` checks the three flags are set. The
//! comparison itself is the shader compiler's, which the knobs do not reach:
//! this is the guard that W6 turning them on by default leaves it unchanged.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_es2_tiled_all
//! ```
//!
//! Linux only (the init entry); elsewhere the file runs zero tests.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(
    feature = "shaderc-online",
    feature = "gpu-vivante",
    feature = "test-knobs",
    not(feature = "gpu-mali"),
    target_os = "linux"
))]

use yakogl::vivante::backend::{
    gc_debug_set_tiled_chain, gc_debug_set_tiled_rt, gc_debug_set_tiled_sample, gc_debug_tiled_chain,
    gc_debug_tiled_rt, gc_debug_tiled_sample,
};

#[path = "es2_invariance.rs"]
mod inv;

extern "C" fn knobs_on() {
    gc_debug_set_tiled_rt(1);
    gc_debug_set_tiled_sample(1);
    gc_debug_set_tiled_chain(1);
}

#[used]
#[link_section = ".init_array"]
static INIT: extern "C" fn() = knobs_on;

#[test]
fn knobs_are_on() {
    // SAFETY: plain reads of ints; the knobs are set before main.
    let (rt, sample, chain) = unsafe {
        (
            core::ptr::addr_of!(gc_debug_tiled_rt).read(),
            core::ptr::addr_of!(gc_debug_tiled_sample).read(),
            core::ptr::addr_of!(gc_debug_tiled_chain).read(),
        )
    };
    assert!(rt != 0 && sample != 0 && chain != 0, "rt={rt} sample={sample} chain={chain}");
}
