// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Rule 4 of docs/notes/mali-fs-arith.md 5.3 for glmark2's terrain noise
//! pass (terrain fs `1637` of `tests/fixtures/mali_glmark2_verdicts.txt`):
//! `max(K - dot(v, v), 0.0)` with `K` a constant in [0, 1] is Mesa's
//! `fsat` of the difference (its range analysis proves the value at most
//! `K`), fused into the `FADD` as `.clamp_0_1`, against the Mesa 26.2.1
//! drm-shim reference `tools/mali/testdata/gm2_terrarith_6` (plan #508
//! terrain-1637-fsat).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_fsat
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// The four `max(0.5 - dot(..), 0.0)` lanes: each dot's chain of `FMA`s,
/// the lanes paired by `MKVEC.v2i16`, then `FADD.v2f16.clamp_0_1` of the
/// constant `0x3800` and the negated pair, two pairs.
#[test]
fn fmax_of_a_constant_minus_a_dot_is_a_clamped_fadd() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrarith_6");
}
