// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR fence poll of 20 us (`CONFIG_YAKOGL_DRV_GPU_PVR_FINE_WAIT`,
//! yakogl-drivers feature `pvr-fine-wait`) is on by default in the AM62P's
//! images and nowhere else (docs/notes/pvr-fence-wait.md;
//! docs/notes/am62p-slow-terrain.md).
//!
//! The contract is one line: the symbol's Kconfig entry, a bool inside
//! `if YAKOGL_DRV_GPU_PVR` whose one default is `default y if
//! SOC_AM62P54_A53`. What makes that line the AM62P image's value (the board
//! selects the SoC, the device tree enables the GPU, no fragment overrides
//! the symbol, CMake turns it into the cargo feature) is Kconfig's and the
//! image build's to resolve: a built image's `.config` holds the result.
//!
//! The Kconfig is compiled in (`include_str!`); the test opens nothing.
#![cfg(feature = "gpu-powervr")]

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");

const SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_FINE_WAIT";

/// The lines of the `config <name>` entry: from its header to the next
/// top-level line that is not part of it (another entry, `if`, `endif`, ...).
fn entry<'a>(kconfig: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("config {name}");
    let mut lines = kconfig.lines().skip_while(|l| l.trim_end() != header);
    let first = lines.next().unwrap_or_else(|| panic!("no `{header}` in driver/zephyr/Kconfig"));
    let mut out = vec![first];
    out.extend(lines.take_while(|l| l.is_empty() || l.starts_with('\t') || l.starts_with(' ')));
    out
}

/// The `default` lines of an entry, trimmed.
fn defaults<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    lines.iter().map(|l| l.trim()).filter(|l| l.starts_with("default")).collect()
}

/// The `if` blocks open at the line that starts with `at` (top-level `if`
/// and `endif` only, as driver/zephyr/Kconfig writes them).
fn open_ifs(kconfig: &str, at: &str) -> Vec<String> {
    let mut stack = Vec::new();
    for l in kconfig.lines() {
        if l.trim_end() == at {
            return stack;
        }
        if let Some(cond) = l.strip_prefix("if ") {
            stack.push(cond.trim().to_string());
        } else if l.starts_with("endif") {
            stack.pop().expect("an endif without an if in driver/zephyr/Kconfig");
        }
    }
    panic!("no `{at}` in driver/zephyr/Kconfig");
}

#[test]
fn kconfig_default_is_y_on_the_am62p_only() {
    let e = entry(KCONFIG, SYMBOL);
    assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{SYMBOL} is a bool: {e:?}");
    assert_eq!(
        defaults(&e),
        ["default y if SOC_AM62P54_A53"],
        "{SYMBOL}: one default, y on the AM62P's A53 and n (no default) on every other SoC"
    );
    assert_eq!(
        open_ifs(KCONFIG, &format!("config {SYMBOL}")),
        ["YAKOGL_DRV_GPU_PVR"],
        "{SYMBOL} is visible only with the PowerVR driver"
    );
}
