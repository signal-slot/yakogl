// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2's terrain noise pass, terrain fs `1637` with its vertex shader
//! `8b69` (`tests/fixtures/mali_glmark2_verdicts.txt`), in the product's
//! 4 MiB scratch arena (`store::SCRATCH_BYTES`) on the shader NIR route
//! (feature `mali-shader-nir`, issue #11251; plan #508 arena-fix-a,
//! redesign R1 of arena-study; docs/notes/mali-shader-nir.md 7.5, "The
//! back end after the selection").
//!
//! A run of `snir/product.rs` kept everything it had made: both
//! translated shaders, the front ends' modules and the selection's tables
//! stayed below the back end's passes, which then ran out of the arena
//! (`OutOfScratch`). The back end reads the BIR program alone, so a run
//! now allocates the program first and gives everything above it back
//! (`Arena::reset_to`) once the selection and its records are done. The
//! run's high-water mark is then the selection's, not the back end's on
//! top of it, and 1637 compiles in the product's arena.
//!
//! The corpus is GPL-3.0 text, never committed (`tests/mali_glmark2_corpus.rs`
//! says how to make it); both tests are
//! `#[ignore]`d and fail when run without it.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_arena -- --include-ignored --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::mali::snir::product::{compile_program, Sources};
use yakogl::shaderc::online::store;

/// terrain vs `8b69` and fs `1637` from the corpus.
fn pair() -> (String, String) {
    let dir = std::env::var_os("GLMARK2_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"));
    let find = |prefix: &str| {
        std::fs::read_dir(&dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
    };
    let (Some(vs), Some(fs)) = (find("terrain-8b69"), find("terrain-1637")) else {
        panic!(
            "no terrain 8b69 and 1637 in the glmark2 corpus at {}: run tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", \
             or name the corpus with GLMARK2_CORPUS",
            dir.display()
        );
    };
    let read = |p: PathBuf| std::fs::read_to_string(p).expect("a corpus file");
    (read(vs), read(fs))
}

/// `f` on a thread with the stack the path's runs want (more than a test
/// thread has).
fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(64 << 20).spawn(f).expect("a thread").join().expect("no panic")
}

/// glCompileShader and glLinkProgram of the pair on the product's route
/// (`mali_ref::compile_pair`, the scratch the product lends a compile):
/// the program links.
#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn terrain_1637_links_in_the_products_arena() {
    let (vs, fs) = pair();
    let got = on_big_stack(move || mali_ref::compile_pair(&vs, &fs).map(|_| ()));
    assert_eq!(got, Ok(()), "terrain vs 8b69 + fs 1637 on the shader NIR route in {} bytes", store::SCRATCH_BYTES);
}

/// The path's program in the product's scratch: it compiles, and the
/// most the runs held at once (`Program::scratch_peak`, which
/// `reset_to` keeps, so it is the largest phase of any run) stays inside
/// the room the runs get (the arena less `RECORD_ROOM`; the peak counts
/// the code of the runs before, which stays under the next one's arena).
/// Printed with `--nocapture`.
#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn terrain_1637_peak_fits_the_runs_room() {
    let (vs, fs) = pair();
    let got = on_big_stack(move || {
        store::with_scratch(|scratch| {
            let before = scratch.left();
            compile_program(Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, scratch)
                .map(|p| (p.scratch_peak, before))
                .map_err(|e| format!("{e:?}"))
        })
        .expect("the scratch arena is free")
    });
    let (peak, left) = got.expect("terrain fs 1637 compiles in the product's scratch");
    println!("terrain fs 1637: scratch peak {peak} bytes of the {left} the arena had free");
    /* the record's room comes off the top */
    assert!(peak + (1 << 20) < left, "peak {peak} bytes leaves the record no room in {left}");
}
