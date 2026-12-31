// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mesa 26.2.1 references that `docs/notes/mali-loops-lowering.md` asks
//! for before steps A0 and S8 (plan #387 item loops3-ref), drawn on Mesa's
//! drm-shim with `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! * `fs_for_highp_40`: the pin at `src/shaderc/online/mali/tests.rs`
//!   (`for (int i = 0; i < 40; i++) c = c * v;`, highp) that A0 turns from a
//!   refusal into a compile. Mesa keeps the loop (it does not unroll 40
//!   iterations of a vec4 body).
//! * `vs_fn_after_seq`, `vs_fn_mixed`: the S8 shapes (a function whose
//!   loop(s) Mesa keeps in a vertex shader, one with a `return` in the loop).
//!   Their loop form is in `docs/notes/mali-deqp-loops3.md`. The sources are
//!   those of `deqp_loops2_vs_fn_*`, drawn again here.
//!
//! `fs_for_highp_40` compiles ([`CAPPED`]): a kept loop, its words are
//! Mesa's with the loop cap's, compared with `CapEdit` in
//! `src/shaderc/online/mali/tests.rs`
//! (`deqp_loops3_fs_for_highp_40_is_mesa_26_2_1_with_the_loop_cap`). The
//! others are byte-equal on the shader NIR path ([`MATCHED`]) and refused by
//! the old walks. `contract` checks every `deqp_loops3_*` reference on
//! disk (`mali_ref::assert_contract`): [`MATCHED`] stays byte-equal,
//! [`CAPPED`] keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering that lifts one
//! lists it in [`MATCHED`] in the same commit. A kept loop carries the pass counter the walk adds, which the
//! shared compare does not edit: compare it with `CapEdit` as
//! `tests/mali_deqp_d/mali_deqp_loops.rs` says. [`compares`] holds their
//! compares, `#[ignore]`d on the old walks.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_loops3::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Kept loops whose pair compiles: Mesa's words with the loop cap's,
/// compared in `src/shaderc/online/mali/tests.rs`.
const CAPPED: &[&str] = &["fs_for_highp_40"];

/// References whose pair compiles and matches Mesa's words byte for byte
/// (`mali_ref::assert_matches`): on the shader NIR path only, the old walks
/// refuse them.
#[cfg(mali_snir)]
const MATCHED: &[&str] = &["vs_fn_after_seq", "vs_fn_mixed"];
#[cfg(not(mali_snir))]
const MATCHED: &[&str] = &[];

fn refusal(name: &str) -> Result<(), String> {
    let r = mali_ref::Reference::load(&format!("deqp_loops3_{name}"));
    mali_ref::compile_pair(&r.vs, &r.fs).map(|_| ())
}

/// The compares of [`MATCHED`]; the old walks refuse each (`--ignored`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn compares() {
    for name in ["vs_fn_after_seq", "vs_fn_mixed"] {
        mali_ref::assert_matches(&format!("deqp_loops3_{name}"));
    }
}

#[test]
fn matched_compile() {
    for name in MATCHED.iter().chain(CAPPED) {
        refusal(name).unwrap_or_else(|e| panic!("{name} is MATCHED but is refused: {e}"));
    }
}

/// The contract of every `deqp_loops3_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_loops3_", MATCHED, CAPPED);
}
