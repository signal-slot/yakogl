// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR fence wait's two build-time values,
//! `CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_RERING_MS` (the period of the KCCB
//! doorbell's re-ring, 0: none) and `CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_REPOST_MS`
//! (the millisecond of the wait's one re-post), leave the wait as it was
//! when nobody sets them: no re-ring without the run-time switch, the
//! switch's re-ring at 7, 15, 23 ... ms, the re-post at 20 ms
//! (docs/notes/pvr-rering-knob.md, docs/notes/pvr-fence-wait.md).
//!
//! Two contracts:
//!
//! - the Kconfig entries: both are ints inside `if YAKOGL_DRV_GPU_PVR` whose
//!   last default is 0 and 20, and whose only other default follows the
//!   experiment option that was there first
//!   (`YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS`: the period 1;
//!   `YAKOGL_DRV_GPU_PVR_REPOST_EARLY`: its `YAKOGL_DRV_GPU_PVR_REPOST_MS`).
//!   Those two options stay `default n`. What a built image's `.config`
//!   holds is Kconfig's to resolve;
//! - the schedule those values give, from the driver crate's own code:
//!   `driver/rust/src/gpu/pvr/wait_knobs.rs` reads nothing of its crate and
//!   is compiled here by path, with the values the Kconfig defaults name.
//!   The wait loop that calls it has its tests beside it
//!   (`cargo test -p yakogl-drivers --lib gpu::pvr::render`).
//!
//! The Kconfig and the CMake list are compiled in (`include_str!`); the test
//! opens nothing.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#[path = "../driver/rust/src/gpu/pvr/wait_knobs.rs"]
mod wait_knobs;

use wait_knobs::{WaitKnobs, REPOST_MS_DEFAULT, REPOST_MS_MAX, RERING_MS_DEFAULT, RERING_MS_MAX};

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const CMAKE: &str = include_str!("../driver/zephyr/CMakeLists.txt");

const RERING: &str = "YAKOGL_DRV_GPU_PVR_WAIT_RERING_MS";
const REPOST: &str = "YAKOGL_DRV_GPU_PVR_WAIT_REPOST_MS";

/// The lines of the `config <name>` entry: from its header to the next
/// top-level line that is not part of it (another entry, `if`, `endif`, ...).
fn entry<'a>(name: &str) -> Vec<&'a str> {
    let header = format!("config {name}");
    let mut lines = KCONFIG.lines().skip_while(|l| l.trim_end() != header);
    let first = lines.next().unwrap_or_else(|| panic!("no `{header}` in driver/zephyr/Kconfig"));
    let mut out = vec![first];
    out.extend(lines.take_while(|l| l.is_empty() || l.starts_with('\t') || l.starts_with(' ')));
    out
}

/// The attribute lines of an entry that start with `word`, trimmed, without
/// the word. (The help text of these entries starts no line with one.)
fn attrs<'a>(lines: &[&'a str], word: &str) -> Vec<&'a str> {
    lines.iter().filter_map(|l| l.trim().strip_prefix(word)).map(str::trim).collect()
}

