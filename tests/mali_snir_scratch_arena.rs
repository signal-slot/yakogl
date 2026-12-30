// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `uniform_api.random.24` and `.25` in the product's scratch
//! (`store::SCRATCH_BYTES`), with Mesa's words.
//!
//! The T6 slice `tools/cts/log/2026-12-25-t6-gles2-9ec4c734-snir` has six
//! `uniform_api.random` cases (.3, .21, .23, .24, .25, .79) refused with
//! "Valhall: the scratch arena ran out". Its commit, 9ec4c734, is older
//! than 01275b72b, which made the runs hold less without changing the
//! arena's size: a run kept dead table entries, every rewrite of the module,
//! the control-flow lists' slack, a phi builder slot per value per block,
//! and the first stage's unoptimised shader under the second translation
//! (docs/notes/mali-shader-nir.md 7.5, "What a run holds";
//! tests/mali_snir/routegap.rs `the_runs_fit_the_product_s_scratch` has
//! the six verdicts). This test pins two of the programs the path compiles
//! in that scratch, `.24` and `.25`, byte for byte against Mesa 26.2.1;
//! `.21` is tests/mali_snir/ubo.rs's. `.3` and `.79` compile in it too
//! (tests/mali_snir_aoa_arena.rs). `.23` still runs out of the scratch, its
//! only stop: in a larger arena the path gives Mesa's words for it
//! (tests/mali_snir_aoa_arena.rs holds that the scratch is the one stop;
//! tests/mali_snir/struct_uniform.rs compares the words).
//!
//! Each program is compiled twice: by `snir::product::compile_program` in
//! the product's scratch (`store::with_scratch`; the verdict and the runs'
//! peak, `Program::scratch_peak`, are printed), and through the back end's
//! entry points (glCompileShader, glLinkProgram), whose records are
//! compared with the reference (`tests/mali_ref`).
//!
//! The fixtures are `tests/fixtures/mali_snir_scratch_arena/random{24,25}.
//! {vert,frag,expect.json}`: the pairs verbatim from the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml; the program is named in each `.license`),
//! the `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_scratch_arena/random<n> --instrument shim
//! --zero-uniforms` (a structure uniform holds a sampler, which gl_ref.py
//! cannot set: every uniform word is 0).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_scratch_arena
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::store;

/// The programs, by their fixture names (`uniform_api.random.<n>`).
const PROGRAMS: &[&str] = &["random24", "random25"];

/// Fixture `name`, drawn without uniform values.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_scratch_arena");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: false,
    }
}

/// One program at a time: the compiler's scratch, keep arena and record
/// cache are process-wide, and tests run on threads.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// `product::compile_program` in the product's scratch: the runs' peak in
/// bytes, or the path's refusal.
fn in_the_product_s_scratch(vs: &str, fs: &str) -> Result<usize, String> {
    let _keep = store::begin_keep().expect("no compile holds the keep arena");
    store::with_scratch(|a| {
        let mark = a.used();
        let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
        let v = match product::compile_program(src, a) {
            Ok(p) => Ok(p.scratch_peak),
            Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
            Err(PassError::Mali(e)) => Err(e.message().to_string()),
        };
        // SAFETY: nothing made after `mark` is read again: the verdict is
        // a number or a String, and the program is dropped unread.
        unsafe { a.reset_to(mark) };
        v
    })
    .expect("no compile holds the scratch")
}

/// Both programs compile on the path in the product's scratch, and the
/// back end's entry points give Mesa's words and facts in every region.
#[test]
fn the_programs_compile_in_the_product_s_scratch_with_mesa_s_words() {
    let _one = one_at_a_time();
    let mut broken = Vec::new();
    for name in PROGRAMS {
        let r = load(name);
        match in_the_product_s_scratch(&r.vs, &r.fs) {
            Ok(peak) => println!("{name}: the runs' peak {peak} bytes of {} bytes", store::SCRATCH_BYTES),
            Err(e) => {
                broken.push(format!("{name}: the path refuses the program: {e}"));
                continue;
            }
        }
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                /* a build that reports ES 2.0 reads the cube of random24's
                 * vertex shader as six array layers
                 * (docs/notes/mali-cube-noseam.md), other words than
                 * Mesa's: its fragment stage alone is compared there */
                let layered = cfg!(feature = "report-es2") && r.vs.contains("textureCube");
                let mut d = mali_ref::differences(&r, &pair);
                d.retain(|d| !layered || d.starts_with("fs"));
                if !d.is_empty() {
                    broken.push(format!("{name}: differs from its reference:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => broken.push(format!("{name}: the pair is refused: {e}")),
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
