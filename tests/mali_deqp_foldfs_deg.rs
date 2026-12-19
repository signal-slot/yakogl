// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `degrees` in the Mali fragment walk takes Mesa's literal only for a
//! call's product (plan #336 item fold-fs-degrees, the fragment side of
//! fold-audit-vs finding V8), against Mesa 26.2.1 drm-shim references
//! (`tools/mali/testdata/foldfs_deg_*`, drawn with `tools/mali/deqp_ref.sh
//! --instrument shim`).
//!
//! Mesa's `_degrees` multiplies by the literal `57.29578` (`0x42652EE1`).
//! The front end expands `degrees(x)` to `x * (180 / PI)` in fp32
//! (`0x42652EE0`, one ulp lower), and the fp32 arms of the fragment walk
//! take Mesa's word for that product (nir_fs/instr_alu.rs `degrees_word`).
//! The walk used to take it for any product by a constant equal to
//! `0x42652EE0`, a source's own `x * vec2(57.295776)` too, and kept the
//! changed word in the shared constant for every later reader. Mesa keeps a
//! source's product as written. The front end marks each call's product
//! (ir.rs `Module::degrees`), and the walk changes the word for a marked
//! product alone. The pairs are the dEQP-GLES2 ShaderOperatorCase template
//! of a mediump fragment shader on highp values (as
//! `operator.angle_and_trigonometry.degrees.highp_vec2_fragment`):
//!
//! - `foldfs_deg_lit`: `in0 * vec2(57.295776)` of a highp varying. Mesa's FAU
//!   has `42652ee0`; before the marker ours had `42652ee1`.
//! - `foldfs_deg_var`: `degrees(in0)` of a highp varying, `42652ee1`.
//! - `foldfs_deg_unif`: `degrees(u_in0) + in0` of a highp uniform,
//!   `42652ee1`; before, the uniform's product had no swap (`42652ee0`).
//! - `foldfs_deg_both_var` (`degrees(in0) + in0.yx * vec2(57.295776)`) and
//!   `foldfs_deg_both_unif` (`degrees(u_in0) + in0 * vec2(57.295776)`): the
//!   call and a source's product on one shared constant, both words in
//!   Mesa's FAU.
//! - The dEQP `degrees` fragment references pinned elsewhere
//!   (`deqp_fclane_op_pair_yz`, `deqp_c1_fcolnode_degrees_hp`,
//!   `deqp_regdeg_degrees_mediump_vec3_fs`) are rechecked here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_foldfs_deg
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn source_product_keeps_its_constant() {
    mali_ref::assert_matches("foldfs_deg_lit");
}

#[test]
fn degrees_of_varying() {
    mali_ref::assert_matches("foldfs_deg_var");
}

#[test]
fn degrees_of_uniform() {
    mali_ref::assert_matches("foldfs_deg_unif");
}

#[test]
fn degrees_and_source_product_of_varying() {
    mali_ref::assert_matches("foldfs_deg_both_var");
}

#[test]
fn degrees_of_uniform_and_source_product() {
    mali_ref::assert_matches("foldfs_deg_both_unif");
}

#[test]
fn deqp_degrees_pair_yz_still_matches() {
    mali_ref::assert_matches("deqp_fclane_op_pair_yz");
}

#[test]
fn deqp_degrees_highp_still_matches() {
    mali_ref::assert_matches("deqp_c1_fcolnode_degrees_hp");
}

#[test]
fn deqp_degrees_mediump_vec3_still_matches() {
    mali_ref::assert_matches("deqp_regdeg_degrees_mediump_vec3_fs");
}
