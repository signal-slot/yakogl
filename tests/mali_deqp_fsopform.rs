// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsopform_*` (plan #387, item
//! fsopform-refs, `docs/notes/mali-fsopform-lowering.md`): the fragment
//! operand-form refusal (`MaliError::FsOperandForm`) that is the first
//! refusal of 176 must-pass dEQP-GLES2 cases at ccc1dc05 (after train 5a).
//! Each pair is a program of one of those cases for which no earlier
//! reference has the same vertex and fragment source, chosen so that every
//! shape and refusal site of the note's table has one. `tests/mali_ref`
//! does the compare. Every pair is the one dEQP-GLES2 (VK-GL-CTS 93bca01)
//! writes, verbatim from the `.qpa` of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh` run at ccc1dc05. Every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim from `tools/mali/drm_shim_ref.sh build`, `--uniform-values`), the
//! `.nir.sha` by `tools/mali/nir_refs.sh`. The G310's words are the G610's
//! (`docs/notes/mali-g310-vs-g610.md`).
//!
//! Plan #494 (item fix-fsopform-admit, step FO1) adds `mb_cond4`,
//! `mb_cond4_combined` and `ob_cond40_combined`: programs of the set
//! `tools/cts/deqp-es2-programs.sh` extracted at da11eb6, drawn the same
//! way.
//!
//! Plan #494 (item fix-fsopform-twins) adds the `tw_rnd_*` references: the
//! `combined` cases that share their fragment source with a `fragment` twin
//! the gate refuses ([`TWINS`]), and those twins (the same set, drawn the
//! same way).
//!
//! Plan #494 (item reg-opf) adds the `reg_rnd_*` references: the two
//! programs e23d15bcc started to refuse, drawn the same way from the
//! `.qpa` of a `MALI_HOST_GPU=g310v2` host measure at aab6e4b96.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_fsopform_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`], drops its `#[ignore]` and updates
//! the note. `references_parse` checks every file and the fragment word count
//! the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsopform
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) each of [`SNIR_LOWERED`] compiles byte-equal as well:
//! its test runs, `contract` keeps it byte-equal, the refusal pins leave
//! it out, and the two link twins the gate refused (`fragment.40`,
//! `combined.4`) are byte-equal.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fsopform_` prefix.
const LOWERED: &[&str] = &[
    /* Plan #494 attrloc-refusal, step FO5: a varying's swapped pair as a
     * colour word (`HalfSwapped@Output` admitted). The pair read in order
     * first keeps its conversion and the word is `IADD.v2u16 r1, r0.h10,
     * 0x0` (ho_attrloc_vec2); the pair read swapped first is Mesa's
     * swapped conversion, `V2F32_TO_V2F16 r0, r1^, r0^` (ho_rnd_expr89,
     * nir_fs.rs `conversion_order`). */
    "ho_attrloc_vec2",
    "ho_inter_39",
    "ho_rnd_expr89",
    /* Plan #387 mali-train-5d, step FC-R5: the product of two constant
     * matrices folded at fp16, each product and sum rounded (nir_fs.rs
     * `walk_nodes`' `Ffma` arm of three constants). */
    "ob_matmul_const_mat4",
    /* Plan #494 fix-fsopform-admit, step FO1: admission only
     * (nir_fs/admitted.rs `drawn_forms`). The gate takes the operand forms
     * whose pair graph the walk already draws with Mesa's words: a lane
     * beside a constant first in a sum that is a colour word (`Mk@AddA`),
     * second in such a product (`Mk@MulB`, the reciprocals' `vec2` of
     * `float / vecN` too), under the fneg of a fused product's first
     * factor (`Mk@NegSrc`), and a lane alone first in a sum with a swapped
     * pair (`Splat@AddA`). */
    "ma_inter_25",
    "ma_rnd_expr3",
    "mb_cond4",
    "mb_div_float_vec3",
    "mb_div_float_vec4",
    "ns_rnd_expr64",
    "sa_add_float_vec4",
    /* The same step: the gate's refusal of a shader alone waits for the
     * link, where the gate reads the graph the vertex shader's constant
     * lanes are folded into (mod.rs `compile_fs_for_vs`). */
    "ob_cond40_combined",
    /* Plan #494 fix-fsopform-cmp-int: the fp32 product of a varying's lane
     * and an int uniform's float (`d.z * float(f)`), here with every
     * varying a constant of the vertex shader, so the link folds the
     * colour. */
    "ip_sconv_comb19",
    /* Plan #336 diff-row9: the same product with the varyings read, its
     * load at the product after the `i2f32` and `d.w` converted at the
     * store after it (nir_fs/conversions.rs `wide_colour_lanes`). */
    "ip_sconv_frag19",
    /* Plan #336 pairneg-fix: one lane of a vector `fneg` beside the
     * constant lane the walk folded is Mesa's `fneg(vec2(lane, k))`, the
     * `vec2` made first and the negation a source modifier of its sum
     * (nir_fs/vectorise.rs `negated_lane_const`), and the constant pair
     * after that sum is added before it (nir_opt_algebraic.py:2400,
     * nir_fs/selection.rs `negated_mk_sums`). */
    "two_rnd_tex112",
    /* Plan #494 fix-c1-fofmab (c1 F-FO-FMAB): the two-lane `ffma` whose
     * second source is the `vec2` of two lanes, its other sources lanes of
     * one load in two words, split into one `ffma` per lane and their
     * `vec2` (nir_fs/fo_fmab.rs `lanes_apart`). */
    "mbf_mix_vec3",
    /* Plan #494 fix-c1-fobasic (c1 F-FO-MA): a colour word of a lane beside
     * a constant plus a constant pair whose high half is -0.0, the lane's
     * sum alone beside the constant (nir_fs/fo_basic.rs `lane_sum`). */
    "ma_inter_95",
    /* Plan #494 fix-fsopform-twins: the `combined` twins of [`TWINS`] but
     * `ob_cond40_combined` (above). The gate refuses their fragment
     * source alone; the refusal waits for the link (mod.rs
     * `compile_fs_for_vs`), where the vertex shader's constant lanes fold
     * the forms away and the words are Mesa's. */
    "tw_rnd_cond42_combined",
    "tw_rnd_expr11_combined",
    "tw_rnd_expr15_combined",
    "tw_rnd_expr40_combined",
    "tw_rnd_expr51_combined",
    "tw_rnd_expr98_combined",
    "tw_rnd_sconv1_combined",
    "tw_rnd_sconv10_combined",
    "tw_rnd_sconv85_combined",
    /* Plan #336 diff-row11: `in0` and `v_in1` packed in one slot converted
     * as one pair with the first-read `v_in1` low, and `vec2(in0, in1)` one
     * `vec2` operation over the `MKVEC` of two conversions' halves
     * (nir_fs/vector16.rs `convert_inputs16`, `beside_pair16`). */
    "bm_conv_float_int_vec2",
];

