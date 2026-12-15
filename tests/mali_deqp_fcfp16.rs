// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler's fp16 `abs`/`add`/compare of a
//! narrowed integer's float (plan #494, item sf-conv-fp16, design-smallfam
//! contract C-e2: the one-lane arm of `Fs::alu16` in
//! `src/shaderc/online/mali/nir_fs/fs_width.rs`, the narrowed integer's
//! float on the colour-of-booleans route and the pairing of two of them in
//! `vector16.rs`) against the Mesa 26.2.1 references of the
//! `conversions.*_fragment` shapes (`tools/mali/testdata/deqp_fcfp16_*`):
//! `F16_TO_S32` / `S32_TO_F32`, the narrowing `FADD.f32 .h0`, then the
//! `FADD.v2f16` of `a - b`, `FADD.v2f16` of `abs(b)`, `FMA.v2f16` and
//! `FCMP_OR.v2f16.ge` of dEQP's `isOk`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fcfp16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `dEQP-GLES2.functional.shaders.conversions.scalar_to_scalar.int_to_float_fragment`:
/// `FADD.v2f16 r0, r0^.h00, u2.w0.neg.h00` of the narrowed `float(in0)`.
#[test]
fn int_to_float() {
    mali_ref::assert_matches("deqp_fcfp16_int_to_float");
}

/// `dEQP-GLES2.functional.shaders.conversions.scalar_to_vector.int_to_vec3_fragment`:
/// lanes x and y paired, lane z alone.
#[test]
fn int_to_vec3() {
    mali_ref::assert_matches("deqp_fcfp16_int_to_vec3");
}

/// Every `deqp_fcfp16_*` reference compiles: the two above byte-equal, and
/// the three that differ, each for a cause outside the `alu16` arms:
///
/// - `ivec4_to_vec2` (`vector_to_vector.ivec4_to_vec2_fragment`): the
///   instructions are Mesa's, the order is not. Mesa has `abs(b)`'s
///   `FADD.v2f16` and the `FMA.v2f16` before the `MKVEC.v2i16` and the
///   `FADD.v2f16` of `a - b`; ours has them after (the order of a vector
///   `lessThanEqual`'s two trees, `nir_fs/order.rs` `swapped_compares`).
/// - `mcomb_int4_mat2` (`matrix_combine.int_int_int_int_to_mat2_fragment`)
///   and `vcomb_int_ivec2_int_vec4`
///   (`vector_combine.int_ivec2_int_to_vec4_fragment`): an integer's
///   float that reaches the mediump variable through a constructor's
///   temporary is Mesa's `ftrunc` (`i2f32(f2i32(a))`, nir_opt_algebraic.py,
///   `F16_TO_F32`, `FROUND.f32.rtz`), narrowed at the variable's store;
///   ours is `F16_TO_S32`, `S32_TO_F32` narrowed in place.
///
/// `rnd_exp15` (`random.exponential.fragment.15`) is another shape.
#[test]
fn contract() {
    mali_ref::assert_contract(
        "deqp_fcfp16_",
        &["int_to_float", "int_to_vec3"],
        &["ivec4_to_vec2", "mcomb_int4_mat2", "vcomb_int_ivec2_int_vec4"],
    );
}
