// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 cel fs fea0 (scene 8, `shading:shading=cel`) on the Mali (plan
//! #508 cel-iand, cel-and-lanes): its specular `if` has the condition `a &&
//! b`. Checked against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_celop_1..3` byte for byte
//! (docs/notes/mali-fs-operand.md, "Cel fs fea0"):
//!
//! - the `&&` of two fp16 compares as a select's mask: each compare one lane,
//!   their masks anded, the first read through its low half
//!   (`LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`), the three standing where
//!   the `iand` does;
//! - the compares inside the `&&` built of single lanes: their operands
//!   share two lanes of one varying only in one aligned pair
//!   (`nir_opt_vectorize`'s `alu_srcs_equal`), so `Normal.x * Normal.y` is
//!   not paired with a dot's `Normal.z * Normal.z` (gm2_celop_2);
//! - a select of one lane on that mask whose sides are computed
//!   (gm2_celop_3's z lane, the blend under the third `if`).
//!
//! fea0 itself still refuses (`tests/mali_glmark2_corpus.rs` holds its
//! verdict), and so does gm2_celop_4, its shape at large: the compares of
//! its `if`s read lit arithmetic (`normalize`, `max`, `pow`), which
//! `plain_cmp` does not take, so its selects reach the generic arm's
//! `cmp_node` (FS_OPERAND; the note's "compares on lit arithmetic").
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

/// gm2_fcsel_3's blend (`0.7 * k + 0.3 * c`) under `a && b`: the dot of the
/// first `if` and the `&&`'s product each of single lanes, then
/// `LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`, `FMA.v2f16 r1, u3.w1, r3,
/// r1^` and `MUX.v2i16 r1, r3^, r1^, r0.h00`.
#[test]
fn gm2_celop_2_the_compares_inside_the_and_are_single_lanes() {
    mali_ref::assert_matches("gm2_celop_2");
}

/// gm2_fcsel_5's chain, its third condition `a && b`: `LSHIFT_AND.v2i16 r0,
/// r0^.h00, 0x0.b00, r1^`, then the z lane's `FMA.v2f16 r2, u3.w0, r3.h00,
/// u3.w1` and `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00` on that mask.
#[test]
fn gm2_celop_3_a_blend_lane_selected_on_the_and_matches_its_reference() {
    mali_ref::assert_matches("gm2_celop_3");
}

/// fea0's shape at large stays refused at FS_OPERAND until compares of lit
/// arithmetic are lowered; a refusal that moves, or a compile, is printed.
#[test]
fn gm2_celop_4_compares_of_lit_arithmetic_are_the_next_cause() {
    mali_ref::assert_gap_or_compiles_ref("gm2_celop_4", "a fragment shader operand of a form or in a place");
}
