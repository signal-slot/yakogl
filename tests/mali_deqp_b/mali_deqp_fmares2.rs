// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fmares2_*` (plan #387, item
//! fmares2-refs, `docs/notes/mali-fmares2-lowering.md`): the dEQP-GLES2 vertex
//! shapes whose first refusal at the integration tip `ccc1dc05` is
//! `FusedMultiplyAdd` and that FM-K6/K7 (`mali-fmares-lowering.md`) do not
//! cover: the `asin`/`acos` (K9), fp32 `atan`/`atan2` (K10), fp16 `atan`/`atan2`
//! (K11) polynomial `ffma`s of vertex values and the random shaders with both
//! (K12). `tests/mali_ref` does the compare.
//!
//! Every reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`) and its `.nir.sha` with
//! `tools/mali/nir_refs.sh`; each pair is verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` at `ccc1dc05`, and each shader's
//! `.license` names its case.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_fmares2_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`] in the same commit, drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the word counts the note quotes ([`WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fmares2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fmares2_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] =
    &["k11_atan2_mediump_vec3", "k11_atan_mediump_vec4", "k11_random_trig94", "k12_random_trig4"];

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
/// branch included).
const WORDS: &[(&str, usize, usize)] = &[
    ("k10_atan2_highp_vec4", 161, 7),
    ("k10_atan_highp_vec3", 73, 7),
    ("k10_random_allfeat95", 48, 7),
    ("k11_atan2_mediump_vec3", 114, 7),
    ("k11_atan_mediump_vec4", 69, 7),
    ("k11_random_trig94", 56, 7),
    ("k12_random_trig19", 114, 7),
    ("k12_random_trig4", 146, 7),
    ("k9_acos_mediump_vec2", 42, 7),
    ("k9_asin_mediump_vec3", 67, 7),
    ("k9_random_trig32", 20, 8),
    ("k9_random_trig77", 147, 7),
];

/// `atan(y, x)` of highp attribute `vec4`s (K10; Mesa: 44 `FMA.f32`, 8 `FRCP.f32`, the harness tail `FMA.v2f16`).
#[test]
fn k10_atan2_highp_vec4() {
    mali_ref::assert_matches("deqp_fmares2_k10_atan2_highp_vec4");
}

/// `atan(vec3)` of a highp attribute (K10; Mesa: 21 `FMA.f32`, 3 `FRCP.f32`, the harness tail `FMA.v2f16`).
#[test]
fn k10_atan_highp_vec3() {
    mali_ref::assert_matches("deqp_fmares2_k10_atan_highp_vec3");
}

/// `random.all_features.vertex.95`: `atan` of a highp vec4 with constant lanes, refused at lane 3 (K10; Mesa: 13 `FMA.f32`, 1 `FRCP.f32`).
#[test]
fn k10_random_allfeat95() {
    mali_ref::assert_matches("deqp_fmares2_k10_random_allfeat95");
}

/// `atan(y, x)` of mediump attribute `vec3`s (K11; Mesa: fp16, 24 `FMA.v2f16`, 6 `FRCP.f16`, 16 `MUX.v2i16`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k11_atan2_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmares2_k11_atan2_mediump_vec3");
}

/// `atan(vec4)` of a mediump attribute (K11; Mesa: fp16, 16 `FMA.v2f16`, 4 `FRCP.f16`, 6 `MUX.v2i16`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k11_atan_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmares2_k11_atan_mediump_vec4");
}

/// `random.trigonometric.vertex.94`: `atan` of a mediump expression (K11; Mesa: fp16 chain, 14 `FMA.v2f16`, 1 `FRCP.f16`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k11_random_trig94() {
    mali_ref::assert_matches("deqp_fmares2_k11_random_trig94");
}

/// `random.trigonometric.vertex.19`: `asin` and `atan` in one shader, both fp32 (K12 = K9 + K10; Mesa: 44 `FMA.f32`).
#[test]
fn k12_random_trig19() {
    mali_ref::assert_matches("deqp_fmares2_k12_random_trig19");
}

/// `random.trigonometric.vertex.4`: two `asin`, three `atan` and a mediump `FRCP.f16` (K12; Mesa: 55 `FMA.f32`, 4 `FRCP.f16`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn k12_random_trig4() {
    mali_ref::assert_matches("deqp_fmares2_k12_random_trig4");
}

/// `acos(vec2)` of a mediump attribute (K9; Mesa: fp32 at mediump, 10 `FMA.f32`, `FRSQ.f32`+`FRCP.f32` per lane).
#[test]
fn k9_acos_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmares2_k9_acos_mediump_vec2");
}

/// `asin(vec3)` of a mediump attribute (K9; Mesa: fp32 at mediump, 24 `FMA.f32`, the Taylor select per lane).
#[test]
fn k9_asin_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmares2_k9_asin_mediump_vec3");
}

/// `random.trigonometric.vertex.32`: two `asin` of one mediump float (K9; Mesa: 8 `FMA.f32`, one chain shared).
#[test]
fn k9_random_trig32() {
    mali_ref::assert_matches("deqp_fmares2_k9_random_trig32");
}

/// `random.trigonometric.vertex.77`: `asin` and `acos` of vec4s (K9; Mesa: 64 `FMA.f32`, 8 `FRSQ.f32`).
#[test]
fn k9_random_trig77() {
    mali_ref::assert_matches("deqp_fmares2_k9_random_trig77");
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
        let r = mali_ref::Reference::load(&format!("deqp_fmares2_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fmares2_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fmares2_{name}.trace"));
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

/// The contract of every `deqp_fmares2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fmares2_", &lowered(), DIFFERS);
}