/// The `if` blocks open at the entry of `name` (top-level `if` and `endif`
/// only, as driver/zephyr/Kconfig writes them).
fn open_ifs(name: &str) -> Vec<String> {
    let at = format!("config {name}");
    let mut stack = Vec::new();
    for l in KCONFIG.lines() {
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

/// An int entry's unconditional default: its last `default` line, which
/// names no condition.
fn plain_default(name: &str) -> String {
    let e = entry(name);
    assert!(e.iter().any(|l| l.trim().starts_with("int ")), "{name} is an int: {e:?}");
    assert_eq!(open_ifs(name), ["YAKOGL_DRV_GPU_PVR"], "{name} is visible only with the PowerVR driver");
    let d = attrs(&e, "default ");
    let last = d.last().unwrap_or_else(|| panic!("{name} has no default"));
    assert!(!last.contains(" if "), "{name}: the last default is unconditional: {d:?}");
    last.to_string()
}

#[test]
fn kconfig_defaults_are_no_rering_and_the_repost_at_20_ms() {
    assert_eq!(plain_default(RERING), RERING_MS_DEFAULT.to_string());
    assert_eq!(plain_default(REPOST), REPOST_MS_DEFAULT.to_string());
    assert_eq!((RERING_MS_DEFAULT, REPOST_MS_DEFAULT), (0, 20));
    // The ranges are the ones the crate accepts: a value Kconfig lets
    // through builds.
    assert_eq!(attrs(&entry(RERING), "range "), [format!("0 {RERING_MS_MAX}")]);
    assert_eq!(attrs(&entry(REPOST), "range "), [format!("1 {REPOST_MS_MAX}")]);
}

#[test]
fn the_experiment_options_stay_off_and_are_the_only_other_defaults() {
    for name in ["YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS", "YAKOGL_DRV_GPU_PVR_REPOST_EARLY"] {
        let e = entry(name);
        assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{name} is a bool: {e:?}");
        assert_eq!(attrs(&e, "default "), ["n"], "{name} is off by default");
    }
    assert_eq!(
        attrs(&entry(RERING), "default "),
        ["1 if YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS", "0"],
        "{RERING}: every millisecond under the experiment option, else none"
    );
    assert_eq!(
        attrs(&entry(REPOST), "default "),
        ["YAKOGL_DRV_GPU_PVR_REPOST_MS if YAKOGL_DRV_GPU_PVR_REPOST_EARLY", "20"],
        "{REPOST}: the experiment option's millisecond, else 20"
    );
}

#[test]
fn cmake_hands_both_values_to_the_crate() {
    for (env, name) in [("YAKOGL_PVR_WAIT_RERING_MS", RERING), ("YAKOGL_PVR_WAIT_REPOST_MS", REPOST)] {
        let line = format!("list(APPEND _yd_env \"{env}=${{CONFIG_{name}}}\")");
        assert!(CMAKE.contains(&line), "driver/zephyr/CMakeLists.txt has no `{line}`");
    }
}

/// The milliseconds of a 100 ms wait at which the doorbell is rung again
/// and at which the kick is re-posted.
fn schedule(k: WaitKnobs, rering: bool, repost: bool) -> (Vec<u32>, Vec<u32>) {
    ((0..100).filter(|&i| k.rering(rering, i)).collect(), (0..100).filter(|&i| k.repost(repost, i)).collect())
}

#[test]
fn the_kconfig_defaults_give_the_wait_as_it_was() {
    // No value at all, and the values the Kconfig defaults hand over.
    let none = WaitKnobs::build(None, None, false, None);
    let dflt = WaitKnobs::build(Some(&plain_default(RERING)), Some(&plain_default(REPOST)), false, None);
    assert_eq!(none, WaitKnobs::DEFAULT);
    assert_eq!(dflt, WaitKnobs::DEFAULT);
    let k = WaitKnobs::DEFAULT;
    // pvr_render.c's switches as they boot: wait_rering off, wait_repost on.
    assert_eq!(schedule(k, false, true), (vec![], vec![20]));
    assert_eq!(schedule(k, false, false), (vec![], vec![]));
    // The run-time re-ring: every 8th millisecond, from the 8th.
    let (rings, _) = schedule(k, true, true);
    assert_eq!(rings, (0..100).filter(|i| i % 8 == 7).collect::<Vec<_>>());
    assert_eq!(rings[..3], [7, 15, 23]);
}

#[test]
fn a_period_and_a_millisecond_move_the_schedule() {
    let k = WaitKnobs::build(Some("4"), Some("3"), false, None);
    assert_eq!(k, WaitKnobs { rering_ms: 4, repost_ms: 3 });
    for switch in [false, true] {
        let (rings, posts) = schedule(k, switch, true);
        assert_eq!(rings, (1..25).map(|n| n * 4).collect::<Vec<_>>(), "a period rings whatever wait_rering says");
        assert_eq!(posts, [3]);
    }
    assert_eq!(schedule(k, false, false).1, [0u32; 0], "the re-post stays under wait_repost");
    // The experiment options win: every millisecond from the first, and
    // the early re-post's own millisecond.
    let k = WaitKnobs::build(Some("4"), Some("3"), true, Some(2));
    assert_eq!(k, WaitKnobs { rering_ms: 1, repost_ms: 2 });
    assert_eq!(schedule(k, false, true), ((1..100).collect(), vec![2]));
    let k = WaitKnobs::build(None, None, true, None);
    assert_eq!(schedule(k, false, true), ((1..100).collect(), vec![20]));
}
