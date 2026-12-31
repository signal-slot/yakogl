// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intval3_*` (plan #387, item
//! intval3-ref, `docs/notes/mali-deqp-intval3.md`): one or two dEQP-GLES2
//! pairs per shape of the must-pass cases whose first refusal is
//! `an integer or boolean value` at `3497799a` (206 cases, all fragment
//! shaders, HOST-ONLY count) that no `deqp_intval_*` reference covers.
//! `tests/mali_ref` does the compare. Every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (`drm_shim_ref.sh run ...
//! --uniform-values` on Mesa 26.2.1's G610 drm-shim; the command is in the
//! note), the pair verbatim from the case's `.qpa`.
//!
//! `rsg_sconv55_fs` is byte-equal since its dead `bvec4` local is left out
//! of the walk (`nir_fs.rs` `ir_live`); the [`LOWERED`] rest since the
//! intval-rest steps (M1, plan #367's `&&` of a shared first operand, then
//! report-draft-2's `||`, `inot` of
//! `fneu`, an int's `-1` and `* -1`, `bool(uniform float)`). The old walks
//! refuse every other reference or give other words. `contract` checks every
//! `deqp_intval3_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and
//! every other one compiles or is refused as a gap, never a back-end defect
//! or a panic. The lowering step that lifts one moves it to [`LOWERED`]
//! (byte-equal) or [`DIFFERS`] (compiles with other words than Mesa's) in the
//! same commit, drops its `#[ignore]` and updates the note.
//! `references_parse` checks every file: the pair is there, each region's
//! words are 64-bit hex, the trace is the reference's own, and the fragment
//! program has the word count the note quotes ([`FS_WORDS`]).
//!
//! `reslib_const_int_vs`, `rsg_condcomb80_fs` and `rsg_sconv55_fs` get part
//! of their result from Mesa's link (a constant varying moved into the
//! fragment shader's FAU, or every varying dead): `mali_ref` runs the GL
//! core's link, which may not reach the same program (`tests/mali_ref`'s
//! module comment). They are checked like the rest until a lowering says;
//! `reslib_const_int_vs` is byte-equal through that link since plan #377
//! item lower-intval-fs-rest.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_intval3::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_intval3_` prefix: each has a byte-compare test below.
const LOWERED: &[&str] = &[
    "opfs_logical_and_bool",
    "opfs_not_equal_int_highp",
    "opfs_notequal_ivec3_mediump",
    "reslib_func_bool_fs",
    "reslib_inout_int_fs",
    "reslib_int_to_bool_fs",
    "reslib_ivec4_to_bvec4_fs",
    "rsg_sconv55_fs",
    /* plan #402 item lower-fsint: `iadd(x, -1)` of a run-time int */
    "opfs_post_decrement_effect_ivec2_highp",
    "opfs_pre_decrement_result_int_mediump",
    /* plan #377 item report-draft-2: `bool(uniform float)` */
    "rsg_sconv72_fs",
    /* plan #377 item lower-intval-fs-rest: the highp `step`'s fp32
     * compares into the mediump colour, and `isOk` of the link's constant
     * varying (one constant in opposite places of `FCMP_AND`) */
    "opfs_step_vec3_highp",
    "reslib_const_int_vs",
    /* plan #387 mali-train-fsunires, step FR1: `vec2(b, -3.5)` of a uniform
     * half and a constant first in a sum, and the other word's `fmul(#a,
     * fmul(b, #c))` reassociated on the pair (nir_opt_algebraic.py:2406,
     * nir_fs.rs `walk_nodes`) */
    "rsg_swizzle12_fs",
    /* plan #402 item lower-fsint3: `RES && isOk(..)`'s `bcsel(a, b, a)`
     * as the masks' `iand`, the two outputs' selects apart */
    "cond_compound_fs",
];

/// The references that compile with other words than Mesa's.
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &[
    /* past the `&&` (lower-fsint3): `in0 - 2.0*in0 < 0.0` is Mesa's
     * `in0 < in0 + in0` (`FADD.v2f16 r1, r0.h00, r0.h00`, `FCMP_OR.v2f16.lt
     * r1, r0.h00, r1^.h00`), not lowered */
    "cond_complex_fs",
];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "cond_complex_fs",
    "idx_tmp_vec3_dynwrite_fs",
    "opfs_step_float_vec2_mediump",
    "rsg_cond12_fs",
    "rsg_condcomb80_fs",
    "rsg_exp76_fs",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included), as the note's
