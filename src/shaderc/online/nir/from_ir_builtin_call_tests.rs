// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The calls to built-ins the translation refuses by name (from_ir/call.rs).

use super::from_ir_tests::{refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = radians(a);"), "a call to radians");
    /* atan's nir_copysign at 16 bits (builtins/atan.rs) */
    refused(SHC_STAGE_VERTEX, &vs("mediump vec4 m = a * u; gl_Position = atan(m);"), "a mediump atan");
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = vec4(degrees(2.0));"),
        "a constant call to degrees (Mesa evaluates it",
    );
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = vec4(normalize(vec3(u_m * a)), 1.0);"),
        "a built-in's argument with a shared value",
    );
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = a * radians(0.5);"), "a constant call to radians (Mesa evaluates it");
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = a * mix(1.0, 2.0, 0.5);"),
        "a constant call to mix (Mesa evaluates it",
    );
}
