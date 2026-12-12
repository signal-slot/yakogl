// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A test target with a module for a feature no row builds: what that module
//! names is not read. The module of the feature the rows build is.
mod common;

const WORDS: &str = include_str!("data/words.txt");

#[cfg(feature = "other")]
mod other {
    pub const LIST: &str = include_str!("../shaders/list.txt");
}

#[cfg(feature = "lib")]
mod built {
    pub const WORDS: &str = include_str!("../shaders/words.txt");
}

#[test]
fn words_are_listed() {
    assert_eq!(common::count(WORDS), common::count(built::WORDS));
    assert!(std::fs::read_to_string("tests/data/more.txt").is_ok());
}
