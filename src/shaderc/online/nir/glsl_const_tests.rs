// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The constant expressions the translation refuses by name (glsl_const.rs,
//! from_ir/reassoc.rs).

use super::from_ir_tests::{refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = a * sqrt(-1.0);"), "a constant expression whose value is NaN");
    /* a `-3.0` (a negation of a literal) and a `const` variable's read
     * move as GLSL moves them (glsl_const.rs `reassociated`), highp or
     * mediump, and the swap is then refused where a literal `3.0`'s is: a
     * vector product made one of two scalars (glsl.rs
     * `reassociate_constant`) */
    for body in [
        "gl_Position = (a * 2.0) * -3.0;",
        "gl_Position = (a * 2.0) * 3.0;",
        "mediump vec4 m = a; gl_Position = (m * 2.0) * -3.0;",
        "const float k = 3.0; gl_Position = (a * 2.0) * k;",
    ] {
        let src = vs(body);
        match super::from_ir_tests::nir_text(SHC_STAGE_VERTEX, &src, None) {
            Err(super::PassError::Mali(super::super::MaliError::ArithConstant)) => {}
            other => panic!("{src}: {other:?}, not the swap's ArithConstant"),
        }
    }
}