/// The references measured to differ from Mesa with the gate open, which
/// step FO1 must leave refused with the operand-form text: the steps after
/// it own them (FO2 and later, docs/notes/mali-fsopform-lowering.md). A
/// step that lowers one moves it to [`LOWERED`].
const STAYS_REFUSED: &[&str] = &[
    "ma_rnd_swz0",
    "mafma_rnd_exp9",
    "maob_rnd_cond40",
    "maob_rnd_expr1",
    "mb_cond4_combined",
    "mbf_rnd_expr51",
    "nf_rnd_expr40",
    "ob_rnd_expr0",
    /* Plan #494 fix-fsopform-twins: the `fragment` twins of [`TWINS`]
     * (with `maob_rnd_cond40`, `mbf_rnd_expr51` and `nf_rnd_expr40`
     * above): no link constant folds their forms, so their program is the
     * shader's own graph, which the gate refuses. */
    "tw_rnd_cond42",
    "tw_rnd_expr11",
    "tw_rnd_expr15",
    "tw_rnd_expr98",
    "tw_rnd_sconv1",
    "tw_rnd_sconv10",
    "tw_rnd_sconv85",
];

/// The references the old walks refuse ([`STAYS_REFUSED`] among them) or
/// compile to other words ([`DIFFERS`]) and the shader NIR path
/// (`mali-shader-nir`) compiles byte-equal to Mesa's.
const SNIR_LOWERED: &[&str] = &[
    "cn_rnd_expr59",
    "if_inter_21",
    "ma_rnd_swz0",
    "maob_rnd_cond40",
    "maob_rnd_expr1",
    "mb_cond4_combined",
    "mbf_matdiv_mat3",
    "mbf_rnd_expr51",
    "nf_cross_highp",
    "nf_rnd_expr40",
    "ob_rnd_expr0",
    /* Plan #494 fix-fsopform-twins: `fragment` twins of [`TWINS`] */
    "tw_rnd_cond42",
    "tw_rnd_expr11",
    "tw_rnd_expr15",
    "tw_rnd_expr98",
    /* Plan #557 invariance-snir: a grafted local read in a later grafted
     * local's right-hand side (`int m = a; int k = m - l;`, from_ir
     * glsl_ir.rs `grafts`) */
    "tw_rnd_sconv10",
    "tw_rnd_sconv85",
    /* Plan #494 snir-swzswz: a value read through a swizzle of a swizzle,
     * read through the IR's composed swizzle (from_ir statements.rs
     * `chains`) */
    "mafma_rnd_exp9",
    /* Plan #494 reg-opf: Mesa's `fneg(vec2(lane, k))` subtracted from a
     * constant pair (`FADD.v2f16 r1, u3.w0, r1^.neg`) and as an `FMA`'s
     * negated addend; the old walks negate each lane alone ([`DIFFERS`]) */
    "reg_rnd_exp60",
    "reg_rnd_sconv24",
];

