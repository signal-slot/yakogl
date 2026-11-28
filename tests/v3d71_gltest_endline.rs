// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 5 gl_test's end line and per-case verdict lines against what
//! `tools/board.sh pi5` reads.
//!
//! - The end line: main_rpi5.c's `printk("v3d_gl_test RECORD end, build
//!   %s\n")` must begin with the `v3d_gl_test RECORD end` alternative of the
//!   pi5 `END_RE_DEFAULT` (an anchored `^(...)` regex), or the run would sit
//!   until RUN_BOUND.
//! - The verdict line: the runner's `gl_test: case {c} {name}: {verdict}`
//!   (driver/tools/pvrlab/runner/src/lib.rs, which gl_test.c links), with its
//!   PASS/FAIL/TIMEOUT words, must match the pattern board.sh's `single_case`
//!   greps (`gl_test: case $n [^:]*: (PASS|FAIL|TIMEOUT)`) and its fail test
//!   (`: (FAIL|TIMEOUT)$`).
//! - A refusal: the back end's `yakogl/v3d: draw refused: <why>` and the
//!   record's `v3d_gl_test: case %d %s` are the prefixes
//!   tools/cts/pi5-gltest-verdicts.sh reads.
//!
//! The sources are read as text with `include_str!` (cargo rebuilds the test
//! when one changes); std only, the regexes are matched by hand.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_gltest_endline
//! ```

const BOARD_SH: &str = include_str!("../tools/board.sh");
const MAIN_RPI5: &str = include_str!("../driver/samples/zephyr/gl_test/src/main_rpi5.c");
const RUNNER: &str = include_str!("../driver/tools/pvrlab/runner/src/lib.rs");
const BACKEND: &str = include_str!("../src/v3d/backend.rs");
const VERDICTS_SH: &str = include_str!("../tools/cts/pi5-gltest-verdicts.sh");

/// The top-level alternatives of the pi5 `END_RE_DEFAULT='^(...)'`.
fn pi5_end_alternatives() -> Vec<&'static str> {
    let at = BOARD_SH.find("\npi5)").expect("board.sh has a pi5 arm");
    let arm = &BOARD_SH[at..];
    let arm = &arm[..arm.find("\n    ;;").expect("pi5 arm end")];
    let line = arm.lines().find(|l| l.trim_start().starts_with("END_RE_DEFAULT='")).expect("pi5 END_RE_DEFAULT");
    let body = line.split_once("='^(").expect("anchored group").1;
    let body = body.rsplit_once(")'").expect("group end").0;
    let (mut out, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in body.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => {
                out.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&body[start..]);
    out
}

/// The format string of the first `printk("<prefix>...")` in `src`.
fn printk_format<'a>(src: &'a str, prefix: &str) -> &'a str {
    let at = src.find(&format!("printk(\"{prefix}")).unwrap_or_else(|| panic!("no printk(\"{prefix}"));
    let rest = &src[at + "printk(\"".len()..];
    &rest[..rest.find('"').expect("format end")]
}

/// `gl_test: case $n [^:]*: (PASS|FAIL|TIMEOUT)` (grep -oE, unanchored).
fn single_case_matches(line: &str, n: u32) -> bool {
    let pre = format!("gl_test: case {n} ");
    line.match_indices(&pre).any(|(at, _)| {
        let rest = &line[at + pre.len()..];
        // [^:]* takes everything before the first colon
        match rest.split_once(':') {
            Some((_, tail)) => ["PASS", "FAIL", "TIMEOUT"].iter().any(|v| tail.starts_with(&format!(" {v}"))),
            None => false,
        }
    })
}

/// `: (FAIL|TIMEOUT)$`: single_case's fail rule.
fn single_case_fails(line: &str) -> bool {
    line.ends_with(": FAIL") || line.ends_with(": TIMEOUT")
}

#[test]
fn end_line_begins_with_the_pi5_end_alternative() {
    let alts = pi5_end_alternatives();
    assert!(alts.contains(&"v3d_gl_test RECORD end"), "{alts:?}");
    let fmt = printk_format(MAIN_RPI5, "v3d_gl_test RECORD end");
    assert_eq!(fmt, "v3d_gl_test RECORD end, build %s\\n");
    let printed = fmt.replace("%s", "bb51b3aa0").replace("\\n", "");
    assert!(printed.starts_with("v3d_gl_test RECORD end"), "{printed}");
    // the record's start line is not an end: it carries a comma after RECORD
    let start = printk_format(MAIN_RPI5, "v3d_gl_test RECORD (");
    assert!(!alts.iter().any(|a| start.starts_with(a)), "{start}");
}

#[test]
fn board_sh_single_case_pattern_is_the_one_checked_here() {
    assert!(
        BOARD_SH.contains(r#"grep -aoE "gl_test: case $n [^:]*: (PASS|FAIL|TIMEOUT)""#),
        "board.sh single_case pattern changed"
    );
    assert!(BOARD_SH.contains(r#"grep -qE ': (FAIL|TIMEOUT)$' <<<"$l""#), "board.sh fail rule changed");
}

#[test]
fn runner_verdict_line_matches_the_board_pattern() {
    assert!(RUNNER.contains(r#"writeln!(l, "gl_test: case {c} {name}: {verdict}")"#), "runner verdict format changed");
    for (word, fails) in [("PASS", false), ("FAIL", true), ("TIMEOUT", true)] {
        assert!(RUNNER.contains(&format!("=> \"{word}\"")), "runner lacks verdict {word}");
        // P9's six cases with the names the runner prints for them
        for (c, name) in
            [(5, "msaa"), (58, "clearscis"), (59, "clearmask"), (66, "clearvp"), (67, "fbods"), (102, "maskclear")]
        {
            let line = format!("gl_test: case {c} {name}: {word}");
            assert!(single_case_matches(&line, c), "{line}");
            assert_eq!(single_case_fails(&line), fails, "{line}");
            // after a console stamp too (grep -o is unanchored)
            assert!(single_case_matches(&format!("[00:00:01.000,000] {line}"), c), "{line}");
        }
    }
    // a skip, another case's line and the record's line are no verdict of case 59
    assert!(!single_case_matches("gl_test: case 59 clearmask: SKIP (no)", 59));
    assert!(!single_case_matches("gl_test: case 5 tri: PASS", 59));
    assert!(!single_case_matches("v3d_gl_test: case 59 FAIL", 59));
}

#[test]
fn refusal_and_record_lines_are_what_the_verdict_reader_reads() {
    assert!(BACKEND.contains(r#"glog!("yakogl/v3d: draw refused: {}", why)"#));
    assert!(VERDICTS_SH.contains("/^yakogl\\/v3d: draw refused: /"));
    assert!(VERDICTS_SH.contains("/^gl_test: case [0-9]+ [^ :]+: /"));
    assert_eq!(printk_format(MAIN_RPI5, "v3d_gl_test: case "), "v3d_gl_test: case %d %s\\n");
    for w in ["PASS", "FAIL", "SKIP", "TIMEOUT"] {
        assert!(MAIN_RPI5.contains(&format!("return \"{w}\";")), "rc_name lacks {w}");
    }
    assert!(VERDICTS_SH.contains("/^v3d_gl_test: case [0-9]+ /"));
}
