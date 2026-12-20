//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare against Mesa 26.2.1 of dEQP-GLES2 reference programs
//! (`tools/mali/testdata/deqp_*`) that the shader NIR path compiles to
//! Mesa's words and that no other test asserted (plan #435, item
//! matched-pin-b2, found by matched-scan's method). The names are those of
//! families whose test file runs without `mali-shader-nir`, or is held by
//! another item, so they are pinned here with the feature on.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_matched_b2
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

#[test]
fn cfinv_i1_1() {
    mali_ref::assert_matches("deqp_cfinv_i1_1");
}

#[test]
fn cfinv_i1_2() {
    mali_ref::assert_matches("deqp_cfinv_i1_2");
}

#[test]
fn cfinv_i1_3() {
    mali_ref::assert_matches("deqp_cfinv_i1_3");
}

#[test]
fn cfinv_i1_4() {
    mali_ref::assert_matches("deqp_cfinv_i1_4");
}

#[test]
fn cfinv_i2_1() {
    mali_ref::assert_matches("deqp_cfinv_i2_1");
}

#[test]
fn cfinv_i2_2() {
    mali_ref::assert_matches("deqp_cfinv_i2_2");
}

#[test]
fn fclane3_rnd_ifelse_uniform() {
    mali_ref::assert_matches("deqp_fclane3_rnd_ifelse_uniform");
}

#[test]
fn fclane3_rnd_mul_uniform_vec4_ctor() {
    mali_ref::assert_matches("deqp_fclane3_rnd_mul_uniform_vec4_ctor");
}

#[test]
fn fclane3_rnd_swizzle_mul_uniform() {
    mali_ref::assert_matches("deqp_fclane3_rnd_swizzle_mul_uniform");
}

#[test]
fn idxloc_fs_var_float_sd() {
    mali_ref::assert_matches("deqp_idxloc_fs_var_float_sd");
}

#[test]
fn idxloc_fs_var_vec3_sd() {
    mali_ref::assert_matches("deqp_idxloc_fs_var_vec3_sd");
}

#[test]
fn loops2_fs_do_dyn_select_iteration_count() {
    mali_ref::assert_matches("deqp_loops2_fs_do_dyn_select_iteration_count");
}

#[test]
fn loops2_fs_for_dyn_select_iteration_count() {
    mali_ref::assert_matches("deqp_loops2_fs_for_dyn_select_iteration_count");
}

#[test]
fn loops2_fs_idx_var_vec4_sd() {
    mali_ref::assert_matches("deqp_loops2_fs_idx_var_vec4_sd");
}

#[test]
fn loops2_vs_inv_mediump_2() {
    mali_ref::assert_matches("deqp_loops2_vs_inv_mediump_2");
}

#[test]
fn loops_l2_do_dyn_nested_sequence() {
    mali_ref::assert_matches("deqp_loops_l2_do_dyn_nested_sequence");
}

#[test]
fn res_fs_past_limits() {
    mali_ref::assert_matches("deqp_res_fs_past_limits");
}

#[test]
fn res_fs_unrolled_break() {
    mali_ref::assert_matches("deqp_res_fs_unrolled_break");
}

#[test]
fn rest2_attrfold_cond25() {
    mali_ref::assert_matches("deqp_rest2_attrfold_cond25");
}

#[test]
fn rest2_attrfold_scalconv61() {
    mali_ref::assert_matches("deqp_rest2_attrfold_scalconv61");
}

#[test]
fn rest2_discard_dyn_always() {
    mali_ref::assert_matches("deqp_rest2_discard_dyn_always");
}

#[test]
fn rest2_discard_dyn_dynamic() {
    mali_ref::assert_matches("deqp_rest2_discard_dyn_dynamic");
}

#[test]
fn rest2_misc_algrw_cond8() {
    mali_ref::assert_matches("deqp_rest2_misc_algrw_cond8");
}

#[test]
fn unitype_intuni_expr44() {
    mali_ref::assert_matches("deqp_unitype_intuni_expr44");
}

#[test]
fn unitype_intuni_sconv26() {
    mali_ref::assert_matches("deqp_unitype_intuni_sconv26");
}

#[test]
fn unitype_intuni_sconv45() {
    mali_ref::assert_matches("deqp_unitype_intuni_sconv45");
}

#[test]
fn unitype_intuni_sconv62() {
    mali_ref::assert_matches("deqp_unitype_intuni_sconv62");
}

#[test]
fn unitype_intuni_swizzle48() {
    mali_ref::assert_matches("deqp_unitype_intuni_swizzle48");
}

#[test]
fn unitype_intuni_tex141() {
    mali_ref::assert_matches("deqp_unitype_intuni_tex141");
}

#[test]
fn unitype_other_cond26() {
    mali_ref::assert_matches("deqp_unitype_other_cond26");
}

#[test]
fn unitype_other_sconv13() {
    mali_ref::assert_matches("deqp_unitype_other_sconv13");
}

#[test]
fn unitype_other_sconv48() {
    mali_ref::assert_matches("deqp_unitype_other_sconv48");
}

#[test]
fn vskern2_rnd_exp17() {
    mali_ref::assert_matches("deqp_vskern2_rnd_exp17");
}

#[test]
fn vskern2_rnd_exp52() {
    mali_ref::assert_matches("deqp_vskern2_rnd_exp52");
}

#[test]
fn vskern2_rnd_exp86() {
    mali_ref::assert_matches("deqp_vskern2_rnd_exp86");
}
