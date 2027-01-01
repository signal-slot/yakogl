// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mesa 26.2.1 references for three matrix cases of the OK3572-C S3b rows
//! (plan #494, tipmeasure-s3b's C-S3B-CF7M), byte-equal on the shader NIR
//! path and all refused by the old walks at the
//! colour-lane site of `nir_fs/vectorise.rs` ("a gl_FragColor lane other
//! than the varying's own lane or a constant"):
//!
//! * `deqp_s3b_cf7m_preinc_mat2_fs_mp`:
//!   `matrix.pre_increment.dynamic_mediump_mat2_fragment`
//! * `deqp_s3b_cf7m_mul_mat4_mat4_dyn_lp`:
//!   `matrix.mul.dynamic_lowp_mat4_mat4_fragment`
//! * `deqp_s3b_cf7m_vec2_mat2_vs_const_mp`:
//!   `matrix.mul.const_mediump_vec2_mat2_vertex`
//!
//! Each pair is the text dEQP-GLES2 (VK-GL-CTS 93bca01,
//! es2fShaderMatrixTests.cpp `ShaderMatrixCase::init`) writes for the
//! case; each reference was drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`).
//!
//! What the references show (why no lowering lands with them): Mesa does
//! not pair the two varying lanes at the leaves. In the fragment cases it
//! does the arithmetic on whole column words first (`FADD_IMM.v2f16` of
//! each column's conversion for `++`; `FMA.v2f16` per column for the mat4
//! product) and joins one half of each *result* with `MKVEC.v2i16` at the
//! end. A `MKVEC` of the two conversions' halves ahead of the arithmetic
//! (the pair graph's `Leaf::Lanes`) draws other words. In the vertex case
//! Mesa keeps all four lanes of `v_color` (`x, y, x, 1.0`, no merge, the
//! constant stored), so its fragment shader is one `v4` load with no
//! `MKVEC`, and its vertex shader is fp16 (`FMA.v2f16`).
//!
//! `pinned`, on the old walks: each stays refused as a gap, the colour-lane
//! gap. When a lowering reaches one there, the pin prints its verdict, and
//! that change removes the `#[ignore]` of its byte-compare below.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_cf7m
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[cfg(not(mali_snir))]
const GAP: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

#[cfg(not(mali_snir))]
const REFS: [&str; 3] =
    ["deqp_s3b_cf7m_preinc_mat2_fs_mp", "deqp_s3b_cf7m_mul_mat4_mat4_dyn_lp", "deqp_s3b_cf7m_vec2_mat2_vs_const_mp"];

#[cfg(not(mali_snir))]
#[test]
fn pinned() {
    let broke: Vec<String> = REFS.iter().filter_map(|n| mali_ref::refusal_change(n, GAP)).collect();
    assert!(broke.is_empty(), "{}", broke.join("\n"));
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused: Mesa vectorises the column arithmetic before the MKVEC (C-S3B-CF7M)")]
fn preinc_mat2_fs_mp() {
    mali_ref::assert_matches("deqp_s3b_cf7m_preinc_mat2_fs_mp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused: Mesa vectorises the column products before the MKVEC (C-S3B-CF7M)")]
fn mul_mat4_mat4_dyn_lp() {
    mali_ref::assert_matches("deqp_s3b_cf7m_mul_mat4_mat4_dyn_lp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused: Mesa keeps v_color's four lanes and an fp16 vertex product (C-S3B-CF7M)")]
fn vec2_mat2_vs_const_mp() {
    mali_ref::assert_matches("deqp_s3b_cf7m_vec2_mat2_vs_const_mp");
}
