// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The product of two negations in a mediump fragment shader on the Mali
//! (plan #367, family `ARITH_CONST`, step NEGNEG), against the Mesa 26.2.1
//! drm-shim references `tools/mali/testdata/gm2_negneg_1` .. `_4`, byte for
//! byte (docs/notes/mali-negneg.md). `fmul(fneg(a), fneg(b))` is
//! `fmul(a, b)` (nir_opt_algebraic.py's negation propagation twice, then
//! `fneg(fneg(x))`); `normalize(-p)` is the shape glmark2's lit shaders
//! (phong `8a64`, cel `fea0`, refract `3fae`) reach it through, as
//! `dot(-p, -p)`.
//!
//! None of the references has a uniform: each is byte-equal drawn with and
//! without `--uniform-values`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_negneg
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `vec3 e = -p.xyz; dot(e, e)`: the three lane products of two negations.
#[test]
fn gm2_negneg_1_a_dot_of_a_negation_with_itself_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_negneg_1");
    mali_ref::assert_matches("gm2_negneg_1");
}

/// `vec4(normalize(-p.xyz), 1.0)`: the dot product of the negation with
/// itself under the reciprocal square root, `fneg(fmul(p, rsq))` on the
/// lanes, the z lane's fneg alone beside the 1.0 (no `vec2(-1.0, 1.0)`
/// product: the word is the colour, not `is_only_used_as_float`).
///
/// Defect NEGNEG-ORDER (docs/notes/mali-negneg.md, 3): every word matches
/// but two are swapped. Mesa runs both pairs' `fmul` before their `fneg`
/// (the rewrite's `fneg` follows the whole vector product); ours runs pair 0's
/// `fmul` and `fneg`, then pair 1's (`FADD.v2f16 r0, r0^.neg` at [8], the z
/// product at [9]).
#[test]
#[ignore = "defect NEGNEG-ORDER: words [8] and [9] swapped (docs/notes/mali-negneg.md, 3)"]
fn gm2_negneg_2_a_normalized_negation_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_negneg_2");
    mali_ref::assert_matches("gm2_negneg_2");
}

/// phong's eye term: `max(0.0, dot(normalize(n), normalize(-p)))`.
///
/// Defect NEGNEG-ORDER (docs/notes/mali-negneg.md, 3): Mesa computes
/// `normalize(n)` before `normalize(-p)` (ours follows the source), and its
/// dot product's `ffma` carries the negation on the other multiplicand
/// (`FMA.v2f16 r1, r2.neg.h11, r0.h11`, ours `r2.h11, r0.neg.h11`). The
/// same arithmetic: a product's sign is exact either way.
#[test]
#[ignore = "defect NEGNEG-ORDER: order of the two normalizes and the fneg's operand (docs/notes/mali-negneg.md, 3)"]
fn gm2_negneg_3_phongs_eye_term_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_negneg_3");
    mali_ref::assert_matches("gm2_negneg_3");
}

/// Two different negated lanes multiplied: `-p.x * -n.y`.
#[test]
fn gm2_negneg_4_a_product_of_two_negated_lanes_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_negneg_4");
    mali_ref::assert_matches("gm2_negneg_4");
}
