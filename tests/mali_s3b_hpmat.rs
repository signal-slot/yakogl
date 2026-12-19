// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of four highp fragment matrix products of the OK3572-C
//! S3b rows (plan #494, tipmeasure-s3b's D-S3B-HPMAT) against Mesa
//! 26.2.1: `matrix.mul.dynamic_highp_mat3_mat3_fragment`,
//! `matrix.mul.uniform_highp_mat3_mat3_fragment`,
//! `matrix.mul_assign.dynamic_highp_mat3_fragment` and
//! `matrix.mul.const_highp_mat2_vec2_fragment`. Each pair is the one
//! dEQP-GLES2 (VK-GL-CTS 93bca01) writes, from the host program dump
//! (`tools/cts/deqp-es2-programs.sh`); each reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! The mat3 products' column sums `res[0] + res[1] + res[2]` are one chain
//! of nine `FMA.f32` a lane (nir_opt_algebraic.py:3998-4005, the late
//! "DPH" reassociation, mali/nir/fuse.rs `dot_addend`); the const mat2's -1.0 lane is
//! the `ffma`'s negated addend (`fmul(a, -1.0)` is `fneg(a)`,
//! nir_opt_algebraic.py:296).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_hpmat
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn mul_dyn_mat3_mat3() {
    mali_ref::assert_matches("deqp_s3b_hpmat_mul_dyn_mat3_mat3");
}

#[test]
fn mul_uni_mat3_mat3() {
    mali_ref::assert_matches("deqp_s3b_hpmat_mul_uni_mat3_mat3");
}

#[test]
fn mulassign_dyn_mat3() {
    mali_ref::assert_matches("deqp_s3b_hpmat_mulassign_dyn_mat3");
}

#[test]
fn mul_const_mat2_vec2() {
    mali_ref::assert_matches("deqp_s3b_hpmat_mul_const_mat2_vec2");
}
