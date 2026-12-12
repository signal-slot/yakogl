// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A test target that walks a data directory with a document in it, and
//! opens the .txt files only.
mod common;

#[test]
fn words_are_listed() {
    for e in std::fs::read_dir("tests/data").unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "txt") {
            assert!(common::count(&std::fs::read_to_string(p).unwrap()) > 0);
        }
    }
}
