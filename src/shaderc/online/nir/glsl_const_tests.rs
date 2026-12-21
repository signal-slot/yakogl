// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The constant expressions the translation refuses by name (glsl_const.rs,
//! from_ir/reassoc.rs).

use super::from_ir_tests::{refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = a * sqrt(-1.0);"), "a constant expression whose value is NaN");
    refused(
        SHC_STAGE_VERTEX,
        /* mediump: glsl_const.rs `reassociated` takes a highp operation
         * only */
        &vs("mediump vec4 m = a; gl_Position = (m * 2.0) * -3.0;"),
        "a constant expression that is no literal in a sum or product with a constant",
    );
    refused(
        SHC_STAGE_VERTEX,
        &vs("const float k = 2.0; gl_Position = (a * 2.0) * k;"),
        "a constant expression that is no literal in a sum or product with a constant",
    );
    /* a highp `-3.0` (a negation of a literal) moves as GLSL moves it
     * (glsl_const.rs `reassociated`), and the swap is then refused where a
     * literal `3.0`'s is: a vector product made one of two scalars
     * (glsl.rs `reassociate_constant`) */
    for k in ["-3.0", "3.0"] {
        let src = vs(&format!("gl_Position = (a * 2.0) * {k};"));
        match super::from_ir_tests::nir_text(SHC_STAGE_VERTEX, &src, None) {
            Err(super::PassError::Mali(super::super::MaliError::ArithConstant)) => {}
            other => panic!("{src}: {other:?}, not the swap's ArithConstant"),
        }
    }
}
