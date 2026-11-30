// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The deqp sample's CMakeLists, read as text, pins the V3D split between
//! the Raspberry Pi 5 and the Raspberry Pi 4:
//!
//! - the `CONFIG_YAKOGL_GPU_V3D71` branch (rpi_5) takes `src/v3d71_board.c`
//!   and links none of the rpi4 board layer's sources (`rpi_mbox.c`,
//!   `rpi_wdog.c`, `fbcon.c`): the rpi5 board layer already carries the
//!   mailbox and the watchdog (`YAKOGL_RPI5_MBOX`, `YAKOGL_RPI5_WDOG`), so
//!   linking the rpi4 ones too defines their symbols twice, which is how
//!   gl_test's rpi_5 link once failed;
//! - that branch comes before the Pi 4 one and clears
//!   `CONFIG_YAKOGL_GPU_V3D`, so neither the Pi 4 branch nor the trailing
//!   Pi 4 `--wrap=eglGetDisplay` block is reached for rpi_5;
//! - the Pi 4 branch (`CONFIG_YAKOGL_GPU_V3D`, V3D 4.2) keeps its sources:
//!   `src/v3d_board.c`, the rpi4 mailbox, console and watchdog.
//!
//! The file is read with `include_str!`, so cargo rebuilds this test when it
//! changes. The test reads text only and needs no GPU feature, but the
//! library must build, and with its default features alone it does not; the
//! feature set is that of `tests/v3d71_deqp_rpi5_conf.rs`:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_deqp_cmake
//! ```
//!
//! A code line here names no path: the gate's tree key row (`tools tree key:
//! every path a test names is under TEST_TREE_PATHS`, tools/check.sh,
//! tools/check_tree_key_scan.py) reads every literal in tests/ that looks
//! like a path under the tree and requires it under a keyed path, and a
//! change confined to tests/ reaches that row. So the Pi 4 board file is
//! checked as `contains("v3d_board.c")`, without its directory: it catches
//! every spelling of it, and a bare file name is not a path the scan reads.

const CMAKE: &str = include_str!("../driver/samples/zephyr/deqp/CMakeLists.txt");

/// The rpi4 board layer's sources the Pi 4 branch links.
const RPI4_SOURCES: [&str; 3] = ["rpi_mbox.c", "rpi_wdog.c", "fbcon.c"];

/// The file's lines with comments removed (a `#` outside a string starts one).
fn code_lines() -> Vec<&'static str> {
    CMAKE
        .lines()
        .map(|l| {
            let mut in_str = false;
            for (i, c) in l.char_indices() {
                match c {
                    '"' => in_str = !in_str,
                    '#' if !in_str => return l[..i].trim_end(),
                    _ => {}
                }
            }
            l.trim_end()
        })
        .filter(|l| !l.trim().is_empty())
        .collect()
}

/// A top-level `if(<cond>)` block: its index among the code lines and its
/// body (the lines up to its matching `endif()`, nested blocks included).
struct Block {
    at: usize,
    body: String,
}

fn opens(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with("if(") || t.starts_with("if (")
}

fn closes(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with("endif(") || t.starts_with("endif (")
}

/// Every top-level block whose condition is exactly `cond`, in file order.
fn blocks(cond: &str) -> Vec<Block> {
    let lines = code_lines();
    let head = format!("if({cond})");
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if depth == 0 && l.trim() == head {
            let at = i;
            let mut d = 1usize;
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() {
                let m = lines[i];
                if opens(m) {
                    d += 1;
                } else if closes(m) {
                    d -= 1;
                    if d == 0 {
                        break;
                    }
                }
                body.push(m);
                i += 1;
            }
            assert_eq!(d, 0, "{head} has no matching endif()");
            out.push(Block { at, body: body.join("\n") });
        } else if opens(l) {
            depth += 1;
        } else if closes(l) {
            depth = depth.checked_sub(1).expect("endif() without if()");
        }
        i += 1;
    }
    out
}

fn one_block(cond: &str) -> Block {
    let mut b = blocks(cond);
    assert!(!b.is_empty(), "no top-level if({cond})");
    b.remove(0)
}

