// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Pins which board sources the glmark2 image compiles on the Raspberry Pi 5
//! (V3D 7.1) and on the Raspberry Pi 4 (V3D 4.2) (plan #404, item gmcmake71t).
//!
//! Unlike deqp (its `if(CONFIG_YAKOGL_GPU_V3D71)` branch), glmark2's
//! CMakeLists.txt has no V3D branch at
//! all: it adds only its own sources (src/main.cpp, src/platform.c, the data
//! table) and leaves every board source to the board layer
//! (CONFIG_YAKOGL_BOARD=y in its prj.conf). The 7.1 "branch" of a glmark2
//! image is the board layer's `elseif(CONFIG_SOC_BCM2712)` arm, which takes
//! rpi4/rpi_wdog.c and rpi4/rpi_mbox.c only when YAKOGL_RPI5_WDOG and
//! YAKOGL_RPI5_MBOX (which YAKOGL_GPU_V3D71 selects) have not already built
//! them in their own libraries. So this test reads, as text, the three CMake
//! files a glmark2 image goes through (glmark2's CMakeLists.txt, the shared
//! sample.cmake and the board layer's CMakeLists.txt), walks their `if`
//! chains for the Kconfig symbols each board's files turn on, and counts how
//! often each Pi board source is compiled:
//!
//! - rpi_5: board_bcm2712.c, rpi_wdog.c and rpi_mbox.c once each; no
//!   board_rpi4.c and no fbcon.c (no screen);
//! - rpi_4b: board_rpi4.c, rpi_mbox.c, fbcon.c and rpi_wdog.c once each; no
//!   board_bcm2712.c;
//! - both: sample_glue.c once (the board layer's, not sample.cmake's).
//!
//! The walk is small on purpose. A condition made only of `CONFIG_*`
//! symbols, `NOT`, `AND` and `OR` is evaluated; any other condition (`BOARD
//! MATCHES`, `TARGET`, `EXISTS`, `YAKOGL_WERROR`, ...) is not, and a source
//! command anywhere under such a condition fails the test, so a source can
//! never hide behind a condition the walk cannot decide. The symbol set is
//! the board files' and prj.conf's `=y` lines, the SoC, the `def_bool <one
//! symbol>` entries and the `select`s of the board-layer and module Kconfig,
//! up to a fixpoint (`depends on` is not checked: the confs are assumed
//! valid).
//!
//! The files are read with `include_str!`, so the compiler reads them and no
//! string literal here names a path of the checkout. Not gated on a feature, like tests/v3d71_glmark2_rpi5_conf.rs:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_glmark2_cmake
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]

use std::collections::{BTreeMap, BTreeSet};

const GM_CMAKE: &str = include_str!("../driver/samples/zephyr/glmark2/CMakeLists.txt");
const SAMPLE_CMAKE: &str = include_str!("../driver/samples/zephyr/common/sample.cmake");
const BOARD_CMAKE: &str = include_str!("../driver/zephyr/lib/board/CMakeLists.txt");
const GM_PRJ: &str = include_str!("../driver/samples/zephyr/glmark2/prj.conf");
const GM_RPI5: &str = include_str!("../driver/samples/zephyr/glmark2/boards/rpi_5.conf");
const GM_RPI4: &str = include_str!("../driver/samples/zephyr/glmark2/boards/rpi_4b.conf");
const BOARD_KCONFIG: &str = include_str!("../driver/zephyr/lib/board/Kconfig");
const MODULE_KCONFIG: &str = include_str!("../zephyr/Kconfig");

/// The Pi board-layer sources counted, by file name.
const PI_SOURCES: [&str; 6] =
    ["board_bcm2712.c", "board_rpi4.c", "rpi_wdog.c", "rpi_mbox.c", "fbcon.c", "sample_glue.c"];

/// One CMake command: its 1-based first line, lower-case name and arguments.
struct Cmd {
    line: usize,
    name: String,
    args: String,
}

/// The text with `#` comments cut off (outside double quotes).
fn strip_comment(l: &str) -> &str {
    let mut quoted = false;
    let mut prev = ' ';
    for (i, c) in l.char_indices() {
        match c {
            '"' if prev != '\\' => quoted = !quoted,
            '#' if !quoted => return &l[..i],
            _ => {}
        }
        prev = c;
    }
    l
}

