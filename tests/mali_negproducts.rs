// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_negproducts_*` (plan #494, item
//! fix-negproducts: cause U10, the dEQP-GLES2 `shaders.random.*` cases the
//! OK3572-C forecast found refused with `MaliError::ArithConstant` by
//! glsl.rs `Tree::neg_products`). A negated literal times a product,
//! `fmul(fmul(a, b), fneg(#c))` in either order, is Mesa's
//! `fneg(fmul(fmul(a, c), b))` (nir_opt_algebraic.py:2387, then :2394), or,
//! when the inner product holds a constant (`log(x)` is `log2(x) * ln 2`),
//! `fneg(fmul(c * k, b))` (:2406); glsl.rs `Tree::neg_chain`.
//!
//! - `chain_fs`, `chain_first_fs`: `(e * j) * -2.0` and `-2.0 * (e * j)`
//!   in a mediump fragment shader (one program, word for word);
//! - `chain_vs`: `a_e * a_j * -2.0` scaling a vertex position;
//! - `chain_vec2_highp_fs`: negmul_three's `a2 * u * -3.0` in a highp
//!   fragment shader; `chain_vec2_first_fs`: `-3.0 * (a2 * u)`, mediump;
//! - `chain_vec3_vs`: a vec3 varying `a_a * u * -1.5`;
//! - `log_fs`, `log_first_fs`, `log_vs`, `log_vec2_vs`: `log(x) * -2.0`,
//!   `-2.0 * log(x)`, `-0.5 * log(vec2)`, the two constants folded;
//! - `negzero_fs`, `negzero_if_fs`: `log(e * j) * -0.0 + 0.001`, the shape
//!   of `shaders.random.all_features.fragment.20`, as a colour and as an
//!   `if` condition;
//! - `basic_expression_combined_75`:
//!   `shaders.random.basic_expression.combined.75`, verbatim (VK-GL-CTS
//!   93bca018).
//!
//! The references are `tools/mali/deqp_ref.sh --instrument shim`.
//! `contract` checks every `deqp_negproducts_*` reference on disk
//! (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_negproducts
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn chain_fs() {
    mali_ref::assert_matches("deqp_negproducts_chain_fs");
}

#[test]
fn chain_first_fs() {
    mali_ref::assert_matches("deqp_negproducts_chain_first_fs");
}

#[test]
fn chain_vs() {
    mali_ref::assert_matches("deqp_negproducts_chain_vs");
}

#[test]
fn chain_vec2_highp_fs() {
    mali_ref::assert_matches("deqp_negproducts_chain_vec2_highp_fs");
}

#[test]
fn chain_vec2_first_fs() {
    mali_ref::assert_matches("deqp_negproducts_chain_vec2_first_fs");
}

#[test]
fn chain_vec3_vs() {
    mali_ref::assert_matches("deqp_negproducts_chain_vec3_vs");
}

#[test]
fn log_fs() {
    mali_ref::assert_matches("deqp_negproducts_log_fs");
}

#[test]
fn log_first_fs() {
    mali_ref::assert_matches("deqp_negproducts_log_first_fs");
}

#[test]
fn log_vs() {
    mali_ref::assert_matches("deqp_negproducts_log_vs");
}

#[test]
fn log_vec2_vs() {
    mali_ref::assert_matches("deqp_negproducts_log_vec2_vs");
}

#[test]
fn negzero_fs() {
    mali_ref::assert_matches("deqp_negproducts_negzero_fs");
}

#[test]
fn negzero_if_fs() {
    mali_ref::assert_matches("deqp_negproducts_negzero_if_fs");
}

#[test]
fn basic_expression_combined_75() {
    mali_ref::assert_matches("deqp_negproducts_basic_expression_combined_75");
}

/// The references that compile byte-equal (their tests run).
const MATCHED: &[&str] = &[
    "basic_expression_combined_75",
    "chain_first_fs",
    "chain_fs",
    "chain_vec2_first_fs",
    "chain_vec2_highp_fs",
    "chain_vec3_vs",
    "chain_vs",
    "log_first_fs",
    "log_fs",
    "log_vec2_vs",
    "log_vs",
    "negzero_fs",
    "negzero_if_fs",
];

/// The contract of every `deqp_negproducts_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_negproducts_", MATCHED, &[]);
}
