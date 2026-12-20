// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The start and end lines the Pi 5 images print (gl_test's `v3d_gl_test
//! RECORD end`, deqp's `v3d_deqp: build <id> DONE|STOPPED|INCOMPLETE END`) against
//! `tools/board.sh pi5`'s `END_RE_DEFAULT` (`board.sh pi5 facts`): if either side is renamed, the
//! board run would no longer end on the image's own end and would sit until
//! its bound.
//!
//! The sources are read with `include_str!`, so cargo rebuilds this test when
//! one of them changes and the gate's tree key sees it; the pi5's value is
//! read through board.sh when the test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_rpi5_markers
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]

const GL_TEST_C: &str = include_str!("../driver/samples/zephyr/gl_test/src/main_rpi4.c");
const DEQP_C: &str = include_str!("../driver/samples/zephyr/deqp/src/v3d_board.c");

#[path = "common/board_fact.rs"]
mod board_fact;
use board_fact::board_fact;

/// The alternatives of the pi5 `END_RE_DEFAULT`.
fn end_alternatives() -> Vec<String> {
    let re = board_fact("pi5", "END_RE_DEFAULT");
    let body = re.strip_prefix("^(").expect("regex start");
    let body = body.strip_suffix(')').expect("regex end");
    // split at the top-level '|' (the groups in it are not split)
    let mut out = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, c) in body.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => {
                out.push(body[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(body[start..].to_string());
    out
}

#[test]
fn gl_test_end_line_is_a_pi5_end() {
    let alts = end_alternatives();
    assert!(alts.iter().any(|a| a == "v3d_gl_test RECORD end"), "{alts:?}");
    assert!(
        GL_TEST_C.contains("printk(\"v3d_gl_test RECORD end, build %s\\n\", V3D_BUILD)"),
        "gl_test no longer prints 'v3d_gl_test RECORD end, build <id>'"
    );
    assert!(GL_TEST_C.contains("v3d_gl_test RECORD, build %s"), "gl_test record start line");
}

#[test]
fn deqp_end_line_is_a_pi5_end() {
    let alts = end_alternatives();
    assert!(alts.iter().any(|a| a == "v3d_deqp: build [^ ]+ (DONE|STOPPED|INCOMPLETE END)"), "{alts:?}");
    // the summary line is "v3d_deqp: build %s %s: ..." with %s the ending
    assert!(DEQP_C.contains("\"v3d_deqp: build %s %s: %u cases"), "deqp summary line");
    assert!(DEQP_C.contains("printk(\"v3d_deqp: build %s\\n\", V3D_BUILD)"), "deqp start line");
    for word in ["\"DONE", "\"INCOMPLETE", "\"STOPPED"] {
        assert!(DEQP_C.contains(word), "deqp ending {word}");
    }
    assert!(DEQP_C.contains("\"v3d_deqp: build %s INCOMPLETE END (%s): %u cases"), "deqp closing record");
}

#[test]
fn end_regex_has_no_other_gl_test_or_deqp_form() {
    let alts = end_alternatives();
    let gl: Vec<_> = alts.iter().filter(|a| a.starts_with("v3d_gl_test")).collect();
    // the record's end, and the line gl_test prints when it runs no case
    // (main_rpi5.c: "v3d_gl_test: FAIL (...)")
    assert_eq!(gl, ["v3d_gl_test RECORD end", "v3d_gl_test: FAIL"]);
    let dq: Vec<_> = alts.iter().filter(|a| a.starts_with("v3d_deqp")).collect();
    assert_eq!(dq.len(), 1, "{dq:?}");
}
