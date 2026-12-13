// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_ar4dyn_*` (plan #387, item
//! ar4dyn-refs, `docs/notes/mali-ar4dyn-lowering.md`): the `dynamic_*` cases of
//! AR-AR4, a highp `mat3` divided in a fragment shader where the dividend is
//! an attribute passed through a `varying highp mat3` (`mat3 / float`,
//! `mat3 / mat3`, `mat3 /= mat3`). Drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`); the
//! pairs are the ShaderMatrixCase template's programs, written after the
//! committed `deqp_fsunires_highp_mat3_dyn_mul` and `deqp_arithres_matdiv_*`
//! pairs (no dEQP binary or CTS source tree is on the farm; the `.license`
//! files say so). `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_ar4dyn_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`], drops its `#[ignore]` and updates
//! the note. `references_parse` checks every file and the fragment word count
//! the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_ar4dyn
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the `deqp_ar4dyn_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &["mat3_float"];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[("assign_mat3", 30), ("mat3_float", 24), ("mat3_mat3", 30)];

/// `v_mat3 / u_in1` with a float divisor: one `FRCP.f32`, the column sum factored over it. The
/// compiler already compiles this shape (24 words, as Mesa), but 6 of them differ: the
/// `FADD.f32` operand order of the second and third column sums and where the third varying
/// load (`index:0x20`) sits. Its uniform sibling `matdiv_hp_mat3_float` is still refused.
#[test]
#[ignore = "differs: operand order and load place of the column sums"]
fn mat3_float() {
    mali_ref::assert_matches("deqp_ar4dyn_mat3_float");
}

/// `v_mat3 / u_in1` with a `mat3` uniform divisor: nine `FRCP.f32` fused into the column sums' chains.
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn mat3_mat3() {
    mali_ref::assert_matches("deqp_ar4dyn_mat3_mat3");
}

/// `tmpValue /= u_in1` (div_assign): the same fragment words as `mat3_mat3`.
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn assign_mat3() {
    mali_ref::assert_matches("deqp_ar4dyn_assign_mat3");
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
        let r = mali_ref::Reference::load(&format!("deqp_ar4dyn_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_ar4dyn_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_ar4dyn_{name}.trace"));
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

/// The contract of every `deqp_ar4dyn_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_ar4dyn_", LOWERED, DIFFERS);
}
