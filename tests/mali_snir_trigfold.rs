// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `random.trigonometric.{vertex,fragment}.15`, whose words
//! differed from Mesa's (issue #31793): the vertex shader loaded the wrong
//! constant and the fragment shader lost the run-time `atan` and `asin` of
//! a varying. Both have
//!
//! ```glsl
//! float c = <x> * float(n);
//! float g = float(2) - 0.0 - tan(c);
//! float f = atan(atan(float(g)));
//! float b = asin(sin(f));
//! c = tan(sin(e));
//! gl_FragColor = sin(d * vec4(c, b, false, a));   /* v_color = ... */
//! ```
//!
//! GLSL's `do_tree_grafting` (opt_tree_grafting.cpp:154-186) moves `g`
//! into `f` and `f` into `b`, but not `b` into the constructor: `c = ...`
//! between them writes `c`, which `b`'s right-hand side reads. The
//! translation (from_ir/glsl_ir.rs `grafts`) checked that only through the
//! reads a graft marks, and a local grafted into a built-in's argument
//! (`g` in `atan`, `f` in `asin`) marks none: it moved `b` past the write,
//! so `g` read the later `c`. The vertex shader folded `asin(sin(atan(
//! atan(2 - tan(tan(sin(-0.875)))))))` = 0.9106 (0x3F692010) in place of
//! `asin(sin(atan(atan(2 - tan(0.5625)))))` = 0.754541 (Mesa's
//! 0x3F412935), and the fragment shader folded what reads `o` away.
//!
//! The fixtures are `tests/fixtures/mali_snir_trigfold/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_trigfold/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_trigfold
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

/// Fixture `name` of `tests/fixtures/mali_snir_trigfold/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_trigfold");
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
/// through the back end's entry points it is Mesa's words in every region.
fn taken_and_mesa(name: &str) -> mali_ref::Pair {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
    pair
}

/// The 32-bit immediates of the `IADD_IMM.i32 rN, 0x0, #imm` words of
/// `code` (Valhall: opcode 0x110 at bits 48-59, the immediate at bits 8-39),
/// the form both compilers load a folded float constant with.
fn iadd_immediates(code: &[u64]) -> Vec<u32> {
    code.iter().filter(|&&w| (w >> 48) & 0xfff == 0x110 && w & 0xff == 0xc0).map(|&w| (w >> 8) as u32).collect()
}

/// `dEQP-GLES2.functional.shaders.random.trigonometric.vertex.15`: `b` is
/// a constant, folded from `c` before its second assignment; the vertex
/// shader loads Mesa's constant 0.754541, not the 0.9106 of the later `c`.
#[test]
fn vertex_15_folds_the_chain_of_the_earlier_c() {
    let _one = serial();
    let pair = taken_and_mesa("vertex15");
    /* the value itself, from the source: c = 0.375 * 1.5 */
    let want = (2.0f64 - 0.5625f64.tan()).atan().atan().sin().asin();
    assert!((want - 0.754_541).abs() < 1e-4, "the chain's value {want}");
    let imms = iadd_immediates(&pair.vs.code);
    let near: Vec<f32> =
        imms.iter().map(|&b| f32::from_bits(b)).filter(|v| (f64::from(*v) - want).abs() < 1e-4).collect();
    assert!(!near.is_empty(), "no constant within 1e-4 of {want} among {imms:08x?}");
    assert!(!imms.contains(&0x3F69_2010), "the constant of the later c (0.9106) is loaded: {imms:08x?}");
}

/// `dEQP-GLES2.functional.shaders.random.trigonometric.fragment.15`: `c`
/// reads the varying `o` before its second assignment, so `b` is the
/// run-time `asin(sin(atan(atan(2 - tan(o.t * 1.5)))))` and `o` stays live
/// in both stages.
#[test]
fn fragment_15_keeps_the_run_time_chain_of_the_varying() {
    let _one = serial();
    taken_and_mesa("fragment15");
}
