// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas fs 1aca's colour lane on the Mali (plan #508
//! lane-ideas-land; docs/notes/mali-fragcolor-lane.md section 5): a lone
//! lane of a function's flattened early-return chain, which was refused at
//! FRAGCOLOR_LANE. `nir_fs/early_return.rs` lowers it as Mesa 26.2.1 draws
//! it in `tools/mali/testdata/gm2_ideaslane_*`: the two inner selects
//! fp32 (`CSEL.u32.eq` of `F16_TO_F32` sides on the `S16_TO_S32` of the fp16
//! compare), the outer one a `MUX.v2i16` per lane on the 16-bit `iand`,
//! its else side the fp32 chain narrowed alone.
//!
//! - gm2_ideaslane_6 (one chain, each lane read alone) and gm2_ideaslane_7
//!   (three chains of one `p` in an unrolled loop, each normalised and
//!   dotted, the clamped terms summed) are byte-equal to Mesa's, the whole
//!   pair.
//! - gm2_ideaslane_5 (gm2_ideaslane_7 with the specular term) and 1aca
//!   itself (gm2_ideas_3) are past the lane and stop at the fragment pair
//!   graph's node limit, the next step (plan #508 pair-graph-u16).
//! - gm2_ideaslane_1 (the quotient pair as the colour) and
//!   gm2_ideaslane_2..4 (a pair of the chain's lanes outside a loop, ideas
//!   fs c565's family) keep their refusals.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_lane
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
/// `MaliError::FragmentTooLarge`: the pair graph's nodes (`MAX_PAIR_NODES`).
const PAIR_NODES: &str = "a fragment colour of more than 255 vectorised operations and operands";

/// One chain, each lane read alone by a dot product.
#[test]
fn gm2_ideaslane_6_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideaslane_6");
}

/// Three chains of one `p` in a loop with a constant bound: what the
/// chains share is made once, each chain's lanes are normalised (`MKVEC`
/// of x and y under one product, z alone) and the clamped diffuse terms
/// are summed before the one product by the constants.
#[test]
fn gm2_ideaslane_7_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideaslane_7");
}

/// The refusal of reference `name`, which must not compile.
fn refusal(name: &str) -> String {
    match mali_ref::outcome(name) {
        Err(e) => e,
        Ok(d) if d.is_empty() => panic!("{name}: byte-equal now; move it to assert_matches"),
        Ok(d) => panic!("{name}: compiles now, not byte-equal: {}", d[0]),
    }
}

/// 1aca whole (gm2_ideas_3) and its form without the struct
/// (gm2_ideaslane_5) are past FRAGCOLOR_LANE, their three chains built,
/// and stop at the pair graph's 255 nodes. The item that widens the graph
/// (pair-graph-u16) moves this pin.
#[test]
fn ideas_1aca_stops_at_the_pair_graphs_node_limit() {
    for name in ["gm2_ideas_3", "gm2_ideaslane_5"] {
        let e = refusal(name);
        assert!(!e.contains(FRAGCOLOR_LANE), "{name}: {e}");
        assert!(e.contains(PAIR_NODES) && mali_ref::is_gap(&e), "{name}: refused elsewhere: {e}");
    }
}

/// The quotient pair as the colour (gm2_ideaslane_1) and a pair of the
/// chain's lanes outside a loop (gm2_ideaslane_2: a word of the colour;
/// gm2_ideaslane_3 and _4: `normalize`'s operand; ideas fs c565's family,
/// plan #508 fix-op-ideas) keep their refusals.
#[test]
fn the_other_reductions_keep_their_refusals() {
    let pins = [
        ("gm2_ideaslane_1", FRAGCOLOR_LANE),
        ("gm2_ideaslane_2", FS_OPERAND),
        ("gm2_ideaslane_3", FS_OPERAND),
        ("gm2_ideaslane_4", FS_OPERAND),
    ];
    for (name, gap) in pins {
        let e = refusal(name);
        assert!(e.contains(gap) && mali_ref::is_gap(&e), "{name}: refused elsewhere: {e}");
    }
}
