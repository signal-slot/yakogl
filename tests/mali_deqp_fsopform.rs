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
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit, drops its `#[ignore]` and
//! updates the note. `references_parse` checks every file and the fragment
//! word count the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsopform
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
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
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &["two_rnd_tex112"];

/// Every ignored reference with its whole `MaliError` message. The step of
/// `docs/notes/mali-fsopform-lowering.md` section 5 that owns each is in
/// its test's comment.
const REFUSED: &[(&str, &str)] = &[
    ("bm_conv_float_int_vec2", TEXT_FOF),
    ("bm_conv_mat4", TEXT_FOF),
    ("cn_rnd_expr5", TEXT_FOF),
    ("cn_rnd_expr59", TEXT_FOF),
    ("if_inter_21", TEXT_FOF),
    ("ma_inter_25", TEXT_FOF),
    ("ma_inter_95", TEXT_FOF),
    ("ma_rnd_expr3", TEXT_FOF),
    ("ma_rnd_swz0", TEXT_FOF),
    ("mafma_rnd_exp9", TEXT_FOF),
    ("maob_rnd_cond40", TEXT_FOF),
    ("maob_rnd_expr1", TEXT_FOF),
    ("mb_div_float_vec3", TEXT_FOF),
    ("mb_div_float_vec4", TEXT_FOF),
    ("mb_inter_45", TEXT_FOF),
    ("mbf_matdiv_mat3", TEXT_FOF),
    ("mbf_mix_vec3", TEXT_FOF),
    ("mbf_rnd_expr51", TEXT_FOF),
    ("nf_cross_highp", TEXT_FOF),
    ("nf_rnd_expr40", TEXT_FOF),
    ("ns_matsub_const_mat2", TEXT_FOF),
    ("ns_matsub_const_mat3", TEXT_FOF),
    ("ns_rnd_expr64", TEXT_FOF),
    ("ob_matadd_highp_mat3", TEXT_FOF),
    ("ob_rnd_expr0", TEXT_FOF),
    ("sa_add_float_vec4", TEXT_FOF),
    ("x2_exp2_vec4", TEXT_FOF),
];

const TEXT_FOF: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";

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
    ("ma_inter_25", 12),
    ("ma_inter_95", 9),
    ("ma_rnd_expr3", 12),
    ("ma_rnd_swz0", 15),
    ("mafma_rnd_exp9", 14),
    ("maob_rnd_cond40", 11),
    ("maob_rnd_expr1", 14),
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
    ("ob_matmul_const_mat4", 7),
    ("ob_rnd_expr0", 9),
    ("sa_add_float_vec4", 15),
    ("two_rnd_tex112", 20),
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
#[ignore = "refused (FsOperandForm: `b2f` of a mask that is no fp16 compare); pinned by refusals_pinned"]
fn bm_conv_float_int_vec2() {
    assert_matches("bm_conv_float_int_vec2");
}

/// `shaders.conversions.matrix_combine.float_ivec3_bvec3_vec4_ivec2_float_ve
/// c2_to_mat4_fragment`: a `mat4` built of float, ivec3, bvec3, vec4, ivec2,
/// float and vec2 values under `isOk` (67 words in Mesa). Shape BM, step FO6
/// (`nir_fs.rs:14450`).
#[test]
#[ignore = "refused (FsOperandForm: `b2f` of a mask that is no fp16 compare); pinned by refusals_pinned"]
fn bm_conv_mat4() {
    assert_matches("bm_conv_mat4");
}

/// `shaders.random.basic_expression.fragment.5`: productions `Mk@FmaB`,
/// `Mk@NegSrc`, `Const@NegSrc`: a constant/lane pair under `fneg` and a
/// `vec2` as an FMA's multiplicand; with the gate off it stops at
/// `ColourForm`. Shape CN, step FO4 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Const@NegSrc` with `Mk@FmaB`, `Mk@NegSrc`); pinned by refusals_pinned"]
fn cn_rnd_expr5() {
    assert_matches("cn_rnd_expr5");
}

/// `shaders.random.basic_expression.fragment.59`: productions `Mk@MulB`,
/// `Mk@FmaB`, `Const@NegSrc`; with the gate off it stops at `ColourForm`.
/// Shape CN, step FO4 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Const@NegSrc` with `Mk@MulB`, `Mk@FmaB`); pinned by refusals_pinned"]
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
#[ignore = "refused (FsOperandForm: `cmp_node`: a varying lane converted alone); pinned by refusals_pinned"]
fn if_inter_21() {
    assert_matches("if_inter_21");
}

