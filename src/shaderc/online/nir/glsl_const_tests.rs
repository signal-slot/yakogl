// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The constant expressions the translation refuses by name (glsl_const.rs,
//! from_ir/reassoc.rs).

use super::from_ir_tests::{refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = a * sqrt(-1.0);"), "a constant expression whose value is NaN");
    /* mediump: glsl_const.rs `reassociated` takes a highp operation's own
     * constant only, but a literal's negation is the same value at any
     * width, so `-3.0` moves here too and the stage is past this site
     * (deqp_snsq_allf_f82, tests/mali_snir_snsq.rs) */
    let src = vs("mediump vec4 m = a; gl_Position = (m * 2.0) * -3.0;");
    if let Err(super::PassError::Refused { shape, .. }) = super::from_ir_tests::nir_text(SHC_STAGE_VERTEX, &src, None) {
        assert!(!shape.contains("a constant expression that is no literal"), "{src}: refused at the site: {shape}");
    }
    /* a highp `-3.0` (a negation of a literal) and a `const` variable's
     * read move as GLSL moves them (glsl_const.rs `reassociated`), and the
     * swap is then refused where a literal `3.0`'s is: a vector product
     * made one of two scalars (glsl.rs `reassociate_constant`) */
    for k in ["-3.0", "3.0", "k"] {
        let src = vs(&format!("const float k = 3.0; gl_Position = (a * 2.0) * {k};"));
        match super::from_ir_tests::nir_text(SHC_STAGE_VERTEX, &src, None) {
            Err(super::PassError::Mali(super::super::MaliError::ArithConstant)) => {}
            other => panic!("{src}: {other:?}, not the swap's ArithConstant"),
        }
    }
}

/// A sum or product of two constant operands, a literal and a tree of the
/// same operation with a literal in it: GLSL moves nothing there and NIR
/// folds the tree in the source's order, so the tree is the literal of
/// NIR's value of it (glsl_const.rs `reassociated`, `stepped`): each step
/// at fp16 in a tree lower_precision lowers, at fp32 otherwise.
#[test]
fn a_product_of_constants_is_folded_in_the_source_s_order() {
    use crate::shaderc::SHC_STAGE_FRAGMENT;
    let fs = "precision mediump float; varying mediump float b; const vec4 p = vec4(0.5, 1.5, 2.0, 3.0); void main() \
              { vec4 f = vec4(4.0, -3.0, 1.0, 2.0) * p * vec4(0.5, -1.5, 2.0, 1.0); gl_FragColor = f + vec4(b); }";
    let vs_partner = super::from_ir_tests::hand_partner(SHC_STAGE_FRAGMENT, fs);
    let text = super::from_ir_tests::nir_text(SHC_STAGE_FRAGMENT, fs, Some(&vs_partner)).expect("the stage translates");
    /* vec4(4.0, -3.0, 1.0, 2.0) * p at fp16, read before the last factor */
    assert!(text.contains("16x4   %3 = load_const (0x4000, 0xc480, 0x4000, 0x4600)"), "{text}");
    assert!(text.contains("fmul %19, %21"), "{text}");
    let src = vs("const vec4 p = vec4(0.1, 1.5, 2.0, 3.0); \
                  gl_Position = a + vec4(4.0, -3.0, 1.0, 2.0) * p * vec4(0.5, -1.5, 2.0, 1.0);");
    let text = super::from_ir_tests::nir_text(SHC_STAGE_VERTEX, &src, None).expect("the stage translates");
    /* 4.0 * 0.1 in fp32 (0x3ecccccd), not 0.5 * 0.1 first */
    assert!(text.contains("load_const (0x3ecccccd, 0xc0900000, 0x40000000, 0x40c00000)"), "{text}");
}
