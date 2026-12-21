// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The reads and products the translation refuses by name (from_ir/alu.rs,
//! from_ir/mod.rs).

use super::from_ir_tests::{refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = vec4(a.xy * u.zw.xx, 0.0, 1.0);"),
        "a value read in one lane into several",
    );
    refused(
        SHC_STAGE_VERTEX,
        "attribute vec4 a; uniform mat2 u_n; void main() { gl_Position = vec4(a.xy * u_n, 0.0, 1.0); }",
        "a variable read once for several users",
    );
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = vec4(mat3(vec3(u.x, a.y, 0.0), u.xyz, a.xyz) * vec3(0.5), 1.0);"),
        "a matrix product the translation does not build",
    );
}
