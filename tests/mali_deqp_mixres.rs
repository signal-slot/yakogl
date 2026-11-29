// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_mixres_*` (plan #387, item
//! mixres-refs, `docs/notes/mali-mixres-lowering.md`): the dEQP-GLES2 cases
//! whose first refusal at `7b982f20` is `MixedPrecision` ("a fragment shader
//! that mixes highp and mediump or lowp float values") and whose shader pair
//! no earlier reference holds byte for byte. With the `deqp_mixprec2_*`,
//! `deqp_mixcol_*`, `deqp_mixprec3_*`, `deqp_mixprec4_*`, `deqp_t3gap_*`,
//! `deqp_arith_*`, `deqp_loops2_*` and `deqp_irindex_*` references the note
//! lists, every one of the 84 cases then has Mesa's words for its own pair.
//! `tests/mali_ref` does the compare. Every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`) from the verbatim shaders of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh` run; each `.license` names its case, and
//! `tools/mali/nir_refs.sh` wrote the `.nir.sha`.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds its state ([`REFUSED`]). All of them refuse with [`TEXT_MIX`] at
//! `7b982f20`. Work that is finished but not landed at that tip changes this
//! family (train 3c's steps M2-1 to M2-3, plan #402's `lower-mixprec3`), so
//! the pin holds in either merge order, as `tests/mali_deqp_nonfin.rs` does:
//! beside [`TEXT_MIX`] it accepts the next refusal the note's probes measured
//! for that reference (the second field), and a reference of [`MAY_COMPILE`]
//! may compile (the probes show its pair compiles once its step lands). It
//! fails on any other text, and when a reference outside [`MAY_COMPILE`]
//! compiles. The lowering step that lifts one moves it to [`LOWERED`]
//! (byte-equal) or [`DIFFERS`] (compiles with other words than Mesa's) in the
//! same commit, drops its `#[ignore]` and updates the note; `settled_lists`
//! names every [`MAY_COMPILE`] reference that compiles and is still in
//! [`REFUSED`] (run it with `--ignored --nocapture`). `references_parse`
//! checks every file and the fragment word count the note quotes
//! ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_mixres
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_mixres_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with the refusals the note's probes measured as
/// its next one (whole `MaliError` or link messages); [`TEXT_MIX`], the
/// refusal at `7b982f20`, is accepted for all.
const REFUSED: &[(&str, &[&str])] = &[
    ("bin_eq_float", &[]),
    ("bin_eq_vec2", &[]),
    ("bin_eq_vec3", &[]),
    ("bin_eq_vec4", &[]),
    ("bin_ge_float", &[]),
    ("bin_gt_float", &[]),
    ("bin_le_float", &[]),
    ("bin_lt_float", &[]),
    ("ge_vec2", &[]),
    ("ge_vec3", &[]),
    ("ge_vec4", &[]),
    ("gt_vec2", &[]),
    ("gt_vec3", &[]),
    ("gt_vec4", &[]),
    ("hp_distance", &[]),
    ("hp_fract_vec3", &[]),
    ("hp_inout_param", &[]),
    ("hp_length_float", &[]),
    ("hp_mat2_mul", &[]),
    ("hp_sqrt_float", &[]),
    ("hp_sqrt_vec4", &[]),
    ("hp_step", &[]),
    ("interact1", &[TEXT_OPERAND]),
    ("interact64", &[TEXT_UNIFORM]),
    ("le_vec3", &[]),
    ("le_vec4", &[]),
    ("loop_for_dyn", &[]),
    ("loop_wh_uni", &[]),
    ("lt_vec2", &[]),
    ("lt_vec3", &[]),
    ("rnd_cmp36", &[]),
    ("rnd_cond1", &[TEXT_OPERAND]),
    ("rnd_cond84", &[TEXT_LINK_B]),
    ("rnd_cond97", &[TEXT_UNIFORM]),
    ("rnd_condc1", &[TEXT_OPERAND]),
    ("rnd_exp91", &[]),
    ("rnd_sconv45", &[TEXT_UNIFORM]),
    ("rnd_sconv86", &[TEXT_LANE]),
    ("rnd_sconvc36", &[TEXT_CONSTPROD]),
    ("rnd_sconvc45", &[TEXT_UNIFORM]),
    ("rnd_sconvc86", &[TEXT_LANE]),
    ("rnd_swz43", &[TEXT_LANE]),
    ("rnd_tex116", &[TEXT_TEXKIND]),
    ("rnd_tex137", &[TEXT_LANE, TEXT_LINK_M]),
    ("rnd_tex18", &[TEXT_TEXKIND]),
    ("rnd_tex27", &[]),
    ("rnd_tex36", &[]),
    ("rnd_tex45", &[TEXT_TEXKIND]),
    ("rnd_tex47", &[]),
    ("rnd_tex5", &[TEXT_TEXCOORD]),
    ("rnd_tex61", &[TEXT_TEXKIND]),
    ("rnd_trig42", &[TEXT_ARITH]),
    ("rnd_trig43", &[TEXT_ARITH]),
    ("rnd_trig6", &[TEXT_ARITH]),
    ("rnd_trig91", &[]),
    ("seq_vec4", &[]),
    ("seq_vec4_ivec4_bvec4", &[]),
];

