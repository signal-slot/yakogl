// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 refract (24) fs 3fae: the specular term beside its chain of
//! look-ups (plan #508 refract-3fae-arith), against the Mesa 26.2.1
//! drm-shim reference `tools/mali/testdata/gm2_refrtex_4`, byte for byte
//! (docs/notes/mali-fs-refract.md, "fs 3fae's specular term"):
//!
//! - `max(0.0, dot(..))` is the dot product's last `FMA.v2f16.clamp_0_inf`;
//! - `pow(h, 50.0)` of the fp16 lane is the fp32 expansion, widened and
//!   narrowed (`F16_TO_F32` .. `FEXP.f32`, `FADD.f32 r0.h0`), the exponent
//!   the fp32 immediate `0x42480000`;
//! - `reflect`'s `-2.0 * d` is `FADD.v2f16 d, d` and a `.neg` on its
//!   readers;
//! - `vec4(0.75) * h + c` is two `FMA.v2f16 u.w1, h.h00, <texel word>`.
//!
//! The chain's own steps (gm2_refrtex_1..3) are `tests/mali_gm2_refract_tex.rs`,
//! and so are the forms beside the chain that the old walks refuse.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_refract_arith
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// 3fae's whole shape: the chain of three look-ups and the specular term
/// added to the last texel.
#[test]
fn gm2_refrtex_4_matches_its_reference() {
    mali_ref::assert_matches("gm2_refrtex_4");
}
