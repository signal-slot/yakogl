// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane3_mat_*` (plan #435, item
//! fclane-lower): the matrix shapes of the FRAGCOLOR_LANE refusal ("a
//! gl_FragColor lane other than the varying's own lane or a constant"),
//! dEQP-GLES2 `shaders.matrix` `*_fragment` cases rebuilt through
//! `ShaderMatrixCase` (item fclane-refs-mat). One test per reference; each
//! compares the instruction words, the FAU words, the work registers and
//! the preload of every region the reference records
//! (`mali_ref::assert_matches`). The design is
//! `docs/notes/mali-fclane3-lowering.md`.
//!
//! - `mul_uniform_lowp_mat3_vec3`: `u_in0 * v_coords` of a `mat3` uniform.
//!   Each term is a `vec3` product by a column: its (x, y) pair and z alone
//!   on the column's second word, instruction by instruction
//!   (nir_fs.rs `Fs::uniform_column`).
//! - `unary_addition_dynamic_lowp_mat2`: `+v_mat2`, no operation. The
//!   colour's first word is the first lanes of the two columns, the high
//!   halves of two conversions that stand second lane low
//!   (nir_fs.rs `column_firsts`).
//! - `mul_uniform_mediump_mat2_mat2`, `mul_uniform_mediump_mat4_vec4`,
//!   `mul_uniform_lowp_vec3_mat3`, `negation_dynamic_mediump_mat3`: byte-equal
//!   before this item (the lowerings of `tests/mali_deqp_fsunif.rs` and
//!   `tests/mali_deqp_fcr4.rs` reach them); kept here so the shapes stay so.
//!
//! `deqp_fclane3_mat_mul_uniform_lowp_mat3_mat3` (`u_in0 * u_in1` of two
//! `mat3` uniforms, the columns summed into the colour) is not here: Mesa
//! fuses the three columns' sums into two chains of `FMA.v2f16` that run
//! into one another, which the pair graph does not draw (the shape of
//! `deqp_fcr4_mat3_mat3_mul_*`, refused in `tests/mali_deqp_fcr4.rs`). The
//! compiler refuses it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fclane3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn fclane3_mat_mul_uniform_lowp_mat3_vec3() {
    mali_ref::assert_matches("deqp_fclane3_mat_mul_uniform_lowp_mat3_vec3");
}

#[test]
fn fclane3_mat_unary_addition_dynamic_lowp_mat2() {
    mali_ref::assert_matches("deqp_fclane3_mat_unary_addition_dynamic_lowp_mat2");
}

#[test]
fn fclane3_mat_mul_uniform_mediump_mat2_mat2() {
    mali_ref::assert_matches("deqp_fclane3_mat_mul_uniform_mediump_mat2_mat2");
}

#[test]
fn fclane3_mat_mul_uniform_mediump_mat4_vec4() {
    mali_ref::assert_matches("deqp_fclane3_mat_mul_uniform_mediump_mat4_vec4");
}

#[test]
fn fclane3_mat_mul_uniform_lowp_vec3_mat3() {
    mali_ref::assert_matches("deqp_fclane3_mat_mul_uniform_lowp_vec3_mat3");
}

#[test]
fn fclane3_mat_negation_dynamic_mediump_mat3() {
    mali_ref::assert_matches("deqp_fclane3_mat_negation_dynamic_mediump_mat3");
}

#[test]
fn fclane3_rnd_exp2_sum_const() {
    mali_ref::assert_matches("deqp_fclane3_rnd_exp2_sum_const");
}

#[test]
fn fclane3_rnd_exp2_sum_uniform() {
    mali_ref::assert_matches("deqp_fclane3_rnd_exp2_sum_uniform");
}
