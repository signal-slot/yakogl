// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_vs_constpair_*` (plan #494 item
//! fix-vs-constpair): the vertex shaders of
//! dEQP-GLES2.functional.shaders.matrix.{pre,post}_{increment,decrement}.
//! dynamic_{lowp,mediump}_mat{2,3,4}_vertex, whose colour is
//! `vec4(.., x, 1.0) + vec4(.., y, 0.0)`: an fp16 pair of a computed lane
//! and a constant on both sides of a sum. `vs_alu16`
//! (src/shaderc/online/mali/nir/alu16.rs) refused it as Fp16Inexact; it
//! now builds each side as Mesa's `nir_op_vec2` does, `MKVEC.v2i16` of the
//! computed half and the constant's half read from the FAU (`U16_TO_U32`
//! where the constant is 0.0), with no lane folded.
//!
//! `mat2`'s pre-increment and pre-decrement also need the matrix
//! attribute's columns narrowed where the mediump local copies them
//! (`vs_mat_column16`, `vs_narrow_matrix` in nir/fp16.rs): those are
//! byte-equal to Mesa. The `mat3` and `mat4` references compile, but
//! their column sums are still computed at 32 bits and narrowed after,
//! where Mesa narrows each column's lanes at the load and adds at 16
//! bits: they are listed as differing, and a later change that makes one
//! byte-equal is printed, not a failure.
//!
//! Each shader is dEQP's (its `.license` names the case), drawn with
//! `tools/mali/deqp_ref.sh`. (`post_*_mat2` compiled before this change
//! and has no reference here.)
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_constpair
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Byte-equal to Mesa's.
const LOWERED: &[&str] = &["preinc_lowp_mat2", "preinc_mediump_mat2", "predec_lowp_mat2", "predec_mediump_mat2"];

/// Compile; the words differ from Mesa's (the columns' sums at 32 bits).
const DIFFERS: &[&str] = &[
    "preinc_lowp_mat3",
    "preinc_lowp_mat4",
    "preinc_mediump_mat3",
    "preinc_mediump_mat4",
    "predec_lowp_mat3",
    "predec_lowp_mat4",
    "predec_mediump_mat3",
    "predec_mediump_mat4",
    "postinc_lowp_mat3",
    "postinc_lowp_mat4",
    "postinc_mediump_mat3",
    "postinc_mediump_mat4",
    "postdec_lowp_mat3",
    "postdec_lowp_mat4",
    "postdec_mediump_mat3",
    "postdec_mediump_mat4",
];

#[test]
fn pre_increment_mat2() {
    mali_ref::assert_matches("deqp_vs_constpair_preinc_mediump_mat2");
    mali_ref::assert_matches("deqp_vs_constpair_preinc_lowp_mat2");
}

#[test]
fn pre_decrement_mat2() {
    mali_ref::assert_matches("deqp_vs_constpair_predec_mediump_mat2");
    mali_ref::assert_matches("deqp_vs_constpair_predec_lowp_mat2");
}

/// Every reference of the family: the `mat2` ones byte-equal, the others
/// compiled, none refused.
#[test]
fn family() {
    mali_ref::assert_contract("deqp_vs_constpair_", LOWERED, DIFFERS);
}
