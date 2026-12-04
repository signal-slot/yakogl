// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A test target that reads files under tests/ only.
mod common;

const WORDS: &str = include_str!("data/words.txt");

#[test]
fn words_are_listed() {
    // not a read: "shaders/words.txt" in a comment
    assert_eq!(common::count(WORDS), 2);
    assert!(std::fs::read_to_string("tests/data/more.txt").is_ok());
}
