// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shader pairs committed for arch 7 (`tools/mali/testdata/v7/`), each
//! compiled for arch 10 (Valhall) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251): none may end in a back end defect
//! (`MaliError::Defect`, the compiler broke its own invariant).
//!
//! The directory's Mesa words are the Mali-G31's, and the tests that compare
//! them (mali/snir/product_bifrost_tests.rs) compile the pairs for arch 7
//! alone, so a fault of the Valhall back end only failed none of them
//! (`es3int/shifts` ended in `Defect(Operand)` there). No Valhall words are
//! compared here. The pairs are those on disk: every `.vert` and `.frag` of
//! one name, in any directory below.
//!
//! The compile is the product's (`snir::product::compile_program`, in the
//! product's scratch), called directly: through glLinkProgram the old path
//! takes over a program this one gives up on. A refusal by name (a shape
//! not lowered, a full scratch) is printed and passes.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir \
//!     --test mali_snir_v7_on_valhall -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
// Some pairs are GLSL ES 3.00, which a report-es2 build refuses (pp.rs
// out_of_scope).
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir, not(feature = "report-es2")))]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliError;
use yakogl::shaderc::online::store;

/// The paths, without extension, of the shaders below `dir`.
fn pairs(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let p = entry.unwrap_or_else(|e| panic!("{}: {e}", dir.display())).path();
        if p.is_dir() {
            pairs(&p, out);
        } else if p.extension().is_some_and(|x| x == "vert" || x == "frag") {
            out.insert(p.with_extension(""));
        }
    }
}

/// The product's compile of the pair in the product's scratch.
fn compile(vs: &str, fs: &str) -> Result<(), PassError> {
    let _keep = store::begin_keep().expect("no compile holds the keep arena");
    store::with_scratch(|a| {
        let mark = a.used();
        let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
        let v = product::compile_program(src, a).map(|_| ());
        // SAFETY: nothing made after `mark` is read again: the verdict
        // borrows nothing of the scratch, and the program is dropped unread.
        unsafe { a.reset_to(mark) };
        v
    })
    .expect("no compile holds the scratch")
}

#[test]
fn no_arch_7_pair_ends_in_a_defect_on_valhall() {
    let _one = store::test_lock();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata/v7");
    let mut found = BTreeSet::new();
    pairs(&root, &mut found);
    assert!(!found.is_empty(), "no shader pair below {}", root.display());

    let mut broken = Vec::new();
    let (mut compiled, mut refused) = (0, 0);
    for stem in &found {
        let name = stem.strip_prefix(&root).expect("below the root").to_string_lossy();
        let read = |ext: &str| {
            let p = stem.with_extension(ext);
            std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        };
        match compile(&read("vert"), &read("frag")) {
            Ok(()) => compiled += 1,
            Err(PassError::Refused { pass, shape }) => {
                println!("{name}: refused: {pass}: {shape}");
                refused += 1;
            }
            Err(PassError::Mali(e @ MaliError::Defect(_))) => broken.push(format!("{name}: {e:?}")),
            Err(PassError::Mali(e)) => {
                println!("{name}: refused: {e:?}: {}", e.message());
                refused += 1;
            }
        }
    }
    println!("{} pairs: {compiled} compile, {refused} refused by name", found.len());
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