/// The references whose pair compiles in a probe of the note (the flag
/// relieved, or the overwritten stores dropped): a landed step may make them
/// compile before this file knows. Byte-equal or not is then the step's to
/// record ([`LOWERED`], [`DIFFERS`]).
const MAY_COMPILE: &[&str] = &[
    "bin_eq_float",
    "bin_eq_vec2",
    "bin_eq_vec3",
    "bin_eq_vec4",
    "bin_ge_float",
    "bin_gt_float",
    "bin_le_float",
    "bin_lt_float",
    "ge_vec2",
    "ge_vec3",
    "ge_vec4",
    "gt_vec2",
    "gt_vec3",
    "gt_vec4",
    "hp_distance",
    "hp_fract_vec3",
    "hp_inout_param",
    "hp_length_float",
    "hp_mat2_mul",
    "hp_sqrt_float",
    "hp_sqrt_vec4",
    "hp_step",
    "le_vec3",
    "le_vec4",
    "loop_for_dyn",
    "loop_wh_uni",
    "lt_vec2",
    "lt_vec3",
    "rnd_cmp36",
    "rnd_exp91",
    "rnd_tex27",
    "rnd_tex36",
    "rnd_tex47",
    "rnd_trig91",
    "seq_vec4",
    "seq_vec4_ivec4_bvec4",
];

const TEXT_MIX: &str =
    "Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet";
const TEXT_ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";
const TEXT_CONSTPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet";
const TEXT_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";
const TEXT_LINK_B: &str =
    "online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('b')";
const TEXT_LINK_M: &str =
    "online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('m')";
const TEXT_OPERAND: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";
const TEXT_TEXCOORD: &str =
    "Valhall: a texture coordinate other than a vec2 varying read whole or two constants is not lowered yet";
const TEXT_TEXKIND: &str = "Valhall: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, a size query) is not lowered yet";
const TEXT_UNIFORM: &str = "Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp, is not lowered yet";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("bin_eq_float", 9),
    ("bin_eq_vec2", 11),
    ("bin_eq_vec3", 13),
    ("bin_eq_vec4", 15),
    ("bin_ge_float", 9),
    ("bin_gt_float", 9),
    ("bin_le_float", 9),
    ("bin_lt_float", 9),
    ("ge_vec2", 14),
    ("ge_vec3", 16),
    ("ge_vec4", 17),
    ("gt_vec2", 12),
    ("gt_vec3", 14),
    ("gt_vec4", 18),
    ("hp_distance", 10),
    ("hp_fract_vec3", 18),
    ("hp_inout_param", 13),
    ("hp_length_float", 13),
    ("hp_mat2_mul", 7),
    ("hp_sqrt_float", 12),
    ("hp_sqrt_vec4", 24),
    ("hp_step", 11),
    ("interact1", 8),
    ("interact64", 7),
    ("le_vec3", 14),
    ("le_vec4", 18),
    ("loop_for_dyn", 20),
    ("loop_wh_uni", 17),
    ("lt_vec2", 14),
    ("lt_vec3", 16),
    ("rnd_cmp36", 9),
    ("rnd_cond1", 14),
    ("rnd_cond84", 8),
    ("rnd_cond97", 10),
    ("rnd_condc1", 14),
    ("rnd_exp91", 7),
    ("rnd_sconv45", 13),
    ("rnd_sconv86", 9),
    ("rnd_sconvc36", 9),
    ("rnd_sconvc45", 7),
    ("rnd_sconvc86", 7),
    ("rnd_swz43", 10),
    ("rnd_tex116", 14),
    ("rnd_tex137", 19),
    ("rnd_tex18", 11),
    ("rnd_tex27", 7),
    ("rnd_tex36", 7),
    ("rnd_tex45", 15),
    ("rnd_tex47", 7),
    ("rnd_tex5", 14),
    ("rnd_tex61", 12),
    ("rnd_trig42", 75),
    ("rnd_trig43", 54),
    ("rnd_trig6", 7),
    ("rnd_trig91", 7),
    ("seq_vec4", 21),
    ("seq_vec4_ivec4_bvec4", 25),
];