/// The `fragment` and `combined` twins of `shaders.random` whose shared
/// fragment source the gate refuses alone (plan #494 fix-fsopform-twins):
/// glCompileShader takes it in both, the `fragment` program is refused at
/// the link with the gate's text, and the `combined` program links with
/// Mesa's words ([`twins_wait_for_the_link`]).
const TWINS: &[(&str, &str)] = &[
    ("tw_rnd_expr11", "tw_rnd_expr11_combined"),
    ("tw_rnd_expr15", "tw_rnd_expr15_combined"),
    ("nf_rnd_expr40", "tw_rnd_expr40_combined"),
    ("mbf_rnd_expr51", "tw_rnd_expr51_combined"),
    ("tw_rnd_expr98", "tw_rnd_expr98_combined"),
    ("maob_rnd_cond40", "ob_cond40_combined"),
    ("tw_rnd_cond42", "tw_rnd_cond42_combined"),
    ("tw_rnd_sconv1", "tw_rnd_sconv1_combined"),
    ("tw_rnd_sconv10", "tw_rnd_sconv10_combined"),
    ("tw_rnd_sconv85", "tw_rnd_sconv85_combined"),
];

/// The references of this build's path that stay byte-equal: [`LOWERED`],
/// and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(feature = "mali-shader-nir") {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// `list` without the references the shader NIR path makes byte-equal,
/// when it is in the product.
fn old_walks_only(list: &[&'static str]) -> Vec<&'static str> {
    let snir = if cfg!(feature = "mali-shader-nir") { SNIR_LOWERED } else { &[] };
    list.iter().copied().filter(|n| !snir.contains(n)).collect()
}

/// What every `MaliError::FsOperandForm` refusal says.
const OPERAND_FORM: &str = "a fragment shader operand of a form or in a place no reference draws";

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[
    /* Plan #494 reg-opf: a varying's lane beside a constant under a vector
     * `fneg`, subtracted from a constant (`b - vec4(e, c, d, 6.5)`) or from
     * a computed value (`x * f - vec4(e, 5.5, d, c)`). Mesa keeps the
     * negated `vec2`; the old walks negate each lane alone and pack it
     * beside the negated constant, as they did before e23d15bcc, which
     * refused both as an operand form (nir_fs/vectorise.rs
     * `negated_lane_const` takes the negated `vec2` only where the gate
     * admits its sum). Byte-equal on the shader NIR path ([`SNIR_LOWERED`]) */
    "reg_rnd_exp60",
    "reg_rnd_sconv24",
];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("bm_conv_float_int_vec2", 21),
    ("bm_conv_mat4", 67),
    ("cn_rnd_expr5", 16),
    ("cn_rnd_expr59", 16),
    ("ho_attrloc_vec2", 7),
    ("ho_inter_39", 8),
    ("ho_rnd_expr89", 10),
    ("if_inter_21", 8),
    ("ip_sconv_comb19", 7),
    ("ip_sconv_frag19", 12),
    ("ma_inter_25", 12),
    ("ma_inter_95", 9),
    ("ma_rnd_expr3", 12),
    ("ma_rnd_swz0", 15),
    ("mafma_rnd_exp9", 14),
    ("maob_rnd_cond40", 11),
    ("maob_rnd_expr1", 14),
    ("mb_cond4", 12),
    ("mb_cond4_combined", 9),
    ("mb_div_float_vec3", 19),
    ("mb_div_float_vec4", 21),
    ("mb_inter_45", 9),
    ("mbf_matdiv_mat3", 23),
    ("mbf_mix_vec3", 26),
    ("mbf_rnd_expr51", 17),
    ("nf_cross_highp", 19),
    ("nf_rnd_expr40", 17),
    ("ns_matsub_const_mat2", 11),
    ("ns_matsub_const_mat3", 14),
    ("ns_rnd_expr64", 15),
    ("ob_matadd_highp_mat3", 24),
    ("ob_cond40_combined", 7),
    ("ob_matmul_const_mat4", 7),
    ("ob_rnd_expr0", 9),
    ("sa_add_float_vec4", 15),
    ("two_rnd_tex112", 20),
    ("tw_rnd_cond42", 13),
    ("tw_rnd_cond42_combined", 7),
    ("tw_rnd_expr11", 18),
    ("tw_rnd_expr11_combined", 16),
    ("tw_rnd_expr15", 18),
    ("tw_rnd_expr15_combined", 15),
    ("tw_rnd_expr40_combined", 7),
    ("tw_rnd_expr51_combined", 9),
    ("tw_rnd_expr98", 13),
    ("tw_rnd_expr98_combined", 13),
    ("tw_rnd_sconv1", 11),
    ("tw_rnd_sconv1_combined", 7),
    ("tw_rnd_sconv10", 10),
    ("tw_rnd_sconv10_combined", 7),
    ("tw_rnd_sconv85", 19),
    ("tw_rnd_sconv85_combined", 7),
    ("x2_exp2_vec4", 24),
];

/// The pair compiles and is byte-equal to its reference.
fn assert_matches(name: &str) {
    let full = format!("deqp_fsopform_{name}");
    let r = mali_ref::Reference::load(&full);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{full}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{full}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.conversions.vector_combine.float_int_to_vec2_fragment`:
/// `vec2(in0, int(v_in1 * 1.0025))` under `isOk`: `b2f` of a 16-bit mask
/// that is no `Fcmp` (the `all(lessThanEqual(..))` of the int-converted
/// lane). Shape BM, step FO6 (`nir_fs.rs:14450`).
#[test]
fn bm_conv_float_int_vec2() {
    assert_matches("bm_conv_float_int_vec2");
}

/// `shaders.conversions.matrix_combine.float_ivec3_bvec3_vec4_ivec2_float_ve
/// c2_to_mat4_fragment`: a `mat4` built of float, ivec3, bvec3, vec4, ivec2,
/// float and vec2 values under `isOk` (67 words in Mesa). Shape BM, step FO6
/// (`nir_fs.rs:14450`).
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn bm_conv_mat4() {
    assert_matches("bm_conv_mat4");
}

/// `shaders.random.basic_expression.fragment.5`: productions `Mk@FmaB`,
/// `Mk@NegSrc`, `Const@NegSrc`: a constant/lane pair under `fneg` and a
/// `vec2` as an FMA's multiplicand; with the gate off it stops at
/// `ColourForm`. Shape CN, step FO4 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn cn_rnd_expr5() {
    assert_matches("cn_rnd_expr5");
}

/// `shaders.random.basic_expression.fragment.59`: productions `Mk@MulB`,
/// `Mk@FmaB`, `Const@NegSrc`; with the gate off it stops at `ColourForm`.
/// Shape CN, step FO4 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn cn_rnd_expr59() {
    assert_matches("cn_rnd_expr59");
}

