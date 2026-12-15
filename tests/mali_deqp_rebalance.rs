// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_rebalance_*` (plan #494, item
//! sf-rebalance-many: design-smallfam contract C-c1, `MaliError::Rebalance`
//! on a value of several uses). Such a value is a variable or a call's
//! argument in GLSL; glsl.rs `Tree::reduction` and `Tree::rebalance`:
//!
//! - as a leaf of a reduction it is a dereference of an inlined
//!   parameter, whose storage lower_precision leaves at 32 bits: a Medium
//!   tree reads it through `f2fmp`, which ends the reduction, so
//!   `sum(vec4 v)`'s `v.x + v.y + v.z + v.w` stays the left chain;
//! - as a tree's root it is a call's argument, an rvalue
//!   `do_rebalance_tree` handles before the inlining
//!   (opt_rebalance_tree.cpp:299-327): `sq(ua * ub * uc * ud)` becomes
//!   `(ua * ub) * (uc * ud)` at either precision.
//!
//! The references:
//!
//! - `arg_mediump_fs`, `arg_highp_fs`: `sq(ua * ub * uc * ud)` of four
//!   float uniforms in a mediump and a highp fragment shader (our text);
//! - `multi_arg_float_vertex`:
//!   `dEQP-GLES2.functional.shaders.functions.misc.multi_arg_float_vertex`,
//!   verbatim (VK-GL-CTS 93bca018). It compiles and differs: Mesa computes
//!   the mediump vertex sums at 16 bits (`V2F32_TO_V2F16`, `FADD.v2f16`),
//!   this back end at 32 bits, as it does `in0.x + in0.y + in0.z + in0.w`
//!   alone; not a rebalance difference.
//!
//! The references are `tools/mali/deqp_ref.sh --instrument shim`.
//! `contract` checks every `deqp_rebalance_*` reference on disk
//! (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_rebalance
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal.
const MATCHED: &[&str] = &["arg_mediump_fs", "arg_highp_fs"];

/// The references that compile and differ.
const DIFFERS: &[&str] = &["multi_arg_float_vertex"];

#[test]
fn arg_mediump_fs() {
    mali_ref::assert_matches("deqp_rebalance_arg_mediump_fs");
}

#[test]
fn arg_highp_fs() {
    mali_ref::assert_matches("deqp_rebalance_arg_highp_fs");
}

#[test]
#[ignore = "compiles; the mediump vertex sums are 32-bit here, 16-bit in Mesa; checked by contract"]
fn multi_arg_float_vertex() {
    mali_ref::assert_matches("deqp_rebalance_multi_arg_float_vertex");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_rebalance_", MATCHED, DIFFERS);
}
