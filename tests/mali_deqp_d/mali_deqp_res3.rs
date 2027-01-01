// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the res3 FsUniform-guard dEQP cases that ref-res3-rest
//! gave a Mesa 26.2.1 reference (`tools/mali/testdata/deqp_misc_res3_*`,
//! docs/notes/mali-deqp-misc.md "res3, the references of ref-res3-rest").
//! A reference our compiler draws is byte-equal; one it refuses is pinned
//! to its refusal text, so a lowering that moves it shows here. The shader
//! NIR path draws them all; the pins are the old walks' ([`old_walks_pin`]).
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The refusal of a mediump uniform read the pair path has no form for.
const FS_UNIFORM: &str = "a mediump fragment shader uniform other than";

/// `name` is byte-equal on the shader NIR path; the old walks refuse it at
/// [`FS_UNIFORM`].
fn old_walks_pin(name: &str) {
    if cfg!(mali_snir) {
        mali_ref::assert_matches(name);
    } else {
        mali_ref::assert_gap_or_compiles_ref(name, FS_UNIFORM);
    }
}

#[test]
fn mul_lowp_mat2_float() {
    mali_ref::assert_matches("deqp_misc_res3_mul_lowp_mat2_float");
}

#[test]
fn mul_mediump_mat2_float() {
    mali_ref::assert_matches("deqp_misc_res3_mul_mediump_mat2_float");
}

#[test]
fn mul_lowp_vec2_mat2() {
    mali_ref::assert_matches("deqp_misc_res3_mul_lowp_vec2_mat2");
}

#[test]
fn mul_mediump_vec2_mat2() {
    mali_ref::assert_matches("deqp_misc_res3_mul_mediump_vec2_mat2");
}

#[test]
fn mul_lowp_vec3_mat3() {
    mali_ref::assert_matches("deqp_misc_res3_mul_lowp_vec3_mat3");
}

/* plan #326 lower-res3-select-2: two `ffma`s of a matrix's halves by one
 * varying lane, each lane alone (nir_fs.rs `vectorise`), and `res.z +
 * res.w` reassociated onto `res.w`'s `ffma` chain (`fma_chain`) */
#[test]
fn mul_lowp_vec4_mat4() {
    mali_ref::assert_matches("deqp_misc_res3_mul_lowp_vec4_mat4");
}

/* a uniform `mat2` column on a varying column's path (plan #402
 * lower-fsunif-old, nir_fs.rs `column_lanes`) */
#[test]
fn sub_lowp_mat2_float() {
    mali_ref::assert_matches("deqp_misc_res3_sub_lowp_mat2_float");
}

/* the same column-wise words of matrixCompMult beside the varying */
#[test]
fn compmult_dyn_lowp_mat4() {
    old_walks_pin("deqp_misc_res3_compmult_dyn_lowp_mat4");
}

/* `vec2(d, b)` and `vec2(e, b)`: a uniform's half and a varying's lane in
 * one MKVEC; `select`'s `!drawn` guard */
#[test]
fn expr_fs_78() {
    old_walks_pin("deqp_misc_res3_expr_fs_78");
}

/* two uniform matrices: Mesa multiplies each column as one word
 * (`FMA.v2f16 r1, u4.w0, r0.h11, 0x0.neg`), the old walks' pair path
 * pairs two columns' halves */
#[test]
fn mul_lowp_mat4_mat4() {
    old_walks_pin("deqp_misc_res3_mul_lowp_mat4_mat4");
}

#[test]
fn mul_mediump_mat4_mat4() {
    old_walks_pin("deqp_misc_res3_mul_mediump_mat4_mat4");
}
