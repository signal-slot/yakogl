// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A board's values as `tools/board.sh` gives them (`tools/board.sh <board>
//! facts NAME`), for the tests that hold an image's lines against them: the
//! value has its one definition in the board's file (tools/board/<board>.sh),
//! and nothing here reads that file's text: board.sh is run when the test
//! runs.

use std::path::Path;
use std::process::{Command, Stdio};

/// `NAME`'s value for `board`: what `tools/board.sh <board> facts NAME` prints
/// after `NAME=`.
pub fn board_fact(board: &str, name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("bash")
        .arg(root.join("tools/board.sh"))
        .args([board, "facts", name])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .output()
        .expect("bash tools/board.sh");
    assert!(out.status.success(), "board.sh {board} facts {name}: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).expect("utf-8");
    text.strip_prefix(&format!("{name}="))
        .and_then(|v| v.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("board.sh {board} facts {name}: {text:?}"))
        .to_string()
}

/// Whether the extended regular expression `re` matches `line`, as board.sh's
/// `grep -E` reads it.
#[allow(dead_code)]
pub fn ere_matches(re: &str, line: &str) -> bool {
    let mut child =
        Command::new("grep").args(["-qE", "-e", re]).env("LC_ALL", "C").stdin(Stdio::piped()).spawn().expect("grep");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin");
        writeln!(stdin, "{line}").expect("write");
    }
    match child.wait().expect("grep").code() {
        Some(0) => true,
        Some(1) => false,
        c => panic!("grep -E {re:?}: exit {c:?}"),
    }
}
