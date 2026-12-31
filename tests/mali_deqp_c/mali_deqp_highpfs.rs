// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_highpfs_*` (plan #387, item
//! highpfs-refs, `docs/notes/mali-highpfs-lowering.md`): the four groups of
//! train 1/2 steps that only the notes describe, the highp fragment shapes
//! (`hp_*`, arith steps 1a/1b/3 at highp), step 4a's pair trees (`pt_*`,
//! mediump `+ - *`, their assignments and `min max clamp`), the
//! `mat4_pair_unread` siblings (`m4_*`) and the `load_mat3` siblings (`l3_*`)
//! of `docs/notes/mali-deqp-irindex.md` 5.2 and 5.3. Each is the dEQP-GLES2
//! case its `.license` names, its sources generated through the dEQP
//! template (VK-GL-CTS 93bca01) as the note says, drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_highpfs_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other
//! words than Mesa's) keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering step
//! that lifts one moves it to [`LOWERED`] or [`DIFFERS`], drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count the note quotes ([`FS_WORDS`]).
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_highpfs::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that compile byte-equal at the tip, without the
/// `deqp_highpfs_` prefix (the pair-tree forms step 4a already covers).
/// `pt_clamp_vec3`, `pt_min_vec3` and `pt_min_vec3_float` since plan #387
/// mali-train-3c (opform O4, the note's step PT1's `min`/`max`/`clamp`).
const LOWERED: &[&str] = &[
    "pt_add_assign_vec3",
    "pt_add_vec3",
    "pt_mul_float_vec4",
    "pt_sub_assign_vec3",
    "pt_sub_vec3",
    "pt_clamp_vec3",
    "pt_min_vec3",
    "pt_min_vec3_float",
    /* plan #387 mali-train-5a, step FC-R1: `(0.0, computed lane)` as an
     * operand (nir_fs.rs `const_then_lane`), products of unaligned varying
     * lanes apart (`split_product`) */
    "pt_add_float_vec2",
    "pt_add_vec2",
    "pt_mul_assign_vec3",
    "pt_mul_vec3",
    /* plan #387 mali-train-5a, step FC-R2: the lanes of a vector operation on
     * a swizzled varying paired as nir_opt_vectorize pairs them, or each alone
     * (nir_fs.rs `vector_mates`) */
    "pt_add_vec3_float",
    "pt_add_vec4",
    "pt_add_vec4_float",
    "pt_max_vec4",
    "pt_mul_vec4",
    "pt_mul_assign_vec3_float",
    "pt_mul_vec3_float",
    /* plan #402 lower-fraglane: `mod` of highp lanes, its `ffma` taken into
     * the highp island with the negation on the first factor (nir_fs.rs
     * `walk_nodes`) */
    "hp_mod_vec3",
    "hp_mod_vec3_float",
    /* plan #402 lower-mixprec-old: `sin`, `cos`, `log2` and `pow`'s `exp2`
     * of highp lanes, operations of the highp island (nir_fs/fold.rs
     * `hp32_op`, `Fs::hp_pow32_of`), narrowed where the mediump variable
     * takes them */
    "hp_cos_vec3",
    "hp_log2_vec3",
    "hp_log_vec3",
    "hp_pow_vec3",
    "hp_sin_vec2",
    "hp_sin_vec3",
    "hp_sin_vec4",
    "hp_tan_vec3",
    /* fsdiff-other: a `mat3` column the link packed across two slots is
     * converted per slot pair and its x and y paired across the two
     * conversions, and `all(lessThanEqual(diff, vec3(eps)))` folds to one
     * compare of an `fmax` tree (nir_fs/vector16.rs `straddle16`,
     * `fold_fge_and16`) */
    "l3_float_to_mat3_vs",
    "l3_mat3_to_mat3_vs",
    "l3_vec3x3_to_mat3_fs",
    "l3_vec3x3_to_mat3_vs",
    /* plan #494 fix-fsopform-twins: byte-equal since fix-fsopform-admit's
     * measure; its test no longer ignored (cdf62204b) */
    "pt_sub_float_vec4",
    /* plan #336 diff-row7: a `mat3` varying's loads and conversions all at
     * the global's copy (`out0 = mat2(in0)`), each slot pair at its first
     * read through a parameter (`func(in0)`) (nir_fs/vector16.rs
     * `convert_inputs16`, `Fs::var_to_global`) */
    "l3_float_mat3_fs",
    "l3_mat3_to_mat2_fs",
    /* plan #336 mat3mat4-zlane: a column's z and the constructor's 0.0 are
     * one `vec2` operand of the column's `.zw` (`U16_TO_U32`), the lanes of
     * one vector operation paired whatever their sources (nir_fs/vector16.rs
     * `lane_const16`) */
    "l3_mat3_to_mat4_fs",
    "hp_exp2_float",
];

