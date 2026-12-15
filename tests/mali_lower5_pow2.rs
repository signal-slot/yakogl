// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pow(x, 2.0)` in a vertex shader on the Mali (plan #367 lower-train-5):
//! glmark2 jellyfish vs 08a2's light falloff, `pow(max(1.0 - d / r, 0.0),
//! 2.0)`, against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_pow2_1` .. `_4`, drawn without
//! `--uniform-values` (docs/notes/mali-lower5-pow2.md).
//!
//! The front end's `pow(a, b)` is `fexp2(fmul(flog2(a), b))`; with `b` the
//! constant 2.0 Mesa's rule makes it `fmul(a, a)`
//! (nir_opt_algebraic.py:1876): one `FMA.f32 r, a, a, 0x0.neg` and no
//! `FPOW_SC_DET` kernel. The exponents 3.0 and 4.0, which the rules beside
//! it rewrite, and the square in a shader with a mediump operation (Mesa's
//! fp16 product) have no lowering and keep their refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_lower5_pow2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const ALGEBRAIC: &str = "a shape Mesa's algebraic rules rewrite without a reference";
const FS: &str = "precision mediump float; varying vec3 vd; void main() { gl_FragColor = vec4(vd, 1.0); }";

/// jellyfish's falloff: `FMA.f32.clamp_0_inf r0, r0^.neg, r1^, 0x3F800000`
/// (the `max(1.0 - d / r, 0.0)`), then `FMA.f32 r0, r0^, r0^, 0x0.neg`.
#[test]
fn gm2_pow2_1_the_falloff_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_pow2_1");
}

/// The square of an attribute's lane: `FMA.f32 r0, r0^, r0^, 0x0.neg` right
/// after its load.
#[test]
fn gm2_pow2_2_an_attribute_squared_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_pow2_2");
}

/// `pow(v, vec3(2.0))`: the three lanes' products `v * gain` first, then
/// the three squares, lane by lane.
#[test]
fn gm2_pow2_3_a_vector_squared_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_pow2_3");
}

/// A mediump attribute squared into a highp product: Mesa's square is the
/// same fp32 `FMA.f32` (the attribute is loaded at 32 bits and the product
/// with the highp uniform is highp).
#[test]
fn gm2_pow2_4_a_mediump_attribute_squared_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_pow2_4");
}

fn vs(head: &str, e: &str) -> String {
    format!(
        "{head} attribute vec3 pos; attribute float wgt; uniform mat4 mvp; uniform vec3 col; varying vec3 vd; \
         void main() {{ vd = col * ({e}); gl_Position = mvp * vec4(pos, 1.0); }}"
    )
}

/// `pow(wgt, 2.0)` compiles to the words of `wgt * wgt`.
#[test]
fn a_square_by_pow_is_the_product() {
    let pow = mali_ref::compile_pair(&vs("", "pow(wgt, 2.0)"), FS).unwrap_or_else(|e| panic!("refused: {e}"));
    let mul = mali_ref::compile_pair(&vs("", "wgt * wgt"), FS).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(pow.digest(), mul.digest());
}

/// The exponents the rules beside it rewrite (3.0 and 4.0) are not drawn by
/// a reference: refused by name, as before. So is the square in a shader
/// with a mediump operation (here the default float precision: Mesa's
/// square is `FMA.v2f16 r0, r0^.h00, r0^.h00, 0x0.neg`, drawn with the
/// drm-shim and not committed). Another exponent keeps the `fpow` kernel.
#[test]
fn the_other_exponents_and_the_mediump_square_stay_refused() {
    for e in ["pow(wgt, 3.0)", "pow(wgt, 4.0)"] {
        mali_ref::assert_gap_or_compiles(&vs("", e), FS, ALGEBRAIC);
    }
    mali_ref::assert_gap_or_compiles(&vs("precision mediump float;", "pow(wgt, 2.0)"), FS, ALGEBRAIC);
    let kernel = mali_ref::compile_pair(&vs("", "pow(wgt, 2.5)"), FS).unwrap_or_else(|e| panic!("refused: {e}"));
    let mul = mali_ref::compile_pair(&vs("", "wgt * wgt"), FS).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_ne!(kernel.digest(), mul.digest());
}
