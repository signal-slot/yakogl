// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 vertex cases that do not pass on the OK3572-C at 02d37ba7
//! (`tools/cts/log/*-ok3572-gles2-*-02d37ba7/cases.tsv`) and whose program the
//! OLD (default) path already compiles to Mesa 26.2.1's words, vertex and
//! fragment stage (plan #494 item pin-vs-oldpath-equal). No compiler code
//! changes: this guards an equality that is there.
//!
//! Measured over every not-pass case with `_vertex` or `.vertex.` in its name:
//! `tools/mali/deqp-host-measure.sh --cases` gives each case's program, and
//! `tools/mali/corpus_diff.py` (gather, ref, measure) compares the old path's
//! words with a fresh `tools/mali/deqp_ref.sh --instrument shim` reference.
//! Each case whose program is equal is a row of [`CASES`], with the reference
//! that holds its program:
//!
//! - `deqp_vs_oldeq_<case>`: a program no reference held before, its fresh
//!   reference made for this test. `<case>` is the program's shortest case
//!   without `dEQP-GLES2.functional.`, `shaders.` and a `_vertex` tail.
//! - any other name: the reference of another test whose `.vert` and `.frag`
//!   are the program's text. Some of those tests only compare
//!   `refused_or_equal`, or keep the reference among those that differ, so the
//!   equality is asserted here by name.
//!
//! A program is pinned only when it is also byte-equal with `report-es2`, the
//! feature of the product's library: the `sampler2D_samplerCube` programs of
//! `uniform_api` are equal without it, but with it their vertex FAU words are
//! in another order, so they are left out. The cases left out (their program
//! differs from Mesa's, or the old path refuses it) are not listed: other
//! tests and the shader NIR path items own them. [`SNIR_MAP_VERTEX`] keeps the cases snir-map-vertex named, so each
//! one is pinned here or left out in [`REFUSED`] with its reason.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_oldpath_equal
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Every pinned case (`dEQP-GLES2.functional.` left out) and the reference that
/// holds its program: a `deqp_vs_oldeq_*` one of this test, else the first, by
/// name, of the references of other tests whose `.vert` and `.frag` are the
/// program's text.
const CASES: &[(&str, &str)] = &[
    (
        "shaders.indexing.matrix_subscript.mat2_dynamic_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat2_dynamic_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat2_dynamic_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat2_dynamic_loop_write_static_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat2_static_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat2_static_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat2_static_loop_write_static_read_vertex",
        "deqp_vscprod_idx_matrix_mat2_static",
    ),
    (
        "shaders.indexing.matrix_subscript.mat3_dynamic_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat3_dynamic_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat3_dynamic_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat3_dynamic_loop_write_static_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat3_static_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat3_static_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat3_static_loop_write_static_read_vertex",
        "deqp_cfold3_idx_mat3_static_static",
    ),
    (
        "shaders.indexing.matrix_subscript.mat4_dynamic_loop_write_dynamic_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat4_dynamic_loop_write_dynamic_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat4_dynamic_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat4_dynamic_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat4_dynamic_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat4_dynamic_loop_write_static_read",
    ),
    ("shaders.indexing.matrix_subscript.mat4_static_loop_write_dynamic_read_vertex", "deqp_cfold4_idx_mat4_static_dyn"),
    (
        "shaders.indexing.matrix_subscript.mat4_static_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat4_static_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.matrix_subscript.mat4_static_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_matrix_subscript_mat4_static_loop_write_static_read",
    ),
    (
        "shaders.indexing.tmp_array.vec2_dynamic_loop_write_dynamic_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec2_dynamic_loop_write_dynamic_read",
    ),
    ("shaders.indexing.tmp_array.vec2_dynamic_loop_write_static_loop_read_vertex", "deqp_idxloc_vs_tmp_vec2_dl_sl"),
    (
        "shaders.indexing.tmp_array.vec2_dynamic_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec2_dynamic_loop_write_static_read",
    ),
    (
        "shaders.indexing.tmp_array.vec2_static_loop_write_dynamic_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec2_static_loop_write_dynamic_read",
    ),
    (
        "shaders.indexing.tmp_array.vec2_static_loop_write_static_loop_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec2_static_loop_write_static_loop_read",
    ),
    (
        "shaders.indexing.tmp_array.vec2_static_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec2_static_loop_write_static_read",
    ),
    ("shaders.indexing.tmp_array.vec4_dynamic_loop_write_dynamic_read_vertex", "deqp_loops2_vs_idx_tmp_vec4_dd"),
    (
        "shaders.indexing.tmp_array.vec4_dynamic_loop_write_static_loop_read_vertex",
        "deqp_cfold4_idx_tmp_vec4_dyn_staticloop",
    ),
    (
        "shaders.indexing.tmp_array.vec4_dynamic_loop_write_static_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec4_dynamic_loop_write_static_read",
    ),
    (
        "shaders.indexing.tmp_array.vec4_static_loop_write_dynamic_read_vertex",
        "deqp_vs_oldeq_indexing_tmp_array_vec4_static_loop_write_dynamic_read",
    ),
    ("shaders.indexing.tmp_array.vec4_static_loop_write_static_loop_read_vertex", "deqp_loops_vs_idx_static"),
    ("shaders.indexing.tmp_array.vec4_static_loop_write_static_read_vertex", "deqp_cfold3_idx_tmp_vec4_static_static"),
    (
        "shaders.indexing.vector_subscript.vec2_static_loop_subscript_write_component_read_vertex",
        "deqp_cfold4_idx_vecsub_vec2_component",
    ),
    (
        "shaders.indexing.vector_subscript.vec2_static_loop_subscript_write_direct_read_vertex",
        "deqp_cfold2_zero_operand_inot",
    ),
    (
        "shaders.indexing.vector_subscript.vec2_static_loop_subscript_write_static_subscript_read_vertex",
        "deqp_vs_oldeq_indexing_vector_subscript_vec2_static_loop_subscript_write_static_subscript_read",
    ),
    ("shaders.matrix.mul.const_lowp_mat2_vec2_vertex", "deqp_vs_oldeq_matrix_mul_const_lowp_mat2_vec2"),
    ("shaders.matrix.mul.const_lowp_mat3_vec3_vertex", "deqp_fmares_k6_const_lowp_mat3_vec3"),
    ("shaders.matrix.mul.const_lowp_mat4_vec4_vertex", "deqp_fmares_k6_const_lowp_mat4_vec4"),
    ("shaders.matrix.mul.const_mediump_mat2_vec2_vertex", "deqp_fmares_k6_const_mediump_mat2_vec2"),
    ("shaders.matrix.mul.const_mediump_mat3_vec3_vertex", "deqp_vs_oldeq_matrix_mul_const_mediump_mat3_vec3"),
    ("shaders.matrix.mul.const_mediump_mat4_vec4_vertex", "deqp_vs_oldeq_matrix_mul_const_mediump_mat4_vec4"),
    ("shaders.matrix.mul.dynamic_highp_mat2_vec2_vertex", "deqp_fma2_attrmat_highp_mat2_vec2"),
    ("shaders.matrix.mul.dynamic_highp_mat3_vec3_vertex", "deqp_constprod_fma_matmul_dynamic_vs"),
    ("shaders.matrix.mul.dynamic_highp_mat4_vec4_vertex", "deqp_fma2_attrmat_highp_mat4_vec4"),
    ("shaders.matrix.mul.dynamic_lowp_mat2_vec2_vertex", "deqp_fmares_k6_dyn_lowp_mat2_vec2"),
    ("shaders.matrix.mul.dynamic_lowp_mat3_vec3_vertex", "deqp_fmavs_mat_dyn_lowp_mat3_vec3"),
    ("shaders.matrix.mul.dynamic_lowp_mat4_vec4_vertex", "deqp_vs_oldeq_matrix_mul_dynamic_lowp_mat4_vec4"),
    ("shaders.matrix.mul.dynamic_mediump_mat2_vec2_vertex", "deqp_vs_oldeq_matrix_mul_dynamic_mediump_mat2_vec2"),
    ("shaders.matrix.mul.dynamic_mediump_mat3_vec3_vertex", "deqp_vs_oldeq_matrix_mul_dynamic_mediump_mat3_vec3"),
    ("shaders.matrix.mul.dynamic_mediump_mat4_vec4_vertex", "deqp_fmares_k6_dyn_mediump_mat4_vec4"),
    ("shaders.matrix.mul.uniform_lowp_mat2_vec2_vertex", "deqp_vs_oldeq_matrix_mul_uniform_lowp_mat2_vec2"),
    ("shaders.matrix.mul.uniform_mediump_mat2_vec2_vertex", "deqp_vs_oldeq_matrix_mul_uniform_mediump_mat2_vec2"),
    ("shaders.matrix.pre_decrement.dynamic_lowp_mat2_vertex", "deqp_vs_constpair_predec_lowp_mat2"),
    ("shaders.matrix.pre_decrement.dynamic_mediump_mat2_vertex", "deqp_vs_constpair_predec_mediump_mat2"),
    ("shaders.matrix.pre_increment.dynamic_lowp_mat2_vertex", "deqp_vs_constpair_preinc_lowp_mat2"),
    ("shaders.matrix.pre_increment.dynamic_mediump_mat2_vertex", "deqp_vs_constpair_preinc_mediump_mat2"),
    ("shaders.matrix.sub.const_highp_mat3_mat3_vertex", "deqp_colour_rtne_sub_mat3_vs"),
    ("shaders.operator.angle_and_trigonometry.acos.highp_float_vertex", "deqp_constprod_fma_trig_acos_vs"),
    ("shaders.operator.angle_and_trigonometry.acos.highp_vec2_vertex", "deqp_fmavs2_trig_acos_highp_vec2"),
    ("shaders.operator.angle_and_trigonometry.acos.highp_vec3_vertex", "deqp_fmavs2_trig_acos_highp_vec3"),
    ("shaders.operator.angle_and_trigonometry.acos.highp_vec4_vertex", "deqp_fmavs2_trig_acos_highp_vec4"),
    ("shaders.operator.angle_and_trigonometry.acos.mediump_float_vertex", "deqp_fmavs2_trig_acos_mediump_float"),
    ("shaders.operator.angle_and_trigonometry.acos.mediump_vec2_vertex", "deqp_fmares2_k9_acos_mediump_vec2"),
    ("shaders.operator.angle_and_trigonometry.acos.mediump_vec3_vertex", "deqp_fmavs2_trig_acos_mediump_vec3"),
    ("shaders.operator.angle_and_trigonometry.acos.mediump_vec4_vertex", "deqp_fmavs2_trig_acos_mediump_vec4"),
    ("shaders.operator.angle_and_trigonometry.asin.highp_float_vertex", "deqp_fmaloc_fma_asin"),
    ("shaders.operator.angle_and_trigonometry.asin.highp_vec2_vertex", "deqp_fmavs2_trig_asin_highp_vec2"),
    ("shaders.operator.angle_and_trigonometry.asin.highp_vec3_vertex", "deqp_fmavs2_trig_asin_highp_vec3"),
    ("shaders.operator.angle_and_trigonometry.asin.highp_vec4_vertex", "deqp_fmavs_asin_highp_vec4"),
    ("shaders.operator.angle_and_trigonometry.asin.mediump_float_vertex", "deqp_fmavs2_trig_asin_mediump_float"),
    ("shaders.operator.angle_and_trigonometry.asin.mediump_vec2_vertex", "deqp_fmavs2_trig_asin_mediump_vec2"),
    ("shaders.operator.angle_and_trigonometry.asin.mediump_vec3_vertex", "deqp_fmares2_k9_asin_mediump_vec3"),
    ("shaders.operator.angle_and_trigonometry.asin.mediump_vec4_vertex", "deqp_fmavs2_trig_asin_mediump_vec4"),
    ("shaders.operator.angle_and_trigonometry.atan.highp_float_vertex", "deqp_fmaloc_fma_atan"),
    ("shaders.operator.angle_and_trigonometry.atan.highp_vec2_vertex", "deqp_fmavs2_trig_atan_highp_vec2"),
    ("shaders.operator.angle_and_trigonometry.atan.highp_vec3_vertex", "deqp_fmares2_k10_atan_highp_vec3"),
    ("shaders.operator.angle_and_trigonometry.atan.highp_vec4_vertex", "deqp_fmavs2_trig_atan_highp_vec4"),
    ("shaders.operator.angle_and_trigonometry.atan2.highp_float_vertex", "deqp_constprod_fma_trig_atan2_vs"),
    ("shaders.operator.angle_and_trigonometry.atan2.highp_vec2_vertex", "deqp_fmavs2_trig_atan2_highp_vec2"),
    ("shaders.operator.angle_and_trigonometry.atan2.highp_vec3_vertex", "deqp_fmavs2_trig_atan2_highp_vec3"),
    ("shaders.operator.angle_and_trigonometry.atan2.highp_vec4_vertex", "deqp_fmares2_k10_atan2_highp_vec4"),
    ("shaders.operator.angle_and_trigonometry.degrees.mediump_float_vertex", "deqp_vscprod16_degrees_mediump_float"),
    ("shaders.operator.angle_and_trigonometry.degrees.mediump_vec2_vertex", "deqp_cfold3_op_degrees_vec2"),
    ("shaders.operator.angle_and_trigonometry.radians.mediump_float_vertex", "deqp_cfold4_op_radians_float"),
    (
        "shaders.operator.angle_and_trigonometry.radians.mediump_vec2_vertex",
        "deqp_vs_oldeq_operator_angle_and_trigonometry_radians_mediump_vec2",
    ),
    ("shaders.operator.angle_and_trigonometry.tan.lowp_float_vertex", "deqp_vskern16_tan_lowp"),
    ("shaders.operator.angle_and_trigonometry.tan.mediump_float_vertex", "deqp_arith_op_angle_tan_vs_mediump"),
    ("shaders.operator.binary_operator.equal.bvec4_vertex", "deqp_c1_vredbool_eq_bvec4"),
    ("shaders.operator.binary_operator.equal.highp_ivec2_vertex", "deqp_arith_op_binary_equal_vs_highp"),
    ("shaders.operator.binary_operator.equal.highp_ivec3_vertex", "deqp_c1_vredchain_eq_highp_ivec3"),
    ("shaders.operator.binary_operator.equal.highp_ivec4_vertex", "deqp_c1_vredchain_eq_highp_ivec4"),
    ("shaders.operator.binary_operator.equal.highp_vec2_vertex", "deqp_c1_vredchain_eq_highp_vec2"),
    ("shaders.operator.binary_operator.equal.highp_vec3_vertex", "deqp_c1_vredchain_eq_highp_vec3"),
    ("shaders.operator.binary_operator.equal.highp_vec4_vertex", "deqp_c1_vredchain_eq_highp_vec4"),
    ("shaders.operator.binary_operator.equal.lowp_ivec2_vertex", "deqp_c1_vredchain_eq_lowp_ivec2"),
    ("shaders.operator.binary_operator.equal.lowp_ivec3_vertex", "deqp_c1_vredchain_eq_lowp_ivec3"),
    ("shaders.operator.binary_operator.equal.lowp_ivec4_vertex", "deqp_c1_vredchain_eq_lowp_ivec4"),
    ("shaders.operator.binary_operator.equal.lowp_vec2_vertex", "deqp_c1_vredchain_eq_lowp_vec2"),
    ("shaders.operator.binary_operator.equal.lowp_vec3_vertex", "deqp_c1_vredchain_eq_lowp_vec3"),
    ("shaders.operator.binary_operator.equal.lowp_vec4_vertex", "deqp_c1_vredchain_eq_lowp_vec4"),
    ("shaders.operator.binary_operator.equal.mediump_ivec2_vertex", "deqp_arith_op_binary_equal_vs_mediump"),
    ("shaders.operator.binary_operator.equal.mediump_ivec3_vertex", "deqp_c1_vredchain_eq_mediump_ivec3"),
    ("shaders.operator.binary_operator.equal.mediump_ivec4_vertex", "deqp_c1_vredchain_eq_mediump_ivec4"),
    ("shaders.operator.binary_operator.equal.mediump_vec2_vertex", "deqp_c1_vredchain_eq_mediump_vec2"),
    ("shaders.operator.binary_operator.equal.mediump_vec3_vertex", "deqp_c1_vredchain_eq_mediump_vec3"),
    ("shaders.operator.binary_operator.equal.mediump_vec4_vertex", "deqp_c1_vredchain_eq_mediump_vec4"),
    ("shaders.operator.binary_operator.not_equal.bvec4_vertex", "deqp_c1_vredbool_ne_bvec4"),
    ("shaders.operator.binary_operator.not_equal.highp_ivec2_vertex", "deqp_arith_op_binary_not_equal_vs_highp"),
    ("shaders.operator.binary_operator.not_equal.highp_ivec3_vertex", "deqp_c1_vredchain_ne_highp_ivec3"),
    ("shaders.operator.binary_operator.not_equal.highp_ivec4_vertex", "deqp_c1_vredchain_ne_highp_ivec4"),
    ("shaders.operator.binary_operator.not_equal.highp_vec2_vertex", "deqp_c1_vredchain_ne_highp_vec2"),
    ("shaders.operator.binary_operator.not_equal.highp_vec3_vertex", "deqp_c1_vredchain_ne_highp_vec3"),
    ("shaders.operator.binary_operator.not_equal.highp_vec4_vertex", "deqp_c1_vredchain_ne_highp_vec4"),
    ("shaders.operator.binary_operator.not_equal.lowp_ivec2_vertex", "deqp_c1_vredchain_ne_lowp_ivec2"),
    ("shaders.operator.binary_operator.not_equal.lowp_ivec3_vertex", "deqp_c1_vredchain_ne_lowp_ivec3"),
    ("shaders.operator.binary_operator.not_equal.lowp_ivec4_vertex", "deqp_c1_vredchain_ne_lowp_ivec4"),
    ("shaders.operator.binary_operator.not_equal.lowp_vec2_vertex", "deqp_c1_vredchain_ne_lowp_vec2"),
    ("shaders.operator.binary_operator.not_equal.lowp_vec3_vertex", "deqp_c1_vredchain_ne_lowp_vec3"),
    ("shaders.operator.binary_operator.not_equal.lowp_vec4_vertex", "deqp_c1_vredchain_ne_lowp_vec4"),
    ("shaders.operator.binary_operator.not_equal.mediump_ivec2_vertex", "deqp_arith_op_binary_not_equal_vs_mediump"),
    ("shaders.operator.binary_operator.not_equal.mediump_ivec3_vertex", "deqp_c1_vredchain_ne_mediump_ivec3"),
    ("shaders.operator.binary_operator.not_equal.mediump_ivec4_vertex", "deqp_c1_vredchain_ne_mediump_ivec4"),
    ("shaders.operator.binary_operator.not_equal.mediump_vec2_vertex", "deqp_arithres_vsfne_mediump_vec2"),
    ("shaders.operator.binary_operator.not_equal.mediump_vec3_vertex", "deqp_c1_vredchain_ne_mediump_vec3"),
    ("shaders.operator.binary_operator.not_equal.mediump_vec4_vertex", "deqp_c1_vredchain_ne_mediump_vec4"),
    ("shaders.operator.bool_compare.all.bvec2_vertex", "deqp_arith_op_bool_all_vs_none"),
    ("shaders.operator.bool_compare.all.bvec3_vertex", "deqp_c1_vredbool_all_bvec3"),
    ("shaders.operator.bool_compare.all.bvec4_vertex", "deqp_c1_vredbool_all_bvec4"),
    ("shaders.operator.bool_compare.any.bvec2_vertex", "deqp_arith_op_bool_any_vs_none"),
    ("shaders.operator.bool_compare.any.bvec3_vertex", "deqp_c1_vredbool_any_bvec3"),
    ("shaders.operator.bool_compare.any.bvec4_vertex", "deqp_c1_vredbool_any_bvec4"),
    ("shaders.operator.common_functions.ceil.lowp_float_vertex", "deqp_c1_vceilsign_ceil_lowp_float"),
    ("shaders.operator.common_functions.ceil.lowp_vec2_vertex", "deqp_c1_vceilsign_ceil_lowp_vec2"),
    ("shaders.operator.common_functions.ceil.lowp_vec3_vertex", "deqp_c1_vceilsign_ceil_lowp_vec3"),
    ("shaders.operator.common_functions.ceil.lowp_vec4_vertex", "deqp_c1_vceilsign_ceil_lowp_vec4"),
    ("shaders.operator.common_functions.ceil.mediump_float_vertex", "deqp_arith_op_common_ceil_vs_mediump"),
    ("shaders.operator.common_functions.ceil.mediump_vec2_vertex", "deqp_c1_vceilsign_ceil_mediump_vec2"),
    ("shaders.operator.common_functions.ceil.mediump_vec3_vertex", "deqp_c1_vceilsign_ceil_mediump_vec3"),
    ("shaders.operator.common_functions.ceil.mediump_vec4_vertex", "deqp_c1_vceilsign_ceil_mediump_vec4"),
    ("shaders.operator.common_functions.clamp.lowp_float_vertex", "deqp_c1_vminmax_clamp_lowp_float"),
    ("shaders.operator.common_functions.clamp.mediump_float_vertex", "deqp_arith_op_common_clamp_vs_mediump"),
    ("shaders.operator.common_functions.max.lowp_float_vertex", "deqp_c1_vminmax_max_lowp_float"),
    ("shaders.operator.common_functions.max.mediump_float_vertex", "deqp_arith_op_common_max_vs_mediump"),
    ("shaders.operator.common_functions.min.lowp_float_vertex", "deqp_c1_vminmax_min_lowp_float"),
    ("shaders.operator.common_functions.min.mediump_float_vertex", "deqp_arith_op_common_min_vs_mediump"),
    ("shaders.operator.common_functions.sign.lowp_float_vertex", "deqp_c1_vceilsign_sign_lowp_float"),
    ("shaders.operator.common_functions.sign.lowp_vec2_vertex", "deqp_c1_vceilsign_sign_lowp_vec2"),
    ("shaders.operator.common_functions.sign.lowp_vec3_vertex", "deqp_c1_vceilsign_sign_lowp_vec3"),
    ("shaders.operator.common_functions.sign.lowp_vec4_vertex", "deqp_c1_vceilsign_sign_lowp_vec4"),
    ("shaders.operator.common_functions.sign.mediump_float_vertex", "deqp_arith_op_common_sign_vs_mediump"),
    ("shaders.operator.common_functions.sign.mediump_vec2_vertex", "deqp_c1_vceilsign_sign_mediump_vec2"),
    ("shaders.operator.common_functions.sign.mediump_vec3_vertex", "deqp_c1_vceilsign_sign_mediump_vec3"),
    ("shaders.operator.common_functions.sign.mediump_vec4_vertex", "deqp_c1_vceilsign_sign_mediump_vec4"),
    ("shaders.operator.exponential.exp.mediump_float_vertex", "deqp_arith_op_exponential_exp_vs_mediump"),
    ("shaders.operator.exponential.log.mediump_float_vertex", "deqp_arith_op_exponential_log_vs_mediump"),
    ("shaders.operator.geometric.reflect.highp_float_vertex", "deqp_constprod_fma_geom_reflect_vs"),
    ("shaders.operator.geometric.reflect.mediump_float_vertex", "deqp_fmares_k7_reflect_mediump_float"),
    ("shaders.operator.geometric.refract.highp_float_float_vertex", "deqp_constprod_fma_geom_refract_vs"),
    ("shaders.operator.geometric.refract.highp_vec2_float_vertex", "deqp_fmavs2_trig_refract_highp_vec2_float"),
    ("shaders.operator.geometric.refract.highp_vec3_float_vertex", "deqp_fmares_k7_refract_highp_vec3"),
    ("shaders.operator.geometric.refract.highp_vec4_float_vertex", "deqp_fmavs2_trig_refract_highp_vec4_float"),
    ("shaders.operator.geometric.refract.mediump_float_float_vertex", "deqp_fmavs2_trig_refract_mediump_float_float"),
    ("shaders.random.all_features.vertex.10", "deqp_ctrlres_vs_peep_allfeat_10"),
    ("shaders.random.all_features.vertex.12", "deqp_vs_foldfloat_all_features_12"),
    ("shaders.random.all_features.vertex.29", "deqp_vs_oldeq_random_all_features_vertex_29"),
    ("shaders.random.all_features.vertex.34", "deqp_vs_oldeq_random_all_features_vertex_34"),
    ("shaders.random.all_features.vertex.35", "deqp_misc2_rebalance_random_vs"),
    ("shaders.random.all_features.vertex.37", "deqp_vs_oldeq_random_all_features_vertex_37"),
    ("shaders.random.all_features.vertex.4", "deqp_vs_oldeq_random_all_features_vertex_4"),
    ("shaders.random.all_features.vertex.41", "deqp_vs_oldeq_random_all_features_vertex_41"),
    ("shaders.random.all_features.vertex.46", "deqp_vs_oldeq_random_all_features_vertex_46"),
    ("shaders.random.all_features.vertex.48", "deqp_vs_oldeq_random_all_features_vertex_48"),
    ("shaders.random.all_features.vertex.49", "deqp_precunk_av49"),
    ("shaders.random.all_features.vertex.50", "deqp_vsfold_all_features_vertex_50"),
    ("shaders.random.all_features.vertex.51", "deqp_fmavs_random_allfeat51"),
    ("shaders.random.all_features.vertex.55", "deqp_vsfold_all_features_vertex_55"),
    ("shaders.random.all_features.vertex.60", "deqp_vs_oldeq_random_all_features_vertex_60"),
    ("shaders.random.all_features.vertex.61", "deqp_vs_oldeq_random_all_features_vertex_61"),
    ("shaders.random.all_features.vertex.63", "deqp_cfold2_random_mixed_rsq_inf"),
    ("shaders.random.all_features.vertex.72", "deqp_arith_random_fsin_vs_none"),
    ("shaders.random.all_features.vertex.74", "deqp_vs_oldeq_random_all_features_vertex_74"),
    ("shaders.random.all_features.vertex.75", "deqp_sncf_af_vertex_75"),
    ("shaders.random.all_features.vertex.8", "deqp_vs_oldeq_random_all_features_vertex_8"),
    ("shaders.random.all_features.vertex.84", "deqp_rebalance_random_vs84"),
    ("shaders.random.all_features.vertex.85", "deqp_vs_oldeq_random_all_features_vertex_85"),
    ("shaders.random.all_features.vertex.86", "deqp_vs_oldeq_random_all_features_vertex_86"),
    ("shaders.random.all_features.vertex.91", "deqp_vs_oldeq_random_all_features_vertex_91"),
    ("shaders.random.all_features.vertex.95", "deqp_constrnd_atan_const_vs"),
    ("shaders.random.all_features.vertex.97", "deqp_vs_oldeq_random_all_features_vertex_97"),
    ("shaders.random.basic_expression.vertex.16", "deqp_halfswap_rest_c8_bexpr_vertex_16"),
    ("shaders.random.basic_expression.vertex.19", "deqp_attrnum_be_v19"),
    ("shaders.random.basic_expression.vertex.28", "deqp_vs_oldeq_random_basic_expression_vertex_28"),
    ("shaders.random.basic_expression.vertex.32", "deqp_halfswap_c1_bexpr_vertex_32"),
    ("shaders.random.basic_expression.vertex.48", "deqp_cfoldr1_expr_vs48"),
    ("shaders.random.basic_expression.vertex.49", "deqp_misc2_attrnum_dead_attrs"),
    ("shaders.random.basic_expression.vertex.55", "deqp_vs_oldeq_random_basic_expression_vertex_55"),
    ("shaders.random.basic_expression.vertex.75", "deqp_vs_oldeq_random_basic_expression_vertex_75"),
    ("shaders.random.basic_expression.vertex.96", "deqp_vs_oldeq_random_basic_expression_vertex_96"),
    ("shaders.random.comparison_ops.vertex.17", "deqp_cfoldr1_cmp_vs17"),
    ("shaders.random.comparison_ops.vertex.18", "deqp_vs_reduce_cmpops_vs18"),
    ("shaders.random.comparison_ops.vertex.37", "deqp_vs_oldeq_random_comparison_ops_vertex_37"),
    ("shaders.random.comparison_ops.vertex.6", "deqp_cfoldr1_cmp_vs6"),
    ("shaders.random.conditionals.vertex.12", "deqp_kfold_k2_chain_cond_vs"),
    ("shaders.random.conditionals.vertex.2", "deqp_cfold2_random_mixed_inot"),
    ("shaders.random.conditionals.vertex.20", "deqp_c1_vredchain_rnd_conditionals_vertex_20"),
    ("shaders.random.conditionals.vertex.31", "deqp_vs_oldeq_random_conditionals_vertex_31"),
    ("shaders.random.conditionals.vertex.32", "deqp_vs_oldeq_random_conditionals_vertex_32"),
    ("shaders.random.conditionals.vertex.38", "deqp_vs_oldeq_random_conditionals_vertex_38"),
    ("shaders.random.conditionals.vertex.39", "deqp_vs_oldeq_random_conditionals_vertex_39"),
    ("shaders.random.conditionals.vertex.40", "deqp_vs_oldeq_random_conditionals_vertex_40"),
    ("shaders.random.conditionals.vertex.41", "deqp_vs_oldeq_random_conditionals_vertex_41"),
    ("shaders.random.conditionals.vertex.6", "deqp_ctrlres_vs_nested_bool"),
    ("shaders.random.conditionals.vertex.63", "deqp_vs_oldeq_random_conditionals_vertex_63"),
    ("shaders.random.conditionals.vertex.65", "deqp_vs_reduce_cond_vs65"),
    ("shaders.random.conditionals.vertex.72", "deqp_vs_oldeq_random_conditionals_vertex_72"),
    ("shaders.random.conditionals.vertex.75", "deqp_vs_oldeq_random_conditionals_vertex_75"),
    ("shaders.random.conditionals.vertex.76", "deqp_vs_reduce_cond_vs76"),
    ("shaders.random.conditionals.vertex.84", "deqp_vs_oldeq_random_conditionals_vertex_84"),
    ("shaders.random.conditionals.vertex.86", "deqp_vs_reduce_cond_vs86"),
    ("shaders.random.conditionals.vertex.88", "deqp_c1_vredchain_rnd_conditionals_vertex_88"),
    ("shaders.random.conditionals.vertex.93", "deqp_vs_oldeq_random_conditionals_vertex_93"),
    ("shaders.random.conditionals.vertex.94", "deqp_c1_vredchain_rnd_conditionals_vertex_94"),
    ("shaders.random.conditionals.vertex.97", "deqp_vs_oldeq_random_conditionals_vertex_97"),
];

