// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 32-bit `<<` and `>>` by a count that is not a constant on the Mali's
//! shader NIR path (feature `mali-shader-nir`, issue #11251): Mesa reads the
//! count's low byte (`bi_byte(s1, 0)`, bifrost_compile.c:3047-3055), and each
//! program here is Mesa 26.2.1's in words, FAU words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_shift_count/<name>.{vert,frag,
//! expect.json}`, each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> <prefix> --instrument shim` (the prefix outside the fixture
//! directory, the result copied in). `es3int_shifts` is the pair
//! `tools/mali/testdata/v7/es3int/shifts`. `tests/mali_ref` does the
//! compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir \
//!     --test mali_snir_shift_count
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
// The shaders are GLSL ES 3.00, which a report-es2 build refuses (pp.rs
// out_of_scope).
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir, not(feature = "report-es2")))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_shift_count/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_shift_count");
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

/// Fixture `name` is the shader NIR path's, and through the back end's entry
/// points it is byte-equal to Mesa's words in every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// Vectors of ints and uints shifted by vector and scalar counts.
#[test]
fn es3int_shifts() {
    assert_taken_and_mesa("es3int_shifts");
}

/// `a << s` and `a >> s` of uint uniforms: the count's uniform word is moved
/// to a register before its byte is read.
#[test]
fn uint_uniforms() {
    assert_taken_and_mesa("uint_uniforms");
}

/// Counts the program computes.
#[test]
fn computed_count() {
    assert_taken_and_mesa("computed_count");
}

/// A constant shifted by a variable count (`3 << s`).
#[test]
fn const_shifted() {
    assert_taken_and_mesa("const_shifted");
}

/// Shifts by variable counts in a vertex shader.
#[test]
fn vertex_shift() {
    assert_taken_and_mesa("vertex_shift");
}

/// The control: a constant count (`a << 3`).
#[test]
fn const_count() {
    assert_taken_and_mesa("const_count");
}
