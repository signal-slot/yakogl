// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_mixres_*` (plan #387, item
//! mixres-refs, `docs/notes/mali-mixres-lowering.md`): the shapes of the 84
//! dEQP-GLES2 cases whose first refusal is `MixedPrecision` ("a fragment
//! shader that mixes highp and mediump or lowp float values") on the host at
//! 7183f671 and, the same 84, at 0179615c (93 at 41be7d36) that no
//! `deqp_mixprec*_*`, `deqp_mixcol_*` or `deqp_t3gap_*` reference draws. Every pair is verbatim from the `.qpa` of
//! a host deqp-gles2 run (`tools/mali/deqp-host-measure.sh`), and every
//! reference was drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa
//! 26.2.1's G610 drm-shim, `--uniform-values`); `tools/mali/g310_check.sh`
//! gives the same words on the G310v2 for all of them. `tests/mali_ref` does
//! the compare.
//!
//! The four references the tip compiles byte-equal (`hp_mat3_add`,
//! `hp_mat4_sub`, `hp_mat2_div`, `hp_mat4_div`: the fp32 folds of
//! `acd108f9d`) are plain tests. A reference only the shader NIR path gives
//! Mesa's words ([`SNIR_LOWERED`]) has its test `#[ignore]`d on the old walks. `contract` checks every `deqp_mixres_*` reference on
//! disk (`mali_ref::assert_contract`): each of [`LOWERED`] stays byte-equal,
//! each of [`DIFFERS`] keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. When a lowering step
//! moves a reference, the same commit adds it to [`LOWERED`] or [`DIFFERS`],
//! drops its `#[ignore]` if it is byte-equal and updates the note.
//! [`references_parse`] checks that every file loads and that the fragment
//! word count matches the one the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_mixres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the compiler makes byte-equal, without the `deqp_mixres_`
/// prefix.
const LOWERED: &[&str] = &[
    "hp_fract_vec3",
    "hp_inout_param",
    /* plan #402 lower-mixprec-old (step MR2): the six transcendentals,
     * operations of the highp island (nir_fs/fold.rs `hp32_op`) */
    "hp_cos",
    "hp_log",
    "hp_log2",
    "hp_pow",
    "hp_sin",
    "hp_tan",
    "hp_mat2_div",
    "hp_mat2_mul",
    "hp_mat3_add",
    "hp_mat4_div",
    "hp_mat4_sub",
    "hp_seq_bvec4",
    "hp_seq_vec4",
    "hp_sqrt_float",
    "hp_sqrt_vec4",
    "hp_step",
    "rnd_block_store",
];

/// The references the old walks compile with other words than Mesa's.
/// `hp_distance`: Mesa's fragment program is `|in1 - in0|` (`sqrt(d * d)` folded to
/// `fabs`, `FADD.f32 r0.h0, r0^.abs, 0x0.neg`) where ours keeps `FMA`,
/// `FRSQ`, `FRCP`, and Mesa's vertex program stores only the one
/// difference lane (5 `vs.varying` words, ours 21).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["hp_distance"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Byte-equal on the shader NIR path only, a kept loop's pass counter left
/// out; the old walks compile other words.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] =
    &["hp_distance", "hp_loop_do_while_uniform", "hp_loop_for_uniform", "hp_loop_while_dynamic"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("hp_bin_eq_vec3", 13),
    ("hp_cos", 18),
    ("hp_distance", 10),
    ("hp_fract_vec3", 18),
    ("hp_inout_param", 13),
    ("hp_log", 16),
    ("hp_log2", 13),
    ("hp_loop_do_while_uniform", 18),
    ("hp_loop_for_uniform", 17),
    ("hp_loop_while_dynamic", 20),
    ("hp_lt_vec3", 16),
    ("hp_mat2_div", 7),
    ("hp_mat2_mul", 7),
    ("hp_mat3_add", 7),
    ("hp_mat4_div", 7),
    ("hp_mat4_sub", 7),
    ("hp_pow", 16),
    ("hp_seq_bvec4", 25),
    ("hp_seq_vec4", 21),
    ("hp_sin", 18),
    ("hp_sqrt_float", 12),
    ("hp_sqrt_vec4", 24),
    ("hp_step", 11),
    ("hp_tan", 23),
    ("rnd_block_store", 8),
    ("rnd_cond1", 14),
];

