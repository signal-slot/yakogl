// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 cel fs fea0's colour on the Mali (plan #367 lower-train-3
//! step 8, proto-fragcolor-lane):
//! a colour an `if` selects, then arithmetic on it under a later `if`.
//! Checked against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_fcsel_*`, byte for byte
//! (docs/notes/mali-fragcolor-lane.md, docs/notes/mali-fs-operand.md):
//!
//! - FRAGCOLOR_LANE, gl_FragColor written in both arms (gm2_fcsel_1): the
//!   output's per-lane stores fold the lanes the arms agree on. The one
//!   select left is a lane alone beside a constant, `MUX.v2i16` of splat
//!   words, then `MKVEC.v2i16 0x0.h0, r0.h0`.
//! - FRAGCOLOR_LANE, a local colour an `if` sets again (gm2_fcsel_2, fea0's
//!   form): `nir_opt_peephole_select` makes one vector `bcsel` of the
//!   local's phi, a lane the arms agree on included. Each lane pair is one
//!   `MUX.v2i16` of the constants' words, and the lane beside the alpha is a
//!   `MUX` of two equal constants.
//! - A chain of such `if`s (gm2_fcsel_4, fea0's diffuse and outline steps):
//!   each `if` is one vector select, its sides the constants and the
//!   earlier select.
//! - FS_OPERAND on that colour (gm2_fcsel_3, fea0's specular blend): the
//!   blend's pair is an `FMA.v2f16` on the local's select, and the second
//!   select is one `MUX.v2i16` of the blend and the local. The lane beside
//!   the alpha has its arithmetic folded into each side of the local's
//!   select. That select is paired with the local's own, and the second
//!   select reads the pair's two halves. Over a chain (gm2_fcsel_5) that
//!   lane's blend is an operation of its own (`FMA.v2f16 .., r3.h00, ..`).
//!   The lanes of a vector select are not CSE'd with each other.
//!
//! Only compares of sums and products of varying lanes take these forms.
//! gm2_nonfin_5 (fea0's shape at large, its compares on the lit arithmetic)
//! keeps its refusal: Mesa pairs the two `if`s' compare operands
//! (`FADD.v2f16.clamp_0_inf` of two lanes), which no lowering here draws.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fragcolor_lane
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// gl_FragColor in both arms of an `if` on a computed fp16 compare.
#[test]
fn gm2_fcsel_1_an_output_written_in_both_arms_matches_its_reference() {
    mali_ref::assert_matches("gm2_fcsel_1");
}

/// A local colour of constants set again under an `if`, written with its
/// alpha replaced: the local's vector select, each lane a select.
#[test]
fn gm2_fcsel_2_a_local_colour_selected_whole_matches_its_reference() {
    mali_ref::assert_matches("gm2_fcsel_2");
}

/// The local colour of gm2_fcsel_2 blended with a constant colour under a
/// second `if`.
#[test]
fn gm2_fcsel_3_arithmetic_on_a_selected_colour_matches_its_reference() {
    mali_ref::assert_matches("gm2_fcsel_3");
}

/// A chain of two `if`s that set the local colour to constants.
#[test]
fn gm2_fcsel_4_a_chain_of_selects_matches_its_reference() {
    mali_ref::assert_matches("gm2_fcsel_4");
}

/// The chain of gm2_fcsel_4 blended under a third `if`: fea0's colour whole.
#[test]
fn gm2_fcsel_5_arithmetic_on_a_chain_matches_its_reference() {
    mali_ref::assert_matches("gm2_fcsel_5");
}

/// fea0's shape at large stays refused: its compares read lit arithmetic
/// that Mesa pairs across the `if`s.
#[test]
fn gm2_nonfin_5_keeps_its_refusal() {
    let text = "a gl_FragColor lane other than the varying's own lane or a constant";
    let moved = mali_ref::refusal_change("gm2_nonfin_5", text);
    assert!(moved.is_none(), "{}", moved.unwrap_or_default());
}

/// The selects the new forms sit beside, byte-equal already: an output
/// written in both arms on a uniform's compare (each lane alone), and two
/// locals each arm writes one of (one vector select of uniform pairs).
#[test]
fn the_earlier_select_forms_still_match_their_references() {
    for n in ["cflow_74_ifoutput", "cflow_74_ifoutput2", "cflow_68_armselect"] {
        mali_ref::assert_matches(n);
    }
}
