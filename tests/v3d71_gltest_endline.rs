// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 5 gl_test's end line and per-case verdict lines against what
//! `tools/board.sh pi5` reads: the end line `v3d_gl_test RECORD end, build
//! <id>` (main_rpi5.c) must be matched by the pi5 `END_RE_DEFAULT`
//! (`tools/board.sh pi5 facts`), the runner's verdict line `gl_test: case <n>
//! <name>: PASS|FAIL|TIMEOUT` (driver/tools/pvrlab/runner, which gl_test.c
//! links) is the form board.sh's `single_case` is tested on (its self-test,
//! tools/board/selftest/verdict_selftest.sh 2b1), and the refusal reason must be told apart by the
//! `yakogl/v3d: draw refused: ` prefix that `tools/cts/pi5-gltest-verdicts.sh`
//! reads. The sources are read with `include_str!` as text; std only.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_gltest_endline
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]

const MAIN_RPI5: &str = include_str!("../driver/samples/zephyr/gl_test/src/main_rpi5.c");
const RUNNER: &str = include_str!("../driver/tools/pvrlab/runner/src/lib.rs");
const BACKEND: &str = include_str!("../src/v3d/backend.rs");
const VERDICTS_SH: &str = include_str!("../tools/cts/pi5-gltest-verdicts.sh");

#[path = "common/board_fact.rs"]
mod board_fact;
use board_fact::{board_fact, ere_matches};

/// The C format string of the first `printk("<prefix>...")` in `src`.
fn printk_format(src: &str, prefix: &str) -> String {
    let at = src.find(&format!("printk(\"{prefix}")).unwrap_or_else(|| panic!("no printk {prefix}"));
    let rest = &src[at + "printk(\"".len()..];
    rest[..rest.find('"').expect("format end")].to_string()
}

#[test]
fn end_line_format_starts_with_the_board_end_text() {
    let fmt = printk_format(MAIN_RPI5, "v3d_gl_test RECORD end");
    assert_eq!(fmt, "v3d_gl_test RECORD end, build %s\\n");
    // the printed line, as board.sh's end pattern reads it (past the
    // console's stamp, which the pattern does not see)
    let printed = fmt.replace("%s", "abc1234").replace("\\n", "");
    let end_re = board_fact("pi5", "END_RE_DEFAULT");
    assert!(ere_matches(&end_re, &printed), "pi5 END_RE_DEFAULT {end_re:?} does not end on {printed:?}");
}

#[test]
fn per_case_record_line_names_the_verdicts_board_reads() {
    // main_rpi5.c's record: "v3d_gl_test: case %d %s" with rc_name().
    assert_eq!(printk_format(MAIN_RPI5, "v3d_gl_test: case "), "v3d_gl_test: case %d %s\\n");
    for w in ["\"PASS\"", "\"FAIL\"", "\"SKIP\"", "\"TIMEOUT\""] {
        assert!(MAIN_RPI5.contains(&format!("return {w};")), "rc_name lacks {w}");
    }
    assert!(VERDICTS_SH.contains("/^v3d_gl_test: case [0-9]+ /"));
}

#[test]
fn runner_verdict_line_is_the_form_board_sh_reads() {
    // "gl_test: case <n> <name>: PASS|FAIL|TIMEOUT", the lines board.sh's
    // single_case is run on in its self-test (verdict_selftest.sh 2b1)
    assert!(RUNNER.contains(r#"writeln!(l, "gl_test: case {c} {name}: {verdict}")"#));
    for v in ["PASS", "FAIL", "TIMEOUT"] {
        assert!(RUNNER.contains(&format!("=> \"{v}\"")), "runner lacks verdict {v}");
    }
}

#[test]
fn refusal_line_is_the_prefix_the_verdict_reader_reads() {
    assert!(BACKEND.contains(r#"glog!("yakogl/v3d: draw refused: {}", why)"#));
    assert!(VERDICTS_SH.contains("/^yakogl\\/v3d: draw refused: /"));
    assert!(VERDICTS_SH.contains("/^gl_test: case [0-9]+ [^ :]+: /"));
}