/// `shaders.operator.binary_operator.equal.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_eq_float() {
    mali_ref::assert_matches("deqp_mixres_bin_eq_float");
}

/// `shaders.operator.binary_operator.equal.highp_vec2_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_eq_vec2() {
    mali_ref::assert_matches("deqp_mixres_bin_eq_vec2");
}

/// `shaders.operator.binary_operator.equal.highp_vec3_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_eq_vec3() {
    mali_ref::assert_matches("deqp_mixres_bin_eq_vec3");
}

/// `shaders.operator.binary_operator.equal.highp_vec4_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_eq_vec4() {
    mali_ref::assert_matches("deqp_mixres_bin_eq_vec4");
}

/// `shaders.operator.binary_operator.greater_or_equal.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_ge_float() {
    mali_ref::assert_matches("deqp_mixres_bin_ge_float");
}

/// `shaders.operator.binary_operator.greater.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_gt_float() {
    mali_ref::assert_matches("deqp_mixres_bin_gt_float");
}

/// `shaders.operator.binary_operator.less_or_equal.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_le_float() {
    mali_ref::assert_matches("deqp_mixres_bin_le_float");
}

/// `shaders.operator.binary_operator.less.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bin_lt_float() {
    mali_ref::assert_matches("deqp_mixres_bin_lt_float");
}

/// `shaders.operator.float_compare.greaterThanEqual.highp_vec2_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn ge_vec2() {
    mali_ref::assert_matches("deqp_mixres_ge_vec2");
}

/// `shaders.operator.float_compare.greaterThanEqual.highp_vec3_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn ge_vec3() {
    mali_ref::assert_matches("deqp_mixres_ge_vec3");
}

/// `shaders.operator.float_compare.greaterThanEqual.highp_vec4_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn ge_vec4() {
    mali_ref::assert_matches("deqp_mixres_ge_vec4");
}

/// `shaders.operator.float_compare.greaterThan.highp_vec2_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn gt_vec2() {
    mali_ref::assert_matches("deqp_mixres_gt_vec2");
}

/// `shaders.operator.float_compare.greaterThan.highp_vec3_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn gt_vec3() {
    mali_ref::assert_matches("deqp_mixres_gt_vec3");
}

/// `shaders.operator.float_compare.greaterThan.highp_vec4_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn gt_vec4() {
    mali_ref::assert_matches("deqp_mixres_gt_vec4");
}

/// `shaders.operator.geometric.distance.highp_float_fragment` (step MR3).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_distance() {
    mali_ref::assert_matches("deqp_mixres_hp_distance");
}

/// `shaders.operator.common_functions.fract.highp_vec3_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_fract_vec3() {
    mali_ref::assert_matches("deqp_mixres_hp_fract_vec3");
}

/// `shaders.functions.qualifiers.inout_highp_float_fragment` (step M2-4a).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_inout_param() {
    mali_ref::assert_matches("deqp_mixres_hp_inout_param");
}

/// `shaders.operator.geometric.length.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_length_float() {
    mali_ref::assert_matches("deqp_mixres_hp_length_float");
}

/// `shaders.matrix.mul.const_highp_mat2_mat2_fragment` (step M2-4b).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_mat2_mul() {
    mali_ref::assert_matches("deqp_mixres_hp_mat2_mul");
}

/// `shaders.operator.exponential.sqrt.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_sqrt_float() {
    mali_ref::assert_matches("deqp_mixres_hp_sqrt_float");
}

/// `shaders.operator.exponential.sqrt.highp_vec4_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_sqrt_vec4() {
    mali_ref::assert_matches("deqp_mixres_hp_sqrt_vec4");
}

