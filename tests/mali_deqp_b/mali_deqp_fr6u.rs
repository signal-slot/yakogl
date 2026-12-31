// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fr6u_*` (plan #387, item fr6u-refs,
//! `docs/notes/mali-fr6u-lowering.md`): the four dEQP-GLES2 fragment shaders
//! that `docs/notes/mali-fsintres-lowering.md` leaves undrawn for step FS-FR6
//! (`struct.{local,uniform}.nested_struct_array_dynamic_index_fragment`,
//! `random.trigonometric.fragment.70`) and for FS-FR4
//! (`random.conditionals.fragment.70`). `tests/mali_ref` does the compare.
//! Every pair is the one dEQP-GLES2 (VK-GL-CTS 93bca01) writes, verbatim from
//! the `.qpa` of a HOST-ONLY `tools/mali/deqp-host-measure.sh` run at
//! 758a4bb0a; every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`).
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_fr6u_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other
//! words than Mesa's) keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering step
//! that lifts one moves it to [`LOWERED`] or [`DIFFERS`], drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count the note quotes ([`FS_WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fr6u::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that are byte-equal, without the `deqp_fr6u_` prefix.
/// `cond_frag70` compiles byte-equal at 758a4bb0a (`random.conditionals.fragment.70`:
/// Mesa folds every int and the `if`, 7 words).
const LOWERED: &[&str] = &["cond_frag70"];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] = &["struct_local_nsa_dyn", "struct_unif_nsa_dyn"];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// The references whose struct uniform members the draw set, compared with
/// those values ([`mali_ref::differences_members_but_cap`]; they are not in
/// `mali_ref::STRUCT_VALUES`, so `mali_ref::assert_matches` would compare
/// Mesa's member values with 0).
const MEMBERS_SET: &[&str] = &["struct_unif_nsa_dyn"];

/// `mali_ref::outcome` of `name`, with the members' values for [`MEMBERS_SET`].
fn outcome(name: &str) -> mali_ref::Outcome {
    if !name.strip_prefix("deqp_fr6u_").is_some_and(|n| MEMBERS_SET.contains(&n)) {
        return mali_ref::outcome(name);
    }
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// [`MEMBERS_SET`]'s byte compare.
fn assert_members_match(name: &str) {
    let d = outcome(name).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] =
    &[("cond_frag70", 7), ("struct_local_nsa_dyn", 247), ("struct_unif_nsa_dyn", 87), ("trig_frag70", 7)];

/// `random.conditionals.fragment.70`: constant ints and an `if` that Mesa folds away.
#[test]
fn cond_frag70() {
    mali_ref::assert_matches("deqp_fr6u_cond_frag70");
}

/// `struct.local.nested_struct_array_dynamic_index_fragment`: a local `S[2]` of
/// nested struct arrays, read at `uniform int` indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn struct_local_nsa_dyn() {
    mali_ref::assert_matches("deqp_fr6u_struct_local_nsa_dyn");
}

/// `struct.uniform.nested_struct_array_dynamic_index_fragment`: the same read
/// from a `uniform S s[2]`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn struct_unif_nsa_dyn() {
    assert_members_match("deqp_fr6u_struct_unif_nsa_dyn");
}

/// `random.trigonometric.fragment.70`: `sin` of a `gl_FragColor` of constants.
#[test]
fn trig_frag70() {
    mali_ref::assert_matches("deqp_fr6u_trig_frag70");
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
        let r = mali_ref::Reference::load(&format!("deqp_fr6u_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fr6u_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fr6u_{name}.trace"));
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

/// The contract of every `deqp_fr6u_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_fr6u_", &lowered(), DIFFERS, outcome);
}
