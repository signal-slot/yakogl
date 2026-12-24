// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `random.all_features.fragment.38`, whose `main` writes
//!
//! ```text
//! gl_FragColor = vec4(u, n, f, -8.0).gabr.qpst + vec4(t, s, -2.5, l) * r * (q)
//!     + (vec4(float(-7), -3.5, -3, exp2(2.375)));
//! ```
//!
//! of `const vec4 r, q`: `(x + (k * r) * q) + c`, a mediump sum whose
//! operand `c` is a literal (a constructor of constants, one `ir_constant`)
//! and whose other operand is a sum of the same kind with a constant
//! expression that is no literal in it, the product `(k * r) * q` of three
//! constants. GLSL's `reassociate_constant` (opt_algebraic.cpp:175-226,
//! :266-283) takes that product for a constant by its
//! `constant_expression_value` and swaps `c` with `x`:
//! `(c + (k * r) * q) + x`, which nir_opt_constant_folding makes one constant. The
//! translation refused it ("a constant expression that is no literal in a
//! sum or product with a constant"): `glsl::passes_nir` moves literals
//! only. glsl_const.rs `reassociated` now makes the product the literal of
//! its value, a tree of literals, `const` variables' reads, `fadd`, `fmul`
//! and `fneg` that NIR folds in fp32 as the evaluation does, so the walk of
//! `glsl::passes_nir` meets it and makes GLSL's swap. A constant that is
//! itself a literal beside it moves at any precision: the made literal is
//! the fp32 value NIR folds before any narrowing.
//!
//! The program is the path's own (`product::compile_program` refuses
//! nothing of it) and Mesa 26.2.1's in words, FAU words and facts. The
//! smaller `sum_of_products` is the same shape alone.
//!
//! The fixtures are `tests/fixtures/mali_snir_cfrand38/<name>.{vert,frag,
//! expect.json}`: `fragment38` copied from
//! tools/mali/testdata/deqp_cfrand_r2_all_features_fragment_38.* (the pair
//! verbatim from dEQP's `.qpa`, the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_cfrand38/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_cfrand38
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

/// Fixture `name` of `tests/fixtures/mali_snir_cfrand38/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_cfrand38");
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

/// `dEQP-GLES2.functional.shaders.random.all_features.fragment.38`.
#[test]
fn all_features_fragment_38() {
    assert_taken_and_mesa("fragment38");
}

/// The shape alone: `a.wzyx + vec4(..) * r * q + vec4(..)` of mediump
/// `const vec4 r, q` in a fragment shader.
#[test]
fn a_literal_beside_a_constant_product_in_a_sum() {
    assert_taken_and_mesa("sum_of_products");
}