/// section 3 quotes them.
const FS_WORDS: &[(&str, usize)] = &[
    ("cond_complex_fs", 25),
    ("cond_compound_fs", 22),
    ("idx_tmp_vec3_dynwrite_fs", 77),
    ("opfs_logical_and_bool", 12),
    ("opfs_not_equal_int_highp", 11),
    ("opfs_notequal_ivec3_mediump", 20),
    ("opfs_post_decrement_effect_ivec2_highp", 17),
    ("opfs_pre_decrement_result_int_mediump", 13),
    ("opfs_sequence_bool_vec2_mediump", 25),
    ("opfs_step_float_vec2_mediump", 16),
    ("opfs_step_vec3_highp", 16),
    ("reslib_const_int_vs", 14),
    ("reslib_func_bool_fs", 13),
    ("reslib_inout_int_fs", 15),
    ("reslib_int_to_bool_fs", 15),
    ("reslib_ivec4_to_bvec4_fs", 28),
    ("rsg_cond12_fs", 31),
    ("rsg_condcomb80_fs", 7),
    ("rsg_exp76_fs", 27),
    ("rsg_sconv55_fs", 9),
    ("rsg_sconv72_fs", 7),
    ("rsg_swizzle12_fs", 11),
];

/// `shaders.conditionals.if.complex_condition_fragment`: `false || a && b`
/// of two fp16 compares, `LSHIFT_AND.v2i16`, the `if` as `MUX.v2i16`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn cond_complex_fs() {
    mali_ref::assert_matches("deqp_intval3_cond_complex_fs");
}

/// `shaders.conditionals.if.compound_statement_fragment`: a one-armed `if`
/// on an fp16 compare writing two outputs, `RES && isOk(...)`.
#[test]
fn cond_compound_fs() {
    mali_ref::assert_matches("deqp_intval3_cond_compound_fs");
}

/// `shaders.indexing.tmp_array.vec3_dynamic_write_static_read_fragment`: a
/// local array written at `uniform int` indices, `ICMP_OR.s32.lt` against
/// the lane constants and a `MUX`/`CSEL` select per element.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn idx_tmp_vec3_dynwrite_fs() {
    mali_ref::assert_matches("deqp_intval3_idx_tmp_vec3_dynwrite_fs");
}

/// `shaders.operator.binary_operator.logical_and.bool_fragment`: `&&` of two
/// `> 0.0` compares is `FMIN.v2f16` and one `FCMP_OR.v2f16.lt.f1`
/// (`iand(flt(a, b), flt(a, c))`, nir_opt_algebraic.py:1157; `nir_fs.rs`
/// `and_masks`, plan #367 lower-train-2 INT_VALUE ideas).
#[test]
fn opfs_logical_and_bool() {
    mali_ref::assert_matches("deqp_intval3_opfs_logical_and_bool");
}

/// `shaders.operator.binary_operator.not_equal.highp_int_fragment`:
/// `ICMP_OR.u32.ne.m1` of two run-time ints.
#[test]
fn opfs_not_equal_int_highp() {
    mali_ref::assert_matches("deqp_intval3_opfs_not_equal_int_highp");
}

/// `shaders.operator.int_compare.notEqual.mediump_ivec3_fragment`:
/// `notEqual` per lane, `vec3(bvec3)` as `MUX.v2i16`.
#[test]
fn opfs_notequal_ivec3_mediump() {
    mali_ref::assert_matches("deqp_intval3_opfs_notequal_ivec3_mediump");
}

/// `shaders.operator.unary_operator.post_decrement_effect.highp_ivec2_fragment`:
/// `res--` is `IADD_IMM.i32 #0xFFFFFFFF` per lane.
#[test]
fn opfs_post_decrement_effect_ivec2_highp() {
    mali_ref::assert_matches("deqp_intval3_opfs_post_decrement_effect_ivec2_highp");
}

/// `shaders.operator.unary_operator.pre_decrement_result.mediump_int_fragment`:
/// `--in0` of a mediump int.
#[test]
fn opfs_pre_decrement_result_int_mediump() {
    mali_ref::assert_matches("deqp_intval3_opfs_pre_decrement_result_int_mediump");
}

/// `shaders.operator.sequence.no_side_effects.mediump_bool_vec2_fragment`:
/// `vec2(bool)` as an fp16 `.f1` compare, `F16_TO_S32` and `S32_TO_F32`.
#[test]
fn opfs_sequence_bool_vec2_mediump() {
    mali_ref::assert_matches("deqp_intval3_opfs_sequence_bool_vec2_mediump");
}

