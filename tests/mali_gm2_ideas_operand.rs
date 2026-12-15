// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas' fs c565 past FS_OPERAND on the Mali (plan #508
//! fix-op-ideas; docs/notes/mali-ideas.md section 5), against the Mesa
//! 26.2.1 drm-shim references `tools/mali/testdata/gm2_ideasop_*` and
//! `gm2_ideas_2` (c565 itself):
//!
//! - the select on `a.w == 0.0 && b.w == 0.0`, the 16-bit `iand` Mesa keeps
//!   when both compares are read again (`kept_and`, `lane_tree.rs`): byte-
//!   equal in gm2_ideasop_8 and _9, and still refused where Mesa folds it
//!   (nir_opt_algebraic.py:1213, gm2_ideasop_1..3);
//! - `b.xyz / b.w - a.xyz / a.w` of a uniform and a varying: byte-equal
//!   (gm2_ideasop_5);
//! - c565's function: compiled, its selects fp16 `MUX.v2i16` where Mesa
//!   widens the chain to fp32 (`CSEL.u32.eq`, narrowed after), the same
//!   values in other words (section 5.6); every word after the chain is
//!   Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_operand
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";

/// The `iand` both of whose compares the later `if`s read again, its
/// select a pair's `MUX.v2i16 r2, r3^, r2^, r1.h00`: the `&&` first
/// (gm2_ideasop_8) and last (gm2_ideasop_9, its compares before the first
/// `if`'s selects).
#[test]
fn a_kept_and_of_two_equalities_selects_as_mesa_does() {
    mali_ref::assert_matches("gm2_ideasop_8");
    mali_ref::assert_matches("gm2_ideasop_9");
}

/// The uniform's divided lanes beside the varying's, the varying's
/// quotient the negated addend (`FMA.v2f16 r0, u2.w0, r1^.h00, r0^.neg`).
#[test]
fn a_uniform_divided_by_its_own_lane_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_5");
}

/// `pow(max(0.0, dot(..)), #k)`, c565's specular term, was lowered before.
#[test]
fn the_specular_power_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_7");
}

/// An `iand` with a compare read once is Mesa's `feq(fadd(fabs(a),
/// fabs(b)), 0.0)` (nir_opt_algebraic.py:1213), not lowered; nor is a
/// compare of two lanes of one varying, which Mesa folds back to fp32
/// (vbranch_8).
#[test]
fn forms_mesa_folds_stay_refused() {
    let moved: Vec<String> = ["gm2_ideasop_1", "gm2_ideasop_2", "gm2_ideasop_3", "vbranch_8"]
        .iter()
        .filter_map(|n| mali_ref::refusal_change(n, FS_OPERAND))
        .collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

fn fragment_text(code: &[u64]) -> Vec<String> {
    code.iter()
        .filter(|w| **w != 0)
        .map(|w| {
            let mut s = String::new();
            isa::describe_word(*w, &mut s).unwrap();
            s
        })
        .collect()
}

/// The reference's fragment program text (`fs.fragment`'s `text`).
fn reference_text(json: &str) -> Vec<String> {
    let region = &json[json.find("\"fs.fragment\"").expect("fs.fragment")..];
    let list = &region[region.find("\"text\": [").expect("text") + 9..];
    let list = &list[..list.find(']').expect("end of text")];
    list.split("\",").map(|l| l.trim().trim_matches(|c| c == '"' || c == ',').to_string()).collect()
}

/// c565's function (gm2_ideasop_4 alone, gm2_ideasop_6 with an undivided
/// last return, gm2_cf_earlyret_fs the early returns of the shader, and
/// c565 itself): each compiles, and differs from its reference only in the
/// fragment program's words (the fp16 select chain, section 5.6).
#[test]
fn the_function_of_c565_compiles_with_fp16_selects() {
    for name in ["gm2_ideasop_4", "gm2_ideasop_6", "gm2_cf_earlyret_fs", "gm2_ideas_2"] {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let d = mali_ref::differences(&r, &pair);
        assert!(
            d.len() == 1 && d[0].starts_with("fs.fragment: ") && d[0].contains("words ours"),
            "{name}: other differences than the fragment program's words:\n{}",
            d.join("\n")
        );
        let ours = fragment_text(&pair.fs.code);
        assert!(!ours.iter().any(|l| l.starts_with("CSEL")), "{name}: no fp32 select:\n{}", ours.join("\n"));
        assert!(ours.iter().any(|l| l.starts_with("LSHIFT_AND.v2i16")), "{name}: the kept `iand`");
    }
}

/// c565's words from the second varying's load to the end (the reflection,
/// `pow`, the lit colour, ATEST and BLEND) are Mesa's.
#[test]
fn c565_after_its_select_chain_matches_its_reference() {
    let r = mali_ref::Reference::load("gm2_ideas_2");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let from = |t: Vec<String>| -> Vec<String> {
        let i = t.iter().position(|l| l.starts_with("LD_VAR_BUF_IMM.f32.slot1")).expect("the second load");
        t[i..].to_vec()
    };
    let ours = from(fragment_text(&pair.fs.code));
    let theirs = from(reference_text(&r.json));
    assert_eq!(ours, theirs, "c565's tail");
}
