// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The rpi_5 deqp image's build line and end formats, checked from source:
//! `src/v3d71_board.c` (the v3d71 board file) emits `v3d_deqp: build <id>`,
//! includes `src/v3d_board.c` whose end lines carry the state words DONE,
//! INCOMPLETE and STOPPED, and the end pattern of each board that runs the
//! image (`tools/board.sh <board> facts END_RE_DEFAULT`) ends on the run's
//! last line: DONE, STOPPED, or after an INCOMPLETE record (case lines follow
//! it) the closing `INCOMPLETE END` record, never on the INCOMPLETE record.
//! Which of them board.sh judges done (DONE) and failed (INCOMPLETE,
//! STOPPED) is its own self-test's (tools/board/selftest/tryboot_selftest.sh
//! 3i2, verdict_selftest.sh 3i2b). The watchdog announcement and the UART record path
//! are present too. Acceptance c3 can then be checked without a built ELF.
//!
//! std only; the sources are read with `include_str!`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_deqp_rpi5_formats
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]

const BOARD71: &str = include_str!("../driver/samples/zephyr/deqp/src/v3d71_board.c");
const BOARD: &str = include_str!("../driver/samples/zephyr/deqp/src/v3d_board.c");
#[path = "common/board_fact.rs"]
mod board_fact;
use board_fact::{board_fact, ere_matches};

const STATES: [&str; 3] = ["DONE", "INCOMPLETE", "STOPPED"];
/// The run's last line in each route: the DONE or STOPPED record, or after
/// the INCOMPLETE record (whose case lines go on) the closing record.
const ENDS: [&str; 3] = ["DONE", "STOPPED", "INCOMPLETE END (dEQP ended after the record)"];

#[test]
fn board_file_emits_the_build_line() {
    assert!(BOARD71.contains(r#"printk("v3d_deqp: build %s\n", V3D_BUILD);"#));
    assert!(BOARD71.contains(r#"#include "v3d_board.c""#), "the end lines come from v3d_board.c");
}

#[test]
fn end_line_formats_are_emitted() {
    // the summary line: 'v3d_deqp: build <id> <state>: N cases, ...'
    assert!(BOARD.contains(r#"printk("v3d_deqp: build %s %s: %u cases, P %u F %u R %u N %u other %u\n""#));
    // the record header: 'v3d_deqp <ending>: build <id>, filter ...'
    assert!(BOARD.contains(r#""v3d_deqp %s: build %s, filter ""#));
    // every state word starts an ending string
    assert!(BOARD.contains(r#"take_record("INCOMPLETE (the photo deadline came first)")"#));
    assert!(BOARD.contains(r#""DONE, all passed""#));
    assert!(BOARD.contains(r#""STOPPED EARLY by dEQP"#));
    // the closing record after an INCOMPLETE one, the run's last line then
    assert!(BOARD.contains(r#""v3d_deqp: build %s INCOMPLETE END (%s): %u cases, P %u F %u R %u N %u other %u\n""#));
}

#[test]
fn board_sh_pi5_matches_the_state_words() {
    for board in ["pi4", "reterminal", "pi5"] {
        let end_re = board_fact(board, "END_RE_DEFAULT");
        for s in ENDS {
            let line = format!("v3d_deqp: build abc1234 {s}: 1 cases, P 1 F 0 R 0 N 0 other 0");
            assert!(ere_matches(&end_re, &line), "{board} END_RE_DEFAULT {end_re:?} does not end on {line:?}");
        }
        let rec =
            "v3d_deqp: build abc1234 INCOMPLETE (the photo deadline came first): 1 cases, P 1 F 0 R 0 N 0 other 0";
        assert!(!ere_matches(&end_re, rec), "{board} END_RE_DEFAULT {end_re:?} ends on the INCOMPLETE record");
    }
    for s in STATES {
        assert!(BOARD.contains(&format!("\"{s}")), "{s} is not an ending of v3d_board.c");
    }
}

#[test]
fn watchdog_and_uart_record_paths_are_present() {
    assert!(BOARD71.contains("rpi_wdog_announce();"));
    assert!(BOARD71.contains("CONFIG_YAKOGL_RPI5_WDOG"));
    assert!(BOARD71.contains("uart_out = __printk_get_hook();"));
    assert!(BOARD71.contains("__printk_hook_install(tap);"));
    assert!(BOARD71.contains("__stdout_hook_install(stdout_tap);"));
    assert!(BOARD.contains("uart_out((unsigned char)c);"));
}
