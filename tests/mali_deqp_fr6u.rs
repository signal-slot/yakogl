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
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file and the fragment word count the note
//! quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fr6u
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal, without the `deqp_fr6u_` prefix.
/// `cond_frag70` compiles byte-equal at 758a4bb0a (`random.conditionals.fragment.70`:
/// Mesa folds every int and the `if`, 7 words).
const LOWERED: &[&str] = &["cond_frag70"];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] =
    &[("struct_local_nsa_dyn", TEXT_ARITH), ("struct_unif_nsa_dyn", TEXT_ARITH), ("trig_frag70", TEXT_ARITH)];

/// What the three refused references stop at (the host measure and this test, 758a4bb0a).
const TEXT_ARITH: &str =
    "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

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
#[ignore = "refused; pinned by refusals_pinned"]
fn struct_local_nsa_dyn() {
    mali_ref::assert_matches("deqp_fr6u_struct_local_nsa_dyn");
}

/// `struct.uniform.nested_struct_array_dynamic_index_fragment`: the same read
/// from a `uniform S s[2]`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn struct_unif_nsa_dyn() {
    mali_ref::assert_matches("deqp_fr6u_struct_unif_nsa_dyn");
}

/// `random.trigonometric.fragment.70`: `sin` of a `gl_FragColor` of constants.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn trig_frag70() {
    mali_ref::assert_matches("deqp_fr6u_trig_frag70");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fr6u_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_fr6u_* reference");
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

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_fr6u_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fr6u_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fr6u_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fr6u_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fr6u_{name}"));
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