/// The cases snir-map-vertex found Mesa's words on the old path at 7bc781a11:
/// groups (b) `matrix.mul.dynamic_highp_*`, (f) `sign.{lowp,mediump}_*`, (g)
/// `asin`/`acos`, the bvec4 pair of (h) `binary_operator.{equal,not_equal}.bvec4`,
/// and `random.all_features.vertex.{45,90}`. Each is in [`CASES`] or in [`REFUSED`].
const SNIR_MAP_VERTEX: &[&str] = &[
    "shaders.matrix.mul.dynamic_highp_mat2_vec2_vertex",
    "shaders.matrix.mul.dynamic_highp_mat3_vec3_vertex",
    "shaders.matrix.mul.dynamic_highp_mat4_vec4_vertex",
    "shaders.operator.angle_and_trigonometry.acos.highp_float_vertex",
    "shaders.operator.angle_and_trigonometry.acos.highp_vec2_vertex",
    "shaders.operator.angle_and_trigonometry.acos.highp_vec3_vertex",
    "shaders.operator.angle_and_trigonometry.acos.highp_vec4_vertex",
    "shaders.operator.angle_and_trigonometry.acos.mediump_float_vertex",
    "shaders.operator.angle_and_trigonometry.acos.mediump_vec2_vertex",
    "shaders.operator.angle_and_trigonometry.acos.mediump_vec3_vertex",
    "shaders.operator.angle_and_trigonometry.acos.mediump_vec4_vertex",
    "shaders.operator.angle_and_trigonometry.asin.highp_float_vertex",
    "shaders.operator.angle_and_trigonometry.asin.highp_vec2_vertex",
    "shaders.operator.angle_and_trigonometry.asin.highp_vec3_vertex",
    "shaders.operator.angle_and_trigonometry.asin.highp_vec4_vertex",
    "shaders.operator.angle_and_trigonometry.asin.mediump_float_vertex",
    "shaders.operator.angle_and_trigonometry.asin.mediump_vec2_vertex",
    "shaders.operator.angle_and_trigonometry.asin.mediump_vec3_vertex",
    "shaders.operator.angle_and_trigonometry.asin.mediump_vec4_vertex",
    "shaders.operator.binary_operator.equal.bvec4_vertex",
    "shaders.operator.binary_operator.not_equal.bvec4_vertex",
    "shaders.operator.common_functions.sign.lowp_float_vertex",
    "shaders.operator.common_functions.sign.lowp_vec2_vertex",
    "shaders.operator.common_functions.sign.lowp_vec3_vertex",
    "shaders.operator.common_functions.sign.lowp_vec4_vertex",
    "shaders.operator.common_functions.sign.mediump_float_vertex",
    "shaders.operator.common_functions.sign.mediump_vec2_vertex",
    "shaders.operator.common_functions.sign.mediump_vec3_vertex",
    "shaders.operator.common_functions.sign.mediump_vec4_vertex",
    "shaders.random.all_features.vertex.45",
    "shaders.random.all_features.vertex.90",
];

