// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irx_*` (plan #387, item irx-refs;
//! `docs/notes/mali-irx-lowering.md`): the three dEQP-GLES2 cases that met
//! `Defect(IrIndex)` with no step in `docs/notes/mali-lowering-schedule.md`
//! 5.6b (IR-X). At 758a4bb0:
//!
//! | reference | dEQP case | stage | outcome | faulting site |
//! |---|---|---|---|---|
//! | `disc_static_loop_texture` | `shaders.discard.static_loop_texture` | fragment | byte-equal (was `Defect(IrIndex)`) | none: lower-irindex3 fixed it (`nir_fs.rs` `select`: an unrolled pass's look-up and discard stand among the pass's nodes, `disc_key`; the colour lane of the coordinate's load at the load, `conversion_order`'s `coord_load`; `docs/notes/mali-deqp-irindex.md` 5.10) |
//! | `disc_function_static_loop_texture` | `shaders.discard.function_static_loop_texture` | fragment | the same | the same (the loop is in `myfunc`, inlined) |
//! | `r99` | `uniform_api.random.99` | vertex | byte-equal | none: lower-vsuniarr3 fixed it (`vs_chain_step`, andtree.rs `Model::bool_neg`); the same pair as `deqp_vsuniarr3_r99` |
//!
//! The discard pairs are the template and DISCARD text of
//! `es2fShaderDiscardTests.cpp` (VK-GL-CTS 93bca01) verbatim; each was drawn
//! with `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_irx_<shape>
//! --instrument shim` (the G610 drm-shim; the G310's words are the same,
//! `docs/notes/mali-g310-vs-g610.md`), and its `.nir.sha` with
//! `tools/mali/nir_refs.sh 'deqp_irx_*'`. `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_irx_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The fix moves a reference it lifts to [`LOWERED`] or [`DIFFERS`].
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_irx
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a fix made byte-equal, without the `deqp_irx_` prefix.
const LOWERED: &[&str] = &[
    "r99",
    /* lower-irindex3 (plan #402): docs/notes/mali-deqp-irindex.md 5.10 */
    "disc_function_static_loop_texture",
    "disc_static_loop_texture",
];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// The words of each reference's `fs.fragment` region.
const FS_WORDS: &[(&str, usize)] =
    &[("disc_function_static_loop_texture", 17), ("disc_static_loop_texture", 17), ("r99", 10)];

/// `for (i < 2) { if (i > 0) if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard; }`
/// in `main` (`shaders.discard.static_loop_texture`).
#[test]
fn disc_static_loop_texture() {
    mali_ref::assert_matches("deqp_irx_disc_static_loop_texture");
}

/// The same loop in `myfunc` called from `main`
/// (`shaders.discard.function_static_loop_texture`).
#[test]
fn disc_function_static_loop_texture() {
    mali_ref::assert_matches("deqp_irx_disc_function_static_loop_texture");
}

/// `uniform_api.random.99`'s vertex shader (a `bool` uniform array element
/// and two zero-compared `mat4` array elements); it met the defect before
/// lower-vsuniarr3.
#[test]
fn r99() {
    mali_ref::assert_matches("deqp_irx_r99");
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
/// words, and `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_irx_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_irx_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_irx_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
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

/// The contract of every `deqp_irx_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_irx_", LOWERED, DIFFERS);
}
