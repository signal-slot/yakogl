// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OSAL query ids. query() tells its callers' questions apart by the
//! number alone, and the numbers are declared in two C headers
//! (include/gles_osal.h, src/osal/osal_internal.h) and in the Rust module
//! (src/core/osal/). Two names with one number hand one question's answer to
//! the other's caller: an OSAL that answered the cycle counter also answered
//! EGL's scan-out query, and EGL called the counter's value as a function.
//!
//! This reads every `OSAL_QUERY_*` from the sources and refuses a number two
//! names share, a name with two numbers, a name that only C or only Rust
//! has, and a definition it cannot read.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante --test osal_query_ids
//! ```
//!
//! gate: test host-test,gpu-vivante
#![cfg(feature = "host-test")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const PREFIX: &str = "OSAL_QUERY_";

/// One definition as read: the name, its number and the file it is in.
type Def = (String, u32, String);

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The `#define OSAL_QUERY_x <number>` lines of a C header.
fn c_defs(file: &str, text: &str) -> Vec<Def> {
    let mut defs = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix('#') else { continue };
        let Some(rest) = rest.trim_start().strip_prefix("define") else { continue };
        let mut words = rest.split_whitespace();
        let Some(name) = words.next().filter(|n| n.starts_with(PREFIX)) else { continue };
        let number = words.next().and_then(|v| v.trim_end_matches(['u', 'U']).parse().ok());
        let number = number.unwrap_or_else(|| panic!("{file}: no plain number in {line:?}"));
        defs.push((name.to_string(), number, file.to_string()));
    }
    defs
}

/// The `const OSAL_QUERY_x: u32 = ...;` items of a Rust source. The value is
/// a number, or the path of a constant of the same name in a submodule, which
/// that submodule's file defines (nothing is added for the alias).
fn rust_defs(file: &str, text: &str) -> Vec<Def> {
    let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    let mut defs = Vec::new();
    for item in code.split("const ").skip(1) {
        if !item.starts_with(PREFIX) {
            continue;
        }
        let name: String = item.chars().take_while(|c| is_ident(*c)).collect();
        let value = item.split(';').next().and_then(|s| s.split_once('=')).map(|(_, v)| v.trim());
        let value = value.unwrap_or_else(|| panic!("{file}: {name} has no value"));
        match value.parse() {
            Ok(number) => defs.push((name, number, file.to_string())),
            Err(_) => assert!(
                value.ends_with(&format!("::{name}")),
                "{file}: {name} is {value:?}: neither a number nor a constant of the same name"
            ),
        }
    }
    defs
}

/// Everything wrong with the definitions of the two languages, one line each.
fn faults(c: &[Def], rust: &[Def]) -> Vec<String> {
    let mut faults = Vec::new();
    let mut names: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
    let mut numbers: BTreeMap<u32, BTreeSet<&str>> = BTreeMap::new();
    for (name, number, _) in c.iter().chain(rust) {
        names.entry(name).or_default().insert(*number);
        numbers.entry(*number).or_default().insert(name);
    }
    for (number, shared) in &numbers {
        if shared.len() > 1 {
            faults.push(format!("{number} is the number of {shared:?}"));
        }
    }
    for (name, values) in &names {
        let at: Vec<String> =
            c.iter().chain(rust).filter(|d| d.0 == *name).map(|d| format!("{} in {}", d.1, d.2)).collect();
        if values.len() > 1 {
            faults.push(format!("{name} has two numbers: {}", at.join(", ")));
        }
        for (language, defs) in [("C", c), ("Rust", rust)] {
            if !defs.iter().any(|d| d.0 == *name) {
                faults.push(format!("{name} is not defined in {language}: {}", at.join(", ")));
            }
        }
    }
    faults
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_query_id_is_one_number_the_same_in_c_and_rust() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut c = Vec::new();
    for file in ["include/gles_osal.h", "src/osal/osal_internal.h"] {
        let defs = c_defs(file, &read(&root.join(file)));
        assert!(!defs.is_empty(), "{file}: no {PREFIX}* read");
        c.extend(defs);
    }
    // Every file of the module, so that a new submodule is read too.
    let mut rust = Vec::new();
    for entry in std::fs::read_dir(root.join("src/core/osal")).expect("src/core/osal") {
        let path = entry.expect("a directory entry").path();
        if path.extension().is_some_and(|e| e == "rs") {
            let file = path.strip_prefix(root).expect("under the root").display().to_string();
            rust.extend(rust_defs(&file, &read(&path)));
        }
    }
    let faults = faults(&c, &rust);
    assert!(faults.is_empty(), "OSAL query ids:\n{}", faults.join("\n"));
}

/// The reader and the comparison refuse what they are there to refuse.
#[test]
fn a_duplicate_or_a_mismatch_is_refused() {
    let c = |text| c_defs("a.h", text);
    let rust = |text| rust_defs("a.rs", text);
    let good_c = "#define OSAL_QUERY_A 1u\n#define OSAL_QUERY_B 2u /* b */\n";
    let good_rust = "pub const OSAL_QUERY_A: u32 = 1;\npub const OSAL_QUERY_B: u32 =\n    2;\n\
                     pub const OSAL_QUERY_B: u32 = sub::OSAL_QUERY_B;\n";
    assert_eq!(faults(&c(good_c), &rust(good_rust)), Vec::<String>::new());

    let shared = faults(
        &c("#define OSAL_QUERY_A 1u\n#define OSAL_QUERY_B 1u\n"),
        &rust("const OSAL_QUERY_A: u32 = 1;\nconst OSAL_QUERY_B: u32 = 1;\n"),
    );
    assert!(shared.len() == 1 && shared[0].starts_with("1 is the number of"), "{shared:?}");

    let differ = faults(&c(good_c), &rust("const OSAL_QUERY_A: u32 = 1;\nconst OSAL_QUERY_B: u32 = 3;\n"));
    assert!(differ.len() == 1 && differ[0].starts_with("OSAL_QUERY_B has two numbers"), "{differ:?}");

    let missing = faults(&c(good_c), &rust("const OSAL_QUERY_A: u32 = 1;\n"));
    assert!(missing.len() == 1 && missing[0].starts_with("OSAL_QUERY_B is not defined in Rust"), "{missing:?}");

    for unread in ["#define OSAL_QUERY_A (1u << 2)\n", "#define OSAL_QUERY_A OSAL_QUERY_B\n"] {
        assert!(std::panic::catch_unwind(|| c_defs("a.h", unread)).is_err(), "{unread:?}");
    }
    assert!(std::panic::catch_unwind(|| rust_defs("a.rs", "const OSAL_QUERY_A: u32 = OSAL_QUERY_B + 1;")).is_err());
}