/// `attribute_location.bind.vec2`: the vertex shader writes `v_color =
/// vec4(a_0.xy, a_0.yx)`, so the link's equal lanes (z is y, w is x) make
/// the colour's second word the varying's pair swapped
/// (`HalfSwapped@Output`). The colour reads the pair in order first: one
/// conversion, the even lane low, and the word is `IADD.v2u16 r1, r0.h10,
/// 0x0`. Shape HO, step FO5. Unlike the others here, the pair is program
/// `5971a2ab3e8f69e3` of the set `tools/cts/deqp-es2-programs.sh`
/// extracted at da11eb6 (plan #494, attrloc-refusal), drawn without
/// `--attrib-bindings` (the case's bound location is not the fragment
/// program's matter, and `mali_ref` binds none), and it is the pair of an
/// earlier reference, `deqp_arith_other_storeoutput_fs_none`, with the
/// same words.
#[test]
fn ho_attrloc_vec2() {
    assert_matches("ho_attrloc_vec2");
}

/// `fragment_ops.interaction.basic_shader.39`: production
/// `HalfSwapped@Output`: a varying's swapped pair as an output word
/// (`a.tsqp`, three of whose lanes the link makes constants). Shape HO,
/// step FO5.
#[test]
fn ho_inter_39() {
    assert_matches("ho_inter_39");
}

/// `shaders.random.basic_expression.fragment.89`: `vec4(c, c, b, a)`: the
/// varyings `b`, `a` as the swapped z,w word (`HalfSwapped@Output`), which
/// is Mesa's swapped conversion (`V2F32_TO_V2F16 r0, r1^, r0^`). Shape HO,
/// step FO5.
#[test]
fn ho_rnd_expr89() {
    assert_matches("ho_rnd_expr89");
}

/// `fragment_ops.interaction.basic_shader.21`: a flattened `if (float(c) +
/// 0.001 >= float(b))`: `cmp_node`'s varying operand is a lane converted
/// alone (`pair_read` false). Shape IF, step FO7 (`nir_fs.rs:13951`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn if_inter_21() {
    assert_matches("if_inter_21");
}

/// `fragment_ops.interaction.basic_shader.25`: production `Mk@AddA`: a
/// `vec2` of halves of two words first in a sum, the sum a colour word and
/// its other operand a uniform's pair: admitted by step FO1
/// (`drawn_forms`). Shape MA.
#[test]
fn ma_inter_25() {
    assert_matches("ma_inter_25");
}

