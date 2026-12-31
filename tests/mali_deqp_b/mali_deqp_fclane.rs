// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane_*` (plan #387, item
//! fclane-ref, `docs/notes/mali-deqp-fclane.md`): one reference per colour
//! shape of the dEQP-GLES2 fragment shaders whose first refusal is
//! `a gl_FragColor lane other than the varying's own lane or a constant`
//! (821 cases at `9ac31f30`, HOST-ONLY count). `tests/mali_ref` does the
//! compare; the references were drawn with `--uniform-values`
//! (`tools/mali/deqp_ref.sh --instrument shim`, the command is in the note).
//!
//! Ten references are byte-equal ([`LOWERED`]): mechanisms A, B and D's
//! `tex_coord_ramp` of `docs/notes/mali-fclane-lowering.md` (plan #387,
//! item fclane-lower-1). Those of [`SNIR_LOWERED`] are byte-equal on the
//! shader NIR path (`cfg(mali_snir)`, the default Mali build) too; the old
//! walks (`mali-old-walks`) refuse them, so their tests are ignored there
//! alone. For a shape a build refuses,
//! the lowering step that lifts a shape moves it to [`LOWERED`] (or [`DIFFERS`]
//! when it compiles with other words than Mesa's) in the same commit, drops
//! the `#[ignore]` and runs the compare.
//! `contract` checks every `deqp_fclane_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] (and on the shader
//! NIR path [`SNIR_LOWERED`]) stays byte-equal, each of
//! [`DIFFERS`] keeps compiling, and every other one compiles or is refused as a
//! gap, never a back-end defect or a panic.
//! Shapes whose reference `gl_ref.py`
//! cannot draw (a `structType` uniform of the `uniform_api` cases) have none:
//! see the note. `mat_cols_sum` and `mat_elem_pairs` were drawn again with
//! `--mat-columns` (their vertex shader's `a_coords` after a matrix
//! attribute took the matrix's second column's location without it).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fclane::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fclane_` prefix: each has a byte-compare test below.
const LOWERED: &[&str] = &[
    /* plan #402 lower-fsunif-rest: a product of compares of int and bool
     * uniforms, one `iand` tree (nir_fs.rs `Fs::bool_product`) */
    "bcast_compare_bool",
    "bcast_compare_int",
    /* plan #387 mali-train-5d, step F2C-1: the select chain over a `vec4`
     * array's elements, one compare of one `fmax` tree (nir_fs.rs
     * `Fs::chain_product`, docs/notes/mali-fcf2c-lowering.md 10) */
    "bcast_compare_array",
    /* Plan #387 mali-train-5d, step F2C-5: dEQP's `multiple_basic` check,
     * a float, an ivec3, a mat3 and a bvec2 compare in one product
     * (nir_fs.rs `Fs::mix_product`). */
    "bcast_compare_float",
    /* Plan #387 mali-train-5d, step F2C-7: the integer constant expression
     * `5-1 + 2*3 - 9/3` folded (nir_fs.rs `Fs::idiv` of two constants). */
    "bcast_const",
    /* plan #494 fix-fs-ffma2: a constant matrix plus or minus a highp
     * float, its columns summed: the zero lanes folded once the sums are
     * scalar, `fadd(a, fadd(a, b))` as `ffma(a, 2.0, b)` and `a + a + a + a`
     * as `fmul(a, 4.0)` (nir_fs/fold.rs `Fs::scalar_sums`) */
    "mat4_swz_sum",
    "mat_cols_sum",
    "mat_elem_pairs",
    "mat_vec_lanes",
    "op_pair_xyz",
    "op_pair_xyzw",
    "op_pair_yz",
    "struct_fields",
    "tex_coord_ramp",
    "tex_zw_lane",
    "varying_merged",
];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] = &["op_pair_other", "op_pair_x", "rnd_vec4", "vec3_local"];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

#[test]
fn bcast_compare_array() {
    mali_ref::assert_matches("deqp_fclane_bcast_compare_array");
}

#[test]
fn bcast_compare_bool() {
    mali_ref::assert_matches("deqp_fclane_bcast_compare_bool");
}

#[test]
fn bcast_compare_float() {
    mali_ref::assert_matches("deqp_fclane_bcast_compare_float");
}

#[test]
fn bcast_compare_int() {
    mali_ref::assert_matches("deqp_fclane_bcast_compare_int");
}

#[test]
fn bcast_const() {
    mali_ref::assert_matches("deqp_fclane_bcast_const");
}

#[test]
fn mat4_swz_sum() {
    mali_ref::assert_matches("deqp_fclane_mat4_swz_sum");
}

#[test]
fn mat_cols_sum() {
    mali_ref::assert_matches("deqp_fclane_mat_cols_sum");
}

#[test]
fn mat_elem_pairs() {
    mali_ref::assert_matches("deqp_fclane_mat_elem_pairs");
}

#[test]
fn mat_vec_lanes() {
    mali_ref::assert_matches("deqp_fclane_mat_vec_lanes");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn op_pair_other() {
    mali_ref::assert_matches("deqp_fclane_op_pair_other");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn op_pair_x() {
    mali_ref::assert_matches("deqp_fclane_op_pair_x");
}

#[test]
fn op_pair_xyz() {
    mali_ref::assert_matches("deqp_fclane_op_pair_xyz");
}

#[test]
fn op_pair_xyzw() {
    mali_ref::assert_matches("deqp_fclane_op_pair_xyzw");
}

#[test]
fn op_pair_yz() {
    mali_ref::assert_matches("deqp_fclane_op_pair_yz");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn rnd_vec4() {
    mali_ref::assert_matches("deqp_fclane_rnd_vec4");
}

#[test]
fn struct_fields() {
    mali_ref::assert_matches("deqp_fclane_struct_fields");
}

#[test]
fn tex_coord_ramp() {
    mali_ref::assert_matches("deqp_fclane_tex_coord_ramp");
}

#[test]
fn tex_zw_lane() {
    mali_ref::assert_matches("deqp_fclane_tex_zw_lane");
}

#[test]
fn varying_merged() {
    mali_ref::assert_matches("deqp_fclane_varying_merged");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn vec3_local() {
    mali_ref::assert_matches("deqp_fclane_vec3_local");
}

/// The contract of every `deqp_fclane_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fclane_", &lowered(), DIFFERS);
}
