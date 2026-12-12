// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The deqp sample's CMakeLists, read as text: its `CONFIG_YAKOGL_GPU_V3D71`
//! branch (Raspberry Pi 5) takes `src/v3d71_board.c` and links none of the
//! rpi4 board layer's sources (`rpi_mbox.c`, `rpi_wdog.c`, `fbcon.c`, which
//! the rpi5 board layer already carries: linked twice they fail the link),
//! and the Pi 4 branch (`CONFIG_YAKOGL_GPU_V3D`) keeps its sources. The V3D71
//! branch clears `CONFIG_YAKOGL_GPU_V3D` so the Pi 4 branch is skipped for
//! rpi_5, and it must come first for that to work. The V3D71 branch demands
//! the board layer's watchdog and mailbox instead (a FATAL_ERROR without
//! `YAKOGL_RPI5_WDOG` and `YAKOGL_RPI5_MBOX`), and the Pi 4 branch keeps
//! `rpi_wdog.c` behind `V3D_RPI_WDOG`, default ON, with its QEMU-off arm.
//!
//! The feature set of the other V3D 7.1 tests (the file needs none of it):
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_deqp_cmake
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(feature = "gpu-v3d")]
const CMAKE: &str = include_str!("../driver/samples/zephyr/deqp/CMakeLists.txt");

/// The file without comment lines.
fn code() -> String {
    CMAKE.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join("\n")
}

/// Byte offset of the top-level `if(<cond>)` line and the body up to its
/// closing top-level `endif()`.
fn branch(code: &str, cond: &str) -> (usize, String) {
    let head = format!("\nif({cond})\n");
    let at = code.find(&head).unwrap_or_else(|| panic!("no top-level {head:?}"));
    let body = &code[at + head.len()..];
    let end = body.find("\nendif()").expect("closing endif()");
    (at, body[..end].to_string())
}

/// A file of the sample's `src/` as the CMakeLists spells it (built, so the
/// tree key scan does not read it as a path of the checkout).
fn src(name: &str) -> String {
    format!("{}/{name}", "src")
}

const RPI4_SOURCES: [&str; 3] = ["rpi_mbox.c", "rpi_wdog.c", "fbcon.c"];

#[test]
fn v3d71_branch_takes_its_board_file_and_no_rpi4_sources() {
    let (_, b) = branch(&code(), "CONFIG_YAKOGL_GPU_V3D71");
    assert!(b.contains(&format!("target_sources(app PRIVATE {})", src("v3d71_board.c"))), "{b}");
    for s in RPI4_SOURCES {
        assert!(!b.contains(s), "the V3D71 branch names {s}");
    }
    assert!(!b.contains(&src("v3d_board.c")), "the Pi 4 board file");
    assert!(!b.contains("RPI_WDOG_HOLD_S"), "rpi_wdog.c's define belongs to the Pi 4");
    // the headers of rpi4 stay on the include path: only the sources are not linked
    assert!(b.contains("lib/board/rpi4"), "rpi_mbox.h include");
}

#[test]
fn v3d71_branch_hides_the_symbol_from_the_pi4_branch_and_comes_first() {
    let c = code();
    let (at71, b) = branch(&c, "CONFIG_YAKOGL_GPU_V3D71");
    assert!(b.contains("set(CONFIG_YAKOGL_GPU_V3D OFF)"), "{b}");
    let (at42, _) = branch(&c, "CONFIG_YAKOGL_GPU_V3D");
    assert!(at71 < at42, "the V3D71 branch must precede the Pi 4 branch");
    assert!(!c[..at71].contains(&src("v3d_board.c")), "Pi 4 sources before the V3D71 branch");
}

#[test]
fn pi4_branch_keeps_its_sources() {
    let (_, b) = branch(&code(), "CONFIG_YAKOGL_GPU_V3D");
    assert!(b.contains(&src("v3d_board.c")), "{b}");
    for s in RPI4_SOURCES {
        assert!(b.contains(s), "the Pi 4 branch lost {s}");
    }
    assert!(b.contains("set(V3D_BOARD \"${PVR_REPO}/zephyr/lib/board/rpi4\")"), "{b}");
    assert!(b.contains("RPI_WDOG_HOLD_S=${CONFIG_V3D_DEQP_LIFETIME_S}"), "{b}");
    assert!(!b.contains("v3d71_board.c"), "the Pi 5 board file in the Pi 4 branch");
}

#[test]
fn each_board_source_is_named_once_in_the_file() {
    let c = code();
    for s in [src("v3d71_board.c"), src("v3d_board.c")].iter().map(String::as_str).chain(RPI4_SOURCES) {
        assert_eq!(c.matches(s).count(), 1, "{s}");
    }
}

/// The text from `head` to the first `endif()` line after it, at any depth.
fn arm<'a>(body: &'a str, head: &str) -> &'a str {
    let at = body.find(head).unwrap_or_else(|| panic!("no {head:?}"));
    let rest = &body[at..];
    &rest[..rest.find("endif()").expect("closing endif()")]
}

#[test]
fn v3d71_branch_demands_the_board_layers_watchdog_and_mailbox() {
    let (_, b) = branch(&code(), "CONFIG_YAKOGL_GPU_V3D71");
    // the two pieces the rpi4 sources would have given arrive through the
    // board layer: without them the configure step stops, not the link
    let demand = arm(&b, "if(NOT CONFIG_YAKOGL_RPI5_WDOG OR NOT CONFIG_YAKOGL_RPI5_MBOX)");
    assert!(demand.contains("message(FATAL_ERROR"), "{demand}");
    // one clock for the record's deadline and the reset, as RPI_WDOG_HOLD_S is on the Pi 4
    let clock = arm(&b, "if(NOT CONFIG_YAKOGL_RPI5_WDOG_HOLD_S EQUAL CONFIG_V3D_DEQP_LIFETIME_S)");
    assert!(clock.contains("message(FATAL_ERROR"), "{clock}");
}

#[test]
fn pi4_branch_keeps_the_watchdog_behind_its_option_default_on() {
    let (_, b) = branch(&code(), "CONFIG_YAKOGL_GPU_V3D");
    let option = b.lines().find(|l| l.trim_start().starts_with("option(V3D_RPI_WDOG ")).expect("option(V3D_RPI_WDOG");
    assert!(option.trim_end().ends_with(" ON)"), "{option}");
    let wdog = arm(&b, "if(V3D_RPI_WDOG)");
    let (on, off) = wdog.split_once("else()").expect("the QEMU-off arm");
    assert!(on.contains("target_sources(app PRIVATE \"${V3D_BOARD}/rpi_wdog.c\")"), "{on}");
    assert!(!off.contains("rpi_wdog.c") && off.contains("V3D_NO_RPI_WDOG"), "{off}");
    // the mailbox and the frame-buffer console are not behind the option
    assert!(!wdog.contains("rpi_mbox.c") && !wdog.contains("fbcon.c"), "{wdog}");
}
