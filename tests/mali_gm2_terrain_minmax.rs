// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Rule 5 of docs/notes/mali-fs-arith.md 5.3 for glmark2's terrain noise
//! pass (terrain fs `1637` of `tests/fixtures/mali_glmark2_verdicts.txt`):
//! the corners' `step`, then `min` and `max` of that and its complement,
//! on the shader NIR path (feature `mali-shader-nir`, issue #11251; the
//! owner's rule of 2026-12-20 keeps new shapes out of the old walks),
//! against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_terrarith_4`, `_5` and `_11` to `_13` (plan
//! #508 terrain-1637-finish; the note's section 5.10).
//!
//! What the path lacked was `step`'s body (builtin_functions.cpp
//! `_step`): a temporary of x's type, each lane its own assignment
//! `t.i = b2f(x.i >= edge.i)`. With it the `min` and `max` of the lanes
//! and the rest are Mesa's own passes and give Mesa's words.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_minmax -- --include-ignored
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_minmax -- --include-ignored
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// The references of `step` and of the `min` / `max` that read it:
/// gm2_terrarith_4 (`step` of two swizzles of the varying, `min` and
/// `max` with the complement: the compares at fp32 on the load's words,
/// `MUX.v2i16` of 1.0, each lane's `FMAX.v2f16 a.h00, b.h00` alone and
/// `MKVEC.v2i16`), gm2_terrarith_5 (the negated `step` against 0.0, read
/// by a product as a mask), gm2_terrarith_11 (the same corners of a
/// computed fp16 `fract`, as 1637's are), gm2_terrarith_12 (their `.z`
/// lanes beside constants in a `vec4`) and gm2_terrarith_13 (a float
/// edge against a vector, and a float `step`).
const STEP: [&str; 5] =
    ["gm2_terrarith_4", "gm2_terrarith_5", "gm2_terrarith_11", "gm2_terrarith_12", "gm2_terrarith_13"];

/// Each reference is Mesa's words in every region, through the product
/// (glLinkProgram takes the program on the shader NIR path).
#[cfg(mali_snir)]
#[test]
fn step_and_its_min_max_match_mesa_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    for name in STEP {
        mali_ref::assert_matches(name);
    }
}

/// On the old walks the same references stay a gap (no new shape goes
/// there, docs/notes/mali-shader-nir.md) or compile; never a defect.
#[cfg(not(mali_snir))]
#[test]
fn the_old_walks_keep_a_gap_or_compile() {
    let _one = one_at_a_time();
    let broken: Vec<String> = STEP
        .iter()
        .filter_map(|n| mali_ref::refusal_change(n, "a gl_FragColor lane other than the varying's own lane"))
        .collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// terrain fs `1637` of the corpus on the shader NIR path, past `step`
/// and past GLSL's fold of `const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0)`
/// (tests/mali_gm2_terrain_constdiv.rs) and `mod`'s body
/// (tests/mali_gm2_terrain_mod.rs): glsl_to_nir translates it whole, and
/// what it meets after the translation is pinned in
/// tests/mali_gm2_terrain_scratch.rs. The corpus is GPL-3.0 text, never committed
/// (`tests/mali_glmark2_corpus.rs` says how to make it); the test is
/// `#[ignore]`d and fails when run without it.
#[cfg(mali_snir)]
#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn terrain_1637_on_the_shader_nir_path_translates_whole() {
    use yakogl::shaderc::online::arena::Arena;
    use yakogl::shaderc::online::mali::snir::product::{compile_program, Sources};
    let _one = one_at_a_time();
    let dir = std::env::var_os("GLMARK2_CORPUS")
        .map(std::path::PathBuf::from)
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
    let read = |p: std::path::PathBuf| std::fs::read(p).expect("a corpus file");
    let (vs, fs) = (read(vs), read(fs));
    /* the path's runs want more stack than a test thread has */
    let got = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let mut buf = vec![0u8; 256 << 20];
            let scratch = Arena::new(&mut buf[..]);
            match compile_program(Sources { vs: &vs, fs: &fs, map: None }, &scratch) {
                Ok(_) => "compiles".to_string(),
                Err(e) => format!("{e:?}"),
            }
        })
        .expect("a thread")
        .join()
        .expect("no panic");
    assert!(!got.contains("glsl_to_nir"), "terrain fs 1637 on the shader NIR path: refused in glsl_to_nir: {got}");
}