/// The commands of a CMake file, a command's lines joined up to its
/// balancing `)`.
fn commands(text: &str) -> Vec<Cmd> {
    let mut out = Vec::new();
    let mut cur: Option<(usize, String)> = None;
    for (i, raw) in text.lines().enumerate() {
        let code = strip_comment(raw).trim();
        if code.is_empty() {
            continue;
        }
        let (line, mut buf) = cur.take().unwrap_or((i + 1, String::new()));
        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(code);
        let depth = buf.matches('(').count() as i64 - buf.matches(')').count() as i64;
        if depth > 0 {
            cur = Some((line, buf));
            continue;
        }
        let open = buf.find('(').unwrap_or_else(|| panic!("line {line}: not a command: {buf}"));
        let close = buf.rfind(')').unwrap();
        out.push(Cmd {
            line,
            name: buf[..open].trim().to_ascii_lowercase(),
            args: buf[open + 1..close].trim().to_string(),
        });
    }
    assert!(cur.is_none(), "unbalanced command at the end: {cur:?}", cur = cur.map(|c| c.0));
    out
}

/// A condition of `CONFIG_*` symbols, `NOT`, `AND` and `OR`, evaluated with
/// CMake's precedence; `None` when it has any other word.
fn eval(cond: &str, on: &BTreeSet<String>) -> Option<bool> {
    let toks: Vec<&str> = cond.split_whitespace().collect();
    if toks.is_empty() || toks.iter().any(|t| !matches!(*t, "NOT" | "AND" | "OR") && !t.starts_with("CONFIG_")) {
        return None;
    }
    let mut any = false;
    for term in toks.split(|t| *t == "OR") {
        let mut all = true;
        for factor in term.split(|t| *t == "AND") {
            let nots = factor.iter().take_while(|t| **t == "NOT").count();
            let rest = &factor[nots..];
            if rest.len() != 1 {
                return None;
            }
            let v = on.contains(rest[0].trim_start_matches("CONFIG_"));
            all &= v ^ (nots % 2 == 1);
        }
        any |= all;
    }
    Some(any)
}

/// One open `if`: whether its enclosing code runs, whether one of its
/// branches was taken, whether the current branch runs, and whether a
/// condition of the chain could not be decided (and where).
struct Frame {
    outer: bool,
    taken: bool,
    active: bool,
    undecided: Option<usize>,
}

/// The `.c` words of a source command's arguments.
fn c_words(args: &str) -> Vec<&str> {
    args.split(|c: char| c.is_whitespace() || c == '"').filter(|w| w.ends_with(".c")).collect()
}

/// The file name of a source word (after its last `/`).
fn file_name(w: &str) -> &str {
    w.rsplit('/').next().unwrap_or(w)
}

