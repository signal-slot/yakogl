// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_swz_ivec*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`) against the
//! Mali online compiler: dEQP's `isOk` of the
//! `swizzles.vector_swizzles.mediump_ivec{2,3,4}_*_vertex` cases,
//! `ivecN(floor(a + 0.5)) == b` of a varying and an int-vector uniform,
//! written as `vec4(RES, RES, RES, 1.0)` (plan #494 item fix-swz-floor,
//! cause U1).
//!
//! The `floor` of the computed sum was refused as `MaliError::Arithmetic`
//! (`nir_fs/instr_float.rs`), then the colour as `MaliError::ColourForm`
//! (the fp16 `ffloor` kept the shader off `bool_colour`'s route). Mesa's
//! program: `V2F32_TO_V2F16`, `FADD_IMM.v2f16 .., #0x38003800`,
//! `FROUND.v2f16.rtn`, `F16_TO_S32.rtz` a lane, the `ICMP_OR/AND.u32.eq`
//! chain against the uniform's words, `LSHIFT_AND.i32`, then the colour's
//! `MUX.v2i16`.
//!
//! | reference | case |
//! |---|---|
//! | `ivec2_xy` | `mediump_ivec2_xy_vertex` |
//! | `ivec3_xyz` | `mediump_ivec3_xyz_vertex` (the odd lane alone: `FADD.f32 .h0`, `FADD.v2f16 .h00`) |
//! | `ivec4_rgba` | `mediump_ivec4_rgba_vertex` |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_swz_ivec
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &["deqp_swz_ivec2_xy", "deqp_swz_ivec3_xyz", "deqp_swz_ivec4_rgba"];

#[test]
fn ivec2_xy() {
    mali_ref::assert_matches("deqp_swz_ivec2_xy");
}

#[test]
fn ivec3_xyz() {
    mali_ref::assert_matches("deqp_swz_ivec3_xyz");
}

#[test]
fn ivec4_rgba() {
    mali_ref::assert_matches("deqp_swz_ivec4_rgba");
}

/// The contract of every `deqp_swz_ivec*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_swz_ivec", MATCHED, &[]);
}