/// Of [`SNIR_MAP_VERTEX`], the cases the old path refuses at this tip, with the
/// reference of their program. 3cd91ea23 (vsfold, after 7bc781a11) refuses
/// both at the guard `vs_fold_differs` of `src/shaderc/online/mali/nir/steps.rs`
/// ("control flow (if, a loop, a return before the end) is not lowered yet"),
/// which `tests/mali_deqp_e/mali_deqp_vsfold.rs` asserts.
const REFUSED: &[(&str, &str)] = &[
    ("shaders.random.all_features.vertex.45", "deqp_vsfold_all_features_vertex_45"),
    ("shaders.random.all_features.vertex.90", "deqp_vsfold_all_features_vertex_90"),
];

/// The prefix of this test's own references.
const PREFIX: &str = "deqp_vs_oldeq_";

/// Every program of [`CASES`] is byte-equal to Mesa's.
#[test]
fn pinned_cases() {
    let mut refs: Vec<&str> = CASES.iter().map(|&(_, r)| r).collect();
    refs.sort();
    refs.dedup();
    for r in refs {
        mali_ref::assert_matches(r);
    }
}

/// Each case snir-map-vertex named is pinned or left out with its reason; a
/// left-out one that compiles to Mesa's words is printed, to be moved to
/// [`CASES`].
#[test]
fn snir_map_vertex() {
    for t in SNIR_MAP_VERTEX {
        let pinned = CASES.iter().any(|&(c, _)| c == *t);
        let refused = REFUSED.iter().find(|&&(c, _)| c == *t);
        assert!(pinned != refused.is_some(), "{t}: pinned and left out, or neither");
        if let Some(&(_, r)) = refused {
            if matches!(mali_ref::outcome(r), Ok(d) if d.is_empty()) {
                println!("{t}: {r} compiles byte-equal now; move it to CASES");
            }
        }
    }
}

/// The contract of every `deqp_vs_oldeq_*` reference
/// (`mali_ref::assert_contract`): each is a row of [`CASES`].
#[test]
fn contract() {
    let own: Vec<&str> = CASES.iter().map(|&(_, r)| r).filter(|r| r.starts_with(PREFIX)).collect();
    mali_ref::assert_contract(PREFIX, &own, &[]);
}
