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
//!   itself (gm2_ideas_3) are past the lane and past the fragment pair
//!   graph's former 255 nodes (plan #508 pair-graph-u16): gm2_ideaslane_5
//!   compiles, one product short of Mesa's words; gm2_ideas_3 stops at the
//!   specular term's `Defect(LaneCycle)` (plan #508 ideas-1aca-specular).
//! - gm2_ideaslane_1 (the quotient pair as the colour) and gm2_ideaslane_2
//!   (a pair of the chain's lanes as a word of the colour) keep their
//!   refusal at the colour's lanes.
//! - gm2_ideaslane_3 and _4 (a pair of the chain's lanes outside a loop as
//!   `normalize`'s operand, ideas fs c565's family) compile since plan #508
//!   fix-op-ideas (`nir_fs/ret_chain.rs`, tests/mali_gm2_ideas_operand.rs):
//!   _3 byte-equal, _4 with other words than Mesa's after the chain.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_lane
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
/// `MaliError::FragmentTooLarge`: the pair graph's nodes (`MAX_PAIR_NODES`).
const PAIR_NODES: &str = "a fragment colour of more than";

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
/// and past the pair graph's cap (they took more than its former 255
/// nodes). gm2_ideas_3 stops at the `LaneCycle` of its specular
/// `pow(..) * c` pair (plan #508 ideas-1aca-specular moves this pin).
/// gm2_ideaslane_5 compiles: Mesa multiplies the summed specular term by
/// `vec3(0.4)` twice (`FMA.v2f16 r1, u6.w0, r2.h00`, then `FMA.v2f16 r2,
/// u6.w0, r2^` of the same splat), the fragment walk once, so its program
/// is one word shorter and reads `r1.h00` where Mesa's reads `r2`; with
/// `u6.w0` = (0.4, 0.4) the two compute the same lanes.
#[test]
fn ideas_1aca_is_past_the_pair_graphs_node_limit() {
    let e = refusal("gm2_ideas_3");
    assert!(!e.contains(FRAGCOLOR_LANE) && !e.contains(PAIR_NODES), "gm2_ideas_3: refused before: {e}");
    assert!(e.contains("LaneCycle"), "gm2_ideas_3: refused elsewhere: {e}");
    match mali_ref::outcome("gm2_ideaslane_5") {
        Ok(d) if d.is_empty() => println!("gm2_ideaslane_5: byte-equal now; move it to assert_matches"),
        Ok(d) => println!("gm2_ideaslane_5: compiles, not byte-equal: {}", d[0]),
        Err(e) => panic!("gm2_ideaslane_5: refused: {e}"),
    }
}

/// The quotient pair as the colour (gm2_ideaslane_1) and a pair of the
/// chain's lanes as a word of the colour (gm2_ideaslane_2) keep their
/// refusal at the colour's lanes.
#[test]
fn the_other_reductions_keep_their_refusals() {
    for name in ["gm2_ideaslane_1", "gm2_ideaslane_2"] {
        let e = refusal(name);
        assert!(e.contains(FRAGCOLOR_LANE) && mali_ref::is_gap(&e), "{name}: refused elsewhere: {e}");
    }
}

/// A pair of the chain's lanes outside a loop as `normalize`'s operand,
/// ideas fs c565's family (plan #508 fix-op-ideas, `nir_fs/ret_chain.rs`).
#[test]
fn gm2_ideaslane_3_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideaslane_3");
}

/// The same with two dot products after the chain: it compiles, with other
/// words than Mesa's after the chain (the operand order of the two dot
/// products, the dot product's rule, not the chain's). Byte-equal moves it
/// to `assert_matches`.
#[test]
fn gm2_ideaslane_4_compiles() {
    match mali_ref::outcome("gm2_ideaslane_4") {
        Err(e) => panic!("gm2_ideaslane_4: refused: {e}"),
        Ok(d) if d.is_empty() => println!("gm2_ideaslane_4: byte-equal now; move it to assert_matches"),
        Ok(d) => println!("gm2_ideaslane_4: not byte-equal: {}", d[0]),
    }
}
