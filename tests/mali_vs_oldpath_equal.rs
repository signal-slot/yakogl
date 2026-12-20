// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Pins the dEQP-GLES2 vertex cases that are not-pass on the OK3572-C at
//! 02d37ba7 (`tools/cts/log/*-ok3572-gles2-*-02d37ba7/cases.tsv`) and that
//! the OLD (default) path already compiles to Mesa 26.2.1's words, vertex
//! and fragment stage (plan #494 item pin-vs-oldpath-equal). No compiler code
//! changes: this guards equality that is there.
//!
//! Measured with `tools/mali/deqp-host-measure.sh --cases` and
//! `tools/mali/corpus_diff.py` (gather, ref, measure) over the not-pass
//! vertex cases: every program whose old-path words equal a fresh Mesa
//! reference is pinned. Two lists:
//!
//! - `NEW`: the programs no existing reference pinned; one `deqp_vs_oldeq_<case>`
//!   reference each (`tools/mali/deqp_ref.sh --instrument shim`). The name is
//!   the shortest case of the program without `shaders.` (a `uniform_api` case
//!   is `functional.uniform_api...`) and without the `_vertex` tail.
//! - `ELSEWHERE`: the programs another test's reference already holds. Some of
//!   those tests only compare `refused_or_equal`, or keep the reference in a
//!   `DIFFERS` list, so equality is asserted here by name.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_oldpath_equal
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// References made for this test, byte-equal to Mesa's (`deqp_vs_oldeq_` +).
const NEW: &[&str] = &[
    "indexing_matrix_subscript_mat2_dynamic_loop_write_static_loop_read",
    "indexing_matrix_subscript_mat2_dynamic_loop_write_static_read",
    "indexing_matrix_subscript_mat2_static_loop_write_static_loop_read",
    "indexing_matrix_subscript_mat3_dynamic_loop_write_static_loop_read",
    "indexing_matrix_subscript_mat3_dynamic_loop_write_static_read",
    "indexing_matrix_subscript_mat3_static_loop_write_static_loop_read",
    "indexing_matrix_subscript_mat4_dynamic_loop_write_dynamic_read",
    "indexing_matrix_subscript_mat4_dynamic_loop_write_static_loop_read",
    "indexing_matrix_subscript_mat4_dynamic_loop_write_static_read",
    "indexing_matrix_subscript_mat4_static_loop_write_static_loop_read",
    "indexing_matrix_subscript_mat4_static_loop_write_static_read",
    "indexing_tmp_array_vec2_dynamic_loop_write_dynamic_read",
    "indexing_tmp_array_vec2_dynamic_loop_write_static_read",
    "indexing_tmp_array_vec2_static_loop_write_dynamic_read",
    "indexing_tmp_array_vec2_static_loop_write_static_loop_read",
    "indexing_tmp_array_vec2_static_loop_write_static_read",
    "indexing_tmp_array_vec4_dynamic_loop_write_static_read",
    "indexing_tmp_array_vec4_static_loop_write_dynamic_read",
    "indexing_vector_subscript_vec2_static_loop_subscript_write_static_subscript_read",
    "matrix_mul_const_lowp_mat2_vec2",
    "matrix_mul_const_mediump_mat3_vec3",
    "matrix_mul_const_mediump_mat4_vec4",
    "matrix_mul_dynamic_lowp_mat4_vec4",
    "matrix_mul_dynamic_mediump_mat2_vec2",
    "matrix_mul_dynamic_mediump_mat3_vec3",
    "matrix_mul_uniform_lowp_mat2_vec2",
    "matrix_mul_uniform_mediump_mat2_vec2",
    "operator_angle_and_trigonometry_radians_mediump_vec2",
    "random_all_features_vertex_29",
    "random_all_features_vertex_34",
    "random_all_features_vertex_37",
    "random_all_features_vertex_4",
    "random_all_features_vertex_41",
    "random_all_features_vertex_46",
    "random_all_features_vertex_48",
    "random_all_features_vertex_60",
    "random_all_features_vertex_61",
    "random_all_features_vertex_74",
    "random_all_features_vertex_75",
    "random_all_features_vertex_8",
    "random_all_features_vertex_85",
    "random_all_features_vertex_86",
    "random_all_features_vertex_91",
    "random_all_features_vertex_97",
    "random_basic_expression_vertex_28",
    "random_basic_expression_vertex_55",
    "random_basic_expression_vertex_75",
    "random_basic_expression_vertex_96",
    "random_comparison_ops_vertex_37",
    "random_conditionals_vertex_31",
    "random_conditionals_vertex_32",
    "random_conditionals_vertex_38",
    "random_conditionals_vertex_39",
    "random_conditionals_vertex_40",
    "random_conditionals_vertex_41",
    "random_conditionals_vertex_63",
    "random_conditionals_vertex_72",
    "random_conditionals_vertex_75",
    "random_conditionals_vertex_84",
    "random_conditionals_vertex_93",
    "random_conditionals_vertex_97",
    "uniform_api_value_initial_get_uniform_array_in_struct_sampler2d_samplercube",
    "uniform_api_value_initial_get_uniform_nested_structs_arrays_sampler2d_samplercube",
    "uniform_api_value_initial_get_uniform_struct_in_array_sampler2d_samplercube",
];

