// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsuniarr3_*` reference
//! (Mesa 26.2.1 on drm-shim, plan #402 item `ref-vsuniarr3`,
//! `docs/notes/mali-deqp-vsuniarr3.md`) against the Mali online compiler:
//! the partly read PLAIN (non-struct) mat4 arrays of the VS uniform-array
//! refusal's case list ("a uniform array is not lowered yet", 193 cases of
//! the slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`). The
//! shaders are dEQP-GLES2's own (`uniform_api.random.71`, `75`, `99`),
//! taken from the `.qpa` of a HOST-ONLY `tools/mali/deqp-host-measure.sh`
//! run at 7183f671; four are cut to one shape each (the `.license` files
//! name the removed lines, and the fragment shader is random.99's, which
//! reads no uniform). The 31 cases still refused with the uniform-array
//! text on the host are struct-member arrays whose vertex shaders are
//! byte-identical to `deqp_vsuniarr_*`, `deqp_vsuniarr2_*` or
//! `deqp_vsuarr_init_*` ones (differing only in their constants for the
//! `_both` variants); they get no reference here.
//!
//! | Reference | dEQP case | Arrays read by the vertex shader | Verdict at the tip |
//! |---|---|---|---|
//! | `r71_mat` | `random.71`, bool compare removed | `mediump mat4 u_var0[5]` at `[0]`, `[2]`, `[4]` | byte-equal |
//! | `r75_mat` | `random.75`, five compares removed | `mediump mat4 u_var3[3]` at `[1]` | byte-equal |
//! | `r99_mat` | `random.99`, bool compare removed | `mediump mat4 u_var2[3]` at `[0]`, `[2]` (zero constants) | byte-equal |
//! | `r75_mix` | `random.75`, struct compare removed | `mat4 u_var2`, `mat4 u_var3[3]` at `[1]`, `vec4 u_var4[5]` at `[0]`, `[2]`, `[4]` | refused: an integer or boolean value |
//! | `r99` | `random.99`, verbatim | `bool u_var0[1]` at `[0]`, `mediump mat4 u_var2[3]` at `[0]`, `[2]` | refused: back-end defect IrIndex |
//!
//! The matched ones run ([`MATCHED`]); the refused ones are `#[ignore]`d,
//! and `refusals_pinned` runs now and holds each refusal's exact text, so a
//! lowering must move its pin.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsuniarr3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The intval refusal, without the `Valhall: ` prefix and the
/// ` is not lowered yet` suffix. `r75_mix` hits it only with all three
/// reads: the mat4, the array element and the vec4 array elements each
/// compile alone and in pairs.
const INT_BOOL: &str = "an integer or boolean value";

/// The back-end defect of `r99`: a bool compare (a bool array element, or
/// a plain bool) beside a mat4 compared to zero constants (an array element
/// or a plain mat4). Without the bool compare it compiles (`r99_mat`).
const IRINDEX: &str = "Valhall back end defect: an invariant of the pipeline did not hold (IrIndex)";

/// The references the compiler makes byte-equal.
const MATCHED: &[&str] = &["r71_mat", "r75_mat", "r99_mat"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[("r75_mix", INT_BOOL), ("r99", IRINDEX)];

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
