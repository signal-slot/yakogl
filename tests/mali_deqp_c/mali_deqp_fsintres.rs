// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsintres_*` (plan #387, item
//! fsintres-design, `docs/notes/mali-fsintres-lowering.md`): the fragment
//! shapes that still refuse "an integer or boolean value" after the
//! `lower-fsint` train and that no `deqp_intval*` / `deqp_fsint*` reference
//! covers (dynamic indexing of local arrays and matrices, int and bool array
//! arguments, a mixed int/bool `bvec2`, the two `fragment_ops.interaction`
//! and one `random.scalar_conversion` shader). `tests/mali_ref` does the
//! compare. Every pair is the one dEQP-GLES2 (VK-GL-CTS 93bca01) writes,
//! verbatim from the `.qpa` of a HOST-ONLY `tools/mali/deqp-host-measure.sh`
//! run at 6e9e515c; every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tools/mali/g310_check.sh` gives the same words for
//! the G310.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_fsintres_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering step that lifts one moves it to [`LOWERED`] or
//! [`DIFFERS`], drops its `#[ignore]` and updates the note. `references_parse`
//! checks every file and the fragment word count the note quotes
//! ([`FS_WORDS`]).
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_fsintres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal (or that were byte-equal when
/// drawn), without the `deqp_fsintres_` prefix.
/// `fn_arr_int` (`-1 * ivec4(arr)`: `imul(a, -1)` is `ineg(a)`) and
/// `inter_96` (its int and bool values all dead) since plan #377 item
/// report-draft-2; `fn_arr_bool` (a kept `fneu` and its 16-bit `inot`)
/// and `vcomb_int_bool_bvec2` (two scalar varyings converted as one pair)
/// since plan #402 item lower-fsint-next.
const LOWERED: &[&str] = &["fn_arr_bool", "fn_arr_int", "inter_96", "vcomb_int_bool_bvec2"];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "idx_float_dyn_dyn",
    "idx_mat4_dyn_static",
    "idx_vec2_static_loop",
    "idx_vec4_dyn_dyn",
    "idx_vec4_dyn_loop",
    "inter_85",
    "rnd_sconv68",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("fn_arr_bool", 24),
    ("fn_arr_int", 28),
    ("idx_float_dyn_dyn", 65),
    ("idx_mat4_dyn_static", 85),
    ("idx_vec2_static_loop", 59),
    ("idx_vec4_dyn_dyn", 98),
    ("idx_vec4_dyn_loop", 92),
    ("inter_85", 9),
    ("inter_96", 7),
    ("rnd_sconv68", 13),
    ("vcomb_int_bool_bvec2", 18),
];

/// `functions.array_arguments.global_in_bool_fragment`: a global `bool[4]`
/// of `!bvec4(v)` lanes passed by value, compared with a `uniform bvec4`.
#[test]
fn fn_arr_bool() {
    mali_ref::assert_matches("deqp_fsintres_fn_arr_bool");
}

/// `functions.array_arguments.global_in_int_fragment`: a global `int[4]` of
/// `ivec4(v * 1.0025)` lanes passed by value, `-1 * ivec4(arr)` compared with
/// a `uniform ivec4`.
#[test]
fn fn_arr_int() {
    mali_ref::assert_matches("deqp_fsintres_fn_arr_int");
}

/// `indexing.tmp_array.float_dynamic_write_dynamic_read_fragment`: a local
/// `float[4]` written and read at `uniform int` indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn idx_float_dyn_dyn() {
    mali_ref::assert_matches("deqp_fsintres_idx_float_dyn_dyn");
}

/// `indexing.matrix_subscript.mat4_dynamic_write_static_read_fragment`: the
/// columns of a local `mat4` written at `uniform int` indices, read at 0..3.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn idx_mat4_dyn_static() {
    mali_ref::assert_matches("deqp_fsintres_idx_mat4_dyn_static");
}

/// `indexing.tmp_array.vec2_dynamic_write_static_loop_read_fragment`: a
/// local `vec2[4]` written at `uniform int` indices, read by a `for` loop of
/// four iterations.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn idx_vec2_static_loop() {
    mali_ref::assert_matches("deqp_fsintres_idx_vec2_static_loop");
}

/// `indexing.tmp_array.vec4_dynamic_write_dynamic_read_fragment`: a local
/// `vec4[4]` written and read at `uniform int` indices.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn idx_vec4_dyn_dyn() {
    mali_ref::assert_matches("deqp_fsintres_idx_vec4_dyn_dyn");
}

/// `indexing.tmp_array.vec4_dynamic_write_dynamic_loop_read_fragment`: a
/// local `vec4[4]` written at `uniform int` indices, read by a loop to
/// `uniform int ui_four` (Mesa unrolls it to the array's four elements).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn idx_vec4_dyn_loop() {
    mali_ref::assert_matches("deqp_fsintres_idx_vec4_dyn_loop");
}

/// `fragment_ops.interaction.basic_shader.85`: `ivec3(true, d, c) != b` of
/// varyings and an int global (Mesa folds it: lane x is 1 against 0), so the
/// colour is `vec4(0, 0, 1, int(e))` of a mediump uniform.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn inter_85() {
    mali_ref::assert_matches("deqp_fsintres_inter_85");
}

/// `fragment_ops.interaction.basic_shader.96`: int and bool values that are
/// all dead (`k != k`, `d - int(h)`); the colour is `b - a`.
#[test]
fn inter_96() {
    mali_ref::assert_matches("deqp_fsintres_inter_96");
}

/// `random.scalar_conversion.fragment.68`: `float(b)` of an int uniform
/// sum and `bool(a)` of an int uniform in colour lanes.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rnd_sconv68() {
    mali_ref::assert_matches("deqp_fsintres_rnd_sconv68");
}

/// `conversions.vector_combine.int_bool_to_bvec2_fragment`: `bvec2(int,
/// bool)` of two scalar varyings compared with a `uniform bvec2`.
#[test]
fn vcomb_int_bool_bvec2() {
    mali_ref::assert_matches("deqp_fsintres_vcomb_int_bool_bvec2");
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
        let r = mali_ref::Reference::load(&format!("deqp_fsintres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fsintres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fsintres_{name}.trace"));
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

/// The contract of every `deqp_fsintres_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsintres_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