/// `fragment_ops.interaction.basic_shader.95`: `c - vec4(-2, b, -2, a)`:
/// production `Mk@AddA`, the `vec2(c.z, 1.0) + vec2(2.0, -0.0)` of the
/// link drawn as Mesa's one-lane sum beside 1.0 (plan #494
/// fix-c1-fobasic, nir_fs/fo_basic.rs). Shape MA.
#[test]
fn ma_inter_95() {
    assert_matches("ma_inter_95");
}

/// `shaders.random.basic_expression.fragment.3`: production `Mk@AddA`, the
/// sum a colour word and its other operand a negated varying pair: admitted
/// by step FO1 (`drawn_forms`). Shape MA.
#[test]
fn ma_rnd_expr3() {
    assert_matches("ma_rnd_expr3");
}

/// `shaders.random.swizzle.fragment.0`: production `Mk@AddA`; with the gate
/// off the same 15 words but the two pushed constant words in the other
/// order. Shape MA, step FO2 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn ma_rnd_swz0() {
    assert_matches("ma_rnd_swz0");
}

/// `shaders.random.exponential.fragment.9`: productions `Mk@AddA`,
/// `Mk@FmaB`; with the gate off 15 words against Mesa's 14. Shape MF, step
/// FO2 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn mafma_rnd_exp9() {
    assert_matches("mafma_rnd_exp9");
}

/// `shaders.random.conditionals.fragment.40`: productions `Mk@AddA`,
/// `Op@AddB`; with the gate off 12 words against Mesa's 11. Shape MAOB, step
/// FO2 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn maob_rnd_cond40() {
    assert_matches("maob_rnd_cond40");
}

/// `shaders.random.basic_expression.fragment.1`: productions `Mk@AddA`,
/// `Mk@NegSrc`, `Op@AddB`; with the gate off 16 words against Mesa's 14.
/// Shape MAOB, step FO2 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn maob_rnd_expr1() {
    assert_matches("maob_rnd_expr1");
}

/// `shaders.random.conditionals.fragment.4`: `a * vec4(e, -1, d + c, b -
/// 4.5)`: production `Mk@MulB`, the varying lane `e` then the constant -1.0
/// second in the product of a colour word, the first factor the varying
/// `a`'s pair in order (`MKVEC.v2i16 r0, r0^.h0, u2.w0.h0`, `FMA.v2f16 r0,
/// r1^, r0^, 0x0.neg`): admitted by step FO1 (`drawn_forms`). Shape MB.
#[test]
fn mb_cond4() {
    assert_matches("mb_cond4");
}

/// `shaders.random.conditionals.combined.4`: [`mb_cond4`]'s fragment source
/// beside a vertex shader that stores `e = float(l) * -0.25` of a false
/// `l`, a constant the link folds in. Mesa's is 0.0 (`MOV`-free: the pair
/// `(0.0, -1.0)` is FAU word `bc000000`), ours -0.0 (`bc008000`). The
/// shader's own graph is one step FO1 admits, so the link refuses the
/// negative zero the fold made ([`a_negative_zero_folded_at_the_link_is_refused`]).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn mb_cond4_combined() {
    assert_matches("mb_cond4_combined");
}

/// `shaders.operator.binary_operator.div.mediump_float_vec3_fragment`:
/// `float / vec3`: production `Mk@MulB` (the reciprocals' `vec2` second in
/// the product with the lane alone): admitted by step FO1 (`drawn_forms`).
/// Shape MB.
#[test]
fn mb_div_float_vec3() {
    assert_matches("mb_div_float_vec3");
}

/// `shaders.operator.binary_operator.div.mediump_float_vec4_fragment`:
/// `float / vec4`: production `Mk@MulB`, admitted by step FO1
/// (`drawn_forms`). Shape MB.
#[test]
fn mb_div_float_vec4() {
    assert_matches("mb_div_float_vec4");
}

/// `fragment_ops.interaction.basic_shader.45`: `e.bgar * vec4(d, c, b, a)`:
/// production `Mk@MulB`; with the gate off 10 words against Mesa's 9. Shape
/// MB, step FO2 (`nir_fs.rs:15454`).
#[test]
fn mb_inter_45() {
    assert_matches("mb_inter_45");
}

/// `shaders.matrix.div.uniform_mediump_mat3_mat3_fragment`: `mat3 / mat3` of
/// uniforms: productions `Mk@MulB`, `Mk@FmaB`; byte-equal with the gate off.
/// Shape MF, step FO1 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn mbf_matdiv_mat3() {
    assert_matches("mbf_matdiv_mat3");
}

/// `shaders.operator.common_functions.mix.mediump_vec3_fragment`: `mix(vec3,
/// vec3, vec3)`: production `Mk@FmaB`; with the gate off 27 words against
/// Mesa's 26. Shape MF, step FO2 (`nir_fs.rs:15454`); byte-equal since
/// fix-c1-fofmab (nir_fs/fo_fmab.rs).
#[test]
fn mbf_mix_vec3() {
    assert_matches("mbf_mix_vec3");
}

