// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_s3b_cf9b_*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`) against the Mali online compiler: a lowp or mediump
//! `mat3` or `mat4` divided by a float, whose column sums are the colour,
//! which was refused as `MaliError::ColourForm` at `divided_pair`
//! (plan #494 item `fix-s3b-cf9b`, contract C-S3B-CF9B of tipmeasure-s3b;
//! the code is `src/shaderc/online/mali/nir_fs/cf9b_divcols.rs`). Each pair
//! is the dEQP-GLES2 program verbatim, its `.license` names the case.
//!
//! - A constant matrix (`const_*`): the front end folds the columns' sum,
//!   and `divided_pair` admits a constant pair beside the reciprocal
//!   first, Mesa's `FRCP.f16 r0, u2.w0.h00` then `FMA.v2f16 r1, r0.h00,
//!   u2.w1, 0x0.neg` of the folded sum (1.2, 0.7).
//! - A varying `mat4` (`dynamic_*`), `res[0].xyz + res[1].yzw + res[2].zwx
//!   + res[3].wxy`: Bifrost vectorises the lanes before the `fdiv` is a
//!   product, so the factoring `fadd(fmul(a, b), fmul(a, c))` reaches some
//!   sums only. x and y of the first sum are factored lane by lane (`FADD`,
//!   `FMA.v2f16 r2, r8.h00, r2^.h00, 0x0.neg`, then `MKVEC.v2i16`), their
//!   second sum is the `ffma` of the third column's pair (`FMA.v2f16 r0,
//!   r5^, r8.h00, r0^`), their third an `ffma` per lane (`FMA.v2f16 r2,
//!   r7^.h00, r8.h00, r0.h00`), and z is factored whole.
//!
//! | reference | dEQP-GLES2 case (`shaders.matrix.div.`) | verdict |
//! |---|---|---|
//! | `div_const_mat3_float_lp` | `const_lowp_mat3_float_fragment` | byte-equal |
//! | `div_dyn_mat4_float_mp` | `dynamic_mediump_mat4_float_fragment` | byte-equal |
//!
//! `const_mediump_mat3` and `const_mediump_mat4` have their references
//! under `deqp_halfswap_rest_c7_*` (pinned below). The constant `mat4`
//! compiles with other words than Mesa's: Mesa keeps the column products of
//! the swizzled constant (`FADD.v2f16 r2, r0.h00, r0.h00`, `U16_TO_U32`,
//! `FMA.v2f16 r2, u3.w0, r0.h00, r2^`, ...), the walk folds the columns
//! first and multiplies once (`FMA.v2f16 r1, r0.h00, u2.w1, 0x0.neg` of
//! 4.0 and 0.2). The lowp `mat4` cases are the mediump programs with the
//! other precision word.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_cf9b
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &["div_const_mat3_float_lp", "div_dyn_mat4_float_mp"];

#[test]
fn const_lowp_mat3() {
    mali_ref::assert_matches("deqp_s3b_cf9b_div_const_mat3_float_lp");
}

#[test]
fn dynamic_mediump_mat4() {
    mali_ref::assert_matches("deqp_s3b_cf9b_div_dyn_mat4_float_mp");
}

/// `matrix.div.const_mediump_mat3_float_fragment` (the C7 reference of
/// fix-halfswap-rest, refused there): byte-equal now.
#[test]
fn const_mediump_mat3() {
    mali_ref::assert_matches("deqp_halfswap_rest_c7_div_const_mediump_mat3");
}

/// `matrix.div.const_mediump_mat4_float_fragment`: compiles, and nothing
/// but the fragment program's words differs from Mesa's (the folded
/// columns, above).
#[test]
fn const_mediump_mat4_compiles_with_the_vertex_programs_equal() {
    let name = "deqp_halfswap_rest_c7_div_const_mediump_mat4";
    let d = mali_ref::outcome(name).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let vs: Vec<&String> = d.iter().filter(|d| !d.starts_with("fs")).collect();
    assert!(vs.is_empty(), "{name}: the vertex programs differ:\n{vs:?}");
}

/// The contract of every `deqp_s3b_cf9b_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_s3b_cf9b_", MATCHED, &[]);
}
