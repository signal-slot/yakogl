// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_varyload_*` reference
//! (Mesa 26.2.1 drm-shim, plan #402 item `ref-varyload`,
//! `docs/notes/mali-deqp-varyload.md`) against the Mali online compiler.
//! The references are the shapes of the 16 `shaders.random.*` cases of the
//! 50 `a fragment varying load or conversion of a form no reference draws`
//! refusals at 8ff01055 (`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/
//! refusals.tsv`) that `deqp_mixprec3`, `mixcol` and `gaps` do not draw.
//! Every source is the verbatim shader of a HOST-ONLY run of
//! `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca01), drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (GPU g610, `--uniform-values`).
//!
//! ```text
//! reference  dEQP-GLES2.functional.shaders.*                  the shape
//! rnd57      random.basic_expression.{fragment,combined}.57   mediump varyings a, b: vec4(a, a, -0.0 * b, a)
//! rnd31      random.basic_expression.{fragment,combined}.31   vec4(b, 1.0, a, a), an unused mediump int uniform
//! cond36     random.conditionals.fragment.36                  folded int constants and two varyings, a vec4 product
//! basic33    random.basic_expression.fragment.33              six mediump float varyings in sums and products
//! cond19     random.conditionals.fragment.19                  a mediump vec3 varying with scalar ones, swizzled vec4s
//! swz41      random.swizzle.fragment.41                       two mediump vec4 varyings, one swizzled, and a float one
//! basic8     random.basic_expression.fragment.8               four varyings and mediump vec4 and float uniforms
//! tex110     random.texture.fragment.110                      varyings, int uniforms and a samplerCube read
//! ```
//!
//! Not drawn (no reference): comparison_ops.fragment.15, swizzle.fragment.{15,36},
//! conditionals.fragment.75, scalar_conversion.{fragment,combined}.65: the
//! eight shapes above are the cap. Since plan #402's `lower-mixprec3`,
//! `rnd57`, `rnd31`, `basic33`, `cond19` and `tex110` are byte-equal
//! ([`MATCHED`]); `cond36` and `basic8` compile with other words than
//! Mesa's ([`DIFFERS`]); `swz41` is byte-equal since plan #387's
//! mali-train-5e (VR2). A refused or differing test is `#[ignore]`d.
//! `contract` checks every `deqp_varyload_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal, each
//! of [`DIFFERS`] keeps compiling, and every other one compiles or is refused
//! as a gap, never a back-end defect or a panic. The lowering that lifts one
//! removes its `ignore` and moves it to [`MATCHED`] in the same commit.
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_varyload::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references byte-equal now, their tests running (plan #402's
/// lower-mixprec3): `rnd57`, `-0.0 * b` folded to `-0.0` before the link
/// (nir_fs.rs `walk_nodes`); `rnd31`, the pair (b, a) converted with its
/// odd lane low (`Conversions::swap` in nir_fs.rs); `basic33`, a slot of
/// two variables converted at their first reader and the dead colour
/// stores dropped (mod.rs `overwritten_stores`); `cond19` and `tex110`,
/// overwritten `gl_FragColor` stores dropped, so their varyings are none.
/// `swz41` since plan #387 mali-train-5e's VR2: the colour's replaced
/// stores and its constant-expression lanes are no unknown lanes
/// (`colour_keeps_whole`, `ir_colour_lane`), and the store of the
/// `vec3(c, b, a).b` constructor's unread lanes is no read of `b`
/// (`live_values`), so the vertex shader stores no `b`.
const MATCHED: &[&str] = &["rnd57", "rnd31", "basic33", "cond19", "tex110", "swz41", "cond36"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &["basic8"];

/// `MATCHED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [MATCHED, snir].concat()
}

/// The references that compile with other words than Mesa's: `cond36`
/// (Mesa's product at fp32 of lanes the front end folded to constants,
/// FAU words `ba00ba00, 00008000` against none) and `basic8` (Mesa splits
/// the z, w pair and fuses each lane alone: 18 fragment words, 19 Mesa's).
const DIFFERS: &[&str] = &["basic8"];

#[test]
fn rnd57() {
    mali_ref::assert_matches("deqp_varyload_rnd57");
}

#[test]
fn rnd31() {
    mali_ref::assert_matches("deqp_varyload_rnd31");
}

#[test]
fn cond36() {
    mali_ref::assert_matches("deqp_varyload_cond36");
}

#[test]
fn basic33() {
    mali_ref::assert_matches("deqp_varyload_basic33");
}

#[test]
fn cond19() {
    mali_ref::assert_matches("deqp_varyload_cond19");
}

#[test]
fn swz41() {
    mali_ref::assert_matches("deqp_varyload_swz41");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: differs from its reference")]
fn basic8() {
    mali_ref::assert_matches("deqp_varyload_basic8");
}

#[test]
fn tex110() {
    mali_ref::assert_matches("deqp_varyload_tex110");
}

/// The contract of every `deqp_varyload_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_varyload_", &lowered(), DIFFERS);
}
