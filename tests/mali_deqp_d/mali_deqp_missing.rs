// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_missing_<family>_<shape>` (plan #377,
//! item ref-missing): the four dEQP shapes that `families-refresh-2` left out
//! of `tools/mali/testdata/deqp_shapes/index.tsv` (loops `vs_for_constant`,
//! loops `vs_for_uniform`, loops `fs_kept_for`, mixprec `fs_highp_declared`).
//! Each reference is the Mesa 26.2.1 drm-shim reference of an existing pair of
//! the same shape (`deqp_loops_vs_for_const`, `deqp_loops_vs_for_uni`,
//! `deqp_loops_fs_for_uni`, `deqp_mixprec3_hp_vec3_sum`), the same shader
//! bytes and expect.json with only the `trace` name changed. One test per
//! reference; one only the old walks fail is `#[ignore]`d on them. `contract`
//! checks every `deqp_missing_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] and, on the shader NIR
//! path, [`SNIR_LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering that moves one moves its entry in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_missing::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that compile byte-equal, without the `deqp_missing_` prefix:
/// `mixprec_fs_highp_declared` since plan #402's lower-mixprec5 (the whole
/// highp varying packed after the other's read lane, nir_fs.rs `layout`).
const MATCHED: &[&str] = &["loops_vs_for_constant", "mixprec_fs_highp_declared"];

/// The references the old walks compile to other words than their expect.json's: the kept
/// mediump loop's words are Mesa's with the loop cap's (20 words against 17;
/// compared for `deqp_loops_fs_for_uni`, the same pair, in
/// `src/shaderc/online/mali/tests.rs`; the vertex one's 27 against 24, for
/// `deqp_loops_vs_for_uni`).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["loops_fs_kept_for", "loops_vs_for_uniform"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// loops/vs_for_constant: a mediump int `for` with a literal bound in the
/// vertex shader (`loops.for_constant_iterations.basic_mediump_int_vertex`).
#[test]
fn loops_vs_for_constant() {
    mali_ref::assert_matches("deqp_missing_loops_vs_for_constant");
}

/// loops/vs_for_uniform: the same loop bounded by an int uniform
/// (`loops.for_uniform_iterations.basic_mediump_int_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "differs: the kept loop's words are Mesa's with the loop cap's")]
fn loops_vs_for_uniform() {
    mali_ref::assert_matches("deqp_missing_loops_vs_for_uniform");
}

/// loops/fs_kept_for: the same loop in a mediump fragment shader
/// (`loops.for_uniform_iterations.basic_mediump_int_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "differs: the kept loop's words are Mesa's with the loop cap's")]
fn loops_fs_kept_for() {
    mali_ref::assert_matches("deqp_missing_loops_fs_kept_for");
}

/// mixprec/fs_highp_declared: a highp float plus vec3 in a fragment shader
/// whose colour is mediump (`operator.binary_operator.add.highp_float_vec3_fragment`).
#[test]
fn mixprec_fs_highp_declared() {
    mali_ref::assert_matches("deqp_missing_mixprec_fs_highp_declared");
}

/// Byte-equal on the shader NIR path only, the kept loop's pass counter left
/// out (the old walks' [`DIFFERS`]).
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["loops_fs_kept_for", "loops_vs_for_uniform"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The contract of every `deqp_missing_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_missing_", &[MATCHED, SNIR_LOWERED].concat(), DIFFERS);
}
