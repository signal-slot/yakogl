// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! a value read through a swizzle of a swizzle that is no plain read of
//! one reader. GLSL has an `ir_swizzle` of an `ir_swizzle`, which
//! glsl_to_nir makes two `mov`s (glsl_to_nir.cpp:2623-2628, `nir_swizzle`
//! each); the IR composes them into one swizzle and the front end records
//! the inner one (ir.rs `Splat::Chain`). The translation refused these
//! with "a swizzle of a swizzle (GLSL's two ir_swizzles; the IR composes
//! them)" (from_ir/statements.rs `chains`); now:
//!
//! - a constructor of constants read through two swizzles
//!   (`vec4(-0.5, -30, 2.75, 1.375).ywzx.xwyz`, `vec4(q, 0, 0.25,
//!   1.0).bgra.sptq` of a `const float q`): GLSL's one vector
//!   `ir_constant`, read whole, the inner swizzle a `mov` of it, the
//!   reader's own swizzle a `mov` of that (`whole_constant` with its
//!   `mid`; glsl_const.rs keeps the inner swizzle of a constructor it
//!   folds);
//! - a read GLSL drops (`j = k.pstq.spqt;` of a `j` nothing reads,
//!   statements.rs `dropped`): made by nobody, so not refused.
//!
//! Each fixture is a dEQP-GLES2 `random.*` program the path refused before
//! at that step; three are now the path's own in both stages and Mesa
//! 26.2.1's in words, FAU words and facts. `vertex62`
//! (`random.all_features.vertex.62`) passes the swizzle and stops at a
//! later step of its own (the integer reassociation GLSL's
//! `reassociate_constant` makes); its reference is kept for the item that
//! takes that step, and the test checks it no longer stops at the swizzle
//! (and compares it with Mesa once the path takes it).
//!
//! The fixtures are `tests/fixtures/mali_snir_swizswiz/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_swizswiz/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_swizswiz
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

/// Fixture `name` of `tests/fixtures/mali_snir_swizswiz/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_swizswiz");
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

/// Through the back end's entry points the program is byte-equal to
/// Mesa's words in every region.
fn assert_mesa(name: &str, r: &mali_ref::Reference) {
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(r, &pair);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// it is Mesa's words.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    assert_mesa(name, &r);
}

/// `dEQP-GLES2.functional.shaders.random.all_features.vertex.88`:
/// `vec4(-0.5, -30, 2.75, 1.375).ywzx.xwyz * ...`, a constructor of
/// literals read through two swizzles: the whole constant, a `mov` of
/// `.ywzx`, the operand's `mov`.
#[test]
fn a_constructor_of_literals_through_two_swizzles() {
    assert_taken_and_mesa("vertex88");
}

/// `dEQP-GLES2.functional.shaders.random.swizzle.vertex.24`: a
/// constructor GLSL folds with constants of the source (glsl_const.rs)
/// read through two swizzles: the fold keeps the inner swizzle as the
/// second `mov` of the whole constant.
#[test]
fn a_folded_constructor_through_two_swizzles() {
    assert_taken_and_mesa("swizzle_vertex24");
}

/// `dEQP-GLES2.functional.shaders.random.trigonometric.vertex.58`:
/// `j = k.pstq.spqt;` of a global `j` nothing reads after: GLSL drops the
/// assignment and its read, so the swizzle of a swizzle is made by nobody.
#[test]
fn a_dropped_read_through_two_swizzles() {
    assert_taken_and_mesa("trig_vertex58");
}

/// `dEQP-GLES2.functional.shaders.random.all_features.vertex.62`:
/// `vec4(q, 0, 0.25, 1.0).bgra.sptq` of a `const float q` no longer stops
/// the path at the swizzle; the program stops at a later step of its own
/// until that step is taken, then it is Mesa's words.
#[test]
fn vertex_62_passes_the_swizzle() {
    let _one = serial();
    let r = load("vertex62");
    let v = path_verdict(&r.vs, &r.fs);
    assert!(!v.contains("swizzle of a swizzle"), "vertex62: still stops at the swizzle: {v}");
    if v == "ok" {
        assert_mesa("vertex62", &r);
    }
}
