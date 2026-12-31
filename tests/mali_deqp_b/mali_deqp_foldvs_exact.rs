// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali vertex walk's inexact rewrites stay out of an invariant
//! output's exact arithmetic, as Mesa 26.2.1's do (plan #336 item
//! fold-vs-exact, fold-audit-vs finding V7), against Mesa 26.2.1 drm-shim
//! references.
//!
//! glsl_to_nir builds an assignment to an invariant or precise variable
//! with `nir_fp_exact | nir_fp_preserve_nan | nir_fp_preserve_inf`
//! (glsl_to_nir.cpp:1899-1902), and GLSL IR's `do_algebraic` skips such an
//! assignment. NIR's rules marked `~`, `contract` or `nnan` then do not
//! match (nir_algebraic.py `fp_math_ctrl_exclude`); an `nsz`-only rule
//! still does. The walk's `exact_build` (set per IR value from
//! `invariant_values`) now guards each such rewrite:
//!
//! - `deqp_foldvs_exact_cancel`: `-a + (a + b)` is not `b` (`~fadd`,
//!   nir_opt_algebraic.py:271-272).
//! - `deqp_foldvs_exact_mulzero`, `_mulzero_s`: `a * 0.0` is kept
//!   (`fmul(nsz,nnan)`, :277-278), as a whole vector and as the
//!   back end's late fold of one lane.
//! - `deqp_foldvs_exact_addup`: `(a + b) + 0.3` is not reassociated
//!   (`~fadd`, :2399-2400).
//! - `deqp_foldvs_exact_mulup`: `(a * b) * 0.3` is not reassociated
//!   (`~fmul`, :2393).
//! - `deqp_foldvs_exact_sqrtexp2`, `_sqrtexp`: `sqrt(exp2(x))` is not
//!   `exp2(0.5 * x)` (`fsqrt(contract)`, :1889).
//! - `deqp_foldvs_exact_pow2`: `pow(x, 2.0)` is not `x * x`
//!   (`fexp2(contract)`, :1876). Mesa keeps the `FEXP` with the exponent
//!   as an `FMA_RSCALE` factor, which the old walks (`mali-old-walks`) do
//!   not make: there it stays refused by name, as it was before the guard.
//!   The shader NIR path (`cfg(mali_snir)`, the default Mali build) gives
//!   Mesa's words.
//!
//! A matrix product's terms are inexact even in an invariant tree: Mesa
//! splits the product into `ir_var_temporary` columns after the last
//! `propagate_invariance` (lower_mat_op_to_vec.cpp, glsl_parser_extras.cpp:
//! 2291-2318). `deqp_foldvs_exact_fmazero` (`u_mat * vec4(p.xyz, 0.0)`:
//! the zero term folds away, `ffma(0.0, a, b)`, :305-306) and
//! `deqp_foldvs_exact_mulzero_matsum` (that product plus a source's own
//! `a_in0 * 0.0`, which is kept) pin it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_foldvs_exact::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
fn cancelled_sum_is_kept() {
    mali_ref::assert_matches("deqp_foldvs_exact_cancel");
}

#[test]
fn zero_product_is_kept() {
    mali_ref::assert_matches("deqp_foldvs_exact_mulzero");
}

#[test]
fn zero_lane_product_is_kept() {
    mali_ref::assert_matches("deqp_foldvs_exact_mulzero_s");
}

#[test]
fn constant_sum_is_not_reassociated() {
    mali_ref::assert_matches("deqp_foldvs_exact_addup");
}

#[test]
fn constant_product_is_not_reassociated() {
    mali_ref::assert_matches("deqp_foldvs_exact_mulup");
}

#[test]
fn sqrt_of_exp2_is_kept() {
    mali_ref::assert_matches("deqp_foldvs_exact_sqrtexp2");
}

#[test]
fn sqrt_of_exp_is_kept() {
    mali_ref::assert_matches("deqp_foldvs_exact_sqrtexp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by pow_two_stays_refused")]
fn pow_two_matches_on_the_path() {
    mali_ref::assert_matches("deqp_foldvs_exact_pow2");
}

#[cfg(not(mali_snir))]
#[test]
fn pow_two_stays_refused() {
    mali_ref::assert_gap_or_compiles_ref("deqp_foldvs_exact_pow2", "a shape Mesa's algebraic rules rewrite");
}

#[test]
fn matrix_zero_term_folds() {
    mali_ref::assert_matches("deqp_foldvs_exact_fmazero");
}

#[test]
fn matrix_zero_term_beside_kept_zero_product() {
    mali_ref::assert_matches("deqp_foldvs_exact_mulzero_matsum");
}