/// `fragment_ops.interaction.basic_shader.25`: production `Mk@AddA`: a
/// `vec2` of halves of two words first in a sum; byte-equal with the gate
/// off. Shape MA, step FO1 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA`); pinned by refusals_pinned"]
fn ma_inter_25() {
    assert_matches("ma_inter_25");
}

/// `fragment_ops.interaction.basic_shader.95`: `c - vec4(-2, b, -2, a)`:
/// production `Mk@AddA`; with the gate off 10 words against Mesa's 9. Shape
/// MA, step FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA`); pinned by refusals_pinned"]
fn ma_inter_95() {
    assert_matches("ma_inter_95");
}

/// `shaders.random.basic_expression.fragment.3`: production `Mk@AddA`; byte-
/// equal with the gate off. Shape MA, step FO1 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA`); pinned by refusals_pinned"]
fn ma_rnd_expr3() {
    assert_matches("ma_rnd_expr3");
}

/// `shaders.random.swizzle.fragment.0`: production `Mk@AddA`; with the gate
/// off the same 15 words but the two pushed constant words in the other
/// order. Shape MA, step FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA`); pinned by refusals_pinned"]
fn ma_rnd_swz0() {
    assert_matches("ma_rnd_swz0");
}

/// `shaders.random.exponential.fragment.9`: productions `Mk@AddA`,
/// `Mk@FmaB`; with the gate off 15 words against Mesa's 14. Shape MF, step
/// FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA` with `Mk@FmaB`); pinned by refusals_pinned"]
fn mafma_rnd_exp9() {
    assert_matches("mafma_rnd_exp9");
}

/// `shaders.random.conditionals.fragment.40`: productions `Mk@AddA`,
/// `Op@AddB`; with the gate off 12 words against Mesa's 11. Shape MAOB, step
/// FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA` with `Op@AddB`); pinned by refusals_pinned"]
fn maob_rnd_cond40() {
    assert_matches("maob_rnd_cond40");
}

/// `shaders.random.basic_expression.fragment.1`: productions `Mk@AddA`,
/// `Mk@NegSrc`, `Op@AddB`; with the gate off 16 words against Mesa's 14.
/// Shape MAOB, step FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@AddA`, `Mk@NegSrc`, `Op@AddB`); pinned by refusals_pinned"]
fn maob_rnd_expr1() {
    assert_matches("maob_rnd_expr1");
}

/// `shaders.operator.binary_operator.div.mediump_float_vec3_fragment`:
/// `float / vec3`: production `Mk@MulB` (the reciprocals' `vec2` second in
/// the product); byte-equal with the gate off. Shape MB, step FO1
/// (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@MulB`); pinned by refusals_pinned"]
fn mb_div_float_vec3() {
    assert_matches("mb_div_float_vec3");
}

/// `shaders.operator.binary_operator.div.mediump_float_vec4_fragment`:
/// `float / vec4`: production `Mk@MulB`; byte-equal with the gate off. Shape
/// MB, step FO1 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@MulB`); pinned by refusals_pinned"]
fn mb_div_float_vec4() {
    assert_matches("mb_div_float_vec4");
}

/// `fragment_ops.interaction.basic_shader.45`: `e.bgar * vec4(d, c, b, a)`:
/// production `Mk@MulB`; with the gate off 10 words against Mesa's 9. Shape
/// MB, step FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@MulB`); pinned by refusals_pinned"]
fn mb_inter_45() {
    assert_matches("mb_inter_45");
}

/// `shaders.matrix.div.uniform_mediump_mat3_mat3_fragment`: `mat3 / mat3` of
/// uniforms: productions `Mk@MulB`, `Mk@FmaB`; byte-equal with the gate off.
/// Shape MF, step FO1 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@MulB` with `Mk@FmaB`); pinned by refusals_pinned"]
fn mbf_matdiv_mat3() {
    assert_matches("mbf_matdiv_mat3");
}

/// `shaders.operator.common_functions.mix.mediump_vec3_fragment`: `mix(vec3,
/// vec3, vec3)`: production `Mk@FmaB`; with the gate off 27 words against
/// Mesa's 26. Shape MF, step FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@FmaB`); pinned by refusals_pinned"]
fn mbf_mix_vec3() {
    assert_matches("mbf_mix_vec3");
}

/// `shaders.random.basic_expression.fragment.51`: production `Mk@FmaB`; with
/// the gate off 18 words against Mesa's 17. Shape MF, step FO2
/// (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@FmaB`); pinned by refusals_pinned"]
fn mbf_rnd_expr51() {
    assert_matches("mbf_rnd_expr51");
}

