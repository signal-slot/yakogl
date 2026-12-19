// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the `tools/mali/testdata/deqp_t4gap_*` references: the
//! Mesa 26.2.1 references that a step of `docs/notes/mali-lowering-schedule.md`
//! section 5.5a (Train 4) lacked (plan #387 item `train4-refgaps`,
//! `docs/notes/mali-train4-refs.md`). Each is drawn on Mesa 26.2.1's G610
//! drm-shim with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`.
//!
//! All ten are `load_mat3` shapes (train 4 commit 4, `mali-highpfs-lowering.md`
//! L3): the vertex half of nine `_vertex` cases of
//! `dEQP-GLES2.functional.shaders.conversions.*` that the design pinned only
//! for three, and `shaders.linkage.varying_type_mat3`. The case name is the
//! reference's name without `highpfs_l3_` and `_vs`
//! (`docs/notes/mali-train4-refs.md` has the table).
//!
//! `contract` checks every `deqp_t4gap_*` reference on disk
//! (`mali_ref::assert_contract_with`): each of [`LOWERED`] stays
//! byte-equal, each of [`DIFFERS`] (compiles with other words than Mesa's)
//! keeps compiling, and every other one compiles or is refused as a gap,
//! never a back-end defect or a panic. The step that makes one byte-equal
//! drops the test's `#[ignore]` and moves it to [`LOWERED`] in the same
//! commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_t4gap
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Byte-equal since plan #336's t4gap-diff-1: the fragment `isOk` of a
/// `mat3` varying converts column 1's lanes in `VAR1` as one pair, pairs
/// its x and y over their `vec2` (nir_fs/vector16.rs `convert_inputs16`,
/// `straddle16`) and folds `all(lessThanEqual(diff, vec3(eps)))` into
/// `FMAX`es and one compare (nir_fs/vector16.rs `fold_fge_and16`).
const LOWERED: &[&str] =
    &["highpfs_l3_ivec3_ivec3_ivec3_to_mat3_vs", "highpfs_l3_mat2_to_mat3_vs", "highpfs_l3_mat4_to_mat3_vs"];

/// Compile with other words than Mesa's: the four `bool` conversions in
/// the vertex shader's `vs.varying` (Mesa narrows each `bool(x)` to fp16
/// first, `FCMP_OR.v2f16.ne`, `S16_TO_S32`, `CSEL.u32.eq`; ours compares at
/// fp32); `int_to_mat3` and `bool_to_mat3` in the fragment shader's lanes
/// the link made constant (Mesa pairs `vec2(x, 0.0)`, `U16_TO_U32`); and
/// `varying_type_mat3`, whose loads Mesa issues before the first column's
/// arithmetic.
const DIFFERS: &[&str] = &[
    "highpfs_l3_bool_bvec2_int_vec4_bool_to_mat3_vs",
    "highpfs_l3_bool_float_int_vec2_bool_bvec2_float_to_mat3_vs",
    "highpfs_l3_bool_to_mat3_vs",
    "highpfs_l3_float_bvec4_ivec2_bool_bool_to_mat3_vs",
    "highpfs_l3_int_to_mat3_vs",
    "highpfs_l3_varying_type_mat3",
    "highpfs_l3_vec2_ivec2_float_float_int_bool_bool_to_mat3_vs",
];

fn reference(name: &str) -> mali_ref::Reference {
    mali_ref::Reference::load(&format!("deqp_t4gap_{name}"))
}

fn differences(name: &str) -> Result<Vec<String>, String> {
    let r = reference(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_members(&r, &pair, false))
}

fn assert_matches(name: &str) {
    let d = differences(name).unwrap_or_else(|e| panic!("deqp_t4gap_{name}: the pair is refused: {e}"));
    assert!(d.is_empty(), "deqp_t4gap_{name}: differs from its reference:\n{}", d.join("\n"));
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: the vertex shader's bool conversions (see DIFFERS)"]
fn highpfs_l3_bool_bvec2_int_vec4_bool_to_mat3_vs() {
    assert_matches("highpfs_l3_bool_bvec2_int_vec4_bool_to_mat3_vs");
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: the vertex shader's bool conversions (see DIFFERS)"]
fn highpfs_l3_bool_float_int_vec2_bool_bvec2_float_to_mat3_vs() {
    assert_matches("highpfs_l3_bool_float_int_vec2_bool_bvec2_float_to_mat3_vs");
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: the vertex shader's bool conversion and the fragment's linked constant lanes (see DIFFERS)"]
fn highpfs_l3_bool_to_mat3_vs() {
    assert_matches("highpfs_l3_bool_to_mat3_vs");
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: the vertex shader's bool conversions (see DIFFERS)"]
fn highpfs_l3_float_bvec4_ivec2_bool_bool_to_mat3_vs() {
    assert_matches("highpfs_l3_float_bvec4_ivec2_bool_bool_to_mat3_vs");
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: the fragment shader's linked constant lanes (see DIFFERS)"]
fn highpfs_l3_int_to_mat3_vs() {
    assert_matches("highpfs_l3_int_to_mat3_vs");
}

/// Byte-equal ([`LOWERED`]; train 4 commit 4, `load_mat3` L3).
#[test]
fn highpfs_l3_ivec3_ivec3_ivec3_to_mat3_vs() {
    assert_matches("highpfs_l3_ivec3_ivec3_ivec3_to_mat3_vs");
}

/// Byte-equal ([`LOWERED`]; train 4 commit 4, `load_mat3` L3).
#[test]
fn highpfs_l3_mat2_to_mat3_vs() {
    assert_matches("highpfs_l3_mat2_to_mat3_vs");
}

/// Byte-equal ([`LOWERED`]; train 4 commit 4, `load_mat3` L3).
#[test]
fn highpfs_l3_mat4_to_mat3_vs() {
    assert_matches("highpfs_l3_mat4_to_mat3_vs");
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: Mesa issues the loads before column 0's arithmetic (see DIFFERS)"]
fn highpfs_l3_varying_type_mat3() {
    assert_matches("highpfs_l3_varying_type_mat3");
}

/// Compiles and differs ([`DIFFERS`]; train 4 commit 4, `load_mat3` L3).
#[test]
#[ignore = "differs: the vertex shader's bool conversions (see DIFFERS)"]
fn highpfs_l3_vec2_ivec2_float_float_int_bool_bool_to_mat3_vs() {
    assert_matches("highpfs_l3_vec2_ivec2_float_float_int_bool_bool_to_mat3_vs");
}

/// The contract of every `deqp_t4gap_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_t4gap_", LOWERED, DIFFERS, |name| {
        differences(name.strip_prefix("deqp_t4gap_").unwrap_or(name))
    });
}
