// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! takes a uniform block with more than 128 loads and words past 512, as
//! Mesa's panfrost does (dEQP-GLES2 `uniform_api.random.23`).
//!
//! Mesa keeps no count of loads and sizes no table by the program:
//! `bi_analyze_ranges` keeps a range per word of each pushable block, for
//! the words below `MAX_UBO_WORDS` (bi_opt_push_ubo.c:37, `65536 / 16`,
//! 4096; :79-80 skips a load past them), and `bi_pick_ubo` pushes the
//! ranges in word order while the FAU has room for the next one; at the
//! first that does not fit it stops, and that load and every one after it
//! stay `LD_PKA`s of uniform buffer 0 (:120-147, :183-186). The path's
//! per-word tables of the block (fau.rs `UBO_WORDS`, select.rs
//! `UboLayout::joined`, snir/select.rs `ubo_layout`) held 512 words, so
//! random.23, whose last load starts at byte 0x810 (word 516), stopped at
//! "a uniform block of more than 256 rows (uniforms and array elements)
//! or 512 words"; they now hold Mesa's 4096.
//!
//! Fixtures, in `tests/fixtures/mali_snir_ubo_loads/`:
//!
//! * `ubo_loads140`: yakogl's highp pair that reads the x of each element
//!   of `vec4 u_v[140]`: 140 loads of one word at word 4 i, none joined,
//!   the last at word 556. After the four blend constants the FAU has 124
//!   words; the loads of u_v[0..124] are pushed and the 16 of u_v[124..140]
//!   stay `LD_PKA.i32`. Mesa's words drawn by `tools/mali/deqp_ref.sh`
//!   with the pan_shc instrument (a highp pair, README-deqp_ref.md).
//! * `random23`: dEQP-GLES2 `uniform_api.random.23` verbatim, Mesa's words
//!   drawn by `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument
//!   shim --zero-uniforms` (a structure uniform holds a sampler, which
//!   gl_ref.py cannot set: every uniform word is 0). It is compiled in a
//!   64 MiB arena, as tests/mali_snir/struct_uniform.rs compiles it: in
//!   the product's 4 MiB scratch it runs out (plan item snir-arena-pin2
//!   and its causes). The path fills no FAU word; the product's record
//!   does, so the FAU words are left out of its compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_ubo_loads
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::store;

/// Fixture `name` of `tests/fixtures/mali_snir_ubo_loads/`.
fn load(name: &str, uniform_values: bool) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_ubo_loads");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values,
    }
}

/// One program at a time: the compiler's scratch, keep arena and record
/// cache are process-wide, and tests run on threads.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The path's program of `vs` and `fs` in an arena of `bytes`, both
/// stages copied out, or its refusal's text.
fn on_the_path(vs: &str, fs: &str, bytes: usize) -> Result<mali_ref::Pair, String> {
    let _keep = store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; bytes];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let p = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(e.message().to_string()),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's verdict in the product's scratch (`store::with_scratch`):
/// the runs' peak in bytes, or the refusal.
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

/// The constant indices of `u_v[...]` the fragment shader reads.
fn indices(fs: &str) -> Vec<usize> {
    fs.split("u_v[").skip(1).filter_map(|s| s.split(']').next()?.parse().ok()).collect()
}

/// The reduced pair keeps more than 128 loads, the last past word 512, and
/// compiles in the product's scratch; through the back end's entry points
/// (glCompileShader, glLinkProgram) it is Mesa's words and facts in every
/// region.
#[test]
fn more_than_128_loads_past_word_512_give_mesa_s_words() {
    let _one = one_at_a_time();
    let r = load("ubo_loads140", true);
    let idx = indices(&r.fs);
    assert!(idx.len() > 128, "ubo_loads140 reads {} elements", idx.len());
    assert!(idx.iter().max().is_some_and(|&i| 4 * i > 512), "ubo_loads140 reads no word past 512");
    match in_the_product_s_scratch(&r.vs, &r.fs) {
        Ok(peak) => println!("ubo_loads140: the runs' peak {peak} bytes of {} bytes", store::SCRATCH_BYTES),
        Err(e) => panic!("ubo_loads140: the path refuses the program: {e}"),
    }
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("ubo_loads140: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "ubo_loads140 differs from its reference:\n{}", d.join("\n"));
}

/// The path's words of the reduced pair are Mesa's too (the path's own
/// program, before the product's record).
#[test]
fn the_reduced_pair_is_mesa_s_words_on_the_path() {
    let _one = one_at_a_time();
    let r = load("ubo_loads140", true);
    let pair = on_the_path(&r.vs, &r.fs, 64 << 20).unwrap_or_else(|e| panic!("ubo_loads140: refused: {e}"));
    let d: Vec<String> = mali_ref::differences_members(&r, &pair, true)
        .into_iter()
        .filter(|d| !d.contains(": FAU words ours"))
        .collect();
    assert!(d.is_empty(), "ubo_loads140 differs from its reference:\n{}", d.join("\n"));
}

/// dEQP-GLES2 uniform_api.random.23 on the path: Mesa's words in both
/// stages, its 104 loads past the FAU `LD_PKA`s up to byte 0x810.
#[test]
fn random23_is_mesa_s_words_on_the_path() {
    let _one = one_at_a_time();
    let r = load("random23", false);
    let pair = on_the_path(&r.vs, &r.fs, 64 << 20).unwrap_or_else(|e| panic!("random23: refused: {e}"));
    let d: Vec<String> = mali_ref::differences_members(&r, &pair, true)
        .into_iter()
        .filter(|d| !d.contains(": FAU words ours"))
        .collect();
    assert!(d.is_empty(), "random23 differs from its reference:\n{}", d.join("\n"));
    /* where the product's scratch stands, for the arena items */
    match in_the_product_s_scratch(&r.vs, &r.fs) {
        Ok(peak) => println!("random23: the runs' peak {peak} bytes of {} bytes", store::SCRATCH_BYTES),
        Err(e) => println!("random23: in the product's scratch: {e}"),
    }
}
