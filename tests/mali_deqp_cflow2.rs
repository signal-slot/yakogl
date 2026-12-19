// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//!
//! The CONTROL_FLOW shapes of the T6 GLES2 host refusals against their Mesa
//! 26.2.1 references `tools/mali/testdata/deqp_cflow2_*` (plan #435, items
//! cflow2-refs and cflow2-lower; the design is
//! `docs/notes/mali-cflow2-lowering.md`). Each reference is one dEQP-GLES2
//! case's pair drawn on Mesa's drm-shim with `--uniform-values`; the letters
//! are the design's.
//!
//! - [`KEPT`]: the lowered shapes. Each is a loop Mesa keeps, so our words
//!   carry the kept-loop pass counter (nir_fs.rs `loop_cap_limit`, a
//!   DELIBERATE deviation from Mesa). Their fragment words are compared word
//!   by word with the cap's edits (`CapEdit`) in
//!   `src/shaderc/online/mali/cflow2_tests.rs`, the expect.json's
//!   `fs.fragment` words and text. Here, through the GL entry points, each
//!   pair compiles and its one difference from the reference is the
//!   fragment program's word count, ours by the cap's words longer: the
//!   vertex regions, the FAU words and the facts are Mesa's. With the
//!   shader NIR path in the product (feature `mali-shader-nir`, the second
//!   gate row) that path compiles each of them to Mesa's words exactly: it
//!   gives a kept loop no pass counter (plan #185 loop-cap) yet, so they
//!   are pinned byte-equal there (issue #11251).
//! - [`REFUSALS`]: the shapes still refused, each with the gap that
//!   refused it when drawn; each is refused as a gap or compiles, and a move
//!   is printed. [`compares`] holds their byte compares, `#[ignore]`d until
//!   a lowering lifts them; the lowering that lifts one moves it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cflow2
//! cargo test -p yakogl-shaderc-mali --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --lib cflow2_tests
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The lowered kept-loop shapes (without the `deqp_cflow2_` prefix), each
/// with its fragment program's word counts, ours and Mesa's: Mesa's words
/// plus the cap's (three per loop: the pre-header's limit, the header's step
/// and compare; one more `LSHIFT_OR` where the stop joins an OR-ed exit).
const KEPT: &[(&str, usize, usize)] = &[
    /* A: the body's `continue` and the dead test after it dropped */
    ("dw_uncont", 26, 23),
    /* B: `if (c1) break;` and the tail test one terminator */
    ("ubreak_dw", 30, 26),
    /* H, I: one kept loop in another */
    ("kept_for_nested", 36, 30),
    ("kept_while_nested", 36, 30),
    /* K: a do-while opening with its inner do-while */
    ("dw_tricky1", 37, 31),
    /* J: two inner do-whiles in sequence in the outer do-while, three
     * kept loops (plan #494 fix-lp3-dowhile) */
    ("kept_dw_seq", 48, 39),
];

/// The walk's `if` refusal (`MaliError::ControlFlow`).
const CONTROL_FLOW: &str = "control flow (if, a loop, a return before the end)";
/// `MaliError::LoopMediump`.
const LOOP_MEDIUMP: &str =
    "a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge)";

/// The link's refusal of a varying the stages place apart
/// (`link.rs` `MALI_LAYOUTS_DIFFER`), whole as the pair's log has it.
const LINK_OFFSETS_B: &str =
    "online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('b')";
/// `MaliError::FsOperandForm`.
const FS_OPERAND_FORM: &str =
    "a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first)";
/// The shapes still refused (without the `deqp_cflow2_` prefix), with the
/// first refusal of their pair, without the "Valhall: " prefix and the " is
/// not lowered yet" suffix.
const REFUSALS: &[(&str, &str)] = &[
    /* C, D, E, F: fp32 selects at the join, narrowed at the colour store
     * (the design's step 3, not lowered) */
    ("struct_condassign", CONTROL_FLOW),
    /* D: joined at 32 bits since plan #494 ctrl-fs-select32; its fp16
     * side subtracts the link's constant lanes, which Mesa keeps as fp16
     * operations on a `MKVEC.v2i16` of a varying's lane and the constant */
    ("fo_basic10", FS_OPERAND_FORM),
    ("rnd_cond79", CONTROL_FLOW),
    /* the fragment `if` on `ivec2 !=` flattened since plan #494
     * ctrl-fs-intcond (walk_if.rs `sel32_lanes`); Mesa's vertex shader
     * stores only `b.z`, the lane the fragment shader reads, at offset 0 */
    ("rnd_cond12", LINK_OFFSETS_B),
    /* G: a struct local's lanes carried as 32-bit phis (step 4). The
     * header takes its lone lanes since plan #494 fix-fs-lone16-phi (a
     * 32-bit entry value narrowed before the loop), so the first refusal
     * is the body's `if` */
    ("kept_idx_struct", CONTROL_FLOW),
    /* L: Mesa keeps the array in scratch memory, which neither the
     * compiler nor the frame builder has (blocked) */
    ("kept_idx_tmparr", LOOP_MEDIUMP),
];

#[test]
fn kept_shapes_differ_by_the_cap_alone() {
    let mut moved = Vec::new();
    for &(name, ours, mesa) in KEPT {
        let full = format!("deqp_cflow2_{name}");
        let r = mali_ref::Reference::load(&full);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                if cfg!(feature = "mali-shader-nir") {
                    /* the shader NIR path's kept loop: Mesa's words, no cap */
                    if !d.is_empty() {
                        moved.push(format!("{full}: expected Mesa's words, got:\n{}", d.join("\n")));
                    }
                } else {
                    let want = format!("fs.fragment: {ours} words ours, {mesa} reference");
                    if d.len() != 1 || !d[0].starts_with(&want) {
                        moved.push(format!("{full}: expected only `{want}`, got:\n{}", d.join("\n")));
                    }
                }
            }
            Err(e) => moved.push(format!("{full}: refused again: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// Each of [`REFUSALS`] is refused as a gap or compiles
/// (`mali_ref::refusal_change`): a refusal that moves, or a compile, is
/// printed, not a failure.
#[test]
fn refusals_pinned() {
    let broken: Vec<String> = REFUSALS
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_cflow2_{name}"), text))
        .collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// The byte compares that become the gate once a lowering lifts a refusal
/// (`--ignored`): C to F with no loop compare here as they are; G and L
/// keep a loop, so need `CapEdit` in `cflow2_tests.rs`.
#[test]
#[ignore = "refused: steps C-G and L of docs/notes/mali-cflow2-lowering.md"]
fn compares() {
    for (name, _) in REFUSALS {
        mali_ref::assert_matches(&format!("deqp_cflow2_{name}"));
    }
}

/// Every `deqp_cflow2_*` reference is in one table.
#[test]
fn references_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.strip_prefix("deqp_cflow2_").and_then(|n| n.strip_suffix(".expect.json")).map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        KEPT.iter().map(|k| k.0.to_string()).chain(REFUSALS.iter().map(|r| r.0.to_string())).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_cflow2_* reference is in no table, or the other way round");
}
