// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vivante ES 2.0 answer comparison of tests/es2_invariance.rs (dEQP
//! invariance common_subexpression_{0..3} at three precisions, the GC7000
//! cases) with the tiled test knob `gc_tiled_rt` on (plan #355, W6's input).
//!
//! The file includes es2_invariance.rs unchanged through `#[path]`, so its
//! cases run as `inv::gc7000::*`. The knob is set before `main` (an
//! `.init_array` entry), so every case, whatever order the harness runs them
//! in, sees it on; `knob_is_on` checks the flag is set. The comparison
//! itself is the shader compiler's, which the knob does not reach: this is
//! the guard that W6 turning it on by default leaves it unchanged.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_es2_tiled_all
//! ```
//!
//! Linux only (the init entry); elsewhere the file runs zero tests.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs

#![cfg(all(
    feature = "shaderc-online",
    feature = "gpu-vivante",
    feature = "test-knobs",
    not(feature = "gpu-mali"),
    target_os = "linux"
))]

use yakogl::vivante::backend::{gc_debug_set_tiled_rt, gc_debug_tiled_rt};

#[path = "es2_invariance.rs"]
mod inv;

extern "C" fn knob_on() {
    gc_debug_set_tiled_rt(1);
}

#[used]
#[link_section = ".init_array"]
static INIT: extern "C" fn() = knob_on;

#[test]
fn knob_is_on() {
    // SAFETY: a plain read of an int; the knob is set before main.
    let rt = unsafe { core::ptr::addr_of!(gc_debug_tiled_rt).read() };
    assert!(rt != 0, "rt={rt}");
}
