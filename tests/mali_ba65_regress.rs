// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Three dEQP-GLES2 programs that compiled before ba65d86b3 ("a product by
//! ±0.0 keeps its lane where Mesa keeps it") and were refused after it
//! (plan #494, item fix-ba65-regress). The pairs are the dEQP shaders
//! verbatim (the host program corpus of `tools/cts/deqp-es2-programs.sh`),
//! the references `tools/mali/testdata/deqp_ba65_regress_*` drawn with
//! `tools/mali/deqp_ref.sh` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`); `tests/mali_ref` does the compare.
//!
//! The fragment walk's constant-product rule (`fmul(#a, fmul(b, #c))`)
//! folds a lane whose two constants multiply to ±0.0 to that constant
//! again, and keeps the varyings `b` reads in the layout as Mesa's link
//! does (`Fs::zero_kept`): ba65d86b3 left the lane's product in place,
//! a form the walk did not lower then, so the shaders were refused. Since
//! fix-zero-kept a pair's product that folds to +0.0 is kept again, with
//! the gate admitting its operand forms, and since plan #435's
//! linkoff-lower so is one that folds to -0.0
//! (tests/mali_deqp_d/mali_deqp_rest2_linkoff.rs).
//!
//! * `bxc49`, random.basic_expression.combined.49: the fragment shader of
//!   basic_expression.fragment.49 (link_varyread_bx49), which its own
//!   compile refused as ColourForm; the link folds the vertex shader's
//!   constant `d`, `e` and `g`, and the program is Mesa's to the byte.
//! * `scc96`, random.scalar_conversion.combined.96: refused as
//!   FsOperandForm; compiles. It differs from Mesa in the colour's y lane,
//!   0.0 where Mesa folds `-1.3125 * 0.0` to -0.0 (no product by a varying,
//!   not this rule).
//! * `scf96`, random.scalar_conversion.fragment.96: refused as
//!   FsOperandForm; compiles. Mesa keeps `(b * 0.5) * 0.0` beside the
//!   computed `-0.25 * b` in one `FMA.v2f16`, and so does the walk since
//!   plan #494's fix-zero-kept (a pair's product that folds to +0.0 is
//!   kept): the program is Mesa's to the byte
//!   (tests/mali_deqp_e/mali_deqp_zero_kept.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_ba65_regress
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Byte-equal to Mesa's program.
const LOWERED: &[&str] = &["bxc49", "scf96"];

/// Compiling, not byte-equal (see the module text).
const DIFFERS: &[&str] = &["scc96"];

/// Every `deqp_ba65_regress_*` pair compiles: [`LOWERED`] byte-equal to
/// its reference, [`DIFFERS`] compiling.
#[test]
fn the_three_programs_compile_again() {
    mali_ref::assert_contract("deqp_ba65_regress_", LOWERED, DIFFERS);
}

/// basic_expression.combined.49 is Mesa's program to the byte.
#[test]
fn bxc49_matches_mesa() {
    mali_ref::assert_matches("deqp_ba65_regress_bxc49");
}
