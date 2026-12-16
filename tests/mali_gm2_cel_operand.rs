// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 cel fs fea0 (scene 8, `shading:shading=cel`) on the Mali (plan
//! #508 fix-op-cel): its specular `if` on `a && b`, and its three `if`s on
//! compares of lit arithmetic. Checked against the Mesa 26.2.1 drm-shim
//! references `tools/mali/testdata/gm2_celop_*`, `gm2_fsarith_5` and
//! `gm2_nonfin_5`, byte for byte (docs/notes/mali-fs-operand.md, "Cel fs
//! fea0"):
//!
//! - the `&&` of two fp16 compares as a select's mask: each compare one lane,
//!   their masks anded, the first read through its low half
//!   (`LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`), the three standing where
//!   the `iand` does (gm2_celop_1, _3, _4);
//! - a compare of any operand tree the pair graph builds of one lane
//!   (`normalize`, `max`, `pow`, `length`), where the select arms took only
//!   sums and products of varying lanes;
//! - a one-lane `max(x, 0.0)` left apart from its producer reads `x` whole
//!   (`FADD.v2f16.clamp_0_inf r4, r0, 0x0.neg`, `bi_lower_swizzle`'s
//!   FCLAMP);
//! - a negated lane of a dot product CSE'd into an earlier product negates
//!   that product's first factor (`reflect(-L, N)` after `dot(N, L)`:
//!   `FMA.v2f16 r8, r3.neg.h11, r0.h11, r7.neg.h00`).
//!
//! gm2_fsarith_5 is fea0's own shape (an original reduction with its
//! constants): fea0 compiles to its operations, one for one
//! (`tests/mali_glmark2_corpus.rs` holds fea0's verdict).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_cel_operand
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// A local colour of constants set again under `a && b`, two compares of
/// varying lanes: the two compares, `LSHIFT_AND.v2i16`, then the local's
/// vector select (`MUX.v2i16 r1, u2.w0, u2.w1, r0.h00`).
#[test]
fn gm2_celop_1_the_and_of_two_compares_matches_its_reference() {
    mali_ref::assert_matches("gm2_celop_1");
}

/// A chain of two `if`s that set the colour to constants, then the blend
/// under `a && b`: the blend's lanes selected on the `LSHIFT_AND`'s mask.
#[test]
fn gm2_celop_3_a_blend_under_the_and_matches_its_reference() {
    mali_ref::assert_matches("gm2_celop_3");
}

/// fea0's shape at large with other constants: the `&&`'s compares and
/// the `iand` stand before the blend, so the compare's 0.6 is pushed before
/// the blend's 0.8 (`FCMP_OR.v2f16.lt.m1 r2, u6.w0, ..`, `MOV.i32 r2,
/// u6.w1`).
#[test]
fn gm2_celop_4_compares_of_lit_arithmetic_match_their_reference() {
    mali_ref::assert_matches("gm2_celop_4");
}

/// fea0's shape with fea0's constants: every form above in one program.
#[test]
fn gm2_fsarith_5_fea0s_shape_matches_its_reference() {
    mali_ref::assert_matches("gm2_fsarith_5");
}

/// The diffuse and outline steps alone: the unfused `max(dot(N, L), 0.0)`
/// reads the dot whole (`FADD.v2f16.clamp_0_inf r1, r0, 0x0.neg`).
#[test]
fn gm2_nonfin_5_an_unfused_max_matches_its_reference() {
    mali_ref::assert_matches("gm2_nonfin_5");
}

/// The blend of gm2_fcsel_3 under `a && b`, one compare a product of two
/// varying lanes: the pair graph pairs that product with the dot product's
/// first (`mates`), where Mesa keeps it one lane (`FMA.v2f16 r0, r0^.h00,
/// r0^.h11, 0x0.neg`). Not lowered here (fea0 has no such product); pinned
/// so the change that lowers it updates this file.
#[test]
fn gm2_celop_2_keeps_its_refusal() {
    let text = "a gl_FragColor lane other than the varying's own lane or a constant";
    let moved = mali_ref::refusal_change("gm2_celop_2", text);
    assert!(moved.is_none(), "{}", moved.unwrap_or_default());
}

/// The select forms these arms sit beside, byte-equal already: a blend on
/// one compare, over a chain, and the `&&` of a select of constants
/// (lane_tree's arm of its own).
#[test]
fn the_select_forms_beside_them_still_match_their_references() {
    for n in ["gm2_fcsel_3", "gm2_fcsel_5", "gm2_nbshrf_2"] {
        mali_ref::assert_matches(n);
    }
}