/// `shaders.operator.geometric.cross.highp_vec3_fragment`: productions
/// `Mk@NegSrc`, `Neg@FmaC`; with the gate off it stops at `MixedPrecision`.
/// Shape NF, step FO4 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@NegSrc` with `Neg@FmaC`); pinned by refusals_pinned"]
fn nf_cross_highp() {
    assert_matches("nf_cross_highp");
}

/// `shaders.random.basic_expression.fragment.40`: production `Neg@FmaC`: a
/// negation as an FMA's addend; with the gate off 17 words, other words than
/// Mesa's. Shape NF, step FO2 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Neg@FmaC`); pinned by refusals_pinned"]
fn nf_rnd_expr40() {
    assert_matches("nf_rnd_expr40");
}

/// `shaders.matrix.sub.const_mediump_mat2_float_fragment`: a constant `mat2`
/// minus a lane: production `Splat@NegSrc`; with the gate off 13 words
/// against Mesa's 11. Shape NS, step FO3 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Splat@NegSrc`); pinned by refusals_pinned"]
fn ns_matsub_const_mat2() {
    assert_matches("ns_matsub_const_mat2");
}

/// `shaders.matrix.sub.const_mediump_mat3_float_fragment`: a constant `mat3`
/// minus a lane: productions `Splat@NegSrc`, `Op@AddB`; with the gate off 13
/// words against Mesa's 14. Shape NS, step FO3 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Splat@NegSrc` with `Op@AddB`); pinned by refusals_pinned"]
fn ns_matsub_const_mat3() {
    assert_matches("ns_matsub_const_mat3");
}

/// `shaders.random.basic_expression.fragment.64`: production `Mk@NegSrc`;
/// byte-equal with the gate off. Shape NS, step FO1 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Mk@NegSrc`); pinned by refusals_pinned"]
fn ns_rnd_expr64() {
    assert_matches("ns_rnd_expr64");
}

/// `shaders.matrix.add.uniform_highp_mat3_mat3_fragment`: `highp mat3 +
/// mat3` of uniforms: production `Op@AddB`; with the gate off it stops at
/// `MixedPrecision`. Shape OB, step FO4 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Op@AddB`); pinned by refusals_pinned"]
fn ob_matadd_highp_mat3() {
    assert_matches("ob_matadd_highp_mat3");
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
#[ignore = "refused (FsOperandForm: `Op@AddB`); pinned by refusals_pinned"]
fn ob_rnd_expr0() {
    assert_matches("ob_rnd_expr0");
}

/// `shaders.operator.binary_operator.add.mediump_float_vec4_fragment`:
/// `float + vec4`: production `Splat@AddA`; byte-equal with the gate off.
/// Shape SA, step FO1 (`nir_fs.rs:15454`).
#[test]
#[ignore = "refused (FsOperandForm: `Splat@AddA`); pinned by refusals_pinned"]
fn sa_add_float_vec4() {
    assert_matches("sa_add_float_vec4");
}

/// `shaders.random.texture.fragment.112`: `l - vec4(k, 2.0, c, j) + i` then
/// products: two varyings' lanes taken apart by `vector_mates` with two
/// loads (`two_loads && pr.apart`). Shape TV, step FO8 (`nir_fs.rs:15344`).
/// It compiles at 877ee2aee (no row ran this file before), in
/// 19 fragment words to Mesa's 20: the pair is converted unswapped, its
/// lanes are negated apart, and the constants are added later than Mesa's
/// two `FADD_IMM`.
#[test]
#[ignore = "differs: conversion order, lanes negated apart, constants added late (19 words, Mesa 20); pinned by refusals_pinned"]
fn two_rnd_tex112() {
    assert_matches("two_rnd_tex112");
}

/// `shaders.operator.exponential.exp2.mediump_vec4_fragment`:
/// `exp2(v_in0.yzwx)`: the `Fexp2` pair's varying lanes are not one aligned
/// pair. Shape X2, step FO9 (`nir_fs.rs:12579`).
#[test]
#[ignore = "refused (FsOperandForm: `Fexp2` of lanes that are no aligned pair); pinned by refusals_pinned"]
fn x2_exp2_vec4() {
    assert_matches("x2_exp2_vec4");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fsopform_")?.strip_suffix(".expect.json").map(str::to_string))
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
/// the trace is the reference's own (`deqp_ref.sh` names it after the
/// prefix), `vs.position` and `fs.fragment` have 64-bit hex words, and
/// `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = FS_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_fsopform_* reference");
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

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_fsopform_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fsopform_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fsopform_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_fsopform_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fsopform_{name}"));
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