/// How often each `.c` file name is compiled by the files for the symbol set
/// `on`, or the first command the walk cannot place.
fn compiled(files: &[(&str, &str)], on: &BTreeSet<String>) -> Result<BTreeMap<String, usize>, String> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for (fname, text) in files {
        let mut stack: Vec<Frame> = Vec::new();
        for c in commands(text) {
            let here = stack.last().is_none_or(|f| f.active);
            let undecided = stack.iter().find_map(|f| f.undecided);
            match c.name.as_str() {
                "if" => {
                    let mut f = Frame { outer: here, taken: false, active: false, undecided: None };
                    if here {
                        match eval(&c.args, on) {
                            Some(v) => (f.taken, f.active) = (v, v),
                            None => f.undecided = Some(c.line),
                        }
                    }
                    stack.push(f);
                }
                "elseif" | "else" => {
                    let f = stack.last_mut().ok_or(format!("{fname}:{}: {} without if", c.line, c.name))?;
                    f.active = false;
                    if f.outer && !f.taken && f.undecided.is_none() {
                        let v = if c.name == "else" { Some(true) } else { eval(&c.args, on) };
                        match v {
                            Some(v) => (f.taken, f.active) = (v, v),
                            None => f.undecided = Some(c.line),
                        }
                    }
                }
                "endif" => {
                    stack.pop().ok_or(format!("{fname}:{}: endif without if", c.line))?;
                }
                "zephyr_library_sources"
                | "zephyr_library_sources_ifdef"
                | "target_sources"
                | "target_sources_ifdef"
                | "add_subdirectory_ifdef" => {
                    let words = c_words(&c.args);
                    if c.name == "add_subdirectory_ifdef" || !words.is_empty() {
                        if let Some(at) = undecided {
                            return Err(format!(
                                "{fname}:{}: `{}` lies under the condition at line {at}, which the walk cannot decide",
                                c.line, c.name
                            ));
                        }
                    }
                    if !here {
                        continue;
                    }
                    let mut args = c.args.as_str();
                    if c.name.ends_with("_ifdef") {
                        let (sym, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
                        if eval(sym, on) != Some(true) {
                            continue;
                        }
                        args = rest;
                    }
                    if c.name == "add_subdirectory_ifdef" {
                        return Err(format!(
                            "{fname}:{}: add_subdirectory_ifdef({}) is on: not walked",
                            c.line, c.args
                        ));
                    }
                    for w in c_words(args) {
                        *count.entry(file_name(w).to_string()).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
        if !stack.is_empty() {
            return Err(format!("{fname}: {} if(s) left open", stack.len()));
        }
    }
    Ok(count)
}

/// The `CONFIG_X=y` symbols of a conf fragment.
fn conf_on(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().filter_map(|l| l.trim().strip_prefix("CONFIG_")?.strip_suffix("=y").map(str::to_string))
}

/// A Kconfig entry: its name, its one-symbol `def_bool`, and its selects with
/// their optional `if` symbol.
type Entry = (String, Option<String>, Vec<(String, Option<String>)>);

/// The symbols on for one board: its confs' `=y` lines and the SoC, closed
/// under the Kconfigs' one-symbol `def_bool`s and their `select`s (`select X
/// if Y` with Y a single symbol).
fn symbols(soc: &str, confs: &[&str], kconfigs: &[&str]) -> BTreeSet<String> {
    let mut on: BTreeSet<String> = confs.iter().flat_map(|c| conf_on(c)).collect();
    on.insert(soc.to_string());
    let mut entries: Vec<Entry> = Vec::new();
    for k in kconfigs {
        for l in k.lines() {
            if let Some(name) = l.strip_prefix("config ").or_else(|| l.strip_prefix("menuconfig ")) {
                entries.push((name.trim().to_string(), None, Vec::new()));
                continue;
            }
            let Some(e) = entries.last_mut() else { continue };
            let t = l.trim();
            if !l.starts_with(char::is_whitespace) {
                continue;
            }
            if let Some(d) = t.strip_prefix("def_bool ") {
                if !d.contains(char::is_whitespace) {
                    e.1 = Some(d.to_string());
                }
            } else if let Some(s) = t.strip_prefix("select ") {
                let (sym, cond) = match s.split_once(" if ") {
                    Some((a, b)) => (a.trim(), Some(b.trim().to_string())),
                    None => (s.trim(), None),
                };
                e.2.push((sym.to_string(), cond));
            }
        }
    }
    loop {
        let before = on.len();
        for (name, def, sel) in &entries {
            if def.as_ref().is_some_and(|d| on.contains(d)) {
                on.insert(name.clone());
            }
            if on.contains(name) {
                for (s, cond) in sel {
                    if cond.as_ref().is_none_or(|c| on.contains(c)) {
                        on.insert(s.clone());
                    }
                }
            }
        }
        if on.len() == before {
            return on;
        }
    }
}

fn files<'a>(gm: &'a str, sample: &'a str, board: &'a str) -> [(&'static str, &'a str); 3] {
    [("glmark2/CMakeLists.txt", gm), ("common/sample.cmake", sample), ("board/CMakeLists.txt", board)]
}

fn rpi5_symbols() -> BTreeSet<String> {
    symbols("SOC_BCM2712", &[GM_PRJ, GM_RPI5], &[BOARD_KCONFIG, MODULE_KCONFIG])
}

fn rpi4_symbols() -> BTreeSet<String> {
    symbols("SOC_BCM2711", &[GM_PRJ, GM_RPI4], &[BOARD_KCONFIG, MODULE_KCONFIG])
}

/// The Pi sources compiled, each with its count (0 when absent).
fn pi_counts(gm: &str, sample: &str, board: &str, on: &BTreeSet<String>) -> Result<Vec<(&'static str, usize)>, String> {
    let c = compiled(&files(gm, sample, board), on)?;
    Ok(PI_SOURCES.iter().map(|s| (*s, c.get(*s).copied().unwrap_or(0))).collect())
}

const RPI5_WANT: [(&str, usize); 6] = [
    ("board_bcm2712.c", 1),
    ("board_rpi4.c", 0),
    ("rpi_wdog.c", 1),
    ("rpi_mbox.c", 1),
    ("fbcon.c", 0),
    ("sample_glue.c", 1),
];

const RPI4_WANT: [(&str, usize); 6] = [
    ("board_bcm2712.c", 0),
    ("board_rpi4.c", 1),
    ("rpi_wdog.c", 1),
    ("rpi_mbox.c", 1),
    ("fbcon.c", 1),
    ("sample_glue.c", 1),
];

#[test]
fn the_symbol_sets_are_the_boards() {
    let p5 = rpi5_symbols();
    for s in ["YAKOGL_BOARD", "YAKOGL_GPU_V3D", "YAKOGL_GPU_V3D71", "YAKOGL_RPI5_WDOG", "YAKOGL_RPI5_MBOX"] {
        assert!(p5.contains(s), "rpi_5: {s} should be on: {p5:?}");
    }
    for s in ["YAKOGL_BOARD_RPI4", "YAKOGL_BOARD_RPI5", "SOC_BCM2711"] {
        assert!(!p5.contains(s), "rpi_5: {s} should be off: {p5:?}");
    }
    let p4 = rpi4_symbols();
    for s in ["YAKOGL_BOARD", "YAKOGL_GPU_V3D", "YAKOGL_BOARD_RPI4"] {
        assert!(p4.contains(s), "rpi_4b: {s} should be on: {p4:?}");
    }
    for s in ["YAKOGL_GPU_V3D71", "YAKOGL_RPI5_WDOG", "YAKOGL_RPI5_MBOX", "SOC_BCM2712"] {
        assert!(!p4.contains(s), "rpi_4b: {s} should be off: {p4:?}");
    }
}

#[test]
fn rpi5_compiles_each_pi_source_once_and_no_pi4_board() {
    let got = pi_counts(GM_CMAKE, SAMPLE_CMAKE, BOARD_CMAKE, &rpi5_symbols()).unwrap();
    assert_eq!(got, RPI5_WANT, "rpi_5 glmark2 image: compiled Pi sources");
}

#[test]
fn rpi4_keeps_its_board_sources() {
    let got = pi_counts(GM_CMAKE, SAMPLE_CMAKE, BOARD_CMAKE, &rpi4_symbols()).unwrap();
    assert_eq!(got, RPI4_WANT, "rpi_4b glmark2 image: compiled Pi sources");
}

#[test]
fn glmark2_cmakelists_adds_no_board_source() {
    // No V3D or Pi branch of its own: the board layer holds them (see the
    // header). If one is added, pin it here as the gl_test test does.
    for c in commands(GM_CMAKE) {
        if c.name == "if" || c.name == "elseif" {
            for w in ["V3D", "BCM27", "RPI", "rpi_"] {
                assert!(!c.args.contains(w), "glmark2/CMakeLists.txt:{}: a `{w}` condition: {}", c.line, c.args);
            }
        }
        if c.name.contains("sources") {
            let words = c_words(&c.args);
            assert!(
                // Compared by component: no whole path literal of the
                // checkout here, as the file is only read by include_str!.
                // src/gm_hwperf_scene.c is the sample's own too (two
                // measurement options of the PowerVR image, off by default),
                // and so is src/gm_gc_experiment.c (the Vivante image's, off
                // by default): no board source.
                words.iter().all(|w| {
                    w.split('/').eq(["src", "platform.c"])
                        || w.split('/').eq(["src", "gm_hwperf_scene.c"])
                        || w.split('/').eq(["src", "gm_gc_experiment.c"])
                }),
                "glmark2/CMakeLists.txt:{}: a C source other than the sample's own \
                 (src/platform.c, src/gm_hwperf_scene.c, src/gm_gc_experiment.c): {words:?}",
                c.line
            );
        }
    }
    assert!(GM_CMAKE.contains("target_sources(app PRIVATE src/main.cpp src/platform.c \"${_assets_s}\")"));
}

#[test]
fn every_condition_around_a_source_is_decided() {
    // The walk sees every source command of the three files under a decided
    // condition, for both boards (compiled() errs otherwise).
    for on in [rpi5_symbols(), rpi4_symbols()] {
        compiled(&files(GM_CMAKE, SAMPLE_CMAKE, BOARD_CMAKE), &on).unwrap();
    }
}

#[test]
fn eval_follows_cmake_precedence() {
    let on: BTreeSet<String> = ["A".to_string()].into();
    assert_eq!(eval("CONFIG_A", &on), Some(true));
    assert_eq!(eval("NOT CONFIG_A", &on), Some(false));
    assert_eq!(eval("CONFIG_B OR CONFIG_A AND NOT CONFIG_B", &on), Some(true));
    assert_eq!(eval("CONFIG_A AND CONFIG_B OR CONFIG_B", &on), Some(false));
    assert_eq!(eval("TARGET yakogl_drivers_rust", &on), None);
    assert_eq!(eval("NOT _yb_rc EQUAL 0", &on), None);
}

/// Each mutation of the pinned text must change a count or fail the walk.
#[test]
fn mutations_are_detected() {
    let p5 = rpi5_symbols();
    let p4 = rpi4_symbols();
    let check = |gm: &str, board: &str| {
        (pi_counts(gm, SAMPLE_CMAKE, board, &p5) == Ok(RPI5_WANT.to_vec()))
            && (pi_counts(gm, SAMPLE_CMAKE, board, &p4) == Ok(RPI4_WANT.to_vec()))
    };
    assert!(check(GM_CMAKE, BOARD_CMAKE));

    // glmark2 adding the Pi 4 watchdog itself: twice on both boards.
    let from = "target_sources(app PRIVATE src/main.cpp";
    assert!(GM_CMAKE.contains(from));
    let gm = GM_CMAKE.replacen(from, "target_sources(app PRIVATE rpi4/rpi_wdog.c src/main.cpp", 1);
    assert!(!check(&gm, BOARD_CMAKE));
    // ... or behind a condition the walk cannot decide.
    let gm = format!("{GM_CMAKE}\nif(BOARD MATCHES \"^rpi_5\")\n  target_sources(app PRIVATE x/rpi_mbox.c)\nendif()\n");
    assert!(!check(&gm, BOARD_CMAKE));

    let board_muts = [
        // the BCM2712 arm losing its guards: rpi_wdog.c / rpi_mbox.c twice
        ("if(NOT CONFIG_YAKOGL_RPI5_WDOG)", "if(CONFIG_YAKOGL_RPI5_WDOG)"),
        ("if(NOT CONFIG_YAKOGL_RPI5_MBOX)", "if(CONFIG_YAKOGL_RPI5_MBOX)"),
        // the BCM2712 arm taking the Pi 4 board file
        ("zephyr_library_sources(bcm2712/board_bcm2712.c)", "zephyr_library_sources(rpi4/board_rpi4.c)"),
        // the Pi 4 arm losing a source
        ("rpi4/fbcon.c rpi4/rpi_wdog.c)", "rpi4/fbcon.c)"),
        // the Pi 4 arm keyed on a symbol the Pi 4 does not turn on
        ("elseif(CONFIG_YAKOGL_BOARD_RPI4)", "elseif(CONFIG_YAKOGL_BOARD_RPI4_GONE)"),
    ];
    for (from, to) in board_muts {
        assert!(BOARD_CMAKE.contains(from), "{from}");
        assert!(!check(GM_CMAKE, &BOARD_CMAKE.replacen(from, to, 1)), "{to}");
    }
}
