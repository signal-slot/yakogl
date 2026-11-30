// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The board split of `driver/samples/zephyr/deqp/CMakeLists.txt`, pinned at
//! the text level: the `CONFIG_YAKOGL_GPU_V3D71` branch (Raspberry Pi 5, V3D
//! 7.1) takes `src/v3d71_board.c` and links no rpi4 board source of its own
//! (`rpi_mbox.c`, `rpi_wdog.c`, `fbcon.c`: its watchdog and mailbox come from
//! the board layer, which `YAKOGL_GPU_V3D71` selects and which the branch
//! demands with a FATAL_ERROR), and it ends with `set(CONFIG_YAKOGL_GPU_V3D
//! OFF)` so the Pi 4 (4.2) branch below sees the symbol off on an rpi_5
//! image. The Pi 4 branch keeps `src/v3d_board.c`, `rpi_mbox.c`, `fbcon.c`
//! and `rpi_wdog.c` (the last behind `V3D_RPI_WDOG`, default ON).
//!
//! gltest71 found exactly this defect in the gl_test sample: its CMakeLists
//! took the 4.2 branch for rpi_5 too and linked `rpi4/rpi_wdog.c` and
//! `rpi_mbox.c` twice at the link step. An rpi_5 image here must fail at the
//! link the same way if the OFF moves after a Pi 4 arm or if the 7.1 branch
//! starts linking board sources itself; a Pi 4 image fails if a kept source
//! is dropped. File parsing only.
//!
//! `#` comments are stripped before parsing, so the assertions read commands
//! and not prose (the branch comments name the rpi4 files as headers and as
//! what the branch must not link). Branches are matched by counting
//! `if(`/`endif()` lines; every condition in this file fits on one line and
//! the file uses `if`/`else`/`endif` chains only.
//!
//! No string literal here starts with a tree path (`src/...`, `zephyr/...`):
//! the gate's tree key scan (tools/check_tree_key_scan.py) reads such a
//! literal as a file the test opens at run time. The patterns carry the
//! character before the path instead (a space or the `/` after
//! `${PVR_REPO}`).
//!
//! The source is read with `include_str!`, so cargo rebuilds this test when
//! the file changes and the gate's tree key sees it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_deqp_cmake
//! ```

const CMAKE: &str = include_str!("../driver/samples/zephyr/deqp/CMakeLists.txt");

/// Each line with its `#` comment removed and trimmed; a CMake `#` comment
/// runs to the end of the line, and a stripped comment line is empty.
fn lines() -> Vec<String> {
    CMAKE.lines().map(|l| l.split('#').next().unwrap_or("").trim().to_string()).collect()
}

/// The branch whose condition line is exactly `cond`: its body lines and the
/// index (0-based, into `lines()`) of its closing `endif()`. Nesting is the
/// `if(`/`endif()` count; `else`/`elseif` lines join the body and change
/// nothing.
fn branch(lines: &[String], cond: &str) -> (Vec<String>, usize) {
    let open = lines.iter().position(|l| l.as_str() == cond).unwrap_or_else(|| panic!("no line {cond}"));
    let mut depth = 1usize;
    let mut body = Vec::new();
    for (i, l) in lines[open + 1..].iter().enumerate() {
        if l.starts_with("endif()") {
            depth -= 1;
            if depth == 0 {
                return (body, open + 1 + i);
            }
        } else if l.starts_with("if(") {
            depth += 1;
        }
        body.push(l.clone());
    }
    panic!("if branch {cond} has no endif()");
}

/// The `target_sources` command lines of a branch body, as one string.
fn sources(body: &[String]) -> String {
    body.iter().filter(|l| l.starts_with("target_sources")).cloned().collect::<Vec<_>>().join(" ")
}

