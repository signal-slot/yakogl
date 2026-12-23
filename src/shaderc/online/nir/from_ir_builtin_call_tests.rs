// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The calls to built-ins the translation refuses by name (from_ir/call.rs).

use super::from_ir_tests::{nir_text, refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    /* radians and degrees are Mesa's bodies (builtins/radians.rs); a
     * product with a constant around or inside one is GLSL's
     * reassociate_constant's, not modelled */
    for src in [vs("gl_Position = radians(a);"), vs("gl_Position = degrees(a);")] {
        assert!(nir_text(SHC_STAGE_VERTEX, &src, None).is_ok(), "{src}: refused");
    }
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = 2.0 * radians(a);"), "a call to radians or degrees in a product");
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = vec4(degrees(2.0));"),
        "a constant call to degrees (Mesa evaluates it",
    );
    /* a matrix product that is a built-in's argument is flattened ahead
     * of the statement and its flattening_tmp read by each copy (call.rs
     * `mark_arg`, glmark2's cel vs); one deeper inside the argument is
     * not */
    let src = vs("gl_Position = vec4(normalize(vec3(u_m * a)), 1.0);");
    assert!(nir_text(SHC_STAGE_VERTEX, &src, None).is_ok(), "{src}: refused");
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = vec4(normalize(vec3(u_m * a) + vec3(u_m * a)), 1.0);"),
        "a matrix product outside an assignment's tree",
    );
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = a * radians(0.5);"), "a constant call to radians (Mesa evaluates it");
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = a * mix(1.0, 2.0, 0.5);"),
        "a constant call to mix (Mesa evaluates it",
    );
}
