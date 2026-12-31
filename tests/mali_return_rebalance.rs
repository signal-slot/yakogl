// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_return_rebal_*` (plan #494, item
//! fix-return-rebalance): a function's `return` expression is a tree
//! GLSL's `do_rebalance_tree` handles (src/shaderc/online/mali/glsl.rs).
//! Mesa runs its GLSL passes on the function before NIR inlines it, so the
//! returned value is an `ir_return`'s rvalue, which the rebalance visitor
//! handles; the front end inlines the call and the IR stores the value as
//! the whole right-hand side of the caller's assignment, which the visitor
//! leaves alone. The front end records each return's value
//! (ir.rs `Module::returns`) and glsl.rs rebalances it.
//!
//! Each pair is our text: a highp vertex shader storing the call's result
//! to a float varying beside a plain mediump fragment shader.
//!
//! - `sum`: `out0 = sum(in0)`, `sum` the dEQP `v.x + v.y + v.z + v.w`:
//!   Mesa balances it, `(v.x + v.y) + (v.z + v.w)`.
//! - `sumexpr`: `out0 = sum(in0 + in0.wzyx)`, the parameter's reads a
//!   variable leaf each (the argument has several uses).
//! - `prod`: `out0 = prod(in0)`, the product `v.x * v.y * v.z * v.w`.
//!
//! The references are `tools/mali/deqp_ref.sh --instrument shim` draws, the
//! `.nir.sha` `tools/mali/nir_refs.sh`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_return_rebalance
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) the three are byte-equal as well: there the return's
//! value is a store to the expanded call's `return_tmp`
//! (snir/from_ir/user_calls.rs), which GLSL's passes (glsl.rs
//! `passes_nir`) take as the `ir_return` rvalue it is in GLSL.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn return_rebal_sum() {
    mali_ref::assert_matches("deqp_return_rebal_sum");
}

#[test]
fn return_rebal_sumexpr() {
    mali_ref::assert_matches("deqp_return_rebal_sumexpr");
}

#[test]
fn return_rebal_prod() {
    mali_ref::assert_matches("deqp_return_rebal_prod");
}