/// `in0 == in1` of two highp vec3s (`operator.binary_operator.equal.highp_vec3_fragment`,
/// step M2-4c): `FCMP_OR.f32` per lane, the three masks reduced.
#[test]
fn hp_bin_eq_vec3() {
    mali_ref::assert_matches("deqp_mixres_hp_bin_eq_vec3");
}

/// `cos(in0)` of a highp float (`operator.angle_and_trigonometry.cos.highp_float_fragment`,
/// step MR2): the fp32 `FSIN_TABLE`/`FCOS_TABLE` kernel, narrowed once.
#[test]
fn hp_cos() {
    mali_ref::assert_matches("deqp_mixres_hp_cos");
}

/// `distance(in0, in1)` of highp floats (`operator.geometric.distance.highp_float_fragment`,
/// step M2-4c): the fragment `FADD.f32` and `|x|`; Mesa's vertex program
/// is 5 `vs.varying` words.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles with other words than Mesa's")]
fn hp_distance() {
    mali_ref::assert_matches("deqp_mixres_hp_distance");
}

/// `fract(in0)` of a highp vec3 (`operator.common_functions.fract.highp_vec3_fragment`,
/// step M2-4c, lower-hpfract-vec3): every lane's `ffloor`, then every lane's
/// `fadd`, as NIR has them; the pressure schedule folds them per lane.
#[test]
fn hp_fract_vec3() {
    mali_ref::assert_matches("deqp_mixres_hp_fract_vec3");
}

/// An `inout highp float` parameter (`functions.qualifiers.inout_highp_float_fragment`,
/// step M2-4a, lower-mixprec2-4a): the parameter folds, the rest is fp16.
#[test]
fn hp_inout_param() {
    mali_ref::assert_matches("deqp_mixres_hp_inout_param");
}

/// `log(in0)` of a highp float (`operator.exponential.log.highp_float_fragment`,
/// step MR2): `FREXPE`, `FLOGD.f32` and two `FMA.f32`, narrowed once.
#[test]
fn hp_log() {
    mali_ref::assert_matches("deqp_mixres_hp_log");
}

/// `log2(in0)` of a highp float (`operator.exponential.log2.highp_float_fragment`, step MR2).
#[test]
fn hp_log2() {
    mali_ref::assert_matches("deqp_mixres_hp_log2");
}

/// A highp float accumulator in a `do while` loop of `ui_three` iterations
/// (`loops.do_while_uniform_iterations.basic_highp_float_fragment`, step MX3).
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn hp_loop_do_while_uniform() {
    mali_ref::assert_matches("deqp_mixres_hp_loop_do_while_uniform");
}

/// A highp float accumulator in a `for` loop of `ui_three` iterations
/// (`loops.for_uniform_iterations.basic_highp_float_fragment`, step MX3):
/// the counter `FADD.f32` and `FCMP_OR.f32.ge` against the uniform.
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn hp_loop_for_uniform() {
    mali_ref::assert_matches("deqp_mixres_hp_loop_for_uniform");
}

/// A highp float accumulator in a `while` loop of a varying-derived count
/// (`loops.while_dynamic_iterations.basic_highp_float_fragment`, step MX3).
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn hp_loop_while_dynamic() {
    mali_ref::assert_matches("deqp_mixres_hp_loop_while_dynamic");
}

/// `lessThan(in0, in1)` of highp vec3s (`operator.float_compare.lessThan.highp_vec3_fragment`, step M2-4c).
#[test]
fn hp_lt_vec3() {
    mali_ref::assert_matches("deqp_mixres_hp_lt_vec3");
}

/// `const highp mat2` divided by a `const highp mat2` (`matrix.div.const_highp_mat2_mat2_fragment`,
/// step M2-4b): a constant colour, two FAU words; folded at fp32 and rounded
/// once (FAU `3c003800`).
#[test]
fn hp_mat2_div() {
    mali_ref::assert_matches("deqp_mixres_hp_mat2_div");
}

