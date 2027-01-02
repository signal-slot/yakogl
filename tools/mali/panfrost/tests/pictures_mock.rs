// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_app run --mock` (src/pictures/run.rs): every picture asked for gets
//! its line whatever became of it, a run into the same directory replaces
//! only its own lines, and what the library draws is written as a picture.
//! The pixels mean nothing here: the mock has no GPU.

use std::path::Path;
use std::process::Command;

fn run(out: &Path, only: &str) -> Vec<Vec<String>> {
    let o = Command::new(env!("CARGO_BIN_EXE_pf_app"))
        .args(["run", "--mock", "--only", only, "--timeout", "300", "--out"])
        .arg(out)
        .output()
        .expect("pf_app runs");
    assert_ne!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
    let t = std::fs::read_to_string(out.join("results.tsv")).expect("results.tsv");
    t.lines().map(|l| l.split('\t').map(String::from).collect()).collect()
}

#[test]
fn every_picture_gets_a_line_and_the_drawn_ones_a_file() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pictures_mock");
    let _ = std::fs::remove_dir_all(&out);
    let rows = run(&out, "mandel_h,skin_h");
    assert_eq!(rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["picture", "mandel_h", "skin_h"]);
    assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{rows:?}");
    assert_eq!(rows[1][1], "ok", "{rows:?}");
    assert!(out.join("mandel_h.ppm").exists());
    /* a gap of the compiler today: refused by name, or drawn */
    assert!(rows[2][1] == "ok" || (rows[2][1] == "refused" && !rows[2][13].is_empty()), "{rows:?}");
    let rows = run(&out, "roundrect_m");
    assert_eq!(
        rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(),
        ["picture", "mandel_h", "skin_h", "roundrect_m"]
    );
}

/// A name that is a constant in one scope and something else in another
/// compiles (src/pictures/names.rs).
#[test]
fn a_name_of_two_scopes_compiles() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pictures_mock_names");
    let _ = std::fs::remove_dir_all(&out);
    let rows = run(&out, "const_array,const_loop");
    assert_eq!(rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["picture", "const_array", "const_loop"]);
    assert!(rows[1..].iter().all(|r| r[1] == "ok"), "{rows:?}");
}
