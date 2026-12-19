// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for a
//! fragment float `!=` of a computed fp16 lane against a constant or a
//! mediump uniform (plan #494 item nc-fne-computed, S3d NC-FNE-COMPUTED
//! sub-shape b; `src/shaderc/online/mali/nir_fs/fne_mixed.rs`). The walk's
//! `Fne` arm refused it as Arithmetic. Mesa keeps the `fneu`
//! (nir_opt_algebraic) and `bi_emit_alu` emits it at 16 bits, the other
//! operand's half read from the FAU: `FCMP_OR.v2f16.ne`.
//!
//! The references `tools/mali/testdata/deqp_fne_comp_*` are drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` from hand-written pairs of
//! the shape (none of the 15 dEQP cases tipmeasure-s3d named reaches the
//! shape at main's tip, see the item's report):
//!
//! - `const`: `a + b != 0.75`: `FADD.v2f16`, then `FCMP_OR.v2f16.ne.f1
//!   r0, r0^.h00, u2.w0, 0x0` (the constant's fp16 bits in the FAU).
//! - `uniform`: `a * b != c`: `FCMP_OR.v2f16.ne.f1 r0, r0^.h00, u2.w0.h00`.
//! - `const_first`: `-1.5 != a - b`, `uniform_first`: `c != a * 2.0`: the
//!   constant or the uniform first, kept first (`u2.w0, r0^.h00`).
//! - `swapped`: both of them in one colour. Each compare is Mesa's, but
//!   Mesa emits both operands (`FADD.v2f16` of `a - b`, then of `a + a`)
//!   before the two compares, where the walk emits the first compare
//!   before the second operand: an order of the vectorised `fneu`, not
//!   fne_mixed.rs's. Held as DIFFERS by the contract.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fne_computed
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the lowering made byte-equal, without the
/// `deqp_fne_comp_` prefix.
const LOWERED: &[&str] = &["const", "uniform", "const_first", "uniform_first"];

/// Compiled, not yet byte-equal (instruction order, see the header).
const DIFFERS: &[&str] = &["swapped"];

#[test]
fn computed_against_constant() {
    mali_ref::assert_matches("deqp_fne_comp_const");
}

#[test]
fn computed_against_uniform() {
    mali_ref::assert_matches("deqp_fne_comp_uniform");
}

#[test]
fn constant_first() {
    mali_ref::assert_matches("deqp_fne_comp_const_first");
}

#[test]
fn uniform_first() {
    mali_ref::assert_matches("deqp_fne_comp_uniform_first");
}

#[test]
#[ignore = "compiled, the two compares in another order than Mesa's; checked by contract"]
fn swapped() {
    mali_ref::assert_matches("deqp_fne_comp_swapped");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fne_comp_", LOWERED, DIFFERS);
}
