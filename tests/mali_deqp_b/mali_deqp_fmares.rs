// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fmares_*` (plan #387, item
//! fmares-refs, `docs/notes/mali-fmares-lowering.md`): the dEQP-GLES2 vertex
//! shapes whose first refusal at the integration tip `349f989f` is
//! `FusedMultiplyAdd` and that no `deqp_constprod_fma_*`, `deqp_kfold_*` or
//! `deqp_fmaloc_*` reference covers: the lowp/mediump and other-size matrix
//! products of constprod K6 (`k6_*`) and the vector, mediump and invariance
//! forms of K7's `reflect`/`refract`/`distance`/`fract` (`k7_*`).
//! `tests/mali_ref` does the compare.
//!
//! Every reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`) and its `.nir.sha` with
//! `tools/mali/nir_refs.sh`; each pair is verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` at `349f989f`, and each shader's
//! `.license` names its case.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_fmares_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`], drops its `#[ignore]` and updates
//! the note. `references_parse` checks every file and the word counts the note
//! quotes ([`WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fmares::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fmares_` prefix.
const LOWERED: &[&str] = &[
    "k6_const_highp_mat4_vec4",
    "k6_dyn_highp_mat2_mat2",
    "k6_dyn_highp_mat3_mat3",
    "k6_mulassign_highp_mat4",
    /* K6b at 16 bits: an attribute matrix times an attribute vector, the
     * attributes narrowed whole in location order (plan #435
     * fmavs-lower-arith, nir.rs `is_attr_vec_mat_term`) */
    "k6_dyn_mediump_mat4_vec4",
    /* K6a at 16 bits: a mediump or lowp `const` matrix times an attribute
     * vector, each column pair an fp16 FAU word (plan #494 fix-vs-k6a,
     * nir/const_mat16.rs `vs_const_mat16`) */
    "k6_const_lowp_mat3_vec3",
    "k6_const_lowp_mat4_vec4",
    "k6_const_mediump_mat2_vec2",
    /* K7 at 16 bits: `reflect` of mediump floats, each attribute lane
     * narrowed alone (plan #543 fma, nir/fma16.rs `vs_reflect16`) */
    "k7_reflect_mediump_float",
];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] =
    &["k7_inv_highp_lowp", "k7_inv_lowp_lowp", "k7_inv_mediump_mediump", "k7_refract_mediump_vec4"];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// The words of each reference's `vs.varying` and `fs.fragment` regions
/// (Mesa's varying program and fragment program, the tail and the blend
/// branch included). `k6_dyn_lowp_mat2_vec2` and `k6_dyn_mediump_mat4_vec4`
/// were 23 and 39 in a draw that gave the matrix one location and so read
/// its second column for `a_coords`; drawn again with a location per column
/// (#25295, tools/mali/gl_ref.py).
const WORDS: &[(&str, usize, usize)] = &[
    ("k6_const_highp_mat4_vec4", 15, 8),
    ("k6_const_lowp_mat3_vec3", 23, 7),
    ("k6_const_lowp_mat4_vec4", 29, 7),
    ("k6_const_mediump_mat2_vec2", 21, 7),
    ("k6_dyn_highp_mat2_mat2", 20, 8),
    ("k6_dyn_highp_mat3_mat3", 46, 8),
    ("k6_dyn_lowp_mat2_vec2", 25, 7),
    ("k6_dyn_mediump_mat4_vec4", 42, 7),
    ("k6_mulassign_highp_mat4", 73, 8),
    ("k7_inv_highp_lowp", 69, 15),
    ("k7_inv_lowp_lowp", 66, 15),
    ("k7_inv_mediump_mediump", 73, 15),
    ("k7_reflect_mediump_float", 27, 7),
    ("k7_refract_highp_vec3", 47, 7),
    ("k7_refract_mediump_vec4", 47, 7),
];

/// `const highp mat4 * attribute vec4` (K6a; Mesa: `FMA.f32` with the zero entries folded out).
#[test]
fn k6_const_highp_mat4_vec4() {
    mali_ref::assert_matches("deqp_fmares_k6_const_highp_mat4_vec4");
}

/// `const lowp mat3 * attribute vec3` (K6a; Mesa: fp16, `FMA.v2f16` of x
/// and y, `z` the attribute's own lane; plan #494 fix-vs-k6a).
#[test]
fn k6_const_lowp_mat3_vec3() {
    mali_ref::assert_matches("deqp_fmares_k6_const_lowp_mat3_vec3");
}