/// `shaders.random.basic_expression.fragment.51`: production `Mk@FmaB`; with
/// the gate off 18 words against Mesa's 17. Shape MF, step FO2
/// (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn mbf_rnd_expr51() {
    assert_matches("mbf_rnd_expr51");
}

/// `shaders.operator.geometric.cross.highp_vec3_fragment`: productions
/// `Mk@NegSrc`, `Neg@FmaC`; with the gate off it stops at `MixedPrecision`.
/// Shape NF, step FO4 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn nf_cross_highp() {
    assert_matches("nf_cross_highp");
}

/// `shaders.random.basic_expression.fragment.40`: production `Neg@FmaC`: a
/// negation as an FMA's addend; with the gate off 17 words, other words than
/// Mesa's. Shape NF, step FO2 (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn nf_rnd_expr40() {
    assert_matches("nf_rnd_expr40");
}

/// `shaders.matrix.sub.const_mediump_mat2_float_fragment`: a constant `mat2`
/// minus a lane: production `Splat@NegSrc`; with the gate off 13 words
/// against Mesa's 11. Shape NS, step FO3 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn ns_matsub_const_mat2() {
    assert_matches("ns_matsub_const_mat2");
}

/// `shaders.matrix.sub.const_mediump_mat3_float_fragment`: a constant `mat3`
/// minus a lane: productions `Splat@NegSrc`, `Op@AddB`; with the gate off 13
/// words against Mesa's 14. Shape NS, step FO3 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn ns_matsub_const_mat3() {
    assert_matches("ns_matsub_const_mat3");
}

/// `shaders.random.basic_expression.fragment.64`: production `Mk@NegSrc`,
/// the fneg the first factor of a colour word's fused product: admitted by
/// step FO1 (`drawn_forms`). Shape NS.
#[test]
fn ns_rnd_expr64() {
    assert_matches("ns_rnd_expr64");
}

/// `shaders.matrix.add.uniform_highp_mat3_mat3_fragment`: `highp mat3 +
/// mat3` of uniforms: production `Op@AddB`; with the gate off it stops at
/// `MixedPrecision`. Shape OB, step FO4 (`nir_fs.rs:15454`).
#[test]
fn ob_matadd_highp_mat3() {
    assert_matches("ob_matadd_highp_mat3");
}

/// `shaders.random.conditionals.combined.40`: the fragment source of
/// [`maob_rnd_cond40`] (`fragment.40`: `Mk@AddA`, `Op@AddB`, refused)
/// beside a vertex shader that stores both varyings as constants. The link
/// folds the colour to a constant (`MOV.i32.discard r0, 0x38000000`,
/// `MOV.i32.wait r1, u2.w0`), which the gate admits: the shader's own
/// refusal waited for the link ([`a_refused_form_waits_for_the_link`]).
/// Shape OB.
#[test]
fn ob_cond40_combined() {
    assert_matches("ob_cond40_combined");
}

/// `shaders.matrix.mul.const_mediump_mat4_mat4_fragment`: the product of two
/// constant `mat4`s: Mesa folds the colour to constants (7 words), and so
/// does the walk since fclres step FC-R5 (plan #387 mali-train-5d: an
/// `ffma` of three constants folded at fp16). It was production `Op@AddB`,
/// shape OB, step FO3.
#[test]
fn ob_matmul_const_mat4() {
    assert_matches("ob_matmul_const_mat4");
}

/// `shaders.random.basic_expression.fragment.0`: production `Op@AddB`; with
/// the gate off 11 words against Mesa's 9. Shape OB, step FO2
/// (`nir_fs.rs:15454`).
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused as a gap; checked by contract")]
fn ob_rnd_expr0() {
    assert_matches("ob_rnd_expr0");
}

/// `shaders.operator.binary_operator.add.mediump_float_vec4_fragment`:
/// `float + vec4`: production `Splat@AddA`, the other operand the varying's
/// swapped pair in both colour words: admitted by step FO1 (`drawn_forms`).
/// Shape SA.
#[test]
fn sa_add_float_vec4() {
    assert_matches("sa_add_float_vec4");
}

/// `shaders.random.texture.fragment.112`: `l - vec4(k, 2.0, c, j) + i` then
/// products, `k` and `c` float varyings beside constants under the vector
/// negation. Shape TV, step FO8. Mesa makes each `vec2(lane, k)` first
/// (`MKVEC.v2i16 r3, r0.h0, u2.w0.h0`), adds the constant pair to `l`'s
/// pair (`FADD_IMM.v2f16 r1, r1^, #0xB4004600`) and then the negated
/// `vec2` (`FADD.v2f16 r1, r1^, r3^.neg`): 20 fragment words.
#[test]
fn two_rnd_tex112() {
    assert_matches("two_rnd_tex112");
}

