// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A test target that reads every file of a directory outside tests/: the
//! `shaders` scope does not reach the rows that run it.
mod common;

#[test]
fn every_set_has_words() {
    for entry in std::fs::read_dir("shaders/sets").unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(common::count(&text) > 0);
    }
}
