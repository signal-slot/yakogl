// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali vertex walk orders a matrix product's terms as Mesa 26.2.1 does
//! once a constant-zero scale drops one out (plan #336 item vs-invzero-fix2,
//! cause found by vs-invzero-cause), against Mesa 26.2.1 drm-shim
//! references.
//!
//! GLSL IR's lower_mat_op_to_vec.cpp:165-178 builds `M * v` as the sum
//! `((c0 * v.x + c1 * v.y) + c2 * v.z) + c3 * v.w`. A term whose scale is a
//! constant 0.0 goes (`fmul(a, 0.0)`, nir_opt_algebraic.py:277-278, then
//! `fadd(a, 0.0)`, :236), and the late fusion (:3818, `fadd(fmul(a, b), c)`
//! is `ffma(a, b, c)`, the first `fmul` source taken) makes the second
//! surviving term the head `fmul` and the first one the `ffma` over it: the
//! surviving columns `[s0, s1, s2, ..]` are `fmul(s1)`, `ffma(s0)`,
//! `ffma(s2)`, ... With no zero that is the front end's `fmul(c1)`,
//! `ffma(c0)`, `ffma(c2)`, `ffma(c3)` (`mat_times_column`). The walk folded
//! the zero term in place and kept the first surviving column as the head;
//! it now swaps the first two survivors when the lower column came first.
//! Invariance is not involved: a matrix product's terms are inexact
//! temporaries (tests/mali_deqp_foldvs_exact.rs), and the non-invariant
//! `deqp_foldvs_invzero_plain` differed the same way.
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
