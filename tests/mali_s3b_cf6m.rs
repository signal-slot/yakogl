// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of four lowp/mediump fragment matrix cases of the
//! OK3572-C S3b rows (plan #494, tipmeasure-s3b's C-S3B-CF6M) against Mesa
//! 26.2.1: `matrix.add.const_lowp_mat4_float_fragment`,
//! `matrix.mul.const_mediump_mat3_vec3_fragment`,
//! `matrix.mul.dynamic_mediump_mat3_mat3_fragment` and
//! `matrix.mul.dynamic_lowp_vec4_mat4_fragment`. Each pair is the one
//! dEQP-GLES2 (VK-GL-CTS 93bca01) writes, from the host program dump
//! (`tools/cts/deqp-es2-programs.sh`); each reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! Each refused at `vectorise`'s last `ColourForm` arm. All four are
//! byte-equal through nir_fs/cf6m_pairs.rs: `v * m` of a matrix varying, a
//! dot product a lane (`MKVEC.v2i16` of the lanes); the column sums of
//! `mat3 * mat3` as Mesa's late "DPH" reassociation, one chain of nine
//! `FMA.v2f16` for x and y and one on `.h00` for z; the lone z of a
//! constant `mat3 * vec3`, the varying's lane once the constant column's
//! 0.0 and 1.0 fold; and `in0 + v` of a constant `mat4`, whose x terms
//! the walk CSEs into one lane and folds (`fadd(c, c)` is `fmul(c, 2.0)`)
//! where Mesa's column pairs keep them three values: `FADD.v2f16 r1, u2.w0,
//! r0.h00` and `FADD.v2f16 r2, 0x3C000000.h11, r0.h00`, the first sum a
//! lane each and `MKVEC.v2i16 r3, r4^.h0, r3^.h0`, then `FADD.v2f16 r1,
//! r3^, r1^`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_cf6m
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn add_const_mat4_float_lp() {
    mali_ref::assert_matches("deqp_s3b_cf6m_add_const_mat4_float_lp");
}

#[test]
fn mul_const_mat3_vec3_mp() {
    mali_ref::assert_matches("deqp_s3b_cf6m_mul_const_mat3_vec3_mp");
}

#[test]
fn mul_mat3_mat3_dyn_mp() {
    mali_ref::assert_matches("deqp_s3b_cf6m_mul_mat3_mat3_dyn_mp");
}

#[test]
fn vec4_mat4_dyn_lp() {
    mali_ref::assert_matches("deqp_s3b_cf6m_vec4_mat4_dyn_lp");
}
