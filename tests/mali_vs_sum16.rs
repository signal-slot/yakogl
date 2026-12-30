// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `tools/mali/testdata/deqp_vs_sum16_lanes` (plan #494, item
//! fix-vs-sum16): a mediump vertex sum of a mediump attribute's lanes.
//!
//! - `lanes` (our text): `out0 = in0.x + in0.y + in0.z + in0.w` in a
//!   vertex shader of `precision mediump float`, `in0` a mediump
//!   attribute. lower_precision narrows the attribute where the sum reads
//!   it (`V2F32_TO_V2F16` of `xy`, then of `zw`) and the sum is fp16, one
//!   lane at a time; the varying store widens it (`F16_TO_F32`).
//!
//! The reference is a `tools/mali/deqp_ref.sh --instrument shim` draw.
//! Its dEQP twin through a function, `deqp_arith_other_x_vs_mediump`
//! (`shaders.functions.misc.multi_arg_float_vertex`), is pinned in
//! `tests/mali_deqp_nir/mali_deqp_rebalance.rs`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_sum16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn vs_sum16_lanes() {
    mali_ref::assert_matches("deqp_vs_sum16_lanes");
}
