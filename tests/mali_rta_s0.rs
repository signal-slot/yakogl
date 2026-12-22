// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 cases outside `functional.texture`, `functional.fragment_ops`
//! and `functional.shaders` that fail on the OK3572-C at 02d37ba7
//! (`tools/cts/log/*-ok3572-gles2-*-02d37ba7/cases.tsv`) with a yakogl
//! compile or link refusal in the slice's console, and whose programs the
//! OLD (default) path now compiles to Mesa 26.2.1's words, vertex and
//! fragment stage (plan #494 item pin-rta-s0b, group S0 of rt-a-rest). The
//! programs are dEQP-GLES2's text as the host run of
//! `tools/mali/deqp-host-measure.sh --cases` logs it (VK-GL-CTS 93bca01, the
//! G310v2 identity); each has a reference drawn by `tools/mali/deqp_ref.sh
//! --instrument shim` (`tools/mali/testdata/deqp_rtas0_*`). A case of several
//! programs is listed once per program; a program shared by several cases
//! has one reference.
//!
//! Left out: every case with a program the old path at the tip refuses
//! (a `gl_FragColor` lane other than the varying's own lane or a constant:
//! the `sampler2D_samplerCube_both` and `_fragment` cases of
//! `uniform_api.info_query` and `uniform_api.value`, and most
//! `uniform_api.random` cases; a uniform past the FAU's 128 words:
//! `uniform_api.random.21`; a shader of more than 2048 IR values:
//! `uniform_api.random.3`, `.23`, `.79`), `uniform_api.random.6` (the vertex
//! FAU words differ), and the cases whose program dEQP does not log
//! (`flush_finish.*`, `state_query.shader.program_active_uniform_types`,
//! `state_query.shader.uniform_value_sampler`: their programs are pinned by
//! tests/mali_fs_transc_chain.rs, tests/mali_deqp_stateq_uniform_types.rs and
//! tests/mali_deqp_texhighp.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_rta_s0
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const PREFIX: &str = "deqp_rtas0_";

