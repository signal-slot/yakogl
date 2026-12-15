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
//! compiles with it, byte for byte since plan #508 fix-tex-refract
//! (docs/notes/mali-fs-refract.md).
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

/// `refract(normalize(-vp.xyz), n, 1.2)` (refract fs 3fae's shape): byte
/// for byte since plan #508 fix-tex-refract. Word 22's product has the
/// value first for a `const float` ratio too (`FMA.v2f16 r5, r5^.neg.h00,
/// u2.w0, ..`), and words 26 to 29 fuse `eta * I - t * N` as Mesa does for
/// a negated `I` (`t * N`, then `ffma(-I, eta, -that)`;
/// docs/notes/mali-fs-refract.md, "fs 3fae's look-ups").
#[test]
fn gm2_cprod_3_refract_of_a_negated_eye_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_cprod_3");
}