#[test]
fn v3d71_branch_takes_the_board_file_and_no_rpi4_board_source() {
    let l = lines();
    let (body71, _) = branch(&l, "if(CONFIG_YAKOGL_GPU_V3D71)");
    assert!(sources(&body71).contains(" src/v3d71_board.c"), "the V3D71 branch does not take src/v3d71_board.c");
    // Nothing of the rpi4 board layer is a source here; the watchdog and the
    // mailbox arrive through the board layer, and v3d71_board.c includes
    // v3d_board.c itself, so adding it would define its symbols twice.
    for banned in ["rpi_mbox.c", "rpi_wdog.c", "fbcon.c", "v3d_board.c", "V3D_BOARD"] {
        for line in &body71 {
            assert!(!line.contains(banned), "the V3D71 branch names {banned}: {line}");
        }
    }
    // The branch instead demands the board layer's two pieces.
    assert!(body71.iter().any(|l| l.contains("CONFIG_YAKOGL_RPI5_WDOG")), "no YAKOGL_RPI5_WDOG demand");
    assert!(body71.iter().any(|l| l.contains("CONFIG_YAKOGL_RPI5_MBOX")), "no YAKOGL_RPI5_MBOX demand");
    assert!(body71.iter().any(|l| l.contains("FATAL_ERROR")), "the demands are not refused");
    // The rpi4 headers stay available for v3d71_board.c's includes.
    assert!(body71.iter().any(|l| l.contains("/zephyr/lib/board/rpi4")), "no rpi4 include directory");
}

#[test]
fn v3d71_branch_hides_the_v3d_symbol_before_every_pi4_branch() {
    let l = lines();
    let (body71, close71) = branch(&l, "if(CONFIG_YAKOGL_GPU_V3D71)");
    assert!(
        body71.iter().any(|l| l.as_str() == "set(CONFIG_YAKOGL_GPU_V3D OFF)"),
        "the V3D71 branch does not turn CONFIG_YAKOGL_GPU_V3D off"
    );
    // Every 4.2 arm (an exact `if(CONFIG_YAKOGL_GPU_V3D)` line: the sample's
    // board sources and the stage-1 archives' EGL wraps) is reached only
    // after that OFF, so an rpi_5 image, which carries the symbol from
    // Kconfig, never fires one.
    let pi4_arms: Vec<usize> =
        l.iter().enumerate().filter(|(_, x)| x.as_str() == "if(CONFIG_YAKOGL_GPU_V3D)").map(|(i, _)| i).collect();
    assert!(!pi4_arms.is_empty(), "no 4.2 branch left in the file");
    for i in pi4_arms {
        assert!(
            i > close71,
            "if(CONFIG_YAKOGL_GPU_V3D) at line {} comes before the 7.1 branch turns the symbol off (line {})",
            i + 1,
            close71 + 1
        );
    }
}

#[test]
fn pi4_branch_keeps_the_rpi4_board_sources() {
    let l = lines();
    let (body42, _) = branch(&l, "if(CONFIG_YAKOGL_GPU_V3D)");
    let srcs = sources(&body42);
    assert!(srcs.contains(" src/v3d_board.c "), "the Pi 4 branch does not link src/v3d_board.c");
    for kept in ["rpi_mbox.c", "fbcon.c"] {
        assert!(srcs.contains(kept), "the Pi 4 branch does not link {kept}");
    }
    assert!(
        body42.iter().any(|l| l.starts_with("set(V3D_BOARD ") && l.contains("/zephyr/lib/board/rpi4")),
        "V3D_BOARD no longer names zephyr/lib/board/rpi4"
    );
    // The watchdog stays behind its option, default ON; the off arm is the
    // QEMU one and says so.
    assert!(
        body42.iter().any(|l| l.starts_with("option(V3D_RPI_WDOG") && l.ends_with("ON)")),
        "V3D_RPI_WDOG is not an option defaulting to ON"
    );
    let (wdog, _) = branch(&l, "if(V3D_RPI_WDOG)");
    assert!(sources(&wdog).contains("rpi_wdog.c"), "the V3D_RPI_WDOG arm does not link rpi_wdog.c");
    assert!(body42.iter().any(|l| l.contains("V3D_NO_RPI_WDOG")), "the watchdog-off arm is gone");
}