/// The references that compile with other words than Mesa's (hazards):
/// since plan #402's fix-irindex, the `load_mat3` siblings (`l3_*`, they
/// were `Defect(IrIndex)`): a load only the second lane of a two-lane
/// conversion reads stands before it (nir_fs.rs `move_loads`,
/// `select_highp`'s load scans), and Mesa converts each load's lanes apart
/// (`mali-deqp-irindex.md` 5.3). The mediump `vec3 * float` products (step
/// PT3) are byte-equal since plan #387 mali-train-5a ([`LOWERED`]).
/// `l3_mat3_to_mat2_fs` and `l3_float_mat3_fs` since plan #336 diff-row7
/// ([`LOWERED`]); `l3_mat3_to_mat4_fs` since plan #336 mat3mat4-zlane
/// ([`LOWERED`]). None is left.
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] =
    &["hp_exp2_vec2", "hp_exp_float", "hp_exp_vec3", "m4_add_lowp_float", "m4_mul_float", "m4_sub_float"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("hp_cos_vec3", 39),
    ("hp_exp2_float", 12),
    ("hp_exp2_vec2", 18),
    ("hp_exp_float", 13),
    ("hp_exp_vec3", 25),
    ("hp_log2_vec3", 25),
    ("hp_log_vec3", 30),
    ("hp_mod_vec3", 28),
    ("hp_mod_vec3_float", 23),
    ("hp_pow_vec3", 35),
    ("hp_sign_vec3", 21),
    ("hp_sin_vec2", 29),
    ("hp_sin_vec3", 39),
    ("hp_sin_vec4", 52),
    ("hp_smoothstep_float_float_vec3", 32),
    ("hp_smoothstep_vec3", 35),
    ("hp_tan_vec3", 54),
    ("l3_float_mat3_fs", 29),
    ("l3_float_to_mat3_vs", 30),
    ("l3_mat3_to_mat2_fs", 20),
    ("l3_mat3_to_mat3_vs", 30),
    ("l3_mat3_to_mat4_fs", 41),
    ("l3_vec3x3_to_mat3_fs", 30),
    ("l3_vec3x3_to_mat3_vs", 30),
    ("m4_add_lowp_float", 37),
    ("m4_mul_float", 31),
    ("m4_postdec", 48),
    ("m4_postinc", 48),
    ("m4_sub_float", 37),
    ("pt_add_assign_vec3", 20),
    ("pt_add_float_vec2", 13),
    ("pt_add_vec2", 15),
    ("pt_add_vec3", 17),
    ("pt_add_vec3_float", 13),
    ("pt_add_vec4", 17),
    ("pt_add_vec4_float", 14),
    ("pt_clamp_vec2_float_float", 19),
    ("pt_clamp_vec3", 26),
    ("pt_max_vec4", 22),
    ("pt_min_vec3", 20),
    ("pt_min_vec3_float", 15),
    ("pt_mul_assign_vec3", 20),
    ("pt_mul_assign_vec3_float", 15),
    ("pt_mul_float_vec4", 15),
    ("pt_mul_vec3", 17),
    ("pt_mul_vec3_float", 13),
    ("pt_mul_vec4", 17),
    ("pt_sub_assign_vec3", 20),
    ("pt_sub_float_vec4", 15),
    ("pt_sub_vec3", 17),
];

