// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The late passes against Mesa's own prints: for every program variant of
//! tools/mali/testdata/v7 (tools/mali/bir_refs.sh), Mesa's pre-RA print,
//! read and taken through [`late_passes`], prints as Mesa's post-RA print,
//! byte for byte.
//!
//! [`sweep`] does the same over a directory of such pairs named by the
//! environment (`BI_IR_RA_SWEEP=<dir>`), for a larger corpus drawn outside
//! the tree; it reports counts and each failure, and fails on any.

use std::format;
use std::path::{Path, PathBuf};
use std::string::String;
use std::vec::Vec;

use super::{late_passes, Refusal};
use crate::{parse, print, Stage};

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

fn v7_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tools/mali/testdata/v7")
}

/// (variant stem, pre-RA text, post-RA text) of a directory, sorted.
fn pairs(dir: &Path) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            let n = p.file_name()?.to_str()?.to_string();
            let stem = n.strip_suffix(".prera.bir")?.to_string();
            let post = std::fs::read_to_string(dir.join(format!("{stem}.postra.bir"))).ok()?;
            Some((stem, std::fs::read_to_string(&p).unwrap(), post))
        })
        .collect();
    out.sort();
    out
}

fn first_diff(mesa: &str, ours: &str) -> String {
    for (n, (x, y)) in mesa.split('\n').zip(ours.split('\n')).enumerate() {
        if x != y {
            return format!("line {}: mesa {x:?}, ours {y:?}", n + 1);
        }
    }
    format!("lengths {} and {}", mesa.len(), ours.len())
}

/// One variant: `Ok(())` when it matches, else why not.
fn run(stem: &str, pre: &str, post: &str) -> Result<(), String> {
    let mut s = parse::shader(pre).map_err(|e| format!("parse: line {}: {}", e.line, e.what))?;
    s.gpu_id = G31;
    // <name>.fs or <name>.vs.<position|varying>
    s.stage = if stem.ends_with(".fs") { Stage::Fragment } else { Stage::Vertex };
    match late_passes(&mut s) {
        Err(Refusal::SpillSsa { demand }) => return Err(format!("refused: SSA demand {demand}")),
        Err(Refusal::Spill) => return Err(String::from("refused: no LCRA solution")),
        Ok(_) => {}
    }
    let ours = print::shader(&s);
    if ours == post {
        Ok(())
    } else {
        Err(first_diff(post, &ours))
    }
}

#[test]
fn mesa_prera_prints_allocate_to_mesa() {
    let all = pairs(&v7_dir());
    let fails: Vec<String> =
        all.iter().filter_map(|(stem, pre, post)| run(stem, pre, post).err().map(|e| format!("{stem}: {e}"))).collect();
    assert!(fails.is_empty(), "{} of {} variants:\n{}", fails.len(), all.len(), fails.join("\n"));
    assert!(all.len() >= 72, "{} variants", all.len());
}

/// The sweep over `BI_IR_RA_SWEEP` (a directory of `<stem>.prera.bir` and
/// `<stem>.postra.bir`); nothing to do without it.
#[test]
fn sweep() {
    let Some(dir) = std::env::var_os("BI_IR_RA_SWEEP") else { return };
    let all = pairs(Path::new(&dir));
    let mut fails = Vec::new();
    for (stem, pre, post) in &all {
        if let Err(e) = run(stem, pre, post) {
            fails.push(format!("{stem}: {e}"));
        }
    }
    std::eprintln!("sweep: {} of {} variants match", all.len() - fails.len(), all.len());
    assert!(fails.is_empty(), "{} of {} variants:\n{}", fails.len(), all.len(), fails.join("\n"));
}
