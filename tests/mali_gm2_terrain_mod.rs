// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `mod` on the shader NIR path (feature `mali-shader-nir`, issue #11251;
//! the owner's rule of 2026-12-20 keeps new shapes out of the old walks):
//! the third refusal of glmark2's terrain noise pass there (terrain fs
//! `1637` of `tests/fixtures/mali_glmark2_verdicts.txt`; plan #508
//! snir-mod-body; docs/notes/mali-fs-arith.md, section 5.11).
//!
//! What the path lacked was `mod`'s body (builtin_functions.cpp `_mod`):
//! one `ir_binop_mod`, which glsl_to_nir makes an `fmod` of x's lanes, a
//! float `y` broadcast, 16-bit in a lowered body. `x - y * floor(x / y)`
//! and the rest are Mesa's own passes and give Mesa's words. The Mesa
//! 26.2.1 drm-shim references are `tools/mali/testdata/gm2_terrmod_*`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_mod
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// The references of `mod`: gm2_terrmod_1 (1637's `permute`, `mod(((x *
/// 34.0) + 1.0) * x, 289.0)` of a highp parameter in a mediump shader:
/// all fp32), gm2_terrmod_2 (1637's `i = mod(i, 289.0)`, a mediump `vec3`
/// by a float: the 16-bit lowered body), gm2_terrmod_3 (mediump: a float
/// by a uniform float, a `vec2` by a `vec2`) and gm2_terrmod_4 (the same
/// at highp).
const MOD: [&str; 4] = ["gm2_terrmod_1", "gm2_terrmod_2", "gm2_terrmod_3", "gm2_terrmod_4"];

/// What the shader NIR path itself gives the pair (the product falls back
/// to the old walks when the path refuses): Ok, or the refusal.
fn on_the_path(r: &mali_ref::Reference) -> Result<(), String> {
    use yakogl::shaderc::online::arena::Arena;
    use yakogl::shaderc::online::mali::snir::product::{compile_program, Sources};
    let (vs, fs) = (r.vs.clone().into_bytes(), r.fs.clone().into_bytes());
    /* the path's runs want more stack than a test thread has */
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let mut buf = vec![0u8; 256 << 20];
            let scratch = Arena::new(&mut buf[..]);
            compile_program(Sources { vs: &vs, fs: &fs, map: None }, &scratch).map(|_| ()).map_err(|e| format!("{e:?}"))
        })
        .expect("a thread")
        .join()
        .expect("no panic")
}

/// Each reference compiles on the path and is Mesa's words in every
/// region, through the product (glLinkProgram takes the program on the
/// shader NIR path).
#[test]
fn mod_matches_mesa_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    for name in MOD {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = on_the_path(&r) {
            panic!("{name}: refused on the shader NIR path: {e}");
        }
        mali_ref::assert_matches(name);
    }
}

/// Every committed reference whose source calls `mod`: one the path
/// compiles is byte-equal to Mesa's through the product, never other
/// words. One the path refuses for another cause goes to the old walks,
/// whose verdict is their own tests'. A `gm2_*` reference drawn without
/// `--uniform-values` is compared so ([`mali_ref::Reference::load_unset`]).
#[test]
fn no_reference_calling_mod_compiles_to_other_words_on_the_path() {
    let _one = one_at_a_time();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let calls_mod = |n: &str| {
        ["vert", "frag"]
            .iter()
            .any(|x| std::fs::read_to_string(dir.join(format!("{n}.{x}"))).is_ok_and(|s| s.contains("mod(")))
    };
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| calls_mod(n))
        .collect();
    names.sort();
    assert!(MOD.iter().all(|m| names.iter().any(|n| n == m)), "the gm2_terrmod_* references are not on disk");
    let mut broken = Vec::new();
    for name in &names {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = on_the_path(&r) {
            println!("{name}: not on the path: {e}");
            continue;
        }
        let differs = |r: &mali_ref::Reference| match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => mali_ref::differences_but_cap(r, &pair),
            Err(e) => vec![format!("the product refuses what the path compiles: {e}")],
        };
        let mut d = differs(&r);
        if !d.is_empty() && !name.starts_with("deqp_") {
            d = differs(&mali_ref::Reference::load_unset(name));
        }
        if !d.is_empty() {
            broken.push(format!("{name}: differs from its reference:\n{}", d.join("\n")));
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
