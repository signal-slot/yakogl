// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `deqp_linkvs_scalar36` (`tools/mali/testdata/`):
//! dEQP-GLES2 `shaders.random.scalar_conversion.combined.36`. The link
//! propagates the constant varying `d = -0.75` into the fragment shader,
//! whose colour is `vec4(-0.75, e, -0.75, d) * vec4(c, b, 0, a)`: one vec4
//! `fmul` to Mesa's linker, which `nir_opt_varyings` does not move
//! (nir_opt_varyings.c:3845-3848). Its lanes x, y and z fold to constants
//! here and leave lane w's `-0.75 * a` the only node of the operation, which
//! the backward code motion (motion.rs) once moved into the vertex shader;
//! there `-0.75 * (v * 2.0)` met the constant-product fold's refusal in a
//! shader with mediump values (nir.rs `Nir::medium_build`, ArithConstant).
//! Mesa keeps the product in the fragment shader (`FMA.f32 r0, u2.w0, r0,
//! 0x0.neg`) and the vertex shader's `a = v * 2.0` is `FADD.f32 r0, r0, r0`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_linkvs_scalar36
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn scalar_conversion_combined_36() {
    mali_ref::assert_matches("deqp_linkvs_scalar36");
}