/// `shaders.random.exponential.fragment.60`: `b - vec4(e, c, d, 6.5) -
/// vec4(0.5, a, -3.75, 4)`, `e` and `d` float varyings beside constants
/// under the vector negation, subtracted from a constant. Mesa makes
/// `vec2(e, 8.0)` and subtracts it from the folded constant pair
/// (`MKVEC.v2i16 r1, r0.h0, u2.w0.h0`, `FADD.v2f16 r1, u3.w0, r1^.neg`).
/// The old walks compile it with each lane negated alone ([`DIFFERS`]; plan
/// #494 reg-opf: e23d15bcc refused it as `FsOperandForm`), the shader NIR
/// path byte-equal.
#[test]
fn reg_rnd_exp60() {
    assert_compiles("reg_rnd_exp60");
}

/// `shaders.random.scalar_conversion.fragment.24`: `gl_FragColor * f -
/// vec4(e, 5.5, d, c)` then a product with a constant, `d` a float varying
/// and `e` a float uniform. Mesa keeps `vec2(d, 2.0)` under the negation
/// as the `FMA`'s addend (`FMA.v2f16 r0, r1^, u5.w0, r0^.neg`) and
/// `vec2(e, 5.5)` subtracted from a constant pair. The old walks compile it
/// with each lane negated alone ([`DIFFERS`]; plan #494 reg-opf: e23d15bcc
/// refused it as `FsOperandForm`), the shader NIR path byte-equal.
#[test]
fn reg_rnd_sconv24() {
    assert_compiles("reg_rnd_sconv24");
}

/// One of [`DIFFERS`]: the old walks compile the pair; with the shader NIR
/// path, when it is one of [`SNIR_LOWERED`], byte-equal.
fn assert_compiles(name: &str) {
    if cfg!(feature = "mali-shader-nir") && SNIR_LOWERED.contains(&name) {
        return assert_matches(name);
    }
    let full = format!("deqp_fsopform_{name}");
    let r = mali_ref::Reference::load(&full);
    if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
        panic!("{full}: the pair is refused: {e}");
    }
}

/// `shaders.operator.exponential.exp2.mediump_vec4_fragment`:
/// `exp2(v_in0.yzwx)`: the `Fexp2` pair's varying lanes are not one aligned
/// pair. Shape X2, step FO9 (`nir_fs.rs:12579`).
#[test]
fn x2_exp2_vec4() {
    assert_matches("x2_exp2_vec4");
}

/// `shaders.random.scalar_conversion.fragment.19`: `d * vec4(-0.0, c, b,
/// int(a))` of an `int b = f * e` (`f` an int uniform): the z lane is the
/// fp32 product of the varying's lane as loaded and the uniform's float
/// (`S32_TO_F32 r0, u2.w0`, `FMA.f32 r0, r2^, r0^, 0x0.neg`), narrowed
/// alone beside `d.w` (`nir_fs/lane_tree.rs` `word_by_int`). Shape IP.
/// Byte-equal: the load stands at the product, after the `i2f32`, and
/// `d.w` is narrowed at the store after the product, as Mesa's
/// `nir_opt_move` and `nir_lower_mediump_io` place them (plan #336
/// diff-row9).
#[test]
fn ip_sconv_frag19() {
    assert_matches("ip_sconv_frag19");
}

/// `shaders.random.scalar_conversion.combined.19`: the same fragment
/// shader behind a vertex shader that writes both varyings as constants,
/// so the link folds the product's varying lane and the colour is two
/// constant words. Shape IP.
#[test]
fn ip_sconv_comb19() {
    assert_matches("ip_sconv_comb19");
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
/// the trace is the reference's own (`deqp_ref.sh` names it after the
/// prefix), `vs.position` and `fs.fragment` have 64-bit hex words, and
/// `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fsopform_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fsopform_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fsopform_{name}.trace"));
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

/// The contract of every `deqp_fsopform_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsopform_", &lowered(), &old_walks_only(DIFFERS));
}

/// The route of a reference's pair through glCompileShader and
/// glLinkProgram.
fn route_of(name: &str) -> mali_ref::Route {
    let r = mali_ref::Reference::load(&format!("deqp_fsopform_{name}"));
    mali_ref::route(&r.vs, &r.fs)
}

