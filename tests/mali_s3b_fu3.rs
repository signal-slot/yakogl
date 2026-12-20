// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mesa 26.2.1 references for the OK3572-C S3b matrix cases of
//! tipmeasure-s3b's contract C-S3B-FU3 (plan #494, item fix-s3b-fu3): a
//! mediump or lowp matrix uniform in a mediump fragment shader, whose lanes
//! the old path's lane tree finds in halves of two FAU words. It refuses
//! them in `nir_fs/vectorise.rs` ("a matrix's or a vector's lanes across
//! two words have no reference", `MaliError::FsUniform`).
//!
//! * `deqp_s3b_fu3_mul_uni_mat4_float_mp`:
//!   `matrix.mul.uniform_mediump_mat4_float_fragment`
//! * `deqp_s3b_fu3_mul_mat2_mat2_dyn_lp`:
//!   `matrix.mul.dynamic_lowp_mat2_mat2_fragment`
//! * `deqp_s3b_fu3_compmult_mat4_mat4_dyn_mp`:
//!   `matrix.matrixcompmult.dynamic_mediump_mat4_mat4_fragment`
//! * `deqp_s3b_fu3_div_uni_mat4_float_lp`:
//!   `matrix.div.uniform_lowp_mat4_float_fragment`
//!
//! Each pair is the text dEQP-GLES2 (VK-GL-CTS 93bca01,
//! es2fShaderMatrixTests.cpp `ShaderMatrixCase::init`) writes for the
//! case. Each reference was drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`).
//! Mesa lowers the uniform to fp16 (`LowerPrecisionFloat16Uniforms`) and
//! joins two rows' halves with `MKVEC.v2i16 r, uA.wN.h0, ...`.
//!
//! Where the shape is lowered: the owner's rule of 2026-12-20 (issue
//! #11251) adds no new shape to the old walks (`nir_fs/`). The shader NIR
//! path (feature `mali-shader-nir`, `snir/`) takes three of these programs
//! and gives Mesa's words. That is pinned here in the feature's row. The
//! fourth, `matrixCompMult`, the path translates
//! (tests/mali_snir_matcompmult.rs), but its vertex shader writes a `mat4`
//! varying, which the path's `nir_lower_io_vars_to_temporaries` refuses
//! ("an output of a matrix type", `snir/io_vs.rs`). The program then falls
//! back to the old path and gets its refusal. Without the feature, all
//! four keep the old path's refusal, pinned as a gap.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_fu3
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_s3b_fu3
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The old path's refusal of all four (`MaliError::FsUniform`).
const GAP: &str = "a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int";

/// The references the shader NIR path compiles to Mesa's words.
const SNIR: [&str; 3] =
    ["deqp_s3b_fu3_mul_uni_mat4_float_mp", "deqp_s3b_fu3_mul_mat2_mat2_dyn_lp", "deqp_s3b_fu3_div_uni_mat4_float_lp"];

/// The reference whose `mat4` varying the shader NIR path's vertex
/// stage does not lower yet.
const COMPMULT: &str = "deqp_s3b_fu3_compmult_mat4_mat4_dyn_mp";

/// Without the feature: each reference stays refused as the old path's
/// gap (a lowering that reaches one prints its verdict).
#[cfg(not(feature = "mali-shader-nir"))]
#[test]
fn old_path_pinned() {
    let broke: Vec<String> =
        SNIR.iter().chain([COMPMULT].iter()).filter_map(|n| mali_ref::refusal_change(n, GAP)).collect();
    assert!(broke.is_empty(), "{}", broke.join("\n"));
}

#[cfg(feature = "mali-shader-nir")]
#[test]
fn mul_uni_mat4_float_mp() {
    mali_ref::assert_matches(SNIR[0]);
}

#[cfg(feature = "mali-shader-nir")]
#[test]
fn mul_mat2_mat2_dyn_lp() {
    mali_ref::assert_matches(SNIR[1]);
}

#[cfg(feature = "mali-shader-nir")]
#[test]
fn div_uni_mat4_float_lp() {
    mali_ref::assert_matches(SNIR[2]);
}

/// With the feature: the program falls back to the old path's gap until
/// the shader NIR path lowers a `mat4` output.
#[cfg(feature = "mali-shader-nir")]
#[test]
fn compmult_mat4_mat4_dyn_mp_pinned() {
    if let Some(m) = mali_ref::refusal_change(COMPMULT, GAP) {
        panic!("{m}");
    }
}

#[cfg(feature = "mali-shader-nir")]
#[test]
#[ignore = "refused: the shader NIR path's vertex stage does not lower a mat4 output yet (snir/io_vs.rs)"]
fn compmult_mat4_mat4_dyn_mp() {
    mali_ref::assert_matches(COMPMULT);
}
