// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Pins the source lists of the gl_test sample's CMakeLists.txt (plan #404,
//! item gtcmake71t). Before its `CONFIG_YAKOGL_GPU_V3D71` branch existed, the
//! rpi_5 image took the Pi 4 (4.2) branch and linked the rpi4 board layer's
//! rpi_wdog.c and rpi_mbox.c twice: once from that branch, once from the
//! board layer, which YAKOGL_GPU_V3D71 makes build them (YAKOGL_RPI5_WDOG,
//! YAKOGL_RPI5_MBOX). So this test reads the file as text and pins:
//!
//! - the V3D71 branch lists the rpi_5 sources (main_rpi5.c) and no `.c` file
//!   of the rpi4 board layer (its headers on the include path are fine);
//! - the 4.2 branch still lists its rpi4 sources (main_rpi4.c, rpi_mbox.c,
//!   fbcon.c, rpi_wdog.c from `${V3D_BOARD}` = zephyr/lib/board/rpi4);
//! - the V3D71 branch comes before the 4.2 one, whose condition a 7.1 build
//!   also meets.
//!
//! An edit of the file (plan #403's STM32MP2 branch, for one) that moves a
//! source across a branch fails here, on the host, before a Zephyr link does.
//!
//! The file is read with `include_str!`, so tools/check.sh's TEST_TREE_PATHS
//! needs no entry, and no string literal here names a path of the checkout
//! (the tree key scan reads those). The price: a change that reaches only the
//! CMakeLists does not select this test's row in a `--changed` run; the
//! nightly run does. The deqp sample's CMakeLists is item dqcmake71t's, a
//! test of its own.
//!
//! Gated on `gpu-v3d` like the other v3d71_gltest_* tests, so the V3D row
//! "every tests/ target" runs it; `gpu-v3d71` implies `gpu-v3d`:
//!
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gltest_cmake
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2

#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d"))]

static CMAKE: &str = include_str!("../driver/samples/zephyr/gl_test/CMakeLists.txt");

/// How the failure messages name the file (not a path literal: see above).
const FILE: &str = "gl_test/CMakeLists.txt";

const V3D71_HEAD: &str = "if(CONFIG_YAKOGL_GPU_V3D71)";
const V3D42_HEAD: &str = "elseif(CONFIG_YAKOGL_GPU_V3D)";

/// The rpi4 board layer's `.c` files and the Pi 4 main, by file name.
const RPI4_SOURCES: [&str; 4] = ["rpi_wdog.c", "rpi_mbox.c", "fbcon.c", "main_rpi4.c"];

/// One line of a branch: its 1-based number and its code, comment cut off.
struct Line {
    n: usize,
    code: String,
}

/// 1-based line number of the top-level line whose text is `head`.
fn head_line(text: &str, head: &str) -> usize {
    let hits: Vec<usize> = text.lines().enumerate().filter(|(_, l)| l.trim_end() == head).map(|(i, _)| i + 1).collect();
    assert_eq!(hits.len(), 1, "{FILE}: `{head}` at column 0 should be there once, found at lines {hits:?}");
    hits[0]
}

/// The non-empty code lines of the branch that starts at the top-level line
/// `head`, up to the next top-level `elseif(`, `else(` or `endif(` (the
/// branch's own nested ifs are indented).
fn branch(text: &str, head: &str) -> Vec<Line> {
    let start = head_line(text, head);
    let mut out = Vec::new();
    let mut closed = false;
    for (i, raw) in text.lines().enumerate().skip(start) {
        if raw.starts_with("elseif(") || raw.starts_with("else(") || raw.starts_with("endif(") {
            closed = true;
            break;
        }
        let code = raw.split('#').next().unwrap_or("").trim();
        if !code.is_empty() {
            out.push(Line { n: i + 1, code: code.to_string() });
        }
    }
    assert!(closed, "{FILE}:{start}: the branch `{head}` has no top-level elseif/else/endif after it");
    assert!(!out.is_empty(), "{FILE}:{start}: the branch `{head}` is empty");
    out
}

/// Every word of the branch (split at blanks, quotes and parentheses) that
/// ends in `.c`, with its line number.
fn c_sources(b: &[Line]) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    for l in b {
        for w in l.code.split(|c: char| c.is_whitespace() || "\"()".contains(c)) {
            if w.ends_with(".c") {
                v.push((l.n, w.to_string()));
            }
        }
    }
    v
}

