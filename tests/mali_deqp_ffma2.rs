// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_ffma2_*` (plan #494, item
//! fix-fs-ffma2): the fragment fp32 sums of a constant matrix plus or minus
//! a highp float, which Mesa's scalar rules fold and reassociate
//! (`fadd(a, fadd(a, b))` is `ffma(a, 2.0, b)`, nir_opt_algebraic.py:275,
//! then :246; nir_fs/fold.rs `Fs::scalar_sums`). The pair is verbatim
//! dEQP-GLES2; the reference was drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim). `tests/mali_ref` does
//! the compare. The add and the mat3 forms are `deqp_cfold4_mat_add_const_mat4`,
//! `deqp_fclane_mat4_swz_sum`, `deqp_arith_matrix_storeout_fs_highp` and
//! `deqp_cfold3_mat_sub_const_mat3`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_ffma2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// A constant mat4 minus a highp float, four swizzled columns summed
/// (`matrix.sub.const_highp_mat4_float_fragment`): `FMA.f32 r0, r0^.neg,
/// 0x40000000, r0^.neg` of `-v` and `FMA.f32 r1, r1^, 0x44000000.h1,
/// 0x0.neg` of `1.0 - v`.
#[test]
fn sub_const_highp_mat4_float() {
    mali_ref::assert_matches("deqp_ffma2_sub_const_highp_mat4_float");
}