/// `dEQP-GLES2.functional.shaders.operator.angle_and_trigonometry.cos.highp_vec3_fragment` (step HF1).
#[test]
fn hp_cos_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_cos_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.exp2.highp_float_fragment` (step HF2).
#[test]
fn hp_exp2_float() {
    mali_ref::assert_matches("deqp_highpfs_hp_exp2_float");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.exp2.highp_vec2_fragment` (step HF2).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn hp_exp2_vec2() {
    mali_ref::assert_matches("deqp_highpfs_hp_exp2_vec2");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.exp.highp_float_fragment` (step HF1).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn hp_exp_float() {
    mali_ref::assert_matches("deqp_highpfs_hp_exp_float");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.exp.highp_vec3_fragment` (step HF1).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn hp_exp_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_exp_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.log2.highp_vec3_fragment` (step HF1).
#[test]
fn hp_log2_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_log2_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.log.highp_vec3_fragment` (step HF1).
#[test]
fn hp_log_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_log_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.mod.highp_vec3_fragment` (step HF2).
#[test]
fn hp_mod_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_mod_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.mod.highp_vec3_float_fragment` (step HF2).
#[test]
fn hp_mod_vec3_float() {
    mali_ref::assert_matches("deqp_highpfs_hp_mod_vec3_float");
}

/// `dEQP-GLES2.functional.shaders.operator.exponential.pow.highp_vec3_fragment` (step HF1).
#[test]
fn hp_pow_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_pow_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.sign.highp_vec3_fragment` (step HF1).
#[test]
fn hp_sign_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_sign_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.angle_and_trigonometry.sin.highp_vec2_fragment` (step HF1).
#[test]
fn hp_sin_vec2() {
    mali_ref::assert_matches("deqp_highpfs_hp_sin_vec2");
}

/// `dEQP-GLES2.functional.shaders.operator.angle_and_trigonometry.sin.highp_vec3_fragment` (step HF1).
#[test]
fn hp_sin_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_sin_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.angle_and_trigonometry.sin.highp_vec4_fragment` (step HF1).
#[test]
fn hp_sin_vec4() {
    mali_ref::assert_matches("deqp_highpfs_hp_sin_vec4");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.smoothstep.highp_float_vec3_fragment` (step HF2).
#[test]
fn hp_smoothstep_float_float_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_smoothstep_float_float_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.smoothstep.highp_vec3_fragment` (step HF2).
#[test]
fn hp_smoothstep_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_smoothstep_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.angle_and_trigonometry.tan.highp_vec3_fragment` (step HF1).
#[test]
fn hp_tan_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_tan_vec3");
}

/// `dEQP-GLES2.functional.shaders.functions.datatypes.float_mat3_fragment` (step L3).
#[test]
fn l3_float_mat3_fs() {
    mali_ref::assert_matches("deqp_highpfs_l3_float_mat3_fs");
}

/// `dEQP-GLES2.functional.shaders.conversions.scalar_to_matrix.float_to_mat3_vertex` (step L3).
#[test]
fn l3_float_to_mat3_vs() {
    mali_ref::assert_matches("deqp_highpfs_l3_float_to_mat3_vs");
}

/// `dEQP-GLES2.functional.shaders.conversions.matrix_to_matrix.mat3_to_mat2_fragment` (step L3).
#[test]
fn l3_mat3_to_mat2_fs() {
    mali_ref::assert_matches("deqp_highpfs_l3_mat3_to_mat2_fs");
}

/// `dEQP-GLES2.functional.shaders.conversions.matrix_to_matrix.mat3_to_mat3_vertex` (step L3).
#[test]
fn l3_mat3_to_mat3_vs() {
    mali_ref::assert_matches("deqp_highpfs_l3_mat3_to_mat3_vs");
}

/// `dEQP-GLES2.functional.shaders.conversions.matrix_to_matrix.mat3_to_mat4_fragment` (step L3).
#[test]
fn l3_mat3_to_mat4_fs() {
    mali_ref::assert_matches("deqp_highpfs_l3_mat3_to_mat4_fs");
}

/// `dEQP-GLES2.functional.shaders.conversions.matrix_combine.vec3_vec3_vec3_to_mat3_fragment` (step L3).
#[test]
fn l3_vec3x3_to_mat3_fs() {
    mali_ref::assert_matches("deqp_highpfs_l3_vec3x3_to_mat3_fs");
}

/// `dEQP-GLES2.functional.shaders.conversions.matrix_combine.vec3_vec3_vec3_to_mat3_vertex` (step L3).
#[test]
fn l3_vec3x3_to_mat3_vs() {
    mali_ref::assert_matches("deqp_highpfs_l3_vec3x3_to_mat3_vs");
}

/// `dEQP-GLES2.functional.shaders.matrix.add.dynamic_lowp_mat4_float_fragment` (step M4).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn m4_add_lowp_float() {
    mali_ref::assert_matches("deqp_highpfs_m4_add_lowp_float");
}

/// `dEQP-GLES2.functional.shaders.matrix.mul.dynamic_mediump_mat4_float_fragment` (step M4; constprod K8 factored, then `Defect(LaneCycle)`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn m4_mul_float() {
    mali_ref::assert_matches("deqp_highpfs_m4_mul_float");
}