/// The file name of a source word (after its last `/`).
fn file_name(w: &str) -> &str {
    w.rsplit('/').next().unwrap_or(w)
}

fn has_source(srcs: &[(usize, String)], name: &str) -> bool {
    srcs.iter().any(|(_, w)| file_name(w) == name)
}

#[test]
fn v3d71_branch_lists_rpi5_sources_and_no_rpi4_ones() {
    let b = branch(CMAKE, V3D71_HEAD);
    let at = head_line(CMAKE, V3D71_HEAD);
    let srcs = c_sources(&b);
    assert!(
        has_source(&srcs, "main_rpi5.c"),
        "{FILE}:{at}: the V3D71 branch does not list main_rpi5.c (sources: {:?})",
        srcs.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>()
    );
    for (n, w) in &srcs {
        let bad = w.contains("rpi4/") || w.contains("V3D_BOARD") || RPI4_SOURCES.contains(&file_name(w));
        assert!(
            !bad,
            "{FILE}:{n}: the V3D71 branch lists the rpi4 source `{w}`; the board layer \
             (YAKOGL_RPI5_WDOG/YAKOGL_RPI5_MBOX) already builds rpi_wdog.c and rpi_mbox.c, \
             so the rpi_5 image would link them twice"
        );
    }
    // The board layer's sources stay a Kconfig matter: the branch checks that
    // the symbols that build them are on instead of adding the files.
    for sym in ["CONFIG_YAKOGL_RPI5_WDOG", "CONFIG_YAKOGL_RPI5_MBOX"] {
        assert!(
            b.iter().any(|l| l.code.contains(sym)),
            "{FILE}:{at}: the V3D71 branch no longer checks {sym} (the board layer's watchdog and mailbox)"
        );
    }
}

#[test]
fn v3d42_branch_keeps_its_rpi4_sources() {
    let b = branch(CMAKE, V3D42_HEAD);
    let at = head_line(CMAKE, V3D42_HEAD);
    let srcs = c_sources(&b);
    for name in RPI4_SOURCES {
        assert!(
            has_source(&srcs, name),
            "{FILE}:{at}: the 4.2 branch no longer lists {name} (sources: {:?})",
            srcs.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>()
        );
    }
    // rpi_mbox.c, fbcon.c and rpi_wdog.c come from ${V3D_BOARD}, which is the
    // rpi4 board layer's directory.
    for name in ["rpi_mbox.c", "fbcon.c", "rpi_wdog.c"] {
        assert!(
            srcs.iter().any(|(_, w)| file_name(w) == name && w.contains("${V3D_BOARD}/")),
            "{FILE}:{at}: the 4.2 branch's {name} no longer comes from ${{V3D_BOARD}}"
        );
    }
    assert!(
        b.iter().any(|l| l.code.starts_with("set(V3D_BOARD ") && l.code.contains("/zephyr/lib/board/rpi4\"")),
        "{FILE}:{at}: the 4.2 branch's V3D_BOARD is no longer zephyr/lib/board/rpi4"
    );
}

#[test]
fn v3d71_branch_comes_before_the_42_one() {
    // A 7.1 build also sets CONFIG_YAKOGL_GPU_V3D (YAKOGL_GPU_V3D71 implies
    // it), so the V3D71 branch must be tested first or it is never taken.
    let a = head_line(CMAKE, V3D71_HEAD);
    let b = head_line(CMAKE, V3D42_HEAD);
    assert!(a < b, "{FILE}:{a}: the V3D71 branch is not ahead of the 4.2 branch (line {b})");
    // and nothing sits between them: the 4.2 branch is the V3D71 one's `elseif`
    let between: Vec<(usize, &str)> = CMAKE
        .lines()
        .enumerate()
        .skip(a)
        .take(b - a - 1)
        .filter(|(_, l)| l.starts_with("elseif(") || l.starts_with("else(") || l.starts_with("endif("))
        .map(|(i, l)| (i + 1, l))
        .collect();
    assert!(between.is_empty(), "{FILE}: top-level branch lines between the V3D71 and 4.2 branches: {between:?}");
}
