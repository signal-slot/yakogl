// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intval5_*` (plan #387, item
//! intval5-ref, section 12 of `docs/notes/mali-intval-rest-lowering.md` and
//! section 3.1 of `docs/notes/mali-deqp-cfold2.md`): the patterns that steps 2
//! to 4 of the `intval-rest` lowering marked "(no reference)" (the fragment
//! uniform compare chains, the three-mask `iand`, a 16-bit mask with a 32-bit
//! one) and the `light_amount` shaders. `tests/mali_ref` does the compare.
//! Every reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`); the pairs are written
//! after the dEQP-GLES2 generator templates, the `light_amount` pairs are
//! `tools/shaders/es100/light_amount_*.vert` verbatim.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_intval5_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering step that lifts one moves it to [`LOWERED`] or
//! [`DIFFERS`], drops its `#[ignore]` and updates the note. `references_parse`
//! checks every file and the fragment word count the note quotes
//! ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_intval5
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal (or that were byte-equal when
/// drawn), without the `deqp_intval5_` prefix.
const LOWERED: &[&str] = &[
    "c_bool3",
    "c_bool_not",
    "c_bvec2",
    "c_bvec3",
    "c_bvec4",
    "c_int3",
    "c_int_k",
    "c_int_lt",
    "c_int_two",
    "c_ivec4",
    /* plan #494 ubo-ldpka: its uniforms past the FAU's 128 words are
     * loaded from uniform buffer 0 (fau.rs `push_ubo`, `keep_loads`) */
    "light_amount_0_16",
    "light_amount_2_2",
    "mask1632",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("c_bool3", 10),
    ("c_bool_not", 11),
    ("c_bvec2", 9),
    ("c_bvec3", 10),
    ("c_bvec4", 12),
    ("c_int3", 14),
    ("c_int_k", 15),
    ("c_int_lt", 11),
    ("c_int_two", 10),
    ("c_ivec4", 15),
    ("light_amount_0_16", 8),
    ("light_amount_2_2", 8),
    ("mask1632", 13),
];

/// `u_a && u_b && u_c` of three `uniform bool`s (the scalar three-mask `iand`).
#[test]
fn c_bool3() {
    mali_ref::assert_matches("deqp_intval5_c_bool3");
}

/// `!u_a && u_b` and `!u_b` of `uniform bool`s.
#[test]
fn c_bool_not() {
    mali_ref::assert_matches("deqp_intval5_c_bool_not");
}

/// `u_a == bvec2(..)` of a `uniform bvec2`.
#[test]
fn c_bvec2() {
    mali_ref::assert_matches("deqp_intval5_c_bvec2");
}

/// `u_a == bvec3(..)` of a `uniform bvec3`.
#[test]
fn c_bvec3() {
    mali_ref::assert_matches("deqp_intval5_c_bvec3");
}

/// `u_a == bvec4(..)` of a `uniform bvec4`.
#[test]
fn c_bvec4() {
    mali_ref::assert_matches("deqp_intval5_c_bvec4");
}

/// `(u_a == -9) && (u_b == 2) && (u_c == -2)` of three `uniform int`s (the three-mask `iand`).
#[test]
fn c_int3() {
    mali_ref::assert_matches("deqp_intval5_c_int3");
}

/// `u == 4`, `u == 9`, `u == 17` of `uniform int`s (the byte-immediate table, k = 4 and up).
#[test]
fn c_int_k() {
    mali_ref::assert_matches("deqp_intval5_c_int_k");
}

/// `u_a < u_b` and `u_a >= 3` of `uniform int`s.
#[test]
fn c_int_lt() {
    mali_ref::assert_matches("deqp_intval5_c_int_lt");
}

/// `(u_a == 2) && (u_b == -3)` of two `uniform int`s.
#[test]
fn c_int_two() {
    mali_ref::assert_matches("deqp_intval5_c_int_two");
}

/// `u_a == ivec4(-1, 8, -4, 10)` of a `uniform ivec4`.
#[test]
fn c_ivec4() {
    mali_ref::assert_matches("deqp_intval5_c_ivec4");
}

/// `light_amount` with 0 directional and 16 omni lights.
#[test]
fn light_amount_0_16() {
    mali_ref::assert_matches("deqp_intval5_light_amount_0_16");
}

/// `light_amount` with 2 directional and 2 omni lights: the unrolled
/// counters' compares and selects fold (ConstantFold step A), byte-equal.
#[test]
fn light_amount_2_2() {
    mali_ref::assert_matches("deqp_intval5_light_amount_2_2");
}

/// `(v.x > 0.0) && (int(v.y) < 1)`: a 16-bit compare mask with a 32-bit one.
#[test]
fn mask1632() {
    mali_ref::assert_matches("deqp_intval5_mask1632");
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
        let r = mali_ref::Reference::load(&format!("deqp_intval5_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_intval5_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_intval5_{name}.trace"));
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

/// The contract of every `deqp_intval5_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_intval5_", LOWERED, DIFFERS);
}
