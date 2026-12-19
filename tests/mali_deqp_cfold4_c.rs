//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold4_*` of group C (plan #435,
//! items cfold4-refs and cfold4-lower-c): the CONST_FOLD function,
//! invariance, matrix-sum and `radians` shapes. The pairs are verbatim from
//! the `.qpa` (`tools/mali/testdata/deqp_shapes/cfold4_*`); `tests/mali_ref`
//! does the compare.
//!
//! Three of the four were byte-equal on main before this item, through
//! lowerings of other items (`Fs::scalar_sums` of nir_fs/fold.rs for the
//! constant mat4). This item lowers `op_radians_float`: the mediump
//! `radians(in0)` of a float local is the one-lane form of the attribute
//! product at 16 bits (nir/ops16.rs `vs_fmul16_width`, `vs_fmul16_input`):
//! `FADD.f32 r0.h0, r2^, 0x0.neg` (the lane narrowed alone, the load cut at
//! it, `.v3`), `FMA.v2f16 r0, r0^.h00, u5.w1, 0x0.neg`, and the vector
//! build `color.x = res` stands between it and `* 25.0 + 0.5`, so no rule
//! folds the two constants (`U16_TO_U32 r0, r0^.h0`, then `FMA.v2f16`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cfold4_c
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `-2.0 * a` of a mat2 varying returned by a function, compared with a
/// uniform mat2 in the fragment shader.
#[test]
fn fn_datatypes_mat2_fs() {
    mali_ref::assert_matches("deqp_cfold4_fn_datatypes_mat2_fs");
}

/// An invariant highp output: `1.0e14 * (a_input.xxxx + a_input.yyyy)`
/// squared and divided by 1.0e14 twice.
#[test]
fn inv_highp_cse2() {
    mali_ref::assert_matches("deqp_cfold4_inv_highp_cse2");
}

/// A constant mat4 plus a highp float, four swizzled columns summed
/// (`matrix.add.const_highp_mat4_float_fragment`).
#[test]
fn mat_add_const_mat4() {
    mali_ref::assert_matches("deqp_cfold4_mat_add_const_mat4");
}

/// `radians(in0) * 25.0 + 0.50` of a mediump float
/// (`operator.angle_and_trigonometry.radians.mediump_float_vertex`).
#[test]
fn op_radians_float() {
    mali_ref::assert_matches("deqp_cfold4_op_radians_float");
}
