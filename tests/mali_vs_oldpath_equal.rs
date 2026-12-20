// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Pins the dEQP-GLES2 programs of the VERTEX cases that did not pass on the
//! OK3572-C at 02d37ba7 (`tools/cts/log/*-ok3572-gles2-*-02d37ba7/cases.tsv`)
//! and whose words the old (default) compile path already makes byte-equal to
//! Mesa 26.2.1, vertex and fragment stage, so no new lowering is needed and
//! nothing may move them. Found with `tools/mali/corpus_diff.py` over the
//! programs of those cases (`$DEQP_ES2_PROGRAMS`), the references drawn
//! afresh by `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`
//! (plan #494 item pin-vs-oldpath-equal). A program whose pair another
//! `tests/mali_*` test already pins is not repeated here.
//!
//! One reference per program, `deqp_vs_oldeq_<case>` (the case without
//! `dEQP-GLES2.functional.`, `shaders.` and the dots turned into `_`); the
//! comment beside each name is the case it was taken from.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_oldpath_equal
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Every program here is byte-equal to Mesa's on the old path.
const MATCHED: &[&str] = &[
    "indexing_matrix_subscript_mat2_dynamic_loop_write_static_loop_read_vertex", // shaders.indexing.matrix_subscript.mat2_dynamic_loop_write_static_loop_read_vertex
    "indexing_matrix_subscript_mat2_dynamic_loop_write_static_read_vertex", // shaders.indexing.matrix_subscript.mat2_dynamic_loop_write_static_read_vertex
    "indexing_matrix_subscript_mat2_static_loop_write_static_loop_read_vertex", // shaders.indexing.matrix_subscript.mat2_static_loop_write_static_loop_read_vertex
    "indexing_matrix_subscript_mat3_dynamic_loop_write_static_loop_read_vertex", // shaders.indexing.matrix_subscript.mat3_dynamic_loop_write_static_loop_read_vertex
    "indexing_matrix_subscript_mat3_dynamic_loop_write_static_read_vertex", // shaders.indexing.matrix_subscript.mat3_dynamic_loop_write_static_read_vertex
    "indexing_matrix_subscript_mat3_static_loop_write_static_loop_read_vertex", // shaders.indexing.matrix_subscript.mat3_static_loop_write_static_loop_read_vertex
    "indexing_matrix_subscript_mat4_dynamic_loop_write_dynamic_read_vertex", // shaders.indexing.matrix_subscript.mat4_dynamic_loop_write_dynamic_read_vertex
    "indexing_matrix_subscript_mat4_dynamic_loop_write_static_loop_read_vertex", // shaders.indexing.matrix_subscript.mat4_dynamic_loop_write_static_loop_read_vertex
    "indexing_matrix_subscript_mat4_dynamic_loop_write_static_read_vertex", // shaders.indexing.matrix_subscript.mat4_dynamic_loop_write_static_read_vertex
    "indexing_matrix_subscript_mat4_static_loop_write_static_loop_read_vertex", // shaders.indexing.matrix_subscript.mat4_static_loop_write_static_loop_read_vertex
    "indexing_matrix_subscript_mat4_static_loop_write_static_read_vertex", // shaders.indexing.matrix_subscript.mat4_static_loop_write_static_read_vertex
    "indexing_tmp_array_vec2_dynamic_loop_write_dynamic_read_vertex", // shaders.indexing.tmp_array.vec2_dynamic_loop_write_dynamic_read_vertex
    "indexing_tmp_array_vec2_dynamic_loop_write_static_read_vertex", // shaders.indexing.tmp_array.vec2_dynamic_loop_write_static_read_vertex
    "indexing_tmp_array_vec2_static_loop_write_dynamic_read_vertex", // shaders.indexing.tmp_array.vec2_static_loop_write_dynamic_read_vertex
    "indexing_tmp_array_vec2_static_loop_write_static_loop_read_vertex", // shaders.indexing.tmp_array.vec2_static_loop_write_static_loop_read_vertex
    "indexing_tmp_array_vec2_static_loop_write_static_read_vertex", // shaders.indexing.tmp_array.vec2_static_loop_write_static_read_vertex
    "indexing_tmp_array_vec4_dynamic_loop_write_static_read_vertex", // shaders.indexing.tmp_array.vec4_dynamic_loop_write_static_read_vertex
    "indexing_tmp_array_vec4_static_loop_write_dynamic_read_vertex", // shaders.indexing.tmp_array.vec4_static_loop_write_dynamic_read_vertex
    "indexing_vector_subscript_vec2_static_loop_subscript_write_static_subscript_read_vertex", // shaders.indexing.vector_subscript.vec2_static_loop_subscript_write_static_subscript_read_vertex
    "matrix_mul_const_lowp_mat2_vec2_vertex", // shaders.matrix.mul.const_lowp_mat2_vec2_vertex
    "matrix_mul_const_mediump_mat3_vec3_vertex", // shaders.matrix.mul.const_mediump_mat3_vec3_vertex
    "matrix_mul_const_mediump_mat4_vec4_vertex", // shaders.matrix.mul.const_mediump_mat4_vec4_vertex
    "matrix_mul_dynamic_lowp_mat4_vec4_vertex", // shaders.matrix.mul.dynamic_lowp_mat4_vec4_vertex
    "matrix_mul_dynamic_mediump_mat2_vec2_vertex", // shaders.matrix.mul.dynamic_mediump_mat2_vec2_vertex
    "matrix_mul_dynamic_mediump_mat3_vec3_vertex", // shaders.matrix.mul.dynamic_mediump_mat3_vec3_vertex
    "matrix_mul_uniform_lowp_mat2_vec2_vertex", // shaders.matrix.mul.uniform_lowp_mat2_vec2_vertex
    "matrix_mul_uniform_mediump_mat2_vec2_vertex", // shaders.matrix.mul.uniform_mediump_mat2_vec2_vertex
    "operator_angle_and_trigonometry_radians_mediump_vec2_vertex", // shaders.operator.angle_and_trigonometry.radians.mediump_vec2_vertex
    "random_all_features_vertex_29",                               // shaders.random.all_features.vertex.29
    "random_all_features_vertex_34",                               // shaders.random.all_features.vertex.34
    "random_all_features_vertex_4",                                // shaders.random.all_features.vertex.4
    "random_all_features_vertex_41",                               // shaders.random.all_features.vertex.41
    "random_all_features_vertex_48",                               // shaders.random.all_features.vertex.48
    "random_all_features_vertex_60",                               // shaders.random.all_features.vertex.60
    "random_all_features_vertex_61",                               // shaders.random.all_features.vertex.61
    "random_all_features_vertex_64",                               // shaders.random.all_features.vertex.64
    "random_all_features_vertex_74",                               // shaders.random.all_features.vertex.74
    "random_all_features_vertex_75",                               // shaders.random.all_features.vertex.75
    "random_all_features_vertex_8",                                // shaders.random.all_features.vertex.8
    "random_all_features_vertex_85",                               // shaders.random.all_features.vertex.85
    "random_all_features_vertex_86",                               // shaders.random.all_features.vertex.86
    "random_all_features_vertex_91",                               // shaders.random.all_features.vertex.91
    "random_all_features_vertex_97",                               // shaders.random.all_features.vertex.97
    "random_basic_expression_vertex_28",                           // shaders.random.basic_expression.vertex.28
    "random_basic_expression_vertex_55",                           // shaders.random.basic_expression.vertex.55
    "random_basic_expression_vertex_75",                           // shaders.random.basic_expression.vertex.75
    "random_basic_expression_vertex_96",                           // shaders.random.basic_expression.vertex.96
    "random_comparison_ops_vertex_37",                             // shaders.random.comparison_ops.vertex.37
    "random_conditionals_vertex_31",                               // shaders.random.conditionals.vertex.31
    "random_conditionals_vertex_32",                               // shaders.random.conditionals.vertex.32
    "random_conditionals_vertex_38",                               // shaders.random.conditionals.vertex.38
    "random_conditionals_vertex_39",                               // shaders.random.conditionals.vertex.39
    "random_conditionals_vertex_40",                               // shaders.random.conditionals.vertex.40
    "random_conditionals_vertex_41",                               // shaders.random.conditionals.vertex.41
    "random_conditionals_vertex_63",                               // shaders.random.conditionals.vertex.63
    "random_conditionals_vertex_75",                               // shaders.random.conditionals.vertex.75
    "random_conditionals_vertex_84",                               // shaders.random.conditionals.vertex.84
    "random_conditionals_vertex_93",                               // shaders.random.conditionals.vertex.93
    "random_conditionals_vertex_97",                               // shaders.random.conditionals.vertex.97
    "uniform_api_value_initial_get_uniform_nested_structs_arrays_sampler2D_samplerCube_vertex", // uniform_api.value.initial.get_uniform.nested_structs_arrays.sampler2D_samplerCube_vertex
    "uniform_api_value_initial_get_uniform_struct_in_array_sampler2D_samplerCube_vertex", // uniform_api.value.initial.get_uniform.struct_in_array.sampler2D_samplerCube_vertex
];

/// None compiles with other words than Mesa's.
const DIFFERS: &[&str] = &[];

#[test]
fn programs() {
    for n in MATCHED {
        mali_ref::assert_matches(&format!("deqp_vs_oldeq_{n}"));
    }
}

/// The contract of every `deqp_vs_oldeq_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vs_oldeq_", MATCHED, DIFFERS);
}