/// `const highp mat2` times a `const highp mat2` (`matrix.mul.const_highp_mat2_mat2_fragment`,
/// step M2-4b): a constant colour, two FAU words.
#[test]
fn hp_mat2_mul() {
    mali_ref::assert_matches("deqp_mixres_hp_mat2_mul");
}

/// `const highp mat3` plus `const highp mat3` (`matrix.add.const_highp_mat3_mat3_fragment`,
/// step M2-4b): folded at fp32 and rounded once (FAU `3f9a40cd`).
#[test]
fn hp_mat3_add() {
    mali_ref::assert_matches("deqp_mixres_hp_mat3_add");
}

/// `const highp mat4` divided by a `const highp mat4` (`matrix.div.const_highp_mat4_mat4_fragment`, step M2-4b).
#[test]
fn hp_mat4_div() {
    mali_ref::assert_matches("deqp_mixres_hp_mat4_div");
}

/// `const highp mat4` minus `const highp mat4` (`matrix.sub.const_highp_mat4_mat4_fragment`, step M2-4b).
#[test]
fn hp_mat4_sub() {
    mali_ref::assert_matches("deqp_mixres_hp_mat4_sub");
}

/// `pow(in0, in1)` of highp floats (`operator.exponential.pow.highp_float_fragment`, step MR2).
#[test]
fn hp_pow() {
    mali_ref::assert_matches("deqp_mixres_hp_pow");
}

/// A highp vec4, ivec4 and bvec4 sequence with no side effects
/// (`operator.sequence.no_side_effects.highp_vec4_ivec4_bvec4_fragment`, step M2-4a).
#[test]
fn hp_seq_bvec4() {
    mali_ref::assert_matches("deqp_mixres_hp_seq_bvec4");
}

/// A highp vec4 sequence with no side effects
/// (`operator.sequence.no_side_effects.highp_vec4_fragment`, step M2-4a).
#[test]
fn hp_seq_vec4() {
    mali_ref::assert_matches("deqp_mixres_hp_seq_vec4");
}

/// `sin(in0)` of a highp float (`operator.angle_and_trigonometry.sin.highp_float_fragment`, step MR2).
#[test]
fn hp_sin() {
    mali_ref::assert_matches("deqp_mixres_hp_sin");
}

/// `sqrt(in0)` of a highp float (`operator.exponential.sqrt.highp_float_fragment`,
/// step M2-4c): `FRSQ.f32`, `FRCP.f32`, one narrowing.
#[test]
fn hp_sqrt_float() {
    mali_ref::assert_matches("deqp_mixres_hp_sqrt_float");
}

/// `sqrt(in0)` of a highp vec4 (`operator.exponential.sqrt.highp_vec4_fragment`, step M2-4c).
#[test]
fn hp_sqrt_vec4() {
    mali_ref::assert_matches("deqp_mixres_hp_sqrt_vec4");
}

/// `step(in0, in1)` of highp floats (`operator.common_functions.step.highp_float_fragment`,
/// step MR3): `FCMP_OR.f32.ge` of the fp32 varying lanes, the `MUX.v2i16`
/// to 1.0 or 0.0 at fp16.
#[test]
fn hp_step() {
    mali_ref::assert_matches("deqp_mixres_hp_step");
}

/// `tan(in0)` of a highp float (`operator.angle_and_trigonometry.tan.highp_float_fragment`,
/// step MR2): the sine and cosine tables, `FRCP.f32` and the product.
#[test]
fn hp_tan() {
    mali_ref::assert_matches("deqp_mixres_hp_tan");
}

/// An output store overwritten by a later store inside a bare block
/// (`fragment_ops.interaction.basic_shader.1`, step M2-1): its fp32
/// product of a mediump uniform and an int uniform leaves no words.
#[test]
fn rnd_block_store() {
    mali_ref::assert_matches("deqp_mixres_rnd_block_store");
}

/// A live fp32 sum of a mediump float uniform under `if` arms
/// (`shaders.random.conditionals.fragment.1`, step M2-2).
#[test]
fn rnd_cond1() {
    mali_ref::assert_matches("deqp_mixres_rnd_cond1");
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
        let r = mali_ref::Reference::load(&format!("deqp_mixres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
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

/// The contract of every `deqp_mixres_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_mixres_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
