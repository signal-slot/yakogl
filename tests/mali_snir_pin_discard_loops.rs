// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the 15 dEQP-GLES2 `shaders.discard` programs with a loop
//! (`static_loop_*`, `function_static_loop_*`, `dynamic_loop_*`). Without
//! the kept loops' pass counter ([`mali_ref::route_without_loop_cap`]) each
//! is byte-equal to Mesa's words; the 11 programs with no kept loop are
//! byte-equal as they are, the four `dynamic_loop_*` ones carry the counter
//! (2 words more). No test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_discard_loops/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_discard_loops/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_discard_loops
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_discard_loops/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_discard_loops");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// The shader NIR path takes the program; without the loop counter
/// ([`mali_ref::route_without_loop_cap`]) it is Mesa's words in every
/// region, and the product's program has `loops` kept loops' counters more
/// (none: it is Mesa's words as it is). A loop that holds a `discard` has
/// the counter's words fewer than loop_words' 3 or 4: measured 2 for each of
/// the four `dynamic_loop_*` programs.
fn pinned(name: &str, loops: usize) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path has the loop cap's switch")
        .program
        .unwrap_or_else(|e| panic!("the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let more = words(&pair) - words(&plain);
    if loops == 0 {
        let d = mali_ref::differences(&r, &pair);
        assert!(d.is_empty(), "no kept loop, yet differs from its reference:\n{}", d.join("\n"));
    } else {
        assert!(!mali_ref::differences(&r, &pair).is_empty(), "byte-equal to its reference: no loop cap in it");
    }
    assert!(
        (2 * loops..=4 * loops).contains(&more),
        "{more} words more than without the loop cap, {loops} kept loop(s)"
    );
}

/// The words of both stages that are not padding.
fn words(p: &mali_ref::Pair) -> usize {
    p.vs.code.iter().chain(&p.fs.code).filter(|&&w| w != 0).count()
}

#[test]
fn function_static_loop_never() {
    pinned("function_static_loop_never", 0);
}

#[test]
fn static_loop_uniform() {
    pinned("static_loop_uniform", 0);
}

#[test]
fn function_static_loop_dynamic() {
    pinned("function_static_loop_dynamic", 0);
}

#[test]
fn dynamic_loop_dynamic() {
    pinned("dynamic_loop_dynamic", 1);
}

#[test]
fn function_static_loop_texture() {
    pinned("function_static_loop_texture", 0);
}

#[test]
fn dynamic_loop_never() {
    pinned("dynamic_loop_never", 0);
}

#[test]
fn static_loop_dynamic() {
    pinned("static_loop_dynamic", 0);
}

#[test]
fn dynamic_loop_texture() {
    pinned("dynamic_loop_texture", 1);
}

#[test]
fn function_static_loop_always() {
    pinned("function_static_loop_always", 0);
}

#[test]
fn static_loop_never() {
    pinned("static_loop_never", 0);
}

#[test]
fn dynamic_loop_uniform() {
    pinned("dynamic_loop_uniform", 1);
}

#[test]
fn function_static_loop_uniform() {
    pinned("function_static_loop_uniform", 0);
}

#[test]
fn dynamic_loop_always() {
    pinned("dynamic_loop_always", 1);
}

#[test]
fn static_loop_texture() {
    pinned("static_loop_texture", 0);
}

#[test]
fn static_loop_always() {
    pinned("static_loop_always", 0);
}
