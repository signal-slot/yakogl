// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the VERTEX stage of dEQP's `swizzles.vector_swizzles.
//! mediump_ivec{2,3,4}_*_vertex` cases against Mesa 26.2.1 (panfrost on
//! drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`,
//! `.nir.sha` by `tools/mali/nir_refs.sh`). `tests/mali_deqp_swz_ivec.rs`
//! pins the fragment stage; its three references also carry the vertex
//! stage of `ivec2_xy`, `ivec3_xyz` and `ivec4_rgba`, checked here too.
//!
//! The 108 cases are 36 distinct vertex programs: the `xyzw`, `rgba` and
//! `stpq` spellings of one swizzle build the same program, and the program
//! depends on the input width and the swizzle's indices alone. One
//! reference per program, named `deqp_swz_ivec_vs_ivec<width>_<xyzw swizzle>`.
//! Every vertex shader is `ivecN in0 = ivecN(a_in0); out0 = in0.<sw>;
//! v_out0 = vecM(out0);` (the attribute is a float vector that converts to
//! int), each fragment shader the `isOk` colour of the sibling test.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_swz_ivec_vs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references of this test that are byte-equal, vertex and fragment.
const MATCHED: &[&str] = &[
    "ivec2_x",
    "ivec2_xx",
    "ivec2_xyxx",
    "ivec2_yx",
    "ivec2_yxy",
    "ivec2_yyyy",
    "ivec3_x",
    "ivec3_xxx",
    "ivec3_xyyx",
    "ivec3_xz",
    "ivec3_xzx",
    "ivec3_yxy",
    "ivec3_z",
    "ivec3_zyx",
    "ivec3_zz",
    "ivec3_zzy",
    "ivec3_zzz",
    "ivec3_zzzz",
    "ivec4_w",
    "ivec4_www",
    "ivec4_wwww",
    "ivec4_wwwy",
    "ivec4_wx",
    "ivec4_wz",
    "ivec4_wzy",
    "ivec4_wzyx",
    "ivec4_wzzw",
    "ivec4_x",
    "ivec4_xxxx",
    "ivec4_xyxx",
    "ivec4_yyw",
    "ivec4_yyyy",
    "ivec4_zzwz",
];

/// None compiles with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// The vertex stage of the three programs `mali_deqp_swz_ivec` pins.
const SIBLINGS: &[&str] = &["deqp_swz_ivec_ivec2_xy", "deqp_swz_ivec_ivec3_xyz", "deqp_swz_ivec_ivec4_rgba"];

/// Every program of `MATCHED` is byte-equal to Mesa's.
#[test]
fn vertex_programs() {
    for n in MATCHED {
        mali_ref::assert_matches(&format!("deqp_swz_ivec_vs_{n}"));
    }
}

/// The three references of `mali_deqp_swz_ivec`, read here for their vertex
/// stage: the whole pair is byte-equal.
#[test]
fn siblings() {
    for n in SIBLINGS {
        mali_ref::assert_matches(n);
    }
}

/// The contract of every `deqp_swz_ivec_vs_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_swz_ivec_vs_", MATCHED, DIFFERS);
}
