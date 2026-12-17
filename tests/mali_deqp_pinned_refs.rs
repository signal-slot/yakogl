// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! Pins of the Mesa 26.2.1 references the Mali online compiler already
//! matches byte for byte while no other test of `tests/` asserts them
//! (plan #435, item pin-matching-refs). The audit: every
//! `tools/mali/testdata/deqp_*.expect.json` whose name (or, of a family a
//! test compares by `mali_ref::assert_contract`, its suffix) appears
//! nowhere in `tests/` was run through the comparator
//! (`mali_ref::assert_matches`, and `differences_members(.., true)` where
//! the reference's draw set its struct members); the references that match
//! at this tip are pinned here, one test each, so they stay so. A shape
//! this file pins gains a test that names the cause of its refusal: that
//! test takes the reference in the same commit and drops it from here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_pinned_refs
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// [`mali_ref::assert_matches`] of a reference drawn with its struct
/// members set (gl_ref.py's `--uniform-values`, the default of
/// `tools/mali/deqp_ref.sh`): the same compare with `members_set` given to
/// [`mali_ref::differences_members`] in place of its row in `STRUCT_VALUES`.
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `dEQP-GLES2.functional.shaders.random.basic_expression.vertex.19`, the
/// host refusal family `ATTR_FOLD` ("a vertex shader whose attribute
/// numbering waits for a fold"): four attributes stand between foldable
/// globals, and the colour is the folded `e` times the `vec4` of their
/// floats. Both stages Mesa's to the byte.
#[test]
fn rest2_attrfold_basic19() {
    mali_ref::assert_matches("deqp_rest2_attrfold_basic19");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.combined.85`, the
/// host refusal family `VARYLINK` ("two varying lanes of equal value (Mesa's
/// link merges them)"): the varying `j` is a product of folded constants on
/// one branch, `q` on another and a uniform's `vec4` on a third. The link's
/// constant pass and both stages Mesa's to the byte.
#[test]
fn rest2_varylink_equal85() {
    mali_ref::assert_matches("deqp_rest2_varylink_equal85");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.combined.37`, the
/// pair verbatim of `deqp_linkvs_cond37` (`tests/mali_linkvs_cond37.rs`),
/// which draws its own reference under that name: this reference of the
/// `VARYLINK` family (`g` set from a folded vector swizzle and, on one side
/// of an `if`, from a folded `float(q)`) was described there but never
/// asserted. Both stages Mesa's to the byte.
#[test]
fn rest2_varylink_noattr37() {
    mali_ref::assert_matches("deqp_rest2_varylink_noattr37");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.inversesqrt.mediump_vec3_fragment`:
/// the fragment `inversesqrt` of a `mediump vec3`, three lanes at the
/// built-in's exact width and not the four the IR's `comps` holds for it.
#[test]
fn width_inversesqrt_vec3_fs() {
    mali_ref::assert_matches("deqp_width_inversesqrt_vec3_fs");
}

/// `dEQP-GLES2.functional.uniform_api.info_query.struct_in_array.mat4_mat2_fragment`,
/// the host refusal family `COLOUR_TOO_LARGE` ("a fragment colour of more
/// than N vectorised operations"): the colour is the chain of `compare_*`
/// products of the three elements' `mat4` and `mat2` struct members. The
/// draw set every member (`--uniform-values`), so its compare takes the
/// member values here; joining `STRUCT_VALUES` is a change of `mali_ref`.
#[test]
fn colbig_iq_struct_in_array() {
    assert_matches_members("deqp_colbig_iq_struct_in_array");
}
