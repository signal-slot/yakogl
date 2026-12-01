// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 21 SHRINK cases of `tools/mali/sweep_passsets.py --delta
//! tools/cts/log` and the one regression behind them, gl_test case 128
//! (plan #367 sweep-shrink-fix, docs/notes/mali-sweep-shrink.md):
//!
//! - the 21 (149, 177-179, 206, 215, 229-240, 243, 248, 249) were no
//!   regression: the two records named `2026-11-t6-...` sorted after
//!   `2026-11-26-t6-sweep-d9efa418`, so an older record was taken for the
//!   newest. Each of the 21 is PASS in both sweeps of the d9efa418 record
//!   and was not PASS in the 1a22bd38 record; the tool now orders the
//!   records by their run date and reports no SHRINK;
//! - case 128 uniidxj was PASS until 1a22bd38 and REFUSED compile at
//!   d9efa418: `gl_FragColor = vec4(v_color.rg, fcols[fidx].ba)`, two lanes
//!   of a mediump varying beside the second word of a vec4 uniform array
//!   element read at a uniform int. It compiles again, byte for byte Mesa
//!   26.2.1's program (`tools/mali/testdata/sweep128_uniidxj`, drm-shim):
//!   the varying loaded whole (`.v4`), the element's second word alone
//!   (`IADD_IMM.i32 #0x4`, `LD_PKA.i32`). Every other place of an indexed
//!   element's lane beside part of a varying has no reference and stays
//!   refused.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_sweep_shrink
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Case 128's pair against its Mesa 26.2.1 drm-shim reference: every
/// region's words, facts and FAU words.
#[test]
fn case_128_uniidxj_matches_its_reference() {
    mali_ref::assert_matches_unset("sweep128_uniidxj");
}

/// The reference's fragment shader is the corpus source gl_test case 128
/// builds (`tools/shaders/es100/uniidx_j.frag`): one program.
#[test]
fn the_corpus_source_of_case_128_is_the_reference_s_program() {
    let r = mali_ref::Reference::load_unset("sweep128_uniidxj");
    let corpus = std::fs::read_to_string(root().join("tools/shaders/es100/uniidx_j.frag")).expect("uniidx_j.frag");
    let ours = mali_ref::compile_pair(&r.vs, &corpus).unwrap_or_else(|e| panic!("uniidx_j.frag is refused: {e}"));
    let theirs = mali_ref::compile_pair(&r.vs, &r.fs).expect("the reference pair compiles");
    assert_eq!(ours.digest(), theirs.digest());
}

/// The fragment program's shape: the varying whole, the element's second
/// word alone, 10 words (the reference's; the two-word `LD_PKA.i64` form
/// 1a22bd38 compiled had as many words and was not Mesa's).
#[test]
fn case_128_loads_one_word_of_the_element() {
    let r = mali_ref::Reference::load_unset("sweep128_uniidxj");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("compiles");
    let fs: Vec<String> = pair.fs.code.iter().map(|w| format!("{w:016x}")).collect();
    assert!(fs.len() >= 10 && fs[10..].iter().all(|w| w == "0000000000000000"), "10 words, then padding: {fs:?}");
    assert_eq!(fs[0], "085c80083200007d", "LD_VAR_BUF_IMM.f32 .v4");
    assert_eq!(fs[4], "0110c10000000441", "IADD_IMM.i32 r1, r1^, #0x4");
    assert_eq!(fs[5], "406a81825800c041", "LD_PKA.i32 @r1, r1^, 0x0");
}

const VS: &str = "attribute vec4 a_pos; attribute vec4 a_color; varying vec4 v_color; \
                  void main() { gl_Position = a_pos; v_color = a_color; }";

fn fs(colour: &str) -> String {
    format!(
        "precision mediump float; uniform vec4 fcols[4]; uniform int fidx; varying vec4 v_color; \
         void main() {{ gl_FragColor = {colour}; }}"
    )
}

