// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The set record of the STM32MP257F-DK's gl_test image: the runner's counters
//! (`Tally`, which leaves a skipped case out of `total`) go through the
//! image's own word arithmetic (gl_test_set_record.h, compiled here with the
//! host `cc`) into the decoder's `SetSummary`. A set with a skipped case and no
//! failure must decode as a pass, one with a failed case as a failure.
//!
//! The runner and the record are compiled in by path (their own unit tests run
//! with them).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test mp2_gltest_set_record
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#[allow(dead_code)]
#[path = "../driver/rust/src/board/record.rs"]
mod record;
#[allow(dead_code)]
#[path = "../driver/tools/pvrlab/runner/src/lib.rs"]
mod runner;

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

const MAIN_MP2: &str = include_str!("../driver/samples/zephyr/gl_test/src/main_stm32mp2.c");
const SET_RECORD_H: &str = include_str!("../driver/samples/zephyr/gl_test/src/gl_test_set_record.h");

const PROBE_C: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include "gl_test_set_record.h"

int main(int argc, char **argv)
{
	int a[6];
	uint32_t w[3];

	if (argc != 7) {
		return 2;
	}
	for (int i = 0; i < 6; i++) {
		a[i] = atoi(argv[i + 1]);
	}
	gl_test_set_words(a[0], a[1], a[2], a[3], a[4], a[5], w);
	printf("%u %u %u\n", w[0], w[1], w[2]);
	return 0;
}
"#;

/// The C probe over the header, built once.
fn probe() -> &'static PathBuf {
    static PROBE: OnceLock<PathBuf> = OnceLock::new();
    PROBE.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir =
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mp2_gltest_set_record_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("gl_test_set_record.h"), SET_RECORD_H).unwrap();
        std::fs::write(dir.join("probe.c"), PROBE_C).unwrap();
        let exe = dir.join("probe");
        let status = Command::new("cc")
            .args(["-std=gnu11", "-Wall", "-Wextra", "-Werror", "-I"])
            .arg(root.join("driver/zephyr/lib/board/include"))
            .arg(dir.join("probe.c"))
            .arg("-o")
            .arg(&exe)
            .status()
            .expect("cc");
        assert!(status.success(), "the probe did not build");
        exe
    })
}

/// The summary the decoder reads from the words the image writes for a walk of
/// 50 cases, numbered 1..=50, with these return codes (0 where not listed).
fn summary(rcs: &[(i32, i32)]) -> record::SetSummary {
    let mut t = runner::Tally::begin(50);
    for c in 1..=50 {
        let rc = rcs.iter().find(|r| r.0 == c).map_or(0, |r| r.1);
        t.case(c, (c - 1) as u32, rc);
    }
    let args = [t.first_fail, t.second_fail, t.first_skip, t.skipped as i32, t.passed as i32, t.total as i32];
    let out = Command::new(probe()).args(args.map(|v| v.to_string())).output().expect("probe");
    assert!(out.status.success());
    let w: Vec<u32> = String::from_utf8(out.stdout).unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
    record::SetSummary::from_words(w[0], w[1], w[2])
}

const FAILED: i32 = -1;
const SKIPPED: i32 = -3;

#[test]
fn a_skipped_case_and_no_failure_is_a_pass() {
    let s = summary(&[(16, SKIPPED)]);
    assert_eq!((s.passed, s.run, s.skipped, s.first_skip), (49, 49, 1, Some(16)));
    assert!(s.consistent() && s.passed_all(), "{s:?}");
}

#[test]
fn a_failed_case_beside_the_skipped_one_is_a_failure() {
    let s = summary(&[(16, SKIPPED), (33, FAILED)]);
    assert_eq!((s.passed, s.run, s.failed(), s.first_fail), (48, 49, 1, Some(33)));
    assert!(s.consistent() && !s.passed_all(), "{s:?}");
}

#[test]
fn the_image_writes_the_words_of_the_header() {
    assert!(MAIN_MP2.contains("#include \"gl_test_set_record.h\""));
    assert!(MAIN_MP2.contains(
        "gl_test_set_words(gl_test_first_fail, gl_test_second_fail, gl_test_first_skip,\n\
         \t\t\t\t  gl_test_skipped, gl_test_passed, gl_test_total, w);\n\
         \t\tboard_result(YK_RECORD_KIND_CASE, w[0], w[1], w[2]);"
    ));
}
