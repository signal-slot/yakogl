// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A look-up through a sampler declared highp in a fragment shader that is
//! not highp, against the Mesa 26.2.1 reference
//! `tools/mali/testdata/deqp_texhighp_uniform_value_sampler`
//! (dEQP-GLES2.functional.state_query.shader.uniform_value_sampler, issue
//! #28397; it failed on the OK3572-C with "Failed to compile shader", slice
//! tools/cts/log/2026-12-14-ok3572-gles2-S1a-02d37ba7/, row T6S1R10).
//!
//! The fragment shader declares `uniform highp sampler2D` and no default
//! float precision, and colours with `vec4(texture2D(s, vec2(0.0)).x)`.
//! Mesa keeps a highp sampler's look-up at 32 bits whatever the shader's
//! precision (the texture's result takes the sampler's precision,
//! lower_precision.cpp), so the program was refused as `TexHighp`. The pair
//! is the string literals of `UniformValueSamplerCase`
//! (es2fShaderStateQueryTests.cpp, VK-GL-CTS 93bca01); the reference was
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_texhighp_uniform_value_sampler --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_texhighp
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn texhighp_uniform_value_sampler() {
    mali_ref::assert_matches("deqp_texhighp_uniform_value_sampler");
}
