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
//! What is checked is the chain's own rows, from the load of `p` to the
//! last outer select:
//!
//! - gm2_ideaslane_7 (three chains of one `p`): byte-equal to the
//!   reference's rows.
//! - gm2_ideaslane_6 (one chain): the reference's rows with the register
//!   numbers left out. Mesa converts `p`'s (z, w) pair before its (x, y)
//!   pair there, which this lowering does not, so the registers differ.
//!
//! The rest of those two programs (the readers of the lanes: `normalize`
//! of lone lanes, the order of the sums) and gm2_ideaslane_5 are other
//! forms; the tests print where each stands. 1aca itself (gm2_ideas_3) is
//! past the lane and refused at its specular term, pinned below.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_lane
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const FRAGCOLOR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// The rows of one chain, from the load of `p` to its last outer select
/// (gm2_ideaslane_6.expect.json), and of three chains of one `p`
/// (gm2_ideaslane_7.expect.json).
const ROWS_ONE: usize = 39;
const ROWS_THREE: usize = 91;

/// The reference's fragment words.
fn reference_words(json: &str) -> Vec<u64> {
    let at = json.find("\"fs.fragment\":").expect("the fragment region");
    let r = &json[at..];
    let r = &r[r.find("\"words\":").expect("its words")..];
    let (open, close) = (r.find('[').expect("a list"), r.find(']').expect("its end"));
    r[open + 1..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect()
}

/// A word's text with the register numbers left out (`r12^` is `r^`).
fn shape(w: u64) -> String {
    let mut t = String::new();
    isa::describe_word(w, &mut t).unwrap();
    let mut out = String::new();
    let mut prev = ' ';
    let mut skip = false;
    for c in t.chars() {
        if skip && c.is_ascii_digit() {
            continue;
        }
        skip = c == 'r' && !prev.is_ascii_alphanumeric() && prev != '.';
        out.push(c);
        prev = c;
    }
    out
}

/// (ours, the reference's) fragment words of reference `name`, which must
/// compile.
fn fragment_words(name: &str) -> (Vec<u64>, Vec<u64>) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    match mali_ref::differences(&r, &pair).first() {
        None => println!("{name}: the whole pair is byte-equal now; make this test assert_matches"),
        Some(d) => println!("{name}: past the chain's rows the pair differs: {}", d.lines().next().unwrap_or("")),
    }
    (pair.fs.code, reference_words(&r.json))
}

/// Three chains of one `p`, their inner selects side by side: every row of
/// the chains is the reference's.
#[test]
fn gm2_ideaslane_7_the_three_chains_rows_are_the_references() {
    let (ours, theirs) = fragment_words("gm2_ideaslane_7");
    assert!(ours.len() >= ROWS_THREE && theirs.len() >= ROWS_THREE);
    if let Some(d) = mali_ref::word_diff("gm2_ideaslane_7 chains", &ours[..ROWS_THREE], &theirs[..ROWS_THREE]) {
        panic!("{d}");
    }
}

/// One chain: every row of the chain is the reference's but for the
/// register numbers.
#[test]
fn gm2_ideaslane_6_the_chains_rows_are_the_references_but_for_registers() {
    let (ours, theirs) = fragment_words("gm2_ideaslane_6");
    assert!(ours.len() >= ROWS_ONE && theirs.len() >= ROWS_ONE);
    let rows = |w: &[u64]| w[..ROWS_ONE].iter().map(|&x| shape(x)).collect::<Vec<_>>();
    let (o, t) = (rows(&ours), rows(&theirs));
    for (i, (a, b)) in o.iter().zip(&t).enumerate() {
        assert_eq!(a, b, "row {i}");
    }
    /* the rows the note names: fp32 inner selects, an fp16 outer one */
    let count = |s: &str| o.iter().filter(|r| r.starts_with(s)).count();
    assert_eq!(count("CSEL.u32.eq"), 6, "{o:#?}");
    assert_eq!(count("MUX.v2i16"), 3, "{o:#?}");
    assert_eq!(count("S16_TO_S32"), 2, "{o:#?}");
    assert_eq!(count("LSHIFT_AND.v2i16"), 1, "{o:#?}");
}

/// The specular term on three chains (gm2_ideaslane_5) is past the lane
/// and refused at an operand form; a pair of the chain's lanes
/// (gm2_ideaslane_2..4, ideas fs c565's family) and the quotient pair as
/// the colour (gm2_ideaslane_1) keep their refusals.
#[test]
fn the_other_reductions_keep_or_move_to_their_own_refusals() {
    let pins = [
        ("gm2_ideaslane_1", FRAGCOLOR_LANE),
        ("gm2_ideaslane_2", FS_OPERAND),
        ("gm2_ideaslane_3", FS_OPERAND),
        ("gm2_ideaslane_4", FS_OPERAND),
        ("gm2_ideaslane_5", FS_OPERAND),
    ];
    let moved: Vec<String> = pins.iter().filter_map(|(n, gap)| mali_ref::refusal_change(n, gap)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// 1aca whole (gm2_ideas_3) is past FRAGCOLOR_LANE. Its three chains are
/// built; the next stop is its specular term, `pow(..) * lamps[k].spc`: the
/// pair of two products of one `fpow` by two different constants goes back
/// to itself through `lane_tree` and is refused as `Defect(LaneCycle)`
/// (`lane_tree.rs` `pair_node`), before the pair graph's node limit is
/// reached. The item that lowers that pair moves this pin.
#[test]
fn ideas_1aca_is_past_its_colour_lane() {
    match mali_ref::outcome("gm2_ideas_3") {
        Ok(d) if d.is_empty() => println!("gm2_ideas_3: byte-equal now; make this test assert_matches"),
        Ok(d) => println!("gm2_ideas_3: compiles now, not byte-equal: {}", d[0].lines().next().unwrap_or("")),
        Err(e) => {
            assert!(!e.contains(FRAGCOLOR_LANE), "{e}");
            assert!(e.contains("LaneCycle") || mali_ref::is_gap(&e), "refused with no gap's message: {e}");
            println!("gm2_ideas_3: refused: {e}");
        }
    }
}
