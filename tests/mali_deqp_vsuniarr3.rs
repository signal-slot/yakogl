// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsuniarr3_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-vsuniarr3`,
//! `docs/notes/mali-deqp-vsuniarr3.md`) against the Mali online compiler: the
//! partly read PLAIN matrix arrays that `deqp_vsuniarr_*`, `deqp_vsuniarr2_*`
//! and `deqp_unif2_*` leave out (they read every element of a mat4 array, or a
//! mat3 element, or are struct members). The refusal is
//! `MaliError::UniformArray`, in the vertex shader, for the highp one; at the
//! tip `mat4_part`, `mat4_col` and `mat2_part` are byte-equal, `mat4_first`
//! differs (word order), `mat4_mul` is refused by the fused multiply-add. The
//! matched ones run ([`MATCHED`]); the rest are `#[ignore]`d. `refusals_pinned` runs now and
//! holds each refusal's exact text, so a lowering must move its pin.
//!
//! The shaders are hand-made in dEQP's `uniform_api` style (not taken from a
//! dEQP run; the dEQP sources were not built for this item). Measured on the
//! host at the tip (HOST-ONLY, `compile_pair`).
//!
//! | Reference | Declaration | Read |
//! |---|---|---|
//! | `mat4_part` | `uniform mediump mat4 u_var[4]` | `u_var[1]` and `[3]` (mediump) |
//! | `mat4_highp` | `uniform highp mat4 u_var[3]` | `u_var[1]` alone (highp) |
//! | `mat4_col` | `uniform mediump mat4 u_var[3]` | one column, `u_var[2][1]` |
//! | `mat2_part` | `uniform mediump mat2 u_var[4]` | `u_var[3]` alone |
//! | `mat4_first` | `uniform mediump mat4 u_var[3]` and a `float` | `u_var[0]` and the float |
//! | `mat4_mul` | `uniform mediump mat4 u_var[2]` | `gl_Position = u_var[1] * a_position` |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsuniarr3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The refusal, without the `Valhall: ` prefix.
const UNIFORM_ARRAY: &str = "a uniform array is not lowered yet";
const FMA: &str = "a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet";

/// The references the compiler makes byte-equal.
const MATCHED: &[&str] = &["mat4_part", "mat4_col", "mat2_part"];

/// The references that compile with other words than Mesa's. `mat4_first`:
/// the same words, Mesa orders the FADD_IMM of `u_var[0]`'s columns with the
/// float's compares differently (words 0-2, 5-7, 10-12 of the varying).
const DIFFERS: &[&str] = &["mat4_first"];

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[("mat4_highp", UNIFORM_ARRAY), ("mat4_mul", FMA)];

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