/// References of other tests, byte-equal to Mesa's, asserted here.
const ELSEWHERE: &[&str] = &[
    "deqp_arith_op_angle_tan_vs_mediump",
    "deqp_arith_op_bool_all_vs_none",
    "deqp_arith_op_common_ceil_vs_mediump",
    "deqp_arith_op_common_clamp_vs_mediump",
    "deqp_arith_op_common_max_vs_mediump",
    "deqp_arith_op_common_min_vs_mediump",
    "deqp_arith_op_common_sign_vs_mediump",
    "deqp_arith_op_exponential_log_vs_mediump",
    "deqp_arith_random_fsin_vs_none",
    "deqp_c1_vceilsign_ceil_lowp_float",
    "deqp_c1_vceilsign_ceil_lowp_vec2",
    "deqp_c1_vceilsign_ceil_lowp_vec3",
    "deqp_c1_vceilsign_ceil_lowp_vec4",
    "deqp_c1_vceilsign_ceil_mediump_vec2",
    "deqp_c1_vceilsign_ceil_mediump_vec3",
    "deqp_c1_vceilsign_sign_lowp_float",
    "deqp_c1_vceilsign_sign_lowp_vec2",
    "deqp_c1_vceilsign_sign_lowp_vec3",
    "deqp_c1_vceilsign_sign_lowp_vec4",
    "deqp_c1_vceilsign_sign_mediump_vec2",
    "deqp_c1_vceilsign_sign_mediump_vec3",
    "deqp_c1_vminmax_clamp_lowp_float",
    "deqp_c1_vminmax_max_lowp_float",
    "deqp_c1_vminmax_min_lowp_float",
    "deqp_c1_vredbool_all_bvec4",
    "deqp_c1_vredbool_any_bvec2",
    "deqp_c1_vredbool_any_bvec4",
    "deqp_c1_vredbool_eq_bvec4",
    "deqp_c1_vredbool_ne_bvec4",
    "deqp_c1_vredchain_eq_highp_ivec2",
    "deqp_c1_vredchain_eq_highp_ivec3",
    "deqp_c1_vredchain_eq_highp_ivec4",
    "deqp_c1_vredchain_eq_highp_vec2",
    "deqp_c1_vredchain_eq_highp_vec3",
    "deqp_c1_vredchain_eq_highp_vec4",
    "deqp_c1_vredchain_eq_lowp_ivec2",
    "deqp_c1_vredchain_eq_lowp_ivec3",
    "deqp_c1_vredchain_eq_lowp_ivec4",
    "deqp_c1_vredchain_eq_lowp_vec2",
    "deqp_c1_vredchain_eq_lowp_vec3",
    "deqp_c1_vredchain_eq_lowp_vec4",
    "deqp_c1_vredchain_eq_mediump_ivec2",
    "deqp_c1_vredchain_eq_mediump_ivec3",
    "deqp_c1_vredchain_eq_mediump_ivec4",
    "deqp_c1_vredchain_eq_mediump_vec2",
    "deqp_c1_vredchain_eq_mediump_vec3",
    "deqp_c1_vredchain_eq_mediump_vec4",
    "deqp_c1_vredchain_ne_highp_ivec2",
    "deqp_c1_vredchain_ne_highp_ivec3",
    "deqp_c1_vredchain_ne_highp_ivec4",
    "deqp_c1_vredchain_ne_highp_vec2",
    "deqp_c1_vredchain_ne_highp_vec3",
    "deqp_c1_vredchain_ne_highp_vec4",
    "deqp_c1_vredchain_ne_lowp_ivec2",
    "deqp_c1_vredchain_ne_lowp_ivec3",
    "deqp_c1_vredchain_ne_lowp_ivec4",
    "deqp_c1_vredchain_ne_lowp_vec2",
    "deqp_c1_vredchain_ne_lowp_vec3",
    "deqp_c1_vredchain_ne_lowp_vec4",
    "deqp_c1_vredchain_ne_mediump_ivec2",
    "deqp_c1_vredchain_ne_mediump_ivec3",
    "deqp_c1_vredchain_ne_mediump_ivec4",
    "deqp_c1_vredchain_ne_mediump_vec2",
    "deqp_c1_vredchain_ne_mediump_vec3",
    "deqp_c1_vredchain_ne_mediump_vec4",
    "deqp_c1_vredchain_rnd_conditionals_vertex_20",
    "deqp_c1_vredchain_rnd_conditionals_vertex_88",
    "deqp_c1_vredchain_rnd_conditionals_vertex_94",
    "deqp_cfold2_random_mixed_inot",
    "deqp_cfold2_random_mixed_rsq_inf",
    "deqp_cfold2_zero_operand_inot",
    "deqp_cfold3_idx_mat3_static_static",
    "deqp_cfold3_idx_tmp_vec4_static_static",
    "deqp_cfold3_op_degrees_vec2",
    "deqp_cfold4_idx_mat4_static_dyn",
    "deqp_cfold4_idx_tmp_vec4_dyn_staticloop",
    "deqp_cfold4_idx_vecsub_vec2_component",
    "deqp_cfold4_op_radians_float",
    "deqp_cfoldr1_cmp_vs17",
    "deqp_cfoldr1_cmp_vs6",
    "deqp_cfoldr1_expr_vs48",
    "deqp_colour_rtne_sub_mat3_vs",
    "deqp_constprod_fma_geom_refract_vs",
    "deqp_constprod_fma_trig_acos_vs",
    "deqp_constrnd_atan_const_vs",
    "deqp_cs16_ceil_mediump_vec4",
    "deqp_cs16_sign_mediump_vec4",
    "deqp_ctrlres_vs_nested_bool",
    "deqp_ctrlres_vs_peep_allfeat_10",
    "deqp_fma2_attrmat_highp_mat2_vec2",
    "deqp_fma2_attrmat_highp_mat4_vec4",
    "deqp_fmaloc_fma_atan",
    "deqp_fmaloc_fma_attrmat_vec",
    "deqp_fmares2_k9_asin_mediump_vec3",
    "deqp_fmares_k6_const_lowp_mat3_vec3",
    "deqp_fmares_k6_const_lowp_mat4_vec4",
    "deqp_fmares_k6_const_mediump_mat2_vec2",
    "deqp_fmares_k6_dyn_lowp_mat2_vec2",
    "deqp_fmares_k6_dyn_mediump_mat4_vec4",
    "deqp_fmares_k7_reflect_mediump_float",
    "deqp_fmavs2_trig_acos_highp_vec2",
    "deqp_fmavs2_trig_acos_highp_vec3",
    "deqp_fmavs2_trig_acos_mediump_float",
    "deqp_fmavs2_trig_acos_mediump_vec2",
    "deqp_fmavs2_trig_acos_mediump_vec3",
    "deqp_fmavs2_trig_acos_mediump_vec4",
    "deqp_fmavs2_trig_asin_highp_float",
    "deqp_fmavs2_trig_asin_highp_vec2",
    "deqp_fmavs2_trig_asin_highp_vec3",
    "deqp_fmavs2_trig_asin_mediump_vec2",
    "deqp_fmavs2_trig_asin_mediump_vec4",
    "deqp_fmavs2_trig_atan2_highp_vec3",
    "deqp_fmavs2_trig_atan2_highp_vec4",
    "deqp_fmavs2_trig_atan_highp_vec2",
    "deqp_fmavs2_trig_atan_highp_vec3",
    "deqp_fmavs2_trig_atan_highp_vec4",
    "deqp_fmavs2_trig_refract_highp_vec2_float",
    "deqp_fmavs2_trig_refract_highp_vec3_float",
    "deqp_fmavs2_trig_refract_highp_vec4_float",
    "deqp_fmavs2_trig_refract_mediump_float_float",
    "deqp_fmavs_asin_highp_vec4",
    "deqp_fmavs_atan2_highp_float",
    "deqp_fmavs_mat_dyn_lowp_mat3_vec3",
    "deqp_fmavs_random_allfeat51",
    "deqp_fmavs_reflect_highp_float",
    "deqp_halfswap_c1_bexpr_vertex_32",
    "deqp_halfswap_rest_c8_bexpr_vertex_16",
    "deqp_idxloc_vs_tmp_vec2_dl_sl",
    "deqp_intvalvs_tex_sia6",
    "deqp_ivtex_arrinstruct",
    "deqp_ivtex_nested",
    "deqp_kfold_k2_chain_cond_vs",
    "deqp_kfold_k5_acos_highp_vec4_vs",
    "deqp_kfold_k5_asin_mediump_vs",
    "deqp_loops2_vs_idx_tmp_vec4_dd",
    "deqp_misc2_attrnum_dead_attrs",
    "deqp_misc2_rebalance_random_vs",
    "deqp_precunk_av49",
    "deqp_rebalance_random_vs84",
    "deqp_rest2_attrfold_basic19",
    "deqp_vs16ref_ball_bvec3",
    "deqp_vs16ref_bany_bvec3",
    "deqp_vs_constpair_predec_lowp_mat2",
    "deqp_vs_constpair_predec_mediump_mat2",
    "deqp_vs_constpair_preinc_lowp_mat2",
    "deqp_vs_constpair_preinc_mediump_mat2",
    "deqp_vs_foldfloat_all_features_12",
    "deqp_vs_reduce_cmpops_vs18",
    "deqp_vs_reduce_cond_vs65",
    "deqp_vs_reduce_cond_vs76",
    "deqp_vs_reduce_cond_vs86",
    "deqp_vsatan_atan2_highp_vec2",
    "deqp_vscprod16_degrees_mediump_float",
    "deqp_vscprod_idx_matrix_mat2_static",
    "deqp_vscprod_idx_tmp_vec4_staticloop",
    "deqp_vsfold_all_features_vertex_50",
    "deqp_vskern16_exp",
    "deqp_vskern16_tan_lowp",
];

/// Every program of `NEW` is byte-equal to Mesa's.
#[test]
fn new_programs() {
    for n in NEW {
        mali_ref::assert_matches(&format!("deqp_vs_oldeq_{n}"));
    }
}

/// Every program of `ELSEWHERE` is byte-equal to Mesa's.
#[test]
fn elsewhere_programs() {
    for n in ELSEWHERE {
        mali_ref::assert_matches(n);
    }
}

/// The contract of every `deqp_vs_oldeq_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vs_oldeq_", NEW, &[]);
}
