// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! Index reuse (`CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE`) and the shared
//! fetch wait (`CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG`) are on by default in
//! the AM62P's images and nowhere else (docs/notes/pvr-terrain-heavy-kick.md,
//! "The AM62P's defaults").
//!
//! The contract for each symbol: its Kconfig entry is a bool inside
//! `if YAKOGL_DRV_GPU_PVR` whose one default is `default y if
//! SOC_AM62P54_A53`, and no Cargo manifest names its feature among the
//! defaults. What makes the Kconfig line the AM62P image's value is Kconfig's
//! and the image build's to resolve: a built image's `.config` holds it.
//!
//! The files are compiled in (`include_str!`); the test opens nothing.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_reuse_gang_default
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(feature = "gpu-powervr")]

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const MANIFESTS: [&str; 4] = [
    include_str!("../Cargo.toml"),
    include_str!("../capi/Cargo.toml"),
    include_str!("../src/pvr/Cargo.toml"),
    include_str!("../src/shaderc/Cargo.toml"),
];

const OPTIONS: [(&str, &str); 2] =
    [("YAKOGL_DRV_GPU_PVR_VERTEX_REUSE", "pvr-vertex-reuse"), ("YAKOGL_DRV_GPU_PVR_FETCH_GANG", "pvr-fetch-gang")];

/// The lines of the `config <name>` entry: from its header to the next
/// top-level line that is not part of it.
fn entry(name: &str) -> Vec<&'static str> {
    let header = format!("config {name}");
    let mut lines = KCONFIG.lines().skip_while(|l| l.trim_end() != header);
    let first = lines.next().unwrap_or_else(|| panic!("no `{header}` in driver/zephyr/Kconfig"));
    let mut out = vec![first];
    out.extend(lines.take_while(|l| l.is_empty() || l.starts_with('\t') || l.starts_with(' ')));
    out
}

/// The `if` blocks open at `config <name>` (top-level `if` and `endif` only,
/// as driver/zephyr/Kconfig writes them).
fn open_ifs(name: &str) -> Vec<&'static str> {
    let header = format!("config {name}");
    let mut stack = Vec::new();
    for l in KCONFIG.lines() {
        if l.trim_end() == header {
            return stack;
        }
        if let Some(cond) = l.strip_prefix("if ") {
            stack.push(cond.trim());
        } else if l.starts_with("endif") {
            stack.pop().expect("an endif without an if in driver/zephyr/Kconfig");
        }
    }
    panic!("no `{header}` in driver/zephyr/Kconfig");
}

#[test]
fn kconfig_default_is_y_on_the_am62p_only() {
    for (symbol, _) in OPTIONS {
        let e = entry(symbol);
        assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{symbol} is a bool: {e:?}");
        let defaults: Vec<_> = e.iter().map(|l| l.trim()).filter(|l| l.starts_with("default ")).collect();
        assert_eq!(defaults, ["default y if SOC_AM62P54_A53"], "{symbol}");
        assert_eq!(open_ifs(symbol), ["YAKOGL_DRV_GPU_PVR"], "{symbol} is visible only with the PowerVR driver");
    }
}

#[test]
fn neither_feature_is_a_cargo_default() {
    for manifest in MANIFESTS {
        /* the `default = [...]` list, over as many lines as it takes */
        let Some(at) = manifest.find("\ndefault = [") else { continue };
        let list = manifest[at..].split(']').next().unwrap();
        for (_, feature) in OPTIONS {
            assert!(!list.contains(feature), "{feature} in {list}");
        }
    }
}