/// `dEQP-GLES2.functional.shaders.matrix.post_decrement.dynamic_mediump_mat4_fragment` (step M4).
#[test]
fn m4_postdec() {
    mali_ref::assert_matches("deqp_highpfs_m4_postdec");
}

/// `dEQP-GLES2.functional.shaders.matrix.post_increment.dynamic_mediump_mat4_fragment` (step M4).
#[test]
fn m4_postinc() {
    mali_ref::assert_matches("deqp_highpfs_m4_postinc");
}

/// `dEQP-GLES2.functional.shaders.matrix.sub.dynamic_mediump_mat4_float_fragment` (step M4).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn m4_sub_float() {
    mali_ref::assert_matches("deqp_highpfs_m4_sub_float");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add_assign_effect.mediump_vec3_fragment` (step PT0).
#[test]
fn pt_add_assign_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_assign_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add.mediump_float_vec2_fragment` (step PT2).
#[test]
fn pt_add_float_vec2() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_float_vec2");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add.mediump_vec2_fragment` (step PT2).
#[test]
fn pt_add_vec2() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_vec2");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add.mediump_vec3_fragment` (step PT0).
#[test]
fn pt_add_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add.mediump_vec3_float_fragment` (step PT1).
#[test]
fn pt_add_vec3_float() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_vec3_float");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add.mediump_vec4_fragment` (step PT2).
#[test]
fn pt_add_vec4() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_vec4");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.add.mediump_vec4_float_fragment` (step PT2).
#[test]
fn pt_add_vec4_float() {
    mali_ref::assert_matches("deqp_highpfs_pt_add_vec4_float");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.clamp.mediump_vec2_float_fragment` (step PT2).
#[test]
fn pt_clamp_vec2_float_float() {
    mali_ref::assert_matches("deqp_highpfs_pt_clamp_vec2_float_float");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.clamp.mediump_vec3_fragment` (step PT1).
#[test]
fn pt_clamp_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_clamp_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.max.mediump_vec4_fragment` (step PT2).
#[test]
fn pt_max_vec4() {
    mali_ref::assert_matches("deqp_highpfs_pt_max_vec4");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.min.mediump_vec3_fragment` (step PT1).
#[test]
fn pt_min_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_min_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.min.mediump_vec3_float_fragment` (step PT1).
#[test]
fn pt_min_vec3_float() {
    mali_ref::assert_matches("deqp_highpfs_pt_min_vec3_float");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.mul_assign_effect.mediump_vec3_fragment` (step PT1).
#[test]
fn pt_mul_assign_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_mul_assign_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.mul_assign_effect.mediump_vec3_float_fragment` (step PT3).
#[test]
fn pt_mul_assign_vec3_float() {
    mali_ref::assert_matches("deqp_highpfs_pt_mul_assign_vec3_float");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.mul.mediump_float_vec4_fragment` (step PT0).
#[test]
fn pt_mul_float_vec4() {
    mali_ref::assert_matches("deqp_highpfs_pt_mul_float_vec4");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.mul.mediump_vec3_fragment` (step PT1).
#[test]
fn pt_mul_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_mul_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.mul.mediump_vec3_float_fragment` (step PT3).
#[test]
fn pt_mul_vec3_float() {
    mali_ref::assert_matches("deqp_highpfs_pt_mul_vec3_float");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.mul.mediump_vec4_fragment` (step PT2).
#[test]
fn pt_mul_vec4() {
    mali_ref::assert_matches("deqp_highpfs_pt_mul_vec4");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.sub_assign_effect.mediump_vec3_fragment` (step PT0).
#[test]
fn pt_sub_assign_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_sub_assign_vec3");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.sub.mediump_float_vec4_fragment` (step PT1).
#[test]
fn pt_sub_float_vec4() {
    mali_ref::assert_matches("deqp_highpfs_pt_sub_float_vec4");
}

/// `dEQP-GLES2.functional.shaders.operator.binary_operator.sub.mediump_vec3_fragment` (step PT0).
#[test]
fn pt_sub_vec3() {
    mali_ref::assert_matches("deqp_highpfs_pt_sub_vec3");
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
        let r = mali_ref::Reference::load(&format!("deqp_highpfs_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_highpfs_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_highpfs_{name}.trace"));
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

/// The contract of every `deqp_highpfs_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_highpfs_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
