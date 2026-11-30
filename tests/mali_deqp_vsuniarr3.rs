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
//! | `mat4_highp` | `uniform highp mat4 u_var[3]` | `u_var[1]` alone (highp) | refused: a uniform array |
//! | `mat4_col` | `uniform mediump mat4 u_var[3]` | one column, `u_var[2][1]` | byte-equal |
//! | `mat2_part` | `uniform mediump mat2 u_var[4]` | `u_var[3]` alone | byte-equal |
//! | `mat4_first` | `uniform mediump mat4 u_var[3]` and a `float` | `u_var[0]` and the float | differs (word order) |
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
//! | `r75_mix` | `random.75`, struct compare removed | `mat4 u_var2`, `mat4 u_var3[3]` at `[1]`, `vec4 u_var4[5]` at `[0]`, `[2]`, `[4]` | refused: an integer or boolean value |
//! | `r99` | `random.99`, verbatim | `bool u_var0[1]` at `[0]`, `mediump mat4 u_var2[3]` at `[0]`, `[2]` | refused: back-end defect IrIndex |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsuniarr3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The refusal, without the `Valhall: ` prefix.
const UNIFORM_ARRAY: &str = "a uniform array is not lowered yet";
const FMA: &str = "a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet";
/// The intval refusal of `r75_mix`, without the `Valhall: ` prefix and the
/// ` is not lowered yet` suffix. It hits only with all three reads: the mat4,
/// the array element and the vec4 array elements each compile alone and in
/// pairs.
const INT_BOOL: &str = "an integer or boolean value";
/// The back-end defect of `r99`: a bool compare (a bool array element, or a
/// plain bool) beside a mat4 compared to zero constants (an array element or a
/// plain mat4). Without the bool compare it compiles (`r99_mat`).
const IRINDEX: &str = "Valhall back end defect: an invariant of the pipeline did not hold (IrIndex)";

/// The references the compiler makes byte-equal.
const MATCHED: &[&str] = &["mat4_part", "mat4_col", "mat2_part", "r71_mat", "r75_mat", "r99_mat"];

/// The references that compile with other words than Mesa's. `mat4_first`:
/// the same words, Mesa orders the FADD_IMM of `u_var[0]`'s columns with the
/// float's compares differently (words 0-2, 5-7, 10-12 of the varying).
const DIFFERS: &[&str] = &["mat4_first"];

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] =
    &[("mat4_highp", UNIFORM_ARRAY), ("mat4_mul", FMA), ("r75_mix", INT_BOOL), ("r99", IRINDEX)];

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
    let mut listed: Vec<String> = REFUSED
        .iter()
        .map(|(n, _)| *n)
        .chain(MATCHED.iter().copied())
        .chain(DIFFERS.iter().copied())
        .map(str::to_string)
        .collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsuniarr3_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_vsuniarr3_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn differences_pinned() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_vsuniarr3_{name}"));
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        assert!(!mali_ref::differences(&r, &pair).is_empty(), "{name}: now byte-equal; move it to MATCHED");
    }
}

/// `uniform mediump mat4 u_var[4]`: `u_var[1]` and `[3]` (mediump).
#[test]
fn mat4_part() {
    mali_ref::assert_matches("deqp_vsuniarr3_mat4_part");
}

/// `uniform highp mat4 u_var[3]`: `u_var[1]` alone (highp).
#[test]
#[ignore = "refused: a uniform array (plain matrix array)"]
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
#[ignore = "differs: Mesa orders the FADD_IMM words differently"]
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
/// three vec4 array elements.
#[test]
#[ignore = "refused: an integer or boolean value (the mat4, mat4 array and vec4 array compares together)"]
fn r75_mix() {
    mali_ref::assert_matches("deqp_vsuniarr3_r75_mix");
}

/// `random.99` verbatim: a bool array element beside a zero-compared mat4
/// array.
#[test]
#[ignore = "refused: back-end defect IrIndex (a bool compare beside a mat4 compared to zeros)"]
fn r99() {
    mali_ref::assert_matches("deqp_vsuniarr3_r99");
}
