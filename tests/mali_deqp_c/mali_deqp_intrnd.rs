// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intrnd_*` (plan #377, item
//! ref-intrnd): the dEQP-GLES2 `shaders.random.*` pairs whose first refusal
//! is `an integer or boolean value` (the measure's shape
//! `intval/random_mixed`), one pair per sub-shape of Mesa's fragment program
//! that the `deqp_intval3_rsg_*` references leave. `tests/mali_ref` does the
//! compare. Each pair is the case's, as VK-GL-CTS 93bca01's
//! `rsg::ProgramGenerator` writes it with the case's parameters and seed
//! (`es2fRandomShaderTests.cpp`), drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (`drm_shim_ref.sh run ... --uniform-values` on Mesa
//! 26.2.1's G610 drm-shim). Every reference was drawn twice with the same
//! bytes.
//!
//! `dead_ivec_uniform_fs` is byte-equal ([`LOWERED`]). The old walks refuse
//! the others or give other words. `contract` checks every `deqp_intrnd_*`
//! reference on disk (`mali_ref::assert_contract`): [`LOWERED`] stays
//! byte-equal, [`DIFFERS`] (compiles with other words than Mesa's) keeps
//! compiling, and every other one compiles or is refused as a gap, never a
//! back-end defect or a panic. The lowering step that lifts one moves it to
//! [`LOWERED`] or [`DIFFERS`] in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file: the pair is there, each region's
//! words are 64-bit hex, the trace is the reference's own, and the fragment
//! program has the word count of [`FS_WORDS`].
//!
//! `int_uniform_lanes_fs` and `bool_uniform_select_comb` have no varying
//! program: Mesa's link removes every varying the fragment shader leaves
//! dead. `mali_ref` runs the GL core's link, which may not reach the same
//! program (`tests/mali_ref`'s module comment).
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_intrnd::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_intrnd_` prefix: each has a byte-compare test below.
/// `dead_ivec_uniform_fs`: its two varyings' pair converted odd lane low
/// (`V2F32_TO_V2F16 r0, r1^, r0^`; nir_fs.rs `conversion_order`, plan #402
/// lower-varyload2).
/// `dead_cond_fs`: byte-equal since fix-fsopform-admit's measure (plan #494
/// fix-fsopform-twins; its test no longer ignored, cdf62204b).
const LOWERED: &[&str] = &["dead_ivec_uniform_fs", "dead_cond_fs"];

/// The references that compile with other words than Mesa's.
/// `bool_varying_lane_fs` since its constant float `if`-condition folds
/// before the link (issue #11309, cfdead.rs through `nir::fold_f32`): its
/// last colour pair is a `MOV` of `0x38000000` (+0.0, 0.5) where Mesa's
/// reads the FAU word `0x38008000` (-0.0, 0.5), the sign of `-1 * 0.0`.
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["bool_varying_lane_fs"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] =
    &["bool_uniform_select_comb", "bool_varying_lane_fs", "dead_bool_cmp_fs", "trunc_atan_fs", "trunc_lane_fs"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("bool_uniform_select_comb", 12),
    ("bool_varying_lane_fs", 10),
    ("dead_bool_cmp_fs", 16),
    ("dead_cond_fs", 13),
    ("dead_ivec_uniform_fs", 11),
    ("int_uniform_lanes_fs", 10),
    ("trunc_atan_fs", 39),
    ("trunc_lane_fs", 11),
];

/// `shaders.random.conditionals.combined.6`: `if (bvec3(e, i, i).t)` of a
/// `uniform float` is `FCMP_OR.v2f16.eq.m1` of its FAU half against 0, and
/// the colour of the `if` / `else if` is two `MUX.v2i16` of FAU constants
/// (the inner `0 <= h - int(-5.0)` and the `else if` fold). The vertex
/// shader is random too; the fragment shader has no varying left.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn bool_uniform_select_comb() {
    mali_ref::assert_matches("deqp_intrnd_bool_uniform_select_comb");
}

/// `shaders.random.conditionals.fragment.37`: `vec4(bool(c), ...)` of a
/// varying is `FCMP_OR.v2f16.ne.f1` (a 1.0/0.0 lane), then `U16_TO_U32` and
/// one `FMA.v2f16` with the constant pair; the int globals and the `if` on
/// `bool(int(e))` fold. Compiles and links with other words than Mesa's
/// ([`DIFFERS`]).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn bool_varying_lane_fs() {
    mali_ref::assert_matches("deqp_intrnd_bool_varying_lane_fs");
}

/// `shaders.random.comparison_ops.fragment.13`: the `vec3 f` of
/// `i > float(g)` (a `uniform int`) and `3 >= 4`, the `vec4 h` of int and
/// bool lanes and the statement `float(2) < float(4)` are dead; no integer
/// op is left, only `FADD_IMM`/`FMA.v2f16` of the varyings and FAU constants.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn dead_bool_cmp_fs() {
    mali_ref::assert_matches("deqp_intrnd_dead_bool_cmp_fs");
}

/// `shaders.random.conditionals.fragment.66`: an `int` local, a `bvec2` of
/// `int(e) != i` and nested `if`s on folded bools; only the `uniform vec4`
/// colour times a constant pair and one varying lane are left.
#[test]
fn dead_cond_fs() {
    mali_ref::assert_matches("deqp_intrnd_dead_cond_fs");
}

/// `shaders.random.comparison_ops.fragment.46`: `ivec3` arithmetic of
/// `uniform ivec3`/`int` values and an `ivec3 !=` statement, all dead; the
/// colour is `vec4(0, c * b, a, 0)` (`FMA.v2f16`, `U16_TO_U32` of the lane
/// beside 0.0).
#[test]
fn dead_ivec_uniform_fs() {
    mali_ref::assert_matches("deqp_intrnd_dead_ivec_uniform_fs");
}

/// `shaders.random.scalar_conversion.fragment.58`: `vec4(bool(int(h)), ...,
/// h)` of a `uniform int` is `ICMP_OR.u32.ne.m1` of its FAU word, `MUX.v2i16`
/// to 1.0/0.0, and `S32_TO_F32` narrowed by `FADD.f32 .h0`; the `ivec4`
/// locals are dead.
#[test]
fn int_uniform_lanes_fs() {
    mali_ref::assert_matches("deqp_intrnd_int_uniform_lanes_fs");
}

/// `shaders.random.trigonometric.fragment.31`: `int(a)` of a varying read
/// back as a float is `FROUND.f32.rtz` (`i2f(f2i(x))` is `ftrunc`), then
/// `atan` of the lanes at fp32 (`FRCP`, the polynomial `FMA.f32` chain,
/// `CSEL.u32.eq`, the sign put back with `LSHIFT_AND/OR.i32`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn trunc_atan_fs() {
    mali_ref::assert_matches("deqp_intrnd_trunc_atan_fs");
}

/// `shaders.random.conditionals.fragment.31`: the last write
/// `vec4(a, b, false, int(a))` leaves `int(a)` as `FROUND.f32.rtz` of the
/// fp32 varying, narrowed by `FADD.f32 .h0`; every earlier write, the int
/// globals and the `if`s are dead or fold.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn trunc_lane_fs() {
    mali_ref::assert_matches("deqp_intrnd_trunc_lane_fs");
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
        let r = mali_ref::Reference::load(&format!("deqp_intrnd_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_intrnd_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_intrnd_{name}.trace"));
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

/// The contract of every `deqp_intrnd_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_intrnd_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
