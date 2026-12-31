// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_mixprec6_*` reference
//! (Mesa 26.2.1 drm-shim, plan #402 item `ref-mixprec6`,
//! `docs/notes/mali-deqp-mixprec6.md`) against the Mali online compiler.
//! The references are shapes of the refusal "a fragment shader that mixes
//! highp and mediump or lowp float values" (MIX) that no existing
//! `deqp_mixprec*`, `deqp_mixres*`, `deqp_mixcol*`, `deqp_varyload*` or other
//! `deqp_*` fragment shader draws. The cases are those first-refused by MIX in
//! a HOST-ONLY run of `tools/mali/deqp-host-measure.sh` at 6bcdc3544 over the
//! slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (VK-GL-CTS
//! 93bca01): 44 cases, 24 of them with a fragment shader byte-equal to an
//! existing reference's, 11 a width or loop-form sibling of one. Each
//! source is the verbatim program of that run, drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (GPU g610, `--uniform-values`).
//!
//! ```text
//! reference      dEQP-GLES2.functional.shaders.*                    the shape
//! mat3_mat3      matrix.mul.const_highp_mat3_mat3_fragment          two const highp mat3 multiplied, column sum into gl_FragColor.xyz
//!                (also const_highp_mat4_mat4)
//! mat4_vec4      matrix.mul.const_highp_mat4_vec4_fragment          const highp mat4 * highp vec4 varying, res.z+res.w into gl_FragColor
//! mix_float      operator.common_functions.mix.highp_float_fragment mix(float, float, float) of three highp varying lanes, into color.x
//! mix_vec2       operator.common_functions.mix.highp_vec2_fragment  mix(vec2, vec2, vec2): a per-lane weight, into color.yz
//! reflect_float  operator.geometric.reflect.highp_float_fragment    reflect(float, float): the dot is a product, into color.x
//! rnd_cond84     random.conditionals.fragment.84                    no highp text; int/bool constants and uniforms under if/else
//! rnd_tex116     random.texture.fragment.116                        no highp text; texture2DProj of a constant-folded coordinate
//! rnd_tex137     random.texture.fragment.137                        no highp text; mediump uniform vec4 times varyings, int uniform lane
//! ```
//!
//! `mat3_mat3`, `mat4_vec4`, `mix_float` and `reflect_float` are byte-equal
//! (`lower-mixprec6`), and `rnd_cond84` (issue #11309's constant float
//! `if`-conditions). Every other reference is byte-equal on the shader NIR path
//! only ([`SNIR_LOWERED`]), its test `#[ignore]`d on the old walks. `contract`
//! checks every `deqp_mixprec6_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal and
//! every other one compiles or is refused as a gap, never a back-end defect or
//! a panic. The lowering that lifts one removes its `ignore` and adds it to
//! [`MATCHED`] in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_mixprec6::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references byte-equal now: `mat3_mat3` (G8, the constant fold: the
/// dot and multiply-add of a `const highp` matrix product at fp32, one
/// rounding to fp16, `highp_tree32`); `mat4_vec4` (a constant matrix times
/// a highp vector, `const_col_chain`), `mix_float` (`mix`'s one `ffma` at
/// fp32, `mix_ffma`) and `reflect_float` (a float `reflect` in Mesa's
/// rebalanced order, `float_reflect`), lowered by `lower-mixprec6` in
/// `nir_fs.rs`. `rnd_cond84` since its constant float `if`-conditions
/// fold before the walks (issue #11309, cfdead.rs through `nir::fold_f32`).
const MATCHED: &[&str] = &["mat3_mat3", "mat4_vec4", "mix_float", "reflect_float", "rnd_cond84"];

/// Byte-equal on the shader NIR path only; the old walks refuse them.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["mix_vec2", "rnd_tex116", "rnd_tex137"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The contract of every `deqp_mixprec6_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_mixprec6_", &[MATCHED, SNIR_LOWERED].concat(), &[]);
}

#[test]
fn mat3_mat3() {
    mali_ref::assert_matches("deqp_mixprec6_mat3_mat3");
}

#[test]
fn mat4_vec4() {
    mali_ref::assert_matches("deqp_mixprec6_mat4_vec4");
}

#[test]
fn mix_float() {
    mali_ref::assert_matches("deqp_mixprec6_mix_float");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn mix_vec2() {
    mali_ref::assert_matches("deqp_mixprec6_mix_vec2");
}

#[test]
fn reflect_float() {
    mali_ref::assert_matches("deqp_mixprec6_reflect_float");
}

#[test]
fn rnd_cond84() {
    mali_ref::assert_matches("deqp_mixprec6_rnd_cond84");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_tex116() {
    mali_ref::assert_matches("deqp_mixprec6_rnd_tex116");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_tex137() {
    mali_ref::assert_matches("deqp_mixprec6_rnd_tex137");
}
