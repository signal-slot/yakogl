// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `reflect(-l, n)` at mediump on the Mali (plan #367 lower-train-6 step
//! 2), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_l6refl_1` .. `_4`, drawn without
//! `--uniform-values` (docs/notes/mali-lower6-reflect.md).
//!
//! `reflect(I, N)` is `I - 2.0 * dot(N, I) * N`; Mesa makes `2.0 * d`
//! `fadd(d, d)` (nir_opt_algebraic.py:274) and the negation a modifier of
//! the two products that read it: `FADD.v2f16 r5, r5^.h00, r5^.h00`, then
//! `FMA.v2f16 .., r5.neg.h00, ..`. The selection had that form only for a
//! dot of varyings' lanes and uniforms' components (`vec_tree`,
//! fsvec_reflect_mediump); with a negation or a constant under the dot it
//! made `FMA.v2f16 .., 0x40000000.neg.h11, 0x0.neg`, a product by -2.0,
//! and the four programs compiled to words that were not Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_lower6_reflect
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The words of the reference's fragment program, as text.
fn fragment_text(name: &str) -> String {
    let r = mali_ref::Reference::load_unset(name);
    let at = r.json.find("\"fs.fragment\"").expect("the reference has fs.fragment");
    r.json[at..].to_string()
}

/// `reflect(-l, n)` of a normalized difference, read by `dot(r, n)`, beside
/// the diffuse dot.
#[test]
fn gm2_l6refl_1_a_reflection_of_a_negation_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6refl_1");
    let text = fragment_text("gm2_l6refl_1");
    assert!(text.contains("FADD.v2f16 r5, r5^.h00, r5^.h00"), "the reference doubles the dot with an FADD");
    assert!(!text.contains("0x40000000"), "the reference has no product by 2.0");
}

/// The reflection's z lane alone under a `pow`.
#[test]
fn gm2_l6refl_2_one_lane_under_a_pow_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6refl_2");
}

/// `l = normalize(p.xyz)`: no constant under the dot, every lane negated.
#[test]
fn gm2_l6refl_3_of_a_normalized_varying_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6refl_3");
}

/// The reflection's z lane alone, no `pow`.
#[test]
fn gm2_l6refl_4_one_lane_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6refl_4");
}

/// The form `vec_tree` had already (a dot of varyings' lanes) is unchanged.
#[test]
fn fsvec_reflect_mediump_still_matches_its_reference() {
    mali_ref::assert_matches("fsvec_reflect_mediump");
}
