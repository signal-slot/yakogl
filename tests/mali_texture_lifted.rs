// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The four dEQP-GLES2 `functional.texture.mipmap.2d.bias.*` cases
//! (`linear_linear`, `linear_nearest`, `nearest_linear`, `nearest_nearest`)
//! that fail on the OK3572-C at 02d37ba7 with "Failed to compile shader
//! program" (`tools/cts/log/*-ok3572-gles2-*-02d37ba7/cases.tsv`): the
//! compiler of that commit refused their program, and the OLD (default)
//! path now compiles it to Mesa 26.2.1's words, vertex and fragment stage
//! (plan #494 item pin-texture-a, finding of rt-a-texture). The four cases
//! differ in sampler filters only; they run one program,
//! `texture2D(u_sampler, v_texCoord, u_bias) * u_colorScale + u_colorBias`.
//! The reference is `tools/mali/deqp_ref.sh --instrument shim` on the
//! program text of `tools/mali/testdata/deqp_shapes/texlook_mip_bias_ll`.
//!
//! Left out: none.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_texture_lifted
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const PREFIX: &str = "deqp_texlift_";

/// Every pinned case and the reference that holds its program.
const CASES: &[(&str, &str)] = &[
    ("dEQP-GLES2.functional.texture.mipmap.2d.bias.linear_linear", "deqp_texlift_mip_bias"),
    ("dEQP-GLES2.functional.texture.mipmap.2d.bias.linear_nearest", "deqp_texlift_mip_bias"),
    ("dEQP-GLES2.functional.texture.mipmap.2d.bias.nearest_linear", "deqp_texlift_mip_bias"),
    ("dEQP-GLES2.functional.texture.mipmap.2d.bias.nearest_nearest", "deqp_texlift_mip_bias"),
];

#[test]
fn pinned_cases_are_mesa_s_words() {
    for &(_, r) in CASES {
        mali_ref::assert_matches(r);
    }
}

/// Every `deqp_texlift_*` reference on disk is a row of [`CASES`] and stays
/// byte-equal.
#[test]
fn contract() {
    let mut own: Vec<&str> = CASES.iter().map(|&(_, r)| r).collect();
    own.dedup();
    mali_ref::assert_contract(PREFIX, &own, &[]);
}
