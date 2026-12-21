//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `tools/mali/testdata/deqp_sweep226_negapi_uni` (plan #435,
//! item sweep226-refs): the shader pair of panthor-gltest sweep cases 226
//! and 227 (`gl_test.c`'s negative uniform API cases). The fragment shader
//! adds a mediump `vec4`, an `ivec4` and a `uvec4` uniform converted to
//! float and a texel. lower_precision lowers no operation that reads an
//! integer's float, so Mesa widens the `vec4`'s halves (`F16_TO_F32`, before
//! the `S32_TO_F32` of the `ivec4`), converts the `uvec4` (`U32_TO_F32`),
//! reads the texture at fp32 (`TEX_SINGLE .. .32.2d`), adds at fp32 and
//! narrows each lane at the colour's store (`FADD.f32 rN.h0`).
//!
//! The reference was drawn with `--zero-uniforms` (gl_ref.py's
//! `--uniform-values` cannot set a `uvec4`): every uniform word of its FAU
//! is 0, so the compare is [`mali_ref::assert_matches`]'s with the reference
//! loaded without uniform values (the code, registers, preload and the FAU
//! words that are not uniforms are compared as they are).
//!
//! The pair is GLSL ES 3.00, which a `report-es2` build refuses at
//! `#version`: the test is left out of that build.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_sweep226
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]
mod mali_ref;

/// [`mali_ref::assert_matches`] of a `deqp_` reference drawn with
/// `--zero-uniforms`: every uniform word compared against 0.
fn assert_matches_zero(name: &str) {
    let r = mali_ref::Reference { uniform_values: false, ..mali_ref::Reference::load(name) };
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// Sweep cases 226 and 227: one pair, byte-equal to Mesa's words.
#[test]
fn negapi_uni() {
    assert_matches_zero("deqp_sweep226_negapi_uni");
}