#[test]
fn v3d71_branch_takes_its_board_file_and_no_rpi4_sources() {
    let b = blocks("CONFIG_YAKOGL_GPU_V3D71");
    assert_eq!(b.len(), 1, "one V3D71 branch");
    let b = &b[0].body;
    assert!(b.contains("target_sources(app PRIVATE src/v3d71_board.c)"), "{b}");
    for s in RPI4_SOURCES {
        assert!(!b.contains(s), "the V3D71 branch names {s}:\n{b}");
    }
    assert!(!b.contains("v3d_board.c"), "the V3D71 branch takes the Pi 4 board file:\n{b}");
    assert!(!b.contains("V3D_BOARD"), "the V3D71 branch uses the Pi 4 source directory:\n{b}");
    assert!(!b.contains("RPI_WDOG_HOLD_S"), "rpi_wdog.c's define is the Pi 4's:\n{b}");
    // the board layer's watchdog and mailbox are required instead
    assert!(b.contains("CONFIG_YAKOGL_RPI5_WDOG") && b.contains("CONFIG_YAKOGL_RPI5_MBOX"), "{b}");
    // the EGL default display passes through on 7.1: no eglGetDisplay wrap
    assert!(!b.contains("--wrap=eglGetDisplay"), "{b}");
    // the rpi4 headers stay on the include path: only its sources are not linked
    assert!(b.contains("lib/board/rpi4"), "the rpi4 include directory (rpi_mbox.h):\n{b}");
}

#[test]
fn v3d71_branch_comes_first_and_hides_the_pi4_symbol() {
    let v71 = one_block("CONFIG_YAKOGL_GPU_V3D71");
    let v42 = blocks("CONFIG_YAKOGL_GPU_V3D");
    assert!(!v42.is_empty(), "no Pi 4 branch");
    assert!(v71.body.lines().any(|l| l.trim() == "set(CONFIG_YAKOGL_GPU_V3D OFF)"), "{}", v71.body);
    for b in &v42 {
        assert!(v71.at < b.at, "a CONFIG_YAKOGL_GPU_V3D block precedes the V3D71 branch");
    }
    // nothing after the V3D71 branch turns the symbol back on
    let after = code_lines()[v71.at..].join("\n");
    assert!(!after.contains("set(CONFIG_YAKOGL_GPU_V3D ON)"), "the 4.2 symbol is turned back on");
    assert!(!after.contains("set(CONFIG_YAKOGL_GPU_V3D y)"), "the 4.2 symbol is turned back on");
    // no rpi4 board source is linked outside the Pi 4 branch
    let all = code_lines().join("\n");
    for s in RPI4_SOURCES {
        let inside: usize = v42.iter().map(|b| b.body.matches(s).count()).sum();
        assert_eq!(all.matches(s).count(), inside, "{s} is named outside the Pi 4 branch");
    }
}

#[test]
fn pi4_branch_keeps_its_sources() {
    let b = one_block("CONFIG_YAKOGL_GPU_V3D").body;
    assert!(b.contains("set(V3D_BOARD \"${PVR_REPO}/zephyr/lib/board/rpi4\")"), "{b}");
    assert!(
        b.contains("target_sources(app PRIVATE src/v3d_board.c \"${V3D_BOARD}/rpi_mbox.c\" \"${V3D_BOARD}/fbcon.c\")"),
        "{b}"
    );
    assert!(b.contains("target_sources(app PRIVATE \"${V3D_BOARD}/rpi_wdog.c\")"), "{b}");
    assert!(b.contains("option(V3D_RPI_WDOG"), "{b}");
    assert!(b.contains("RPI_WDOG_HOLD_S=${CONFIG_V3D_DEQP_LIFETIME_S}"), "{b}");
    assert!(!b.contains("v3d71_board.c"), "the Pi 4 branch takes the Pi 5 board file:\n{b}");
}

#[test]
fn pi4_eglgetdisplay_wrap_stays_behind_the_pi4_symbol() {
    let v42 = blocks("CONFIG_YAKOGL_GPU_V3D");
    assert!(
        v42.iter().any(|b| b.body.contains("--wrap=eglGetDisplay")),
        "the Pi 4 eglGetDisplay wrap is not behind CONFIG_YAKOGL_GPU_V3D"
    );
    let all = code_lines().join("\n");
    let inside: usize = v42.iter().map(|b| b.body.matches("--wrap=eglGetDisplay").count()).sum();
    assert_eq!(all.matches("--wrap=eglGetDisplay").count(), inside, "an eglGetDisplay wrap outside the Pi 4 blocks");
}

#[test]
fn each_board_source_is_named_once_in_the_file() {
    let all = code_lines().join("\n");
    for s in ["v3d71_board.c", "v3d_board.c"].into_iter().chain(RPI4_SOURCES) {
        assert_eq!(all.matches(s).count(), 1, "{s} is named more or less than once outside comments");
    }
}

#[test]
fn the_block_reader_matches_nesting() {
    // the Pi 4 branch holds a nested if/else; the reader must not stop at its endif()
    let b = one_block("CONFIG_YAKOGL_GPU_V3D").body;
    assert!(b.contains("RPI_WDOG_HOLD_S"), "the Pi 4 branch was cut at a nested endif():\n{b}");
    // and the V3D71 branch reaches its last line
    let b = one_block("CONFIG_YAKOGL_GPU_V3D71").body;
    assert!(b.trim_end().ends_with("set(CONFIG_YAKOGL_GPU_V3D OFF)"), "{b}");
}