/// Step FO1 admits no program measured to differ: each of [`STAYS_REFUSED`]
/// (those of [`SNIR_LOWERED`] only on the old walks alone) is refused as a
/// gap, or compiles byte-equal to its reference
/// (`mali_ref::held_change`: printed, the change that makes it moves
/// it to [`LOWERED`]). Admitted with other words than Mesa's, or refused
/// with no gap's message, it fails. A refusal at another gap than the
/// operand form's is printed.
#[test]
fn differing_programs_stay_refused() {
    let mut bad = Vec::new();
    for name in old_walks_only(STAYS_REFUSED) {
        bad.extend(mali_ref::held_change(&format!("deqp_fsopform_{name}"), OPERAND_FORM));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A program of the twins' kind waits for the link: glCompileShader takes
/// the fragment shader of `name` (a reference measured to differ), and the
/// program is refused at the link's vertex step with the gate's text, or
/// links byte-equal to the reference (`mali_ref::admission_change`:
/// printed). Admitted with other words than Mesa's, refused at another
/// step, or refused with no gap's message, it fails; a refusal at another
/// gap is printed.
fn held_at_the_link(name: &str) -> Vec<String> {
    let r = mali_ref::Reference::load(&format!("deqp_fsopform_{name}"));
    let route = mali_ref::route(&r.vs, &r.fs);
    let mut bad = Vec::new();
    if let Err(e) = &route.fs {
        bad.push(format!("{name}: glCompileShader of the fragment shader: {e:?}"));
    }
    match &route.program {
        Err(e) if e.step != mali_ref::Step::VsLinked => {
            bad.push(format!("{name}: refused otherwise ({:?}): {}", e.step, e.log))
        }
        Err(e) if !e.log.contains(OPERAND_FORM) => {
            bad.extend(mali_ref::admission_change(&r, &route.program));
            println!("{name}: refused at the link at another gap than the operand form's: {}", e.text());
        }
        _ => bad.extend(mali_ref::admission_change(&r, &route.program)),
    }
    bad
}

/// The gate's refusal of a fragment shader alone waits for the link.
/// `fragment.40` and `combined.40` share one fragment source, whose own
/// graph the gate refuses: glCompileShader takes it in both, the link
/// refuses `fragment.40` with the gate's text (its vertex shader stores no
/// constant, so the graph is the shader's own; [`held_at_the_link`]), and
/// `combined.40` links ([`ob_cond40_combined`]). The shader NIR path
/// compiles `fragment.40` byte-equal.
#[test]
fn a_refused_form_waits_for_the_link() {
    let (alone, linked) = (
        mali_ref::Reference::load("deqp_fsopform_maob_rnd_cond40"),
        mali_ref::Reference::load("deqp_fsopform_ob_cond40_combined"),
    );
    assert_eq!(alone.fs, linked.fs, "the twins share the fragment source");
    if cfg!(feature = "mali-shader-nir") {
        /* the shader NIR path takes the program, Mesa's words */
        assert_matches("maob_rnd_cond40");
    } else {
        let bad = held_at_the_link("maob_rnd_cond40");
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    let r = route_of("ob_cond40_combined");
    assert!(r.fs.is_ok(), "glCompileShader of the fragment shader: {:?}", r.fs);
    assert!(r.program.is_ok(), "combined.40 links");
}

/// A program step FO1 lets through is refused at the link when the fold of
/// the vertex shader's constant lanes leaves a negative zero in the colour:
/// `combined.4` shares [`mb_cond4`]'s fragment source, which compiles
/// alone, and its constant differs from Mesa's in the zero's sign
/// ([`held_at_the_link`]). The shader NIR path compiles it byte-equal.
#[test]
fn a_negative_zero_folded_at_the_link_is_refused() {
    if cfg!(feature = "mali-shader-nir") {
        /* the shader NIR path takes the program: the zero's sign is Mesa's */
        assert_matches("mb_cond4_combined");
    } else {
        let bad = held_at_the_link("mb_cond4_combined");
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}

/// Every pair of [`TWINS`]: one fragment source, which glCompileShader
/// takes in both programs. The `combined` program links byte-equal to
/// Mesa's. The `fragment` program waits for the link
/// ([`held_at_the_link`]): refused there with the gate's text, or linked
/// byte-equal; where the shader NIR path is in the product and draws it
/// ([`SNIR_LOWERED`]), it links byte-equal.
#[test]
fn twins_wait_for_the_link() {
    let mut bad = Vec::new();
    for (alone, linked) in TWINS {
        let (a, l) = (
            mali_ref::Reference::load(&format!("deqp_fsopform_{alone}")),
            mali_ref::Reference::load(&format!("deqp_fsopform_{linked}")),
        );
        if a.fs != l.fs {
            bad.push(format!("{alone}, {linked}: not one fragment source"));
            continue;
        }
        if !lowered().contains(alone) {
            bad.extend(held_at_the_link(alone));
        }
        let r = route_of(linked);
        if let Err(e) = &r.fs {
            bad.push(format!("{linked}: glCompileShader of the fragment shader: {e:?}"));
        }
        if r.program.is_err() {
            bad.push(format!("{linked}: the link is refused"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for (alone, linked) in TWINS {
        assert_matches(linked);
        if lowered().contains(alone) {
            assert_matches(alone);
        }
    }
}
