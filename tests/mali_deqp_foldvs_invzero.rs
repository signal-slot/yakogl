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
//! Item vs-invzero-fix2 (cause found by vs-invzero-cause) added more shapes,
//! drawn with tools/mali/deqp_ref.sh; `vs_mat_refold` gives Mesa's words for
//! each. The first three are the same sources as the shapes above. A zero
//! z keeps the order of no zero, and invariance is not involved (the
//! non-invariant product differed the same way before the fix):
//!
//! - `deqp_foldvs_invzero_min`: `u_mat * vec4(a_position.x, 0.0,
//!   a_position.zw)`, head column 2, then 0 and 3.
//! - `deqp_foldvs_invzero_plain`: the same product, not invariant.
//! - `deqp_foldvs_invzero_zerox`: `vec4(0.0, a_position.yzw)`, head 2, then
//!   1 and 3.
//! - `deqp_foldvs_invzero_zeroz`: `vec4(a_position.xy, 0.0, a_position.w)`,
//!   the order of no zero (1, 0, 3).
//! - `deqp_foldvs_invzero_twozero`: `vec4(a_position.x, 0.0, 0.0,
//!   a_position.w)`, head 3, then 0.
//! - `deqp_foldvs_invzero_wone`: `vec4(a_position.x, 0.0, a_position.z,
//!   1.0)`, the `w` of 1.0's column moved into the first term (`ffma(c0, x,
//!   c3)`, then column 2).
//! - `deqp_foldvs_invzero_mat3`: a mat3's `vec3(a_position.x, 0.0,
//!   a_position.z)`, head 2, then 0.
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

#[test]
fn zero_y_term_second_column_heads() {
    mali_ref::assert_matches("deqp_foldvs_invzero_min");
}

#[test]
fn zero_y_term_not_invariant() {
    mali_ref::assert_matches("deqp_foldvs_invzero_plain");
}

#[test]
fn zero_x_term_second_column_heads() {
    mali_ref::assert_matches("deqp_foldvs_invzero_zerox");
}

#[test]
fn zero_z_term_keeps_order() {
    mali_ref::assert_matches("deqp_foldvs_invzero_zeroz");
}

#[test]
fn two_zero_terms_last_column_heads() {
    mali_ref::assert_matches("deqp_foldvs_invzero_twozero");
}

#[test]
fn zero_y_term_with_w_one() {
    mali_ref::assert_matches("deqp_foldvs_invzero_wone");
}

#[test]
fn zero_y_term_of_mat3() {
    mali_ref::assert_matches("deqp_foldvs_invzero_mat3");
}
