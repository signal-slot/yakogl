// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_misc2_*` (plan #387, item
//! misc2-ref: the small refusal texts no other item owns; see
//! `docs/notes/mali-deqp-misc2.md`). One test per reference:
//!
//! - shape `invariant_arith` (`MaliError::Invariant`, an invariant output
//!   computed with arithmetic): `invariant_cse`, both shaders of
//!   `shaders.invariance.highp.common_subexpression_0` verbatim (its first
//!   program); `invariant_posonly`, that case's invariant `gl_Position`
//!   alone, with a constant varying and a constant colour (our text).
//! - `MaliError::Rebalance` (a chain of three or more additions or
//!   multiplications): `rebalance_funcsum_fs`
//!   (`shaders.functions.misc.multi_arg_float_fragment`, a `sum()` of four
//!   lanes through a function; its `_vertex` twin is arith-ref's
//!   `deqp_arith_other_x_vs_mediump`, the same pair and words, pinned in
//!   `tests/mali_deqp_a/mali_deqp_arith.rs`), `rebalance_invariant`
//!   (`shaders.invariance.highp.common_subexpression_1`, the chain under an
//!   invariant `gl_Position`), `rebalance_random_fs` / `_vs`
//!   (`shaders.random.all_features.{fragment.24,vertex.35}`).
//! - `MaliError::AlgebraicForm`, the two `shaders.random` cases:
//!   `algebraic_random13` / `algebraic_random46`
//!   (`shaders.random.comparison_ops.fragment.{13,46}`).
//! - `MaliError::AttributeNumbering`: `attrnum_zero_lanes`
//!   (`shaders.random.scalar_conversion.vertex.97`, attribute lanes times a
//!   constant 0) and `attrnum_dead_attrs`
//!   (`shaders.random.basic_expression.vertex.49`, attributes read only by
//!   dead code or through a constant -0.0 product).
//!
//! Every dEQP pair is verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` (`.license` sidecars). The other texts
//! of the item already have references of other items' tests, or no Mesa
//! reference could be drawn here: the note says which and why.
//!
//! `invariant_posonly`, `invariant_cse`, `algebraic_random46` and both
//! `attrnum_*` compile (byte-equal; `misc2_invariant_cse_vertex` compares `invariant_cse`'s
//! vertex shader beside a plain fragment shader), and so do `rebalance_funcsum_fs`,
//! `rebalance_invariant` and `rebalance_random_vs`. `rebalance_random_fs` and
//! `algebraic_random13` are byte-equal on the shader NIR path only
//! ([`SNIR_LOWERED`]); their tests are ignored on the old walks.
//! `contract` checks every `deqp_misc2_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal and
//! every other one compiles or is refused as a gap, never a back-end defect or
//! a panic; the lowering removes the `ignore` and adds the reference to
//! [`MATCHED`].
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_misc2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Both shaders byte-equal since plan #387 mali-train-3a (unifmp U2,
/// nir_fs.rs `vectorise`): the fragment colour's `vec4(u_color.r, u_color.g,
/// blue, u_color.a)` is the uniform's aligned pair, then `MKVEC.v2i16 r2,
/// r0^.h0, u2.w1.h1` of the sum and the uniform's high half, which ATEST
/// reads in place; `dot(v_unrelated, vec4(1.0))` is the lanes' sum.
#[test]
fn misc2_invariant_cse() {
    mali_ref::assert_matches("deqp_misc2_invariant_cse");
}

#[test]
fn misc2_invariant_posonly() {
    mali_ref::assert_matches("deqp_misc2_invariant_posonly");
}

#[test]
fn misc2_rebalance_funcsum_fs() {
    mali_ref::assert_matches("deqp_misc2_rebalance_funcsum_fs");
}

#[test]
fn misc2_rebalance_invariant() {
    mali_ref::assert_matches("deqp_misc2_rebalance_invariant");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn misc2_rebalance_random_fs() {
    mali_ref::assert_matches("deqp_misc2_rebalance_random_fs");
}

#[test]
fn misc2_rebalance_random_vs() {
    mali_ref::assert_matches("deqp_misc2_rebalance_random_vs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn misc2_algebraic_random13() {
    mali_ref::assert_matches("deqp_misc2_algebraic_random13");
}

#[test]
fn misc2_algebraic_random46() {
    mali_ref::assert_matches("deqp_misc2_algebraic_random46");
}

#[test]
fn misc2_attrnum_zero_lanes() {
    mali_ref::assert_matches("deqp_misc2_attrnum_zero_lanes");
}

#[test]
fn misc2_attrnum_dead_attrs() {
    mali_ref::assert_matches("deqp_misc2_attrnum_dead_attrs");
}

/// `invariant_cse`'s vertex shader, byte-equal in both vertex programs: the
/// term the invariant `gl_Position` shares with `v_unrelated` exact in both
/// (nir.rs `Nir::mark_exact`), the rest of `v_unrelated` fused. The pair
/// here reads `v_unrelated` whole beside a plain fragment shader, every
/// lane as the reference's `dot` does; only the vertex regions are
/// compared (the whole pair: `misc2_invariant_cse`).
#[test]
fn misc2_invariant_cse_vertex() {
    let r = mali_ref::Reference::load("deqp_misc2_invariant_cse");
    let fs = "varying mediump vec4 v_unrelated;\nvoid main ()\n{\n    gl_FragColor = v_unrelated;\n}\n";
    let pair = mali_ref::compile_pair(&r.vs, fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let d: Vec<String> = mali_ref::differences(&r, &pair)
        .into_iter()
        .filter(|d| d.starts_with("vs") || d.starts_with("secondary"))
        .collect();
    assert!(d.is_empty(), "differs from deqp_misc2_invariant_cse:\n{}", d.join("\n"));
}

/// The references that compile byte-equal (their tests run): the exact
/// build of an invariant output whose program has no other arithmetic
/// (nir.rs `build`, `Nir::exact`); `algebraic_random46`'s pair of two
/// varyings converted odd lane low (nir_fs.rs `conversion_order`, plan #402
/// lower-varyload2); the two `attrnum_*` pairs, whose lanes a late fold
/// makes constants stored and loaded with the numbering walk's attribute
/// locations (nir/build.rs `build`, plan #494 sf-attrnum).
const MATCHED: &[&str] = &[
    "deqp_misc2_invariant_posonly",
    "deqp_misc2_invariant_cse",
    "deqp_misc2_algebraic_random46",
    "deqp_misc2_attrnum_zero_lanes",
    "deqp_misc2_attrnum_dead_attrs",
];

/// Byte-equal on the shader NIR path only; the old walks refuse them.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["deqp_misc2_rebalance_random_fs", "deqp_misc2_algebraic_random13"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The contract of every `deqp_misc2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_misc2_", &[MATCHED, SNIR_LOWERED].concat(), &[]);
}
