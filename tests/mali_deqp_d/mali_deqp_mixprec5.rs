// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_mixprec5_*` reference
//! (Mesa 26.2.1 drm-shim, plan #402 item `ref-mixprec5`,
//! `docs/notes/mali-deqp-mixprec5.md`) against the Mali online compiler.
//! The references are shapes of the two refusals "a fragment shader that
//! mixes highp and mediump or lowp float values" (MIX, 168 Fail on the board)
//! and "a fragment varying load or conversion of a form no reference draws"
//! (LOAD, 50 Fail) at 8ff01055 (`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-
//! 8ff01055/refusals.tsv`) that no existing `deqp_*` fragment shader draws:
//! each source is the verbatim shader of a HOST-ONLY run of
//! `tools/mali/deqp-host-measure.sh` at the tip (VK-GL-CTS 93bca01), checked
//! byte for byte against every `tools/mali/testdata/*.frag`. Drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (GPU g610, `--uniform-values`).
//!
//! ```text
//! reference         dEQP-GLES2.functional.shaders.operator.*       text  the shape
//! mulasg_vec3_float binary_operator.*_assign_*.highp_vec3_float   LOAD  `vec3 *= float` (mul_assign_result), highp varyings, into color.xyz
//! div_vec2_float    binary_operator.div.highp_vec2_float          LOAD  `vec2 / float`, highp varyings, into color.yz
//! refract_vec2      geometric.refract.highp_vec2_float            LOAD  refract(vec2, vec2, float), three highp varyings, into color.yz
//! length_vec3       geometric.length.highp_vec3                   LOAD  length of a highp vec3, into color.x
//! mod_vec2_float    common_functions.mod.highp_vec2_float         LOAD  mod(vec2, float), into color.yz
//! lt_vec3           float_compare.lessThan.highp_vec3             MIX   lessThan on a highp vec3 pair, bvec3 into color.xyz
//! ```
//!
//! `lt_vec3`, `length_vec3`, `mulasg_vec3_float`, `div_vec2_float` and
//! `mod_vec2_float` are byte-equal ([`MATCHED`]). `refract_vec2` is byte-equal
//! on the shader NIR path only ([`SNIR_LOWERED`]); the old walks refuse it, so
//! there its test is `#[ignore]`d. `contract` checks every
//! `deqp_mixprec5_*` reference on disk (`mali_ref::assert_contract`):
//! [`MATCHED`] stays byte-equal, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering that lifts one
//! removes its `ignore` and lists it in [`MATCHED`] in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_mixprec5::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references byte-equal now: `lt_vec3` since plan #402's
/// lower-mixprec3 (its highp compare kept fp32, `FCMP_OR.f32`, nir_fs.rs
/// `walk_nodes`); `mulasg_vec3_float` and `div_vec2_float` since plan
/// #402's lower-mixprec5 (the whole highp `v_in0` beside the read `v_in1.x`
/// packed in one slot as Mesa's link does, nir_fs.rs `layout`);
/// `length_vec3` since plan #377's lower-mixprec2-4c (M2-4c: `sqrt` of the
/// highp sum of squares stays fp32, `FRSQ.f32` then `FRCP.f32`, nir_fs.rs
/// `hp32_op`); `mod_vec2_float` since plan #402's lower-fraglane (`mod`'s
/// `ffma` taken into the highp island with the negation on its first
/// factor, `FMA.f32 r1, r0.neg, r4^, r1^`, nir_fs.rs `walk_nodes`).
const MATCHED: &[&str] = &["lt_vec3", "mulasg_vec3_float", "div_vec2_float", "length_vec3", "mod_vec2_float"];

/// Byte-equal on the shader NIR path only; the old walks refuse it.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["refract_vec2"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
fn mulasg_vec3_float() {
    mali_ref::assert_matches("deqp_mixprec5_mulasg_vec3_float");
}

#[test]
fn div_vec2_float() {
    mali_ref::assert_matches("deqp_mixprec5_div_vec2_float");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn refract_vec2() {
    mali_ref::assert_matches("deqp_mixprec5_refract_vec2");
}

#[test]
fn length_vec3() {
    mali_ref::assert_matches("deqp_mixprec5_length_vec3");
}

#[test]
fn mod_vec2_float() {
    mali_ref::assert_matches("deqp_mixprec5_mod_vec2_float");
}

#[test]
fn lt_vec3() {
    mali_ref::assert_matches("deqp_mixprec5_lt_vec3");
}

/// The contract of every `deqp_mixprec5_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_mixprec5_", &[MATCHED, SNIR_LOWERED].concat(), &[]);
}