/// `shaders.operator.common_functions.step.highp_float_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn hp_step() {
    mali_ref::assert_matches("deqp_mixres_hp_step");
}

/// `fragment_ops.interaction.basic_shader.1` (step MR4).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn interact1() {
    mali_ref::assert_matches("deqp_mixres_interact1");
}

/// `fragment_ops.interaction.basic_shader.64` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn interact64() {
    mali_ref::assert_matches("deqp_mixres_interact64");
}

/// `shaders.operator.float_compare.lessThanEqual.highp_vec3_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn le_vec3() {
    mali_ref::assert_matches("deqp_mixres_le_vec3");
}

/// `shaders.operator.float_compare.lessThanEqual.highp_vec4_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn le_vec4() {
    mali_ref::assert_matches("deqp_mixres_le_vec4");
}

/// `shaders.loops.for_dynamic_iterations.basic_highp_float_fragment` (step MR1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn loop_for_dyn() {
    mali_ref::assert_matches("deqp_mixres_loop_for_dyn");
}

/// `shaders.loops.while_uniform_iterations.basic_highp_float_fragment` (step MR1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn loop_wh_uni() {
    mali_ref::assert_matches("deqp_mixres_loop_wh_uni");
}

/// `shaders.operator.float_compare.lessThan.highp_vec2_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn lt_vec2() {
    mali_ref::assert_matches("deqp_mixres_lt_vec2");
}

/// `shaders.operator.float_compare.lessThan.highp_vec3_fragment` (step M2-4c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn lt_vec3() {
    mali_ref::assert_matches("deqp_mixres_lt_vec3");
}

/// `shaders.random.comparison_ops.fragment.36` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_cmp36() {
    mali_ref::assert_matches("deqp_mixres_rnd_cmp36");
}

/// `shaders.random.conditionals.fragment.1` (step M2-2).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_cond1() {
    mali_ref::assert_matches("deqp_mixres_rnd_cond1");
}

/// `shaders.random.conditionals.fragment.84` (step MR4).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_cond84() {
    mali_ref::assert_matches("deqp_mixres_rnd_cond84");
}

/// `shaders.random.conditionals.fragment.97` (step MR4).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_cond97() {
    mali_ref::assert_matches("deqp_mixres_rnd_cond97");
}

/// `shaders.random.conditionals.combined.1` (step M2-2).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_condc1() {
    mali_ref::assert_matches("deqp_mixres_rnd_condc1");
}

/// `shaders.random.exponential.fragment.91` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_exp91() {
    mali_ref::assert_matches("deqp_mixres_rnd_exp91");
}

/// `shaders.random.scalar_conversion.fragment.45` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_sconv45() {
    mali_ref::assert_matches("deqp_mixres_rnd_sconv45");
}

/// `shaders.random.scalar_conversion.fragment.86` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_sconv86() {
    mali_ref::assert_matches("deqp_mixres_rnd_sconv86");
}

/// `shaders.random.scalar_conversion.combined.36` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_sconvc36() {
    mali_ref::assert_matches("deqp_mixres_rnd_sconvc36");
}

/// `shaders.random.scalar_conversion.combined.45` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_sconvc45() {
    mali_ref::assert_matches("deqp_mixres_rnd_sconvc45");
}

/// `shaders.random.scalar_conversion.combined.86` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_sconvc86() {
    mali_ref::assert_matches("deqp_mixres_rnd_sconvc86");
}

/// `shaders.random.swizzle.fragment.43` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_swz43() {
    mali_ref::assert_matches("deqp_mixres_rnd_swz43");
}

/// `shaders.random.texture.fragment.116` (step M2-2).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex116() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex116");
}

/// `shaders.random.texture.fragment.137` (step M2-2).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex137() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex137");
}

/// `shaders.random.texture.fragment.18` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex18() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex18");
}

/// `shaders.random.texture.fragment.27` (step MX5).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex27() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex27");
}

/// `shaders.random.texture.fragment.36` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex36() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex36");
}

/// `shaders.random.texture.fragment.45` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex45() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex45");
}

/// `shaders.random.texture.fragment.47` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex47() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex47");
}

/// `shaders.random.texture.fragment.5` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex5() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex5");
}

/// `shaders.random.texture.fragment.61` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_tex61() {
    mali_ref::assert_matches("deqp_mixres_rnd_tex61");
}

