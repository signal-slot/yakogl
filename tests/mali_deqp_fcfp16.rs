// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler's fp16 `abs`/`add`/compare of a
//! narrowed integer's float (plan #494, item sf-conv-fp16, design-smallfam
//! contract C-e2) against the Mesa 26.2.1 references of the
//! `conversions.*_fragment` shapes (`tools/mali/testdata/deqp_fcfp16_*`):
//! `F16_TO_S32` / `S32_TO_F32` (or, through a constructor's temporary,
//! `F16_TO_F32` / `FROUND.f32.rtz`), the narrowing `FADD.f32 .h0`, then the
//! `FADD.v2f16` of `a - b`, `FADD.v2f16` of `abs(b)`, `FMA.v2f16` and
//! `FCMP_OR.v2f16.ge` of dEQP's `isOk`. The parts: the one-lane arm of
//! `Fs::alu16` (`nir_fs/fs_width.rs`), the narrowed integer's float on the
//! colour-of-booleans route and the pairing of two of them
//! (`nir_fs/vector16.rs`), the `ftrunc` of a constructor's temporary
//! (`nir_fs/instr.rs`), and the order of a vector `lessThanEqual` and of a
//! global's assignment (`nir_fs/order.rs`).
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

/// `dEQP-GLES2.functional.shaders.conversions.vector_to_vector.ivec4_to_vec2_fragment`:
/// `MKVEC.v2i16 r0, r1^.h0, r0^.h0` of the two narrowed lanes, after
/// `abs(b)`'s `FADD.v2f16` and the `FMA.v2f16` (Mesa's `fge_pan(y, x)`
/// with `y`'s tree first; the global `out0` is not grafted).
#[test]
fn ivec4_to_vec2() {
    mali_ref::assert_matches("deqp_fcfp16_ivec4_to_vec2");
}

/// `dEQP-GLES2.functional.shaders.conversions.matrix_combine.int_int_int_int_to_mat2_fragment`:
/// each `float(inN)` through the constructor's temporary is `ftrunc`
/// (`F16_TO_F32`, `FROUND.f32.rtz`), narrowed at `out0`.
#[test]
fn mcomb_int4_mat2() {
    mali_ref::assert_matches("deqp_fcfp16_mcomb_int4_mat2");
}

/// `dEQP-GLES2.functional.shaders.conversions.vector_combine.int_ivec2_int_to_vec4_fragment`:
/// as `mcomb_int4_mat2`, four lanes in two pairs.
#[test]
fn vcomb_int_ivec2_int_vec4() {
    mali_ref::assert_matches("deqp_fcfp16_vcomb_int_ivec2_int_vec4");
}
