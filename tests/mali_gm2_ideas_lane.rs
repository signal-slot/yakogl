// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas fs 1aca's gl_FragColor lane on the Mali (plan #508
//! fix-lane-ideas; docs/notes/mali-fragcolor-lane.md section 5): a lone
//! colour lane of a function's three early returns, flattened. Checked
//! against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_ideaslane_*`.
//!
//! The outer select, on the 16-bit `iand` of the two fp16 compares, stays
//! fp16 (`MUX.v2i16 .., iand.h00` per lane); its else side is the two inner
//! selects at fp32, which Mesa's first peephole flattened: `S16_TO_S32` of
//! each compare's mask, `F16_TO_F32` of each fp16 side, `CSEL.u32.eq`, then
//! the narrowing `FADD.f32 r.h0` (`nir_fs/early_return.rs`).
//!
//! - gm2_ideaslane_6 (the chain dotted with a varying, each lane read
//!   alone) is byte-equal.
//! - gm2_ideaslane_7 (three lamps of a local array, a loop) compiles; its
//!   words differ from Mesa's (the lamps' quotient differences as lone
//!   lanes, not Mesa's `FMA.v2f16 .., r1.neg` pairs).
//! - gm2_ideaslane_5 (_7 with the specular term) and so 1aca itself go on
//!   to the next refusal: an operation second in a sum (FS_OPERAND, _5)
//!   and the pair graph's 255 nodes (1aca, `tests/mali_int_value_ideas.rs`).
//! - gm2_ideaslane_2..4, the chain's lanes as a pair, are c565's FS_OPERAND
//!   form and keep it; gm2_ideaslane_1 (one early return, the quotient pair
//!   as the colour) keeps FRAGCOLOR_LANE.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_lane
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// One lamp, the chain's lanes each read alone by a dot product.
#[test]
fn gm2_ideaslane_6_a_lone_lane_of_the_chain_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideaslane_6");
}

/// Three lamps in a loop: the chains compile, their quotients shared.
#[test]
fn gm2_ideaslane_7_three_lamps_compile() {
    let r = mali_ref::outcome("gm2_ideaslane_7");
    assert!(r.is_ok(), "gm2_ideaslane_7: {r:?}");
}

/// The forms this lowering does not take keep their refusals.
#[test]
fn the_other_forms_keep_their_refusals() {
    let moved: Vec<String> = [
        ("gm2_ideaslane_1", FRAGCOLOR_LANE),
        ("gm2_ideaslane_2", FS_OPERAND),
        ("gm2_ideaslane_3", FS_OPERAND),
        ("gm2_ideaslane_4", FS_OPERAND),
        ("gm2_ideaslane_5", FS_OPERAND),
    ]
    .iter()
    .filter_map(|(n, text)| mali_ref::refusal_change(n, text))
    .collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}