/// Every pinned case and the reference that holds one of its programs.
const CASES: &[(&str, &str)] = &[
    ("dEQP-GLES2.functional.attribute_location.bind.vec2", "deqp_rtas0_attrloc_bind_vec2"),
    ("dEQP-GLES2.functional.attribute_location.bind_time.reattach", "deqp_rtas0_attrloc_reattach"),
    ("dEQP-GLES2.functional.attribute_location.bind_time.reattach", "deqp_rtas0_attrloc_reattach_2"),
    ("dEQP-GLES2.functional.light_amount.10omni", "deqp_rtas0_light_10omni"),
    ("dEQP-GLES2.functional.light_amount.12omni", "deqp_rtas0_light_12omni"),
    ("dEQP-GLES2.functional.light_amount.14omni", "deqp_rtas0_light_14omni"),
    ("dEQP-GLES2.functional.light_amount.16dir", "deqp_rtas0_light_16dir"),
    ("dEQP-GLES2.functional.light_amount.16omni", "deqp_rtas0_light_16omni"),
    ("dEQP-GLES2.functional.uniform_api.info_query.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.info_query.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.info_query.basic_array.mat4_both", "deqp_rtas0_uapi_basic_array_mat4_both"),
    ("dEQP-GLES2.functional.uniform_api.info_query.basic_array.mat4_fragment", "deqp_rtas0_uapi_basic_array_mat4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.info_query.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.info_query.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.info_query.nested_structs_arrays.mat4_mat2_fragment", "deqp_rtas0_uapi_nested_structs_arrays_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.info_query.nested_structs_arrays.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_nested_structs_arrays_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.info_query.struct_in_array.mat4_mat2_both", "deqp_rtas0_uapi_struct_in_array_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.info_query.struct_in_array.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_struct_in_array_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.random.2", "deqp_rtas0_uapi_random_2"),
    ("dEQP-GLES2.functional.uniform_api.random.34", "deqp_rtas0_uapi_random_34"),
    ("dEQP-GLES2.functional.uniform_api.random.50", "deqp_rtas0_uapi_random_50"),
    ("dEQP-GLES2.functional.uniform_api.random.71", "deqp_rtas0_uapi_random_71"),
    ("dEQP-GLES2.functional.uniform_api.random.83", "deqp_rtas0_uapi_random_83"),
    ("dEQP-GLES2.functional.uniform_api.random.97", "deqp_rtas0_uapi_random_97"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_full.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_full.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_full.basic_array.mat4_both", "deqp_rtas0_uapi_basic_array_mat4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_full.basic_array.mat4_fragment", "deqp_rtas0_uapi_basic_array_mat4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_partial.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_partial.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_partial.basic_array.mat4_both", "deqp_rtas0_uapi_basic_array_mat4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.basic_array_assign_partial.basic_array.mat4_fragment", "deqp_rtas0_uapi_basic_array_mat4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.basic_array.mat4_both", "deqp_rtas0_uapi_basic_array_mat4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.basic_array.mat4_fragment", "deqp_rtas0_uapi_basic_array_mat4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.basic_array_first_elem_without_brackets.mat4_both", "deqp_rtas0_uapi_basic_array_mat4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.basic_array_first_elem_without_brackets.mat4_fragment", "deqp_rtas0_uapi_basic_array_mat4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.nested_structs_arrays.mat4_mat2_fragment", "deqp_rtas0_uapi_nested_structs_arrays_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.nested_structs_arrays.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_nested_structs_arrays_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.struct_in_array.mat4_mat2_both", "deqp_rtas0_uapi_struct_in_array_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.get_uniform.struct_in_array.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_struct_in_array_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.basic_array.mat4_both", "deqp_rtas0_uapi_basic_array_mat4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.basic_array.mat4_fragment", "deqp_rtas0_uapi_basic_array_mat4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.nested_structs_arrays.mat4_mat2_fragment", "deqp_rtas0_uapi_nested_structs_arrays_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.nested_structs_arrays.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_nested_structs_arrays_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.struct_in_array.mat4_mat2_both", "deqp_rtas0_uapi_struct_in_array_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_pointer.render.struct_in_array.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_struct_in_array_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.get_uniform.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.get_uniform.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.get_uniform.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.get_uniform.nested_structs_arrays.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_nested_structs_arrays_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.get_uniform.struct_in_array.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_struct_in_array_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.render.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.render.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.render.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.render.nested_structs_arrays.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_nested_structs_arrays_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.assigned.by_value.render.struct_in_array.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_struct_in_array_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.array_in_struct.float_vec4_both", "deqp_rtas0_uapi_init_array_in_struct_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.array_in_struct.float_vec4_fragment", "deqp_rtas0_uapi_init_array_in_struct_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.array_in_struct.mat4_mat2_both", "deqp_rtas0_uapi_init_array_in_struct_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_init_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.array_in_struct.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_init_array_in_struct_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.basic_struct.float_vec4_both", "deqp_rtas0_uapi_init_basic_struct_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.basic_struct.float_vec4_fragment", "deqp_rtas0_uapi_init_basic_struct_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.basic_struct.mat4_mat2_both", "deqp_rtas0_uapi_init_basic_struct_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.basic_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_init_basic_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_init_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_init_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.nested_structs_arrays.float_vec4_both", "deqp_rtas0_uapi_init_nested_structs_arrays_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.nested_structs_arrays.float_vec4_fragment", "deqp_rtas0_uapi_init_nested_structs_arrays_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_both", "deqp_rtas0_uapi_init_nested_structs_arrays_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_fragment", "deqp_rtas0_uapi_init_nested_structs_arrays_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.nested_structs_arrays.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_init_nested_structs_arrays_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.struct_in_array.float_vec4_both", "deqp_rtas0_uapi_init_struct_in_array_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.struct_in_array.float_vec4_fragment", "deqp_rtas0_uapi_init_struct_in_array_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.struct_in_array.mat4_mat2_both", "deqp_rtas0_uapi_init_struct_in_array_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.struct_in_array.mat4_mat2_fragment", "deqp_rtas0_uapi_init_struct_in_array_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.get_uniform.struct_in_array.sampler2D_samplerCube_vertex", "deqp_rtas0_uapi_init_struct_in_array_sampler2d_samplercube_vertex"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.array_in_struct.float_vec4_both", "deqp_rtas0_uapi_init_array_in_struct_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.array_in_struct.float_vec4_fragment", "deqp_rtas0_uapi_init_array_in_struct_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.array_in_struct.mat4_mat2_both", "deqp_rtas0_uapi_init_array_in_struct_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.array_in_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_init_array_in_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.basic_struct.float_vec4_both", "deqp_rtas0_uapi_init_basic_struct_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.basic_struct.float_vec4_fragment", "deqp_rtas0_uapi_init_basic_struct_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.basic_struct.mat4_mat2_both", "deqp_rtas0_uapi_init_basic_struct_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.basic_struct.mat4_mat2_fragment", "deqp_rtas0_uapi_init_basic_struct_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.multiple_nested_structs_arrays.both", "deqp_rtas0_uapi_init_multiple_nested_structs_arrays_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.multiple_nested_structs_arrays.fragment", "deqp_rtas0_uapi_init_multiple_nested_structs_arrays_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.nested_structs_arrays.float_vec4_both", "deqp_rtas0_uapi_init_nested_structs_arrays_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.nested_structs_arrays.float_vec4_fragment", "deqp_rtas0_uapi_init_nested_structs_arrays_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.nested_structs_arrays.mat4_mat2_both", "deqp_rtas0_uapi_init_nested_structs_arrays_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.nested_structs_arrays.mat4_mat2_fragment", "deqp_rtas0_uapi_init_nested_structs_arrays_mat4_mat2_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.struct_in_array.float_vec4_both", "deqp_rtas0_uapi_init_struct_in_array_float_vec4_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.struct_in_array.float_vec4_fragment", "deqp_rtas0_uapi_init_struct_in_array_float_vec4_fragment"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.struct_in_array.mat4_mat2_both", "deqp_rtas0_uapi_init_struct_in_array_mat4_mat2_both"),
    ("dEQP-GLES2.functional.uniform_api.value.initial.render.struct_in_array.mat4_mat2_fragment", "deqp_rtas0_uapi_init_struct_in_array_mat4_mat2_fragment"),
];

/// The reference's pair, compiled, against its expect.json with the struct
/// members' values gl_ref.py set (`deqp_ref.sh` draws with
/// `--uniform-values`, as `tools/mali/corpus_diff.py` compares; most of
/// these programs read struct-member uniforms).
fn outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
}

#[test]
fn pinned_cases_are_mesa_s_words() {
    for &(case, r) in CASES {
        match outcome(r) {
            Ok(d) => assert!(d.is_empty(), "{case} ({r}): differs from its reference:\n{}", d.join("\n")),
            Err(e) => panic!("{case} ({r}): the pair is refused: {e}"),
        }
    }
}

/// Every `deqp_rtas0_*` reference on disk is a row of [`CASES`] and stays
/// byte-equal.
#[test]
fn contract() {
    let mut own: Vec<&str> = CASES.iter().map(|&(_, r)| r).collect();
    own.sort();
    own.dedup();
    mali_ref::assert_contract_with(PREFIX, &own, &[], outcome);
}
