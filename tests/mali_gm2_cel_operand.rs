// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 cel fs fea0 (scene 8, `shading:shading=cel`) on the Mali (plan
//! #508 cel-iand): its specular `if` has the condition `a && b`. Checked
//! against the Mesa 26.2.1 drm-shim reference `tools/mali/testdata/gm2_celop_1`
//! byte for byte (docs/notes/mali-fs-operand.md, "Cel fs fea0"):
//!
//! - the `&&` of two fp16 compares as a select's mask: each compare one lane,
//!   their masks anded, the first read through its low half
//!   (`LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`), the three standing where
//!   the `iand` does.
//!
//! fea0 itself still refuses (`tests/mali_glmark2_corpus.rs` holds its
//! verdict): the compares inside its `&&` read lit arithmetic, and the
//! compares of gm2_celop_2 / _3 must be built as single lanes first.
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
