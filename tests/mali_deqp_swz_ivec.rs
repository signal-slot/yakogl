// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_swz_ivec_*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`) against the
//! Mali online compiler: the fragment shader of dEQP's shader-library
//! `_vertex` cases with an `ivecN` output,
//!
//! ```glsl
//! bool isOk (vec2 a, ivec2 b) { return (ivec2(floor(a + 0.5)) == b); }
//! ...
//! bool RES = isOk(v_out0, ref_out0);
//! gl_FragColor = vec4(RES, RES, RES, 1.0);
//! ```
//!
//! which was refused as `MaliError::ColourForm` (cause U1 of plan #494's
//! forecast-s3de, item `fix-swz-floor`: `dEQP-GLES2.functional.shaders.
//! swizzles.vector_swizzles.mediump_ivec{2,3,4}_*_vertex`). The colour is a
//! colour of booleans (`nir_fs::bool_colour`) whose route did not take the
//! fp16 `floor` of a computed lane nor its `f2i32`; the code is
//! `src/shaderc/online/mali/nir_fs/swz_ivec.rs`. Mesa's fragment program
//! (`ivec2_xy`): `V2F32_TO_V2F16 r0, r0^, r1^`, `FADD_IMM.v2f16 r0, r0^,
//! #0x38003800`, `FROUND.v2f16.rtn r0, r0^`, `F16_TO_S32.rtz` of each half,
//! `ICMP_OR.u32.eq.m1`, `ICMP_AND.u32.eq.m1`, then the colour's `MUX.v2i16`.
//! An odd last lane is a pair of its own (`ivec3_xyz`: `FADD.f32 r1.h0`,
//! `FADD.v2f16 r1, r1^.h00, 0x38000000.h11`, `FROUND.v2f16.rtn r1, r1^.h00`).
//!
//! Each pair is the dEQP-GLES2 program verbatim, its `.license` names the
//! case: one per width, the other swizzles of a width differ in the vertex
//! shader's swizzle alone.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_swz_ivec
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &["ivec2_xy", "ivec3_xyz", "ivec4_rgba"];

/// None compiles with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// `swizzles.vector_swizzles.mediump_ivec2_xy_vertex`: one pair.
#[test]
fn ivec2_xy() {
    mali_ref::assert_matches("deqp_swz_ivec_ivec2_xy");
}

/// `swizzles.vector_swizzles.mediump_ivec3_xyz_vertex`: a pair and a lone
/// third lane.
#[test]
fn ivec3_xyz() {
    mali_ref::assert_matches("deqp_swz_ivec_ivec3_xyz");
}

/// `swizzles.vector_swizzles.mediump_ivec4_rgba_vertex`: two pairs.
#[test]
fn ivec4_rgba() {
    mali_ref::assert_matches("deqp_swz_ivec_ivec4_rgba");
}

/// The contract of every `deqp_swz_ivec_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_swz_ivec_", MATCHED, DIFFERS);
}