/// `const lowp mat4 * attribute vec4` (K6a; Mesa: fp16, `FMA.v2f16` x6).
#[test]
fn k6_const_lowp_mat4_vec4() {
    mali_ref::assert_matches("deqp_fmares_k6_const_lowp_mat4_vec4");
}

/// `const mediump mat2 * attribute vec2` (K6a: a `const` matrix column; Mesa: `FMA.v2f16`).
#[test]
fn k6_const_mediump_mat2_vec2() {
    mali_ref::assert_matches("deqp_fmares_k6_const_mediump_mat2_vec2");
}

/// `attribute highp mat2 * uniform mat2` (K6c: attribute times uniform matrix; Mesa: `FMA.f32` x8).
#[test]
fn k6_dyn_highp_mat2_mat2() {
    mali_ref::assert_matches("deqp_fmares_k6_dyn_highp_mat2_mat2");
}

/// `attribute highp mat3 * uniform mat3` (K6c; Mesa: 27 `FMA.f32`, 6 `FADD.f32`).
#[test]
fn k6_dyn_highp_mat3_mat3() {
    mali_ref::assert_matches("deqp_fmares_k6_dyn_highp_mat3_mat3");
}

/// `attribute lowp mat2 * attribute vec2` (K6b; Mesa: fp16).
#[test]
fn k6_dyn_lowp_mat2_vec2() {
    mali_ref::assert_matches("deqp_fmares_k6_dyn_lowp_mat2_vec2");
}

/// `attribute mediump mat4 * attribute vec4` (K6b: an attribute matrix column; Mesa: fp16, `FMA.v2f16` x8).
#[test]
fn k6_dyn_mediump_mat4_vec4() {
    mali_ref::assert_matches("deqp_fmares_k6_dyn_mediump_mat4_vec4");
}

/// `res = a_mat4; res *= u_in1` of highp mat4 (K6c through a local; Mesa: 48 `FMA.f32`, 9 `FADD.f32`).
#[test]
fn k6_mulassign_highp_mat4() {
    mali_ref::assert_matches("deqp_fmares_k6_mulassign_highp_mat4");
}

/// `invariance.highp.subexpression_precision_lowp`: lowp unrelated output, highp `gl_Position` chain (K7; Mesa: fp32 position, fp16 varying).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k7_inv_highp_lowp() {
    mali_ref::assert_matches("deqp_fmares_k7_inv_highp_lowp");
}

/// `invariance.lowp.subexpression_precision_lowp`: lowp `refract`, `distance`, `fract` into an invariant `gl_Position` (K7; Mesa: fp16).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k7_inv_lowp_lowp() {
    mali_ref::assert_matches("deqp_fmares_k7_inv_lowp_lowp");
}

/// `invariance.mediump.subexpression_precision_mediump` (K7; Mesa: fp16 with `FROUND.v2f16` for `fract`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k7_inv_mediump_mediump() {
    mali_ref::assert_matches("deqp_fmares_k7_inv_mediump_mediump");
}

/// `reflect(float, float)` of mediump attribute lanes (K7: the scalar `reflect`; Mesa: fp16; plan #543 fma, nir/fma16.rs).
#[test]
fn k7_reflect_mediump_float() {
    mali_ref::assert_matches("deqp_fmares_k7_reflect_mediump_float");
}

/// `refract(vec3, vec3, float)` of highp attribute lanes (K7: the `refract` `ffma`).
#[test]
fn k7_refract_highp_vec3() {
    mali_ref::assert_matches("deqp_fmares_k7_refract_highp_vec3");
}

/// `refract(vec4, vec4, float)` of mediump attribute lanes (K7; Mesa: fp16, `FMA.v2f16` x14).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k7_refract_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmares_k7_refract_mediump_vec4");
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
/// prefix), `vs.position`, `vs.varying` and `fs.fragment` have 64-bit hex
/// words, and `vs.varying` and `fs.fragment` have the counts of [`WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, vs_words, fs_words) in WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fmares_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fmares_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fmares_{name}.trace"));
        }
        for (region, want) in [("vs.position", None), ("vs.varying", Some(*vs_words)), ("fs.fragment", Some(*fs_words))]
        {
            match region_words(&r.json, region) {
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if want.is_some_and(|w| w != n) {
                        bad.push(format!("{name}: {region} has {n} words, WORDS says {want:?}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The contract of every `deqp_fmares_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fmares_", &lowered(), DIFFERS);
}
