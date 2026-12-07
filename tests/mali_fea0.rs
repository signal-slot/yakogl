// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 scene 8 (shading=cel) fragment shader fea0's first refusal at the
//! integration tip (plan #367 proto-scene8-fea0): `normalize(-p)` of a
//! mediump varying, whose `dot(-p, -p)` is a product of two negations,
//! `fmul(fneg(a), fneg(b))`. Mesa's rule `fmul(fneg(a), b)` is
//! `fneg(fmul(a, b))` (nir_opt_algebraic.py:2387) twice, then
//! `fneg(fneg(m))` is `m` (:230): `fmul(a, b)`. Checked against the Mesa
//! 26.2.1 drm-shim reference `tools/mali/testdata/gm2_cprod_1`, byte for
//! byte (docs/notes/mali-constprod-lowering.md S2 and section 9).
//!
//! refract fs 3fae's reduction gm2_cprod_3 had the same first refusal and
//! compiles with it; its 40 words are Mesa's 40 with the factors of one
//! product in another order (five before plan #367 lower-train-6 step 1)
//! and refract()'s two products fused the other way round (section 9 of
//! the note), pinned at its first differing word.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fea0
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `normalize(-vp.xyz)` at mediump: the negations meet in the dot product
/// and cancel, one `FMA.v2f16` pair of `p * p` as Mesa's.
#[test]
fn gm2_cprod_1_a_normalize_of_a_negation_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_cprod_1");
}

/// The late rule `vec2(fneg@16(a), b)` is `fmul(vec2(a, b), vec2(-1.0,
/// 1.0))` (nir_opt_algebraic.py:3871) still holds for a scalar `fneg`
/// beside a constant: the arm the lane of a vector `fneg` now leaves.
#[test]
fn deqp_constop_op_minus_keeps_its_late_fneg_rule() {
    mali_ref::assert_matches("deqp_constop_op_minus_lowp_float_fs");
}

/// `refract(normalize(-vp.xyz), n, 1.2)` (refract fs 3fae's shape): past
/// the product of two negations the program compiles, 40 words as Mesa's.
/// Words 18 to 20, `dot(N, I)`'s products of the negated `I`, are Mesa's
/// since plan #367 lower-train-6 step 1 (the negated operand first,
/// docs/notes/mali-lower6-dot.md). Word 22 holds Mesa's product with its
/// two factors exchanged (`FMA.v2f16 r5, r5^.neg.h00, u2.w0, ..` against
/// our `u2.w0.neg, r5^.h00`), and words 26 to 29 fuse refract()'s `eta *
/// I - t * N` from its other product (Mesa: `t * N`, then `ffma(-I, eta,
/// -that)`; ours: `eta * I`, then `ffma(-t, N, -that)`). No other region
/// differs. When a later lowering moves the first differing word, this
/// pin moves with it.
#[test]
fn gm2_cprod_3_refract_compiles_and_differs_from_word_22() {
    let r = mali_ref::Reference::load_unset("gm2_cprod_3");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("gm2_cprod_3 is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    let text = d.join("\n");
    assert!(
        d.iter().all(|l| l.starts_with("fs.fragment")),
        "gm2_cprod_3: a region other than fs.fragment differs:\n{text}"
    );
    assert!(text.contains("40 words ours, 40 reference"), "gm2_cprod_3: the word count moved:\n{text}");
    let first = text.find("*[").map(|i| &text[i..i + 5]);
    assert_eq!(first, Some("*[22]"), "gm2_cprod_3: the first differing word moved:\n{text}");
}
