// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_colbig_*` (plan #435, item fcfp16-refs): dEQP's
//! `uniform_api` struct cases with a `mat4` and a `mat2` member, drawn when
//! their fragment colour was refused as "more than 255 vectorised operations
//! and operands" (`FragmentTooLarge`). `tests/mali_ref` does the compare; the
//! struct members' uniforms are set as gl_ref.py set them.
//!
//! `contract` checks every `deqp_colbig_*` reference on disk
//! (`mali_ref::assert_contract_with`): each of [`LOWERED`] stays byte-equal,
//! and one added later compiles or is refused as a gap, never a back-end
//! defect or a panic. Every reference here is byte-equal to Mesa's, and was
//! before plan #494's item fix-ftl-zero-pairs (nir_fs/vector16.rs
//! `pair_members16`), whose own case is `deqp_newtext_ftl_struct_in_array_both`
//! (`tests/mali_deqp_newtext.rs`): they are that change's regression
//! references, the same struct members' check pairs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_colbig
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal to Mesa's, without the `deqp_colbig_`
/// prefix: all of them.
const LOWERED: &[&str] = &[
    "init_get_nested_both",
    "init_render_nested",
    "iq_array_in_struct",
    "iq_nested",
    "iq_struct_in_array",
    "ptr_render_array_in_struct",
];

fn outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, true))
}

/// `deqp_colbig_<name>` compiles to its reference's words.
fn assert_matches(name: &str) {
    let d = outcome(&format!("deqp_colbig_{name}")).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// The contract of every `deqp_colbig_*` reference.
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_colbig_", LOWERED, &[], outcome);
}

/// `uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_both`.
#[test]
fn init_get_nested_both() {
    assert_matches("init_get_nested_both");
}

/// `uniform_api.value.initial.render.nested_structs_arrays.mat4_mat2_fragment`.
#[test]
fn init_render_nested() {
    assert_matches("init_render_nested");
}

/// `uniform_api.info_query.array_in_struct.mat4_mat2_fragment`.
#[test]
fn iq_array_in_struct() {
    assert_matches("iq_array_in_struct");
}

/// `uniform_api.info_query.nested_structs_arrays.mat4_mat2_fragment`.
#[test]
fn iq_nested() {
    assert_matches("iq_nested");
}

/// `uniform_api.info_query.struct_in_array.mat4_mat2_fragment`.
#[test]
fn iq_struct_in_array() {
    assert_matches("iq_struct_in_array");
}

/// `uniform_api.value.assigned.by_pointer.render.array_in_struct.mat4_mat2_fragment`.
#[test]
fn ptr_render_array_in_struct() {
    assert_matches("ptr_render_array_in_struct");
}
