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
//! The reference was drawn with gl_ref.py's `--uniform-values`, so the FAU
//! words are compared by value too: the `uvec4`'s and the `ivec4`'s are
//! integers, the `vec4`'s halves.
//!
//! The pair is GLSL ES 3.00, which a `report-es2` build refuses at
//! `#version`: the test is left out of that build.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_sweep226
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]
mod mali_ref;

/// Sweep cases 226 and 227: one pair, byte-equal to Mesa's words.
#[test]
fn negapi_uni() {
    mali_ref::assert_matches("deqp_sweep226_negapi_uni");
}
