// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsuniarr3_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-vsuniarr3`,
//! `docs/notes/mali-deqp-vsuniarr3.md`) against the Mali online compiler: the
//! partly read PLAIN matrix arrays that `deqp_vsuniarr_*`, `deqp_vsuniarr2_*`
//! and `deqp_unif2_*` leave out (they read every element of a mat4 array, or a
//! mat3 element, or are struct members). The refusal is
//! `MaliError::UniformArray`, in the vertex shader. The matched ones run
//! ([`MATCHED`]); the rest are `#[ignore]`d. `refusals_pinned` runs now and
//! holds each refusal's exact text, so a lowering must move its pin.
//!
//! Two sets. The first six are hand-made in dEQP's `uniform_api` style:
//!
//! | Reference | Declaration | Read | Verdict at the tip |
//! |---|---|---|---|
//! | `mat4_part` | `uniform mediump mat4 u_var[4]` | `u_var[1]` and `[3]` (mediump) | byte-equal |
//! | `mat4_highp` | `uniform highp mat4 u_var[3]` | `u_var[1]` alone (highp) | byte-equal (since lower-vsuniarr3: its columns narrowed a pair of words at a time where `compare_mat4`'s mediump parameters take them) |
//! | `mat4_col` | `uniform mediump mat4 u_var[3]` | one column, `u_var[2][1]` | byte-equal |
//! | `mat2_part` | `uniform mediump mat2 u_var[4]` | `u_var[3]` alone | byte-equal |
//! | `mat4_first` | `uniform mediump mat4 u_var[3]` and a `float` | `u_var[0]` and the float | byte-equal (since lower-uniarray-rest's `fmax` tree model) |
//! | `mat4_mul` | `uniform mediump mat4 u_var[2]` | `gl_Position = u_var[1] * a_position` | refused: a fused multiply-add |
//!
//! The other five are dEQP-GLES2's own shaders (`uniform_api.random.71`, `75`,
//! `99`), taken from the `.qpa` of a HOST-ONLY `tools/mali/deqp-host-measure.sh`
//! run at 7183f671 over the refusal's 193 cases (slices
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`); four are cut to one
//! shape each (the `.license` files name the removed lines; the fragment
//! shader is random.99's, which reads no uniform). The 31 cases still refused
//! with the uniform-array text in that run are struct-member arrays whose
//! vertex shaders equal `deqp_vsuniarr_*`, `deqp_vsuniarr2_*` or
//! `deqp_vsuarr_init_*` ones; they get no reference here.
//!
//! | Reference | dEQP case | Arrays read by the vertex shader | Verdict at the tip |
//! |---|---|---|---|
//! | `r71_mat` | `random.71`, bool compare removed | `mediump mat4 u_var0[5]` at `[0]`, `[2]`, `[4]` | byte-equal |
//! | `r75_mat` | `random.75`, five compares removed | `mediump mat4 u_var3[3]` at `[1]` | byte-equal |
//! | `r99_mat` | `random.99`, bool compare removed | `mediump mat4 u_var2[3]` at `[0]`, `[2]` (zero constants) | byte-equal |
//! | `r75_mix` | `random.75`, struct compare removed | `mat4 u_var2`, `mat4 u_var3[3]` at `[1]`, `vec4 u_var4[5]` at `[0]`, `[2]`, `[4]` | byte-equal, compared with gl_ref.py's struct-member values (its draw set them) |
//! | `r99` | `random.99`, verbatim | `bool u_var0[1]` at `[0]`, `mediump mat4 u_var2[3]` at `[0]`, `[2]` | byte-equal (since lower-vsuniarr3: the `iand` tree of the bool's `inot` and the compares, andtree.rs `Model::bool_neg`) |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsuniarr3
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FMA: &str = "a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet";

/// The references the compiler makes byte-equal. `mat4_highp` and `r99`
/// since lower-vsuniarr3 (`mat4_highp` was refused as a uniform array,
/// `r99` with the IrIndex defect: a bool compare beside a mat4 compared to
/// zero constants). `r75_mix` is compared with the struct members' values
/// gl_ref.py set (it was compared with zeros, so its FAU words 11-18, the
/// mediump mat4 `u_var2`'s fp16 halves 48.0 to 63.0, differed).
const MATCHED: &[&str] = &[
    "mat4_part",
    "mat4_highp",
    "mat4_col",
    "mat2_part",
    "mat4_first",
    "r71_mat",
    "r75_mat",
    "r99_mat",
    "r75_mix",
    "r99",
];

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[("mat4_mul", FMA)];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsuniarr3_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsuniarr3_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_vsuniarr3_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// [`mali_ref::assert_matches`] of a reference whose struct members
/// gl_ref.py set (`--uniform-values`): its FAU words are compared with the
/// members' values, not with zeros (`mali_ref::differences_members`; the
/// reference is not in `mali_ref::STRUCT_VALUES`).
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `uniform mediump mat4 u_var[4]`: `u_var[1]` and `[3]` (mediump).
#[test]
fn mat4_part() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat4_part");
}

/// `uniform highp mat4 u_var[3]`: `u_var[1]` alone (highp).
#[test]
fn mat4_highp() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat4_highp");
}

/// `uniform mediump mat4 u_var[3]`: one column, `u_var[2][1]`.
#[test]
fn mat4_col() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat4_col");
}

/// `uniform mediump mat2 u_var[4]`: `u_var[3]` alone.
#[test]
fn mat2_part() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat2_part");
}

/// `uniform mediump mat4 u_var[3]` and a `float`: `u_var[0]` and the float.
#[test]
fn mat4_first() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat4_first");
}

/// `uniform mediump mat4 u_var[2]`: `gl_Position = u_var[1] * a_position`.
#[test]
#[ignore = "refused: a fused multiply-add (matrix product of an array element)"]
fn mat4_mul() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat4_mul");
}

/// `random.71` without its bool compare: `u_var0[0]`, `[2]`, `[4]` of a
/// `mediump mat4 u_var0[5]`.
#[test]
fn r71_mat() {
    mali_ref::assert_matches("deqp_vsuniarr3_r71_mat");
}

/// `random.75` cut to `u_var3[1]` of a `mediump mat4 u_var3[3]`.
#[test]
fn r75_mat() {
    mali_ref::assert_matches("deqp_vsuniarr3_r75_mat");
}

/// `random.99` without its bool compare: `u_var2[0]` and `[2]` of a
/// `mediump mat4 u_var2[3]`, each compared to zeros.
#[test]
fn r99_mat() {
    mali_ref::assert_matches("deqp_vsuniarr3_r99_mat");
}

/// `random.75` without its struct compare: a mat4, a mat4 array element and
/// three vec4 array elements; its draw set the unread struct's member.
#[test]
fn r75_mix() {
    assert_matches_members("deqp_vsuniarr3_r75_mix");
}

/// `random.99` verbatim: a bool array element beside a zero-compared mat4
/// array.
#[test]
fn r99() {
    mali_ref::assert_matches("deqp_vsuniarr3_r99");
}
