// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 `shaders.random.all_features` cases that glsl.rs refused
//! as `MaliError::ArithConstant` after fix-negproducts (plan #494, item
//! nc-arithk-glsl; tipmeasure-s3d's NC-ARITHK-GLSL): fragment 38, 48, 56,
//! 79 and vertex 6, 17, 77, 94. Each refusal (the mixed-width swap of
//! `Tree::reassociate_constant`, a failed `Tree::hoist_operand` in
//! `Tree::neg_products`, `Tree::neg_chain`) was on a constant expression
//! the GLSL front end folds whole before `do_algebraic` and NIR see it: a
//! built-in call of constant arguments (`asin(-0.375)`,
//! `exp(acos(float(j)) * -0.25)`), a global's constant initializer
//! (`-3.75 * tan(..)`), a read of a `const` global (`exp(-0.5 * e)`).
//! Where a rule cannot take such a tree (`Tree::const_expr`), glsl.rs now
//! leaves it to the builders' constant folding, the negated literal made
//! one constant as the front end makes it (`Tree::neg_literal_folded`);
//! where a rule can, it still does (tests/mali_c1_vredchain.rs's
//! `all_features_vertex_52`).
//!
//! The references `tools/mali/testdata/deqp_negchain2_*` are the cases'
//! programs verbatim (VK-GL-CTS 93bca01, the host's FMA-contracted
//! generator), made with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1). The shader NIR path (the default build) compiles all eight
//! byte-equal, and [`SNIR_LOWERED`] holds them to it. `vertex_77` is in
//! [`DIFFERS`] for the old walks, which compile it with other words, for two
//! causes outside these passes (its varying `v_color`): `exp(b2f(c))` is
//! Mesa's `bcsel(c, e, 1.0)` (a `CSEL` of the folded constants) where the
//! old walks multiply and run `FEXP`, and the lane `exp(ae * -0.5)` of the
//! non-`const` global `ae` is folded with `expf` (varying_use.rs, GLSL's
//! constant rule) where Mesa's NIR folds `exp2f(x * log2(e))`, one ulp
//! apart (`0x3E845CB2` against `0x3E845CB3`). The old walks stop each of the
//! other seven at a later gap, never at the constant product again
//! (`REFUSED` names each one's refusal; a case that moves on is printed).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_negchain_rest::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The refusal glsl.rs gave every case before (`MaliError::ArithConstant`).
#[cfg(not(mali_snir))]
const ARITH_CONSTANT: &str = "a constant product in a shape Mesa's algebraic rules move or fold";

/// The cases the old walks refuse, each with the gap that refuses it.
#[cfg(not(mali_snir))]
const REFUSED: &[(&str, &str)] = &[
    ("all_features_fragment_38", "an integer or boolean value"),
    ("all_features_fragment_48", "a gl_FragColor lane other than the varying's own lane or a constant"),
    ("all_features_fragment_56", "arithmetic other than +, -, *"),
    ("all_features_fragment_79", "arithmetic other than +, -, *"),
    ("all_features_vertex_6", "a constant operation on or to a value that is not a finite normal float"),
    ("all_features_vertex_17", "control flow (if, a loop, a return before the end)"),
    ("all_features_vertex_94", "arithmetic other than +, -, *"),
];

/// The cases the shader NIR path compiles byte-equal.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "all_features_fragment_38",
    "all_features_fragment_48",
    "all_features_fragment_56",
    "all_features_fragment_79",
    "all_features_vertex_6",
    "all_features_vertex_17",
    "all_features_vertex_77",
    "all_features_vertex_94",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The cases the old walks compile, not byte-equal yet (see above).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["all_features_vertex_77"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

#[cfg(not(mali_snir))]
#[test]
fn no_constant_product_refusal() {
    let mut broken = Vec::new();
    for (name, gap) in REFUSED {
        let name = format!("deqp_negchain2_{name}");
        match mali_ref::outcome(&name) {
            Err(e) if e.contains(ARITH_CONSTANT) => {
                broken.push(format!("{name}: refused as a constant product again: {e}"))
            }
            Err(e) if !mali_ref::is_gap(&e) => broken.push(format!("{name}: refused with no gap's message: {e}")),
            _ => {}
        }
        if let Some(m) = mali_ref::refusal_change(&name, gap) {
            broken.push(m);
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_negchain2_", SNIR_LOWERED, DIFFERS);
}