/// `shaders.operator.common_functions.step.mediump_float_vec2_fragment`:
/// `step` is `FCMP_OR.v2f16.ge.f1` (a 1.0/0.0 result): Mesa pairs the two
/// lanes' compares (`v_in0.z` in both, `v_in1.yx` one aligned pair), which
/// the colour's pair graph does not draw (`nir_fs.rs` `fp16_cmp_pairs`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn opfs_step_float_vec2_mediump() {
    mali_ref::assert_matches("deqp_intval3_opfs_step_float_vec2_mediump");
}

/// `shaders.operator.common_functions.step.highp_vec3_fragment`: `step` at
/// highp is `FCMP_OR.f32.ge.m1` and a `MUX.v2i16` to 1.0/0.0; the link
/// keeps the varyings' lanes read (`.v3` stores, a `.v2` load first).
#[test]
fn opfs_step_vec3_highp() {
    mali_ref::assert_matches("deqp_intval3_opfs_step_vec3_highp");
}

/// `shaders.constants.int_0_vertex`: the int `isOk` of a constant varying,
/// which Mesa's link moves into the FAU (no varying program).
#[test]
fn reslib_const_int_vs() {
    mali_ref::assert_matches("deqp_intval3_reslib_const_int_vs");
}

/// `shaders.functions.datatypes.bool_bool_fragment`: `!bool(v)` is
/// `FCMP_OR.v2f16.eq`, compared with a `uniform bool` by `ICMP_OR.v2u16.eq`.
#[test]
fn reslib_func_bool_fs() {
    mali_ref::assert_matches("deqp_intval3_reslib_func_bool_fs");
}

/// `shaders.functions.qualifiers.inout_int_fragment`: an `inout int`
/// negated, `ISUB.s32 0, x`, compared with a `uniform int`.
#[test]
fn reslib_inout_int_fs() {
    mali_ref::assert_matches("deqp_intval3_reslib_inout_int_fs");
}

/// `shaders.conversions.scalar_to_scalar.int_to_bool_fragment`: `bool(int)`
/// is `ICMP_OR.u32.ne 0`, compared with a `uniform bool` word.
#[test]
fn reslib_int_to_bool_fs() {
    mali_ref::assert_matches("deqp_intval3_reslib_int_to_bool_fs");
}

/// `shaders.conversions.vector_to_vector.ivec4_to_bvec4_fragment`: four
/// `bool(int)` compared with a `uniform bvec4`, `ICMP_AND` and `LSHIFT_AND`.
#[test]
fn reslib_ivec4_to_bvec4_fs() {
    mali_ref::assert_matches("deqp_intval3_reslib_ivec4_to_bvec4_fs");
}

/// `shaders.random.conditionals.fragment.12`: an `if` on `ivec2` uniform
/// arithmetic `!=`, `ICMP_OR.u32.ne` chained and `CSEL.u32.eq` per lane.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn rsg_cond12_fs() {
    mali_ref::assert_matches("deqp_intval3_rsg_cond12_fs");
}

/// `shaders.random.conditionals.combined.80`: `d != d` of a `uniform ivec4`
/// folds to false; the colour is the FAU's constants.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rsg_condcomb80_fs() {
    mali_ref::assert_matches("deqp_intval3_rsg_condcomb80_fs");
}

/// `shaders.random.exponential.fragment.76`: a dead `int(varying)` and
/// `exp2(float(uniform int))` as `LDEXP.f32 1.0, u`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rsg_exp76_fs() {
    mali_ref::assert_matches("deqp_intval3_rsg_exp76_fs");
}

/// `shaders.random.scalar_conversion.fragment.55`: `vec4(..., uniform int)`
/// is `S32_TO_F32` of the FAU word; the `bvec4` local is dead.
#[test]
fn rsg_sconv55_fs() {
    mali_ref::assert_matches("deqp_intval3_rsg_sconv55_fs");
}

/// `shaders.random.scalar_conversion.fragment.72`: `vec4(bool(uniform
/// float), ...)` is `FCMP_OR.v2f16.ne.f1` of the FAU word.
#[test]
fn rsg_sconv72_fs() {
    mali_ref::assert_matches("deqp_intval3_rsg_sconv72_fs");
}

/// `shaders.random.swizzle.fragment.12`: every int and bool value is a dead
/// global or folds; no integer op is left. Byte-equal since step FR1 of
/// docs/notes/mali-fsunires-lowering.md.
#[test]
fn rsg_swizzle12_fs() {
    mali_ref::assert_matches("deqp_intval3_rsg_swizzle12_fs");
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
        let r = mali_ref::Reference::load(&format!("deqp_intval3_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_intval3_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_intval3_{name}.trace"));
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

/// The contract of every `deqp_intval3_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_intval3_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
