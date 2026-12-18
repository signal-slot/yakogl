// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A matrix product whose vector has a zero component sums its other terms
//! in Mesa 26.2.1's order (plan #336 item vs-invzero-fix, found by
//! fold-vs-exact), against Mesa 26.2.1 drm-shim references.
//!
//! lower_mat_op_to_vec sums `c0 * x + c1 * y + c2 * z + c3 * w` from column
//! 0. The terms are inexact even under `invariant gl_Position;` (they are
//! `ir_var_temporary` columns), so `nir_opt_algebraic` folds a zero term
//! away (`fmul(a, 0.0)`, then `fadd(a, 0.0)`) before the late fusion makes
//! the first of the two products left the `ffma` and the second its
//! addend. The front end builds the terms already fused, the head `fmul`
//! column 1's; the vertex walk's `vs_mat_refold` (mali/nir/shapes.rs)
//! reorders them where a zero term moved the head:
//!
//! - `foldvs_invzero`: `u_mat * vec4(p.x, 0.0, p.zw)`, the head column 2's
//!   (`FMA.f32 r1, u5.w0, r2, 0x0.neg`), not `ffma(c0, x, 0.0)`.
//! - `foldvs_invzero_c0`: `u_mat * vec4(0.0, p.yzw)`, the head column 2's,
//!   column 1 fused into it.
//! - `foldvs_invzero_two`: `u_mat * vec4(p.x, 0.0, 0.0, p.w)`, the head
//!   column 3's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_foldvs_invzero
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn zero_column_one_moves_the_head() {
    mali_ref::assert_matches("foldvs_invzero");
}

#[test]
fn zero_column_zero_moves_the_head() {
    mali_ref::assert_matches("foldvs_invzero_c0");
}

#[test]
fn two_zero_columns_move_the_head() {
    mali_ref::assert_matches("foldvs_invzero_two");
}
