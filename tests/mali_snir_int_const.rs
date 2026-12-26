// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the two dEQP-GLES2 programs snir-constmatrix left refused at GLSL's
//! `reassociate_constant` of integer constant expressions, each now the
//! path's own and Mesa 26.2.1's in words, FAU words and facts:
//!
//! - an integer sum or product whose every leaf is a constant once GLSL
//!   has grafted its locals (`bool(int(false) + k + j.x)` of a local `int
//!   k = l.s;` and `const ivec3 l, j`): glsl_const.rs `reassociation` no
//!   longer refuses a literal beside a constant tree of the same operation
//!   there, because two's complement sums and products give one value in
//!   any order and NIR folds the whole tree to it;
//! - a literal beside a grafted local's integer sum with a literal in it
//!   (`float(int(t) + s)` of `int s = int(-2.0) + u;`): from_ir/reassoc.rs
//!   `across_grafts` walks integer trees as float ones and makes GLSL's
//!   swap, `u + (-2 + 1)` (opt_algebraic.cpp:175-216); `integer_trees`
//!   leaves that shape to it instead of refusing it.
//!
//! The fixtures are `tests/fixtures/mali_snir_int_const/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! <prefix> --instrument shim` (the prefix outside the fixture directory,
//! the result copied in). `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_int_const
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_int_const/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_int_const");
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

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// through the back end's entry points it is byte-equal to Mesa's words in
/// every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `random.all_features.vertex.61`: `int(false) + k + j.x`, every leaf a
/// constant after the grafts.
#[test]
fn integer_literal_beside_a_constant_tree() {
    assert_taken_and_mesa("all_features_vertex_61");
}

/// `random.scalar_conversion.combined.64`: `int(t) + s` of a grafted `int s
/// = int(-2.0) + u`, GLSL's `u + (-2 + 1)`.
#[test]
fn integer_constant_across_a_grafted_local() {
    assert_taken_and_mesa("scalar_conversion_combined_64");
}
