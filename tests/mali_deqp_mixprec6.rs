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
//! `if`-conditions). Every other reference is refused at the tip (MIX), so
//! its test is `#[ignore]`d
//! and [`refusals_pinned`] (running) holds its refusal and checks that every
//! `deqp_mixprec6_*` reference on disk is listed. The lowering that lifts one
//! removes its `ignore` and moves it from [`REFUSED`] to [`MATCHED`] in the
//! same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_mixprec6
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const MIX: &str =
    "Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet";

/// The references byte-equal now: `mat3_mat3` (G8, the constant fold: the
/// dot and multiply-add of a `const highp` matrix product at fp32, one
/// rounding to fp16, `highp_tree32`); `mat4_vec4` (a constant matrix times
/// a highp vector, `const_col_chain`), `mix_float` (`mix`'s one `ffma` at
/// fp32, `mix_ffma`) and `reflect_float` (a float `reflect` in Mesa's
/// rebalanced order, `float_reflect`), lowered by `lower-mixprec6` in
/// `nir_fs.rs`. `rnd_cond84` since its constant float `if`-conditions
/// fold before the walks (issue #11309, cfdead.rs through `nir::fold_f32`).
const MATCHED: &[&str] = &["mat3_mat3", "mat4_vec4", "mix_float", "reflect_float", "rnd_cond84"];

/// Every refused reference with its whole refusal text.
const REFUSED: &[(&str, &str)] = &[("mix_vec2", MIX), ("rnd_tex116", MIX), ("rnd_tex137", MIX)];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_mixprec6_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_mixprec6_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_mixprec6_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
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
#[ignore = "refused: a fragment shader that mixes highp and mediump or lowp float values; pinned by refusals_pinned"]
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
#[ignore = "refused: a fragment shader that mixes highp and mediump or lowp float values; pinned by refusals_pinned"]
fn rnd_tex116() {
    mali_ref::assert_matches("deqp_mixprec6_rnd_tex116");
}

#[test]
#[ignore = "refused: a fragment shader that mixes highp and mediump or lowp float values; pinned by refusals_pinned"]
fn rnd_tex137() {
    mali_ref::assert_matches("deqp_mixprec6_rnd_tex137");
}
