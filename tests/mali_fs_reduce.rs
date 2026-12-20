// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for a
//! fragment vector `!=` whose reduction a constant lane decides (plan #494
//! item fix-fs-reduce; `src/shaderc/online/mali/nir_fs/fs_reduce.rs`). A
//! `!=` lane of two constants was refused by the walk's `Fne` arm; Mesa
//! scalarises the `bany_fnequalN` (`nir_lower_alu_width`), folds that
//! lane and with it the `ior` chain, so the `if` on it is constant.
//!
//! The references `tools/mali/testdata/deqp_fs_reduce_*` are drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! - `cond_fragment_64`, `cond_combined_64`: random.conditionals.
//!   {fragment,combined}.64, `if (vec4(a, -4, n, o) != vec4(0, -6, -7.75,
//!   c) - vec4(-0.5, -3, f, q))`: lane y is `-4.0 != -3.0`, the `if` taken.
//! - `cond_fragment_35`, `cond_combined_35`: random.conditionals.
//!   {fragment,combined}.35, a `const bool` of a vec3 `!=` of constants
//!   beside an `if` on an ivec4 `!=`.
//! - `bs_0`: fragment_ops.interaction.basic_shader.0, `const bool a =
//!   float(0.0) != float(0.0)`.
//! - `bs_36`: byte-equal too.
//! - `cond_fragment_81`, `cond_fragment_86`: their constant lanes fold
//!   too; the `if` behind them (a run-time vector `!=` mask joining fp16
//!   lanes) is the walk's (`nir_fs/walk_if.rs`), refused as a gap and
//!   checked by the contract.
//! - `uu2_ne`, `uu3_ne`, `uu4_ne`: written by hand, `if (u != w)` of two
//!   mediump uniform vecN. Mesa compares the halves at fp16
//!   (`FCMP_OR.v2f16.ne.m1`, the second pair chained into the first's
//!   result), ORs the two halves of the mask (`IADD.v2u16 r1, r0.h11,
//!   0x0`, `LSHIFT_OR.v2i16`) and selects with `MUX.v2i16`. Still refused
//!   (the `Fne` arm takes no lane of two uniform halves, and the `if`'s
//!   join behind it is the walk's), a gap checked by the contract.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_reduce
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the lowering made byte-equal, without the
/// `deqp_fs_reduce_` prefix.
const LOWERED: &[&str] =
    &["cond_fragment_64", "cond_combined_64", "cond_fragment_35", "cond_combined_35", "bs_0", "bs_36"];

#[test]
fn cond_fragment_64() {
    mali_ref::assert_matches("deqp_fs_reduce_cond_fragment_64");
}

#[test]
fn cond_combined_64() {
    mali_ref::assert_matches("deqp_fs_reduce_cond_combined_64");
}

#[test]
fn cond_fragment_35() {
    mali_ref::assert_matches("deqp_fs_reduce_cond_fragment_35");
}

#[test]
fn cond_combined_35() {
    mali_ref::assert_matches("deqp_fs_reduce_cond_combined_35");
}

#[test]
fn bs_0() {
    mali_ref::assert_matches("deqp_fs_reduce_bs_0");
}

#[test]
fn bs_36() {
    mali_ref::assert_matches("deqp_fs_reduce_bs_36");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fs_reduce_", LOWERED, &[]);
}
