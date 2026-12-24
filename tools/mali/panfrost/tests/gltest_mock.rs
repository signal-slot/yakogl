// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_gltest --mock` on the host: gl_test's cases through the whole binary
//! (the parent, a `--one` child each, gl_test.c, the GL core, the arch-7
//! path) over the G31 mock OSAL (src/mock_g31.rs). No GPU runs the kicks,
//! so a built case reads PASS or FAIL by what the CPU left in the target;
//! what is held here is which cases the GL path builds and the whole
//! reason of a refused one, as the board's run will print it.
//!
//! `cargo test -p yakogl-mali-panfrost --test gltest_mock`

use std::process::Command;

/// The verdict lines of `pf_gltest --mock <cases>`, as (case, verdict word,
/// the rest).
fn verdicts(cases: &[u32]) -> Vec<(u32, String, String)> {
    let out = Command::new(env!("CARGO_BIN_EXE_pf_gltest"))
        .arg("--mock")
        .args(cases.iter().map(u32::to_string))
        .args(["--timeout", "120"])
        .output()
        .expect("pf_gltest runs");
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .filter_map(|l| l.strip_prefix("pf_gltest: verdict case "))
        .map(|l| {
            let (case, rest) = l.split_once(' ').unwrap();
            let (_, rest) = rest.split_once(": ").unwrap();
            let (word, why) = rest.split_once(' ').unwrap_or((rest, ""));
            (case.parse().unwrap(), word.to_string(), why.to_string())
        })
        .collect()
}

/// A case the arch-7 path builds reads PASS or FAIL on the mock, never
/// REFUSED or FAULT: 1 (the clear and a triangle), 191 (`varyfma`, a
/// vertex shader's varying from uniforms, which Mesa types uint32:
/// jm_ref/gl/uniform_varying), 249 (`linewidth`).
#[test]
fn the_cases_the_arch7_path_builds_are_not_refused() {
    for (case, word, why) in verdicts(&[1, 191, 249]) {
        assert!(word == "PASS" || word == "FAIL", "case {case}: {word} {why}");
    }
}

/// A refused case names the refusal whole: an occlusion query (196,
/// `occl`) is refused by the query's begin and by its counted draw, with
/// no fault (the arch-10 counter block is not the job manager's).
#[test]
fn an_occlusion_query_is_refused_whole() {
    let v = verdicts(&[196]);
    assert_eq!(v.len(), 1);
    let (_, word, why) = &v[0];
    assert_eq!((word.as_str(), why.as_str()), ("REFUSED", "draw: mali jm: an occlusion query is not built yet"));
}