/// `shaders.random.trigonometric.fragment.42` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_trig42() {
    mali_ref::assert_matches("deqp_mixres_rnd_trig42");
}

/// `shaders.random.trigonometric.fragment.43` (step MR4).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_trig43() {
    mali_ref::assert_matches("deqp_mixres_rnd_trig43");
}

/// `shaders.random.trigonometric.fragment.6` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_trig6() {
    mali_ref::assert_matches("deqp_mixres_rnd_trig6");
}

/// `shaders.random.trigonometric.fragment.91` (step M2-1).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_trig91() {
    mali_ref::assert_matches("deqp_mixres_rnd_trig91");
}

/// `shaders.operator.sequence.no_side_effects.highp_vec4_fragment` (step M2-4a).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn seq_vec4() {
    mali_ref::assert_matches("deqp_mixres_seq_vec4");
}

/// `shaders.operator.sequence.no_side_effects.highp_vec4_ivec4_bvec4_fragment` (step M2-4a).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn seq_vec4_ivec4_bvec4() {
    mali_ref::assert_matches("deqp_mixres_seq_vec4_ivec4_bvec4");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_mixres_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// The words of `region` in an expect.json, or None when the region is
/// absent; a word that is not 16 hex digits is an error.
fn region_words(json: &str, region: &str) -> Option<Result<usize, String>> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at..];
    let words = match rest.find("\"words\": [") {
        Some(w) => &rest[w + "\"words\": [".len()..],
        None => return Some(Err(format!("{region}: no words"))),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(Err(format!("{region}: {w:?} is not a 64-bit hex word")));
        }
        n += 1;
    }
    Some(Ok(n))
}

/// Every reference on disk parses: both shaders are there and not empty,
/// the licences and the `.nir.sha` are beside them, the trace is the
/// reference's own (`deqp_ref.sh` names it after the prefix), `vs.position`
/// and `fs.fragment` have 64-bit hex words, and `fs.fragment` has the count
/// of [`FS_WORDS`].
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = FS_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_mixres_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_mixres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        for ext in ["vert.license", "frag.license", "nir.sha"] {
            let p = format!("tools/mali/testdata/deqp_mixres_{name}.{ext}");
            if std::fs::metadata(&p).map(|m| m.len() == 0).unwrap_or(true) {
                bad.push(format!("{name}: {p} is missing or empty"));
            }
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_mixres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_mixres_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None if region == "vs.varying" => {}
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if region == "fs.fragment" && n != *fs_words {
                        bad.push(format!("{name}: fs.fragment has {n} words, FS_WORDS says {fs_words}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each refused reference is refused with [`TEXT_MIX`] or one of its texts in
/// [`REFUSED`] (the whole message, not a substring) or, if it is in
/// [`MAY_COMPILE`], compiles; each of [`DIFFERS`] compiles and differs, each
/// of [`LOWERED`] is byte-equal, and the three lists cover every
/// `deqp_mixres_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_mixres_* reference has no outcome here");
    for name in MAY_COMPILE {
        assert!(REFUSED.iter().any(|(n, _)| n == name), "{name}: in MAY_COMPILE but not in REFUSED");
    }
    let mut changed = Vec::new();
    for (name, next) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_mixres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if !MAY_COMPILE.contains(name) {
                    let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                    changed.push(format!("{name}: now compiles; move it to {to}"));
                }
            }
            Err(e) => {
                if e != TEXT_MIX && !next.contains(&e.as_str()) {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_mixres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_mixres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// The upkeep the tolerant pin leaves: fails naming every [`MAY_COMPILE`]
/// reference that compiles while still in [`REFUSED`], with the list it
/// belongs in, and every reference refused with another text than
/// [`TEXT_MIX`]. Not part of the gate (the pin above is); a lowering step
/// runs it with `--ignored` to bring the lists up to date.
#[test]
#[ignore = "upkeep report; fails when a REFUSED entry is out of date"]
fn settled_lists() {
    let mut stale = Vec::new();
    for (name, _) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_mixres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                stale.push(format!("{name}: compiles; move it to {to}"));
            }
            Err(e) if e != TEXT_MIX => stale.push(format!("{name}: refused with {e:?}")),
            Err(_) => {}
        }
    }
    assert!(stale.is_empty(), "{}", stale.join("\n"));
}
