// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `functional.fragment_ops` programs. The group's only programs
//! in the harvest are the 100 random shader pairs of
//! `fragment_ops.interaction.basic_shader.*` (blend, depth, stencil and
//! scissor cases use dEQP's fixed reference and quad programs, which the
//! harvest does not hold). Those that compile to Mesa's words are pinned
//! here.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_fragops/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_fragops/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_fragops
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_fragops/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_fragops");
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

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn basic_shader_82() {
    gives_mesas_words("basic_shader_82");
}

#[test]
fn basic_shader_91() {
    gives_mesas_words("basic_shader_91");
}

#[test]
fn basic_shader_41() {
    gives_mesas_words("basic_shader_41");
}

#[test]
fn basic_shader_57() {
    gives_mesas_words("basic_shader_57");
}

#[test]
fn basic_shader_9() {
    gives_mesas_words("basic_shader_9");
}

#[test]
fn basic_shader_65() {
    gives_mesas_words("basic_shader_65");
}

#[test]
fn basic_shader_33() {
    gives_mesas_words("basic_shader_33");
}

#[test]
fn basic_shader_49() {
    gives_mesas_words("basic_shader_49");
}

#[test]
fn basic_shader_73() {
    gives_mesas_words("basic_shader_73");
}

#[test]
fn basic_shader_1() {
    gives_mesas_words("basic_shader_1");
}

#[test]
fn basic_shader_17() {
    gives_mesas_words("basic_shader_17");
}

#[test]
fn basic_shader_25() {
    gives_mesas_words("basic_shader_25");
}
