// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vs_reduce_*` (plan #494 item
//! fix-vs-reduce, cause U3): a vertex `any` / `all` of a vector compare
//! that constants decide. `vs_reduce` (src/shaderc/online/mali/nir/reduce.rs)
//! folds `ivecN == ivecN` / `!=` (`ball_iequalN`, `bany_inequalN`) of
//! constant lanes as it folded the float compares, and a reduction one
//! constant lane decides (a false lane under `all`, a true one under
//! `any`) whatever its other lanes are, as Mesa's `lower_reduction`,
//! constant folding and `iand(a, 0)` / `ior(a, ~0)` leave it: a constant,
//! no instruction. Before, each of these programs was refused as
//! Arithmetic at `vs_reduce`'s last arm.
//!
//! Each reference is one dEQP-GLES2 program verbatim (its `.license` names
//! the case), drawn with `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! - `cmpops_vs18`: `ball_iequal2` of constant lanes;
//! - `cond_vs65`: `bany_inequal4` of constant lanes;
//! - `cond_vs86`: `ball_iequal3` of constant lanes;
//! - `cond_vs76`: `ball_fequal2`, a constant lane that is false beside a
//!   computed one;
//! - `cond_comb18`: `ball_fequal4`, three constant lanes, one false;
//! - `cond_comb98`: `bany_fnequal4`, two constant lanes, one true.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_reduce
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn cmpops_vs18() {
    mali_ref::assert_matches("deqp_vs_reduce_cmpops_vs18");
}

#[test]
fn cond_vs65() {
    mali_ref::assert_matches("deqp_vs_reduce_cond_vs65");
}

#[test]
fn cond_vs86() {
    mali_ref::assert_matches("deqp_vs_reduce_cond_vs86");
}

#[test]
fn cond_vs76() {
    mali_ref::assert_matches("deqp_vs_reduce_cond_vs76");
}

#[test]
fn cond_comb18() {
    mali_ref::assert_matches("deqp_vs_reduce_cond_comb18");
}

#[test]
fn cond_comb98() {
    mali_ref::assert_matches("deqp_vs_reduce_cond_comb98");
}
