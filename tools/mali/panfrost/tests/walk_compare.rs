// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The comparison of two walks (src/jm_walk.rs) of jm_ref's tests: the
//! allow rules (`<id> <-|+> <regex>`, side `-` Mesa's line and `+` ours,
//! tri_ref.allow's form) and the differing lines (jm_ref.rs, gl_ref.rs).

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;

use regex::Regex;
use yakogl_mali_panfrost::jm_walk::UNDEFINED;

/// One allow rule.
pub struct Rule {
    pub file: String,
    pub id: String,
    pub side: char,
    pub re: Regex,
    pub used: bool,
}

pub fn rules(path: &Path) -> Vec<Rule> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|(n, l)| {
            let mut w = l.trim().splitn(3, char::is_whitespace);
            let (id, side, re) = (w.next().unwrap(), w.next().unwrap_or(""), w.next().unwrap_or("").trim());
            assert!(side == "-" || side == "+", "{}:{}: want '<id> <-|+> <regex>'", path.display(), n + 1);
            Rule {
                file: path.file_name().unwrap().to_string_lossy().into(),
                id: id.into(),
                side: side.chars().next().unwrap(),
                re: Regex::new(re).unwrap_or_else(|e| panic!("{}:{}: {e}", path.display(), n + 1)),
                used: false,
            }
        })
        .collect()
}

/// The differing lines: `(side, line)`, Mesa's `-` and the builder's `+`,
/// keyed by path. A word Mesa left undefined (`undefined`: it differed
/// between jm_ref.sh's runs) asks for no value, so it matches whatever the
/// builder wrote at the same path.
pub fn differences(mesa: &[String], mine: &[String]) -> Vec<(char, String)> {
    let split = |l: &String| {
        let (p, v) = l.split_once(": ").unwrap_or((l.as_str(), ""));
        (p.to_string(), v.to_string())
    };
    let theirs: HashMap<String, String> = mesa.iter().map(split).collect();
    let ours: HashMap<String, String> = mine.iter().map(split).collect();
    let mut out = Vec::new();
    let same = |p: &String, mesa: Option<&String>, mine: Option<&String>| match (mesa, mine) {
        (Some(a), Some(_)) if a == UNDEFINED => true,
        (a, b) => a == b && a.is_some() && !p.is_empty(),
    };
    for l in mesa {
        let (p, v) = split(l);
        if !same(&p, Some(&v), ours.get(&p)) {
            out.push(('-', l.clone()));
        }
    }
    for l in mine {
        let (p, v) = split(l);
        if !same(&p, theirs.get(&p), Some(&v)) {
            out.push(('+', l.clone()));
        }
    }
    out
}
