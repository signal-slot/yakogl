// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_misc_*` (plan #377, family misc: the small
//! refusals — comparison forms, the mediump/lowp vertex `mat4 * mat4` over 32
//! work registers, mediump `gl_FragCoord.z`, the factored constant matrix
//! products, an invariant `gl_Position`; see `docs/notes/mali-deqp-misc.md`).
//! One test per reference. Nine compile byte-equal and run: `cmp_fne_hp`,
//! `cmp_ine0_hp`, `cmp_notequal_vec2`, the four `constmat_*`, `fragcoord_xyz`
//! and `invariant_position` (a copy, which has no arithmetic to keep exact).
//! The two `spill_*` compile with other words than Mesa's ([`DIFFERS`]), each
//! test ignored with its difference quoted. `contract` checks every
//! `deqp_misc_*` reference on disk (`mali_ref::assert_contract`): [`DIFFERS`]
//! keeps compiling, and every other one compiles or is refused as a gap, never
//! a back-end defect or a panic.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_misc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn misc_cmp_fne_hp() {
    mali_ref::assert_matches("deqp_misc_cmp_fne_hp");
}

#[test]
fn misc_cmp_ine0_hp() {
    mali_ref::assert_matches("deqp_misc_cmp_ine0_hp");
}

/// Drawn with `--uniform-values`: the FAU word of the bool `ref_out0` is
/// Mesa's true, `ffffffff`.
#[test]
fn misc_cmp_notequal_vec2() {
    mali_ref::assert_matches("deqp_misc_cmp_notequal_vec2");
}

#[test]
fn misc_constmat_mat2_highp() {
    mali_ref::assert_matches("deqp_misc_constmat_mat2_highp");
}

#[test]
fn misc_constmat_mat2_mediump() {
    mali_ref::assert_matches("deqp_misc_constmat_mat2_mediump");
}

#[test]
fn misc_constmat_mat4_highp() {
    mali_ref::assert_matches("deqp_misc_constmat_mat4_highp");
}

#[test]
fn misc_constmat_mat4_mediump() {
    mali_ref::assert_matches("deqp_misc_constmat_mat4_mediump");
}

#[test]
fn misc_fragcoord_xyz() {
    mali_ref::assert_matches("deqp_misc_fragcoord_xyz");
}

#[test]
fn misc_invariant_position() {
    mali_ref::assert_matches("deqp_misc_invariant_position");
}

#[test]
#[ignore = "differs: the fp16 product's pairs, of which the column sums read one lane, are not shrunk to it (`nir_opt_shrink_vectors`) and the swizzled sums pair otherwise"]
fn misc_spill_lowp_mat4_mat4() {
    mali_ref::assert_matches("deqp_misc_spill_lowp_mat4_mat4");
}

#[test]
#[ignore = "differs: the fp16 product's pairs, of which the column sums read one lane, are not shrunk to it (`nir_opt_shrink_vectors`) and the swizzled sums pair otherwise"]
fn misc_spill_mediump_mat4_mat4() {
    mali_ref::assert_matches("deqp_misc_spill_mediump_mat4_mat4");
}

/// The ignored references that compile with other words than Mesa's: the
/// mediump and lowp `mat4 * mat4` (the vertex walk's fp16 pairs of every
/// column word since plan #377's spike-unitype-rest, no longer over 32 work
/// registers; the flat `.v4` with its 1.0 is Mesa's).
const DIFFERS: &[&str] = &["deqp_misc_spill_lowp_mat4_mat4", "deqp_misc_spill_mediump_mat4_mat4"];

/// The contract of every `deqp_misc_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_misc_", &[], DIFFERS);
}
