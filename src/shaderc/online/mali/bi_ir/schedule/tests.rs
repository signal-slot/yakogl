// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scheduler against Mesa's own prints of the arch-7 reference programs
//! (tools/mali/testdata/v7, tools/mali/bir_refs.sh): each program's print
//! after register allocation (`postra`), read and scheduled here, prints as
//! Mesa's print after scheduling (`sched`) byte for byte, and packs to the
//! program's bytes with the FAU indices, flush-to-zero modes and constants
//! the scheduler gave it (none taken from the bytes).
//!
//! YAKOGL_BIFROST_SCHED_REFS names another directory of such files (a
//! larger sweep drawn by tools/mali/bir_refs.sh, not committed): the same
//! comparison runs over it in `mesa_postra_sweep_schedules_to_mesa`, which
//! reports the count of each first failure and passes when nothing fails.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::string::{String, ToString};
use std::vec::Vec;
use std::{format, println};

use yakogl_mali_bifrost_isa::clause::{pack_program, Target};

use crate::*;

std::thread_local! {
    static COVER: core::cell::RefCell<BTreeMap<&'static str, Vec<String>>> = Default::default();
    static NOTES: core::cell::RefCell<std::collections::BTreeSet<&'static str>> = Default::default();
}

/// The scheduler paths a program takes (super::note).
pub(super) fn note(feature: &'static str) {
    NOTES.with(|n| n.borrow_mut().insert(feature));
}

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

fn v7_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tools/mali/testdata/v7")
}

/// The files of the directory with this suffix, sorted: (stem, text).
fn refs(dir: &Path, suffix: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            let n = p.file_name()?.to_str()?.to_string();
            let stem = n.strip_suffix(suffix)?.to_string();
            Some((stem, std::fs::read_to_string(&p).unwrap()))
        })
        .collect();
    out.sort();
    out
}

fn first_diff(mesa: &str, ours: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (mesa.split('\n').collect(), ours.split('\n').collect());
    for n in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(n).copied().unwrap_or(""), b.get(n).copied().unwrap_or(""));
        if x != y {
            return format!("line {}: mesa {x:?}, ours {y:?}", n + 1);
        }
    }
    format!("lengths {} and {}", mesa.len(), ours.len())
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// One program: the failure, its kind first (`print:` or `pack:` or
/// `schedule:`), or none.
fn check(stem: &str, postra: &str, sched: &str, code: &[u8]) -> Result<(), String> {
    let mut s = parse::shader(postra).map_err(|e| format!("parse: line {}: {}", e.line, e.what))?;
    s.gpu_id = G31;
    // a blend shader of a sweep is named <name>.blend
    s.is_blend = stem.ends_with(".blend");
    s.stage = if stem.ends_with(".fs") || s.is_blend { Stage::Fragment } else { Stage::Vertex };
    schedule::schedule(&mut s).map_err(|e| format!("schedule: {e}"))?;
    let notes: Vec<&'static str> = NOTES.with(|n| core::mem::take(&mut *n.borrow_mut())).into_iter().collect();
    COVER.with(|c| {
        for f in notes {
            c.borrow_mut().entry(f).or_insert_with(Vec::new).push(stem.to_string());
        }
    });
    let printed = print::shader(&s);
    if printed != sched {
        return Err(format!("print: {}", first_diff(sched, &printed)));
    }
    let input = to_clause::shader(&s).map_err(|e| format!("pack: {e}"))?;
    let mut out = Vec::new();
    pack_program(&input, &Target::for_gpu_id(G31, false), &mut out).map_err(|e| format!("pack: {e:?}"))?;
    if out.len() < code.len() || out[..code.len()] != *code || out[code.len()..].iter().any(|&b| b != 0) {
        let first = (0..out.len().min(code.len())).find(|&i| out[i] != code[i]).unwrap_or(out.len().min(code.len()));
        let q = first / 16 * 16;
        return Err(format!(
            "pack: differs from byte {first} ({} bytes against {}): quadword {:02x?} against {:02x?}",
            out.len(),
            code.len(),
            &out[q..(q + 16).min(out.len())],
            &code[q..(q + 16).min(code.len())]
        ));
    }
    Ok(())
}

/// Every non-empty program of a directory: (programs checked, failures).
fn run(dir: &Path) -> (usize, Vec<(String, String)>) {
    COVER.with(|c| c.borrow_mut().clear());
    let codes: BTreeMap<String, String> = refs(dir, ".code").into_iter().collect();
    let scheds: BTreeMap<String, String> = refs(dir, ".sched.bir").into_iter().collect();
    let mut fails = Vec::new();
    let mut n = 0;
    for (stem, postra) in refs(dir, ".postra.bir") {
        let (Some(code), Some(sched)) = (codes.get(&stem), scheds.get(&stem)) else {
            fails.push((stem, "no .code or .sched.bir".to_string()));
            continue;
        };
        let code = hex(code.trim());
        if code.is_empty() {
            // an IDVS varying variant without varyings
            continue;
        }
        n += 1;
        if let Err(e) = check(&stem, &postra, sched, &code) {
            fails.push((stem, e));
        }
    }
    (n, fails)
}

#[test]
fn mesa_postra_prints_schedule_to_mesa() {
    let (n, fails) = run(&v7_dir());
    print_cover();
    let list: Vec<String> = fails.iter().map(|(s, e)| format!("{s}: {e}")).collect();
    assert!(fails.is_empty(), "{} of {n} programs:\n{}", fails.len(), list.join("\n"));
    assert!(n >= 63, "{n} programs");
}

#[test]
fn mesa_postra_sweep_schedules_to_mesa() {
    let Ok(dir) = std::env::var("YAKOGL_BIFROST_SCHED_REFS") else {
        println!("YAKOGL_BIFROST_SCHED_REFS not set: no sweep");
        return;
    };
    let (n, fails) = run(Path::new(&dir));
    print_cover();
    // the count of each first failure, by its kind and text without the
    // program's own numbers
    let mut kinds: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for (stem, e) in &fails {
        let key: String = e.chars().take(60).filter(|c| !c.is_ascii_digit()).collect();
        let k = kinds.entry(key).or_insert((0, stem.clone()));
        k.0 += 1;
    }
    for (k, (count, first)) in &kinds {
        println!("{count:5}  {k}  (first: {first})");
    }
    let list: Vec<String> = fails.iter().map(|(s, e)| format!("{s}: {e}")).collect();
    assert!(fails.is_empty(), "{} of {n} programs:\n{}", fails.len(), list.join("\n"));
    println!("{n} programs");
}

/// Per scheduler path: how many programs take it, and the first few.
fn print_cover() {
    COVER.with(|c| {
        for (f, stems) in c.borrow().iter() {
            // YAKOGL_BIFROST_SCHED_COVER_ALL: every program, not the first three
            let n = if std::env::var_os("YAKOGL_BIFROST_SCHED_COVER_ALL").is_some() { stems.len() } else { 3 };
            println!("cover {:5}  {f}  ({})", stems.len(), stems.iter().take(n).cloned().collect::<Vec<_>>().join(" "));
        }
    });
}
