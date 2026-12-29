// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `dFdx`, `dFdy` and `fwidth` on the Mali's shader NIR path (feature
//! `mali-shader-nir`), highp and mediump, held to Mesa 26.2.1's words on
//! the G610 (issue #34827: a highp one was refused as `a derivative of
//! other than one 16-bit lane`, one whose uses all ignore its sign by that
//! name): `bi_emit_derivative` (bifrost_compile.c:1506-1550), whose sign
//! fix is left out where every use is an `abs` or a square.
//!
//! The fixtures are `tests/fixtures/mali_snir_derivatives/<name>.{vert,
//! frag,expect.json}`, the `expect.json` drawn with `tools/mali/
//! deqp_ref.sh <vert> <frag> <prefix> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_derivatives
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_derivatives/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_derivatives");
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

/// The shader NIR path takes fixture `name`, and through the back end's
/// entry points it is Mesa's words in every region.
fn assert_mesa_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// One lane along each axis, four along both, and one of an expression, a
/// negation and an `abs`.
#[test]
fn signed_derivatives() {
    assert_mesa_words("dx_highp");
    assert_mesa_words("dy_highp");
    assert_mesa_words("dxdy_highp");
    assert_mesa_words("dxdy_mediump");
    assert_mesa_words("expr_highp");
}

/// Every use ignores the sign: `fwidth`'s `abs`, `length`'s square (beside
/// a `dFdy` whose sign is read).
#[test]
fn derivatives_without_a_sign() {
    assert_mesa_words("fwidth_highp");
    assert_mesa_words("fwidth_mediump");
    assert_mesa_words("length_highp");
    assert_mesa_words("length_mediump");
}

/// One use ignores the sign, another reads it: the fix stays.
#[test]
fn a_sign_one_use_reads() {
    assert_mesa_words("both_highp");
    assert_mesa_words("both_mediump");
}
