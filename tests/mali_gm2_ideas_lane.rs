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
//!   graph's old limit of 255 nodes (plan #508 pair-graph-u16,
//!   tests/mali_pair_graph_wide.rs): they compile, with other words than
//!   Mesa's at the end of the colour (plan #508 ideas-1aca-finish).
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
//! The two gate rows run the same file. With `mali-shader-nir` the shader
//! NIR path gives Mesa's words for gm2_ideaslane_1; the refusal pin of
//! the old walks runs only without it.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[cfg(not(feature = "mali-shader-nir"))]
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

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
#[cfg(not(feature = "mali-shader-nir"))]
fn refusal(name: &str) -> String {
    match mali_ref::outcome(name) {
        Err(e) => e,
        Ok(d) if d.is_empty() => panic!("{name}: byte-equal now; move it to assert_matches"),
        Ok(d) => panic!("{name}: compiles now, not byte-equal: {}", d[0]),
    }
}

/// 1aca whole (gm2_ideas_3) and its form without the struct
/// (gm2_ideaslane_5) are past FRAGCOLOR_LANE, their three chains built, and
/// past the pair graph's old 255 nodes (plan #508 pair-graph-u16): they
/// compile, with other words than Mesa's at the end of the colour (the
/// order of the per-lamp sums and the colour's last word, plan #508
/// ideas-1aca-finish). Byte-equal moves them to `assert_matches`.
#[test]
fn ideas_1aca_compiles_past_the_old_node_limit() {
    for name in ["gm2_ideas_3", "gm2_ideaslane_5"] {
        match mali_ref::outcome(name) {
            Err(e) => panic!("{name}: refused: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: byte-equal now; move it to assert_matches"),
            Ok(d) => println!("{name}: not byte-equal: {}", d[0]),
        }
    }
}

/// The quotient pair as the colour (gm2_ideaslane_1) and a pair of the
/// chain's lanes as a word of the colour (gm2_ideaslane_2) keep their
/// refusal at the colour's lanes.
#[test]
#[cfg(not(feature = "mali-shader-nir"))]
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

/// With `mali-shader-nir` the shader NIR path gives Mesa's words for the
/// quotient pair as the colour (gm2_ideaslane_1).
#[cfg(feature = "mali-shader-nir")]
#[test]
fn gm2_ideaslane_1_matches_its_reference_on_the_shader_nir_path() {
    mali_ref::assert_matches("gm2_ideaslane_1");
}

/// gm2_ideaslane_2 (a pair of the chain's lanes as a word of the colour)
/// is the other refusal of the old walks; with the feature it only has to
/// not be refused at FRAGCOLOR_LANE (no claim about its words).
#[cfg(feature = "mali-shader-nir")]
#[test]
fn gm2_ideaslane_2_is_not_refused_at_the_colour_lane_on_the_shader_nir_path() {
    if let Err(e) = mali_ref::outcome("gm2_ideaslane_2") {
        assert!(!e.contains("a gl_FragColor lane other than"), "refused at the colour lane: {e}");
    }
}