/// The neighbours of case 128's colour that no reference draws: the
/// element's first word, its lanes out of place, one lane of it, the
/// varying's lanes out of place. Each stays refused as it was at d9efa418.
#[test]
fn unmeasured_places_of_an_indexed_element_beside_part_of_a_varying_stay_refused() {
    for colour in [
        "vec4(fcols[fidx].rg, v_color.ba)",
        "vec4(v_color.rg, fcols[fidx].rg)",
        "vec4(v_color.rg, fcols[fidx].ab)",
        "vec4(v_color.r, fcols[fidx].gba)",
        "vec4(v_color.rgb, fcols[fidx].a)",
        "vec4(v_color.gr, fcols[fidx].ba)",
    ] {
        match mali_ref::compile_pair(VS, &fs(colour)) {
            Ok(_) => panic!("{colour}: compiles, with no reference"),
            Err(e) => assert!(e.contains("is not lowered yet"), "{colour}: {e}"),
        }
    }
}

/// The verdict of each case in each sweep of a record of tools/cts/log.
fn sweeps(record: &str) -> Vec<BTreeMap<u32, String>> {
    (1..=2)
        .map(|n| {
            let p = root().join(format!("tools/cts/log/{record}/sweep-{n}.verdicts.txt"));
            let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            text.lines()
                .filter_map(|l| {
                    let rest = l.strip_prefix("panthor-gltest: verdict case ")?;
                    let (case, rest) = rest.split_once(' ')?;
                    let (_, verdict) = rest.split_once(": ")?;
                    Some((case.parse().ok()?, verdict.split(' ').next().unwrap_or("").to_string()))
                })
                .collect()
        })
        .collect()
}

/// The 21 cases `--delta` named as SHRINK, and the class of each
/// (docs/notes/mali-sweep-shrink.md, section 2).
const SHRINK_21: [u32; 21] =
    [149, 177, 178, 179, 206, 215, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 243, 248, 249];

/// Each of the 21 is PASS in both sweeps of the newest record (d9efa418,
/// 2026-11-26) and was not PASS in the record before it (1a22bd38,
/// 2026-11-12): passes gained, read backwards by the tool.
#[test]
fn the_21_shrink_cases_are_passes_the_newest_record_gained() {
    let (new, old) = (sweeps("2026-11-26-t6-sweep-d9efa418"), sweeps("2026-11-t6-sweep-1a22bd38"));
    for case in SHRINK_21 {
        for (n, s) in new.iter().enumerate() {
            assert_eq!(s.get(&case).map(String::as_str), Some("PASS"), "case {case}, d9efa418 sweep {}", n + 1);
        }
        for (n, s) in old.iter().enumerate() {
            assert_ne!(s.get(&case).map(String::as_str), Some("PASS"), "case {case}, 1a22bd38 sweep {}", n + 1);
        }
    }
    /* the one case that did leave PASS between the two records */
    for s in &old {
        assert_eq!(s.get(&128).map(String::as_str), Some("PASS"));
    }
    for s in &new {
        assert_eq!(s.get(&128).map(String::as_str), Some("REFUSED"));
    }
}

/// `sweep_passsets.py --delta tools/cts/log` exits 0 and names no SHRINK;
/// the two records without a day in their name are ordered before the
/// record of 2026-11-26. Without python3 this prints `GAP` and checks
/// nothing (a gap, not a pass).
#[test]
fn sweep_passsets_delta_reports_no_shrink() {
    let out = match std::process::Command::new("python3")
        .args(["-I", "tools/mali/sweep_passsets.py", "--delta", "tools/cts/log"])
        .current_dir(root())
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            println!("GAP sweep_passsets_delta_reports_no_shrink: python3 does not run ({e})");
            return;
        }
    };
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "exit {:?}:\n{text}{}", out.status.code(), String::from_utf8_lossy(&out.stderr));
    assert!(!text.contains("SHRINK"), "{text}");
    let at = |name: &str| text.find(&format!("\n{name} ")).unwrap_or_else(|| panic!("no line of {name}:\n{text}"));
    assert!(at("2026-11-t6-sweep336") < at("2026-11-t6-sweep-1a22bd38"), "{text}");
    assert!(at("2026-11-t6-sweep-1a22bd38") < at("2026-11-26-t6-sweep-d9efa418"), "{text}");
}
