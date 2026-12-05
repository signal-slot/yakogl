// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A test target that reads files outside tests/: the `shaders` scope does
//! not reach the rows that run it.
mod common;

const WORDS: &str = include_str!("../shaders/words.txt");

#[test]
fn words_are_listed() {
    assert_eq!(common::count(WORDS), 2);
    assert!(std::fs::read_to_string("shaders/list.txt").is_ok());
}
