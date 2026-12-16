// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment lane's product by +0.0 is kept where Mesa keeps it (plan
//! #494, item fix-zero-kept). The fragment walk's constant-product rule
//! (`fmul(#a, fmul(b, #c))`, nir_fs `const_product`) folded a lane whose
//! two constants multiply to ±0.0 to that constant. In the pair walk, Mesa's
//! program keeps a product that folds to +0.0 as the pair's product,
//! `U16_TO_U32` of the `vec2` of the lane and 0.0, then one `FMA.v2f16`.
//! The walk now keeps it as `fmul(x, 0.0)` and its reads
//! (`Fs::zero_kept`). The gate admits the operand forms of that product
//! only where such a product is in the colour (selection.rs
//! `zero_kept_products`). A product that folds to -0.0 is kept the same way
//! since plan #435's linkoff-lower (tests/mali_deqp_rest2_linkoff.rs);
//! deqp_ba65_regress_bxc49's is of constants the link folded, no product.
//!
//! The references are the existing Mesa 26.2.1 ones (G610 drm-shim,
//! `tools/mali/deqp_ref.sh --uniform-values`); `tests/mali_ref` does the
//! compare:
//!
//! * `deqp_ba65_regress_scf96`, random.scalar_conversion.fragment.96:
//!   `(b * 0.5) * 0.0` beside `-0.25 * b`;
//! * `deqp_defects_lanecycle_fs`, the same fragment shader in the
//!   `lanecycle` defect's pair;
//! * `deqp_defects_lanecycle_reduced`, `vec4(2.0) * b * vec4(0.0, 0.0, b,
//!   0.0)`: lane w's `(2.0 * b) * 0.0` beside lane z's `(2.0 * b) * b`,
//!   with `2.0 * b` drawn as `FADD.v2f16 r1, r0.h00, r0.h00`.
//!
//! random.all_features.fragment.49 is not here. Its text in the host
//! program corpus is refused before the zero form, at the global
//! initialiser's constant `sqrt(vec4(true, true, 4, b)).b` (Arithmetic)
//! and then as FsUniform, so it has no reference yet.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_zero_kept
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// random.scalar_conversion.fragment.96 is Mesa's program to the byte.
#[test]
fn scf96_matches_mesa() {
    mali_ref::assert_matches("deqp_ba65_regress_scf96");
}

/// The `lanecycle` defect's dEQP pair is Mesa's program to the byte.
#[test]
fn lanecycle_fs_matches_mesa() {
    mali_ref::assert_matches("deqp_defects_lanecycle_fs");
}

/// The reduced `lanecycle` shader is Mesa's program to the byte.
#[test]
fn lanecycle_reduced_matches_mesa() {
    mali_ref::assert_matches("deqp_defects_lanecycle_reduced");
}

/// random.basic_expression.combined.49's `(2.375 * e) * -0.0` is Mesa's
/// program: the link folds `e`, so the lane is a constant, no kept product.
#[test]
fn negative_zero_product_still_folds() {
    mali_ref::assert_matches("deqp_ba65_regress_bxc49");
}
