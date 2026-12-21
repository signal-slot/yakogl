// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shapes GLSL's own passes change that the translation refuses by name
//! (from_ir/glsl_ir.rs).

use super::from_ir_tests::{refused, vs};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    /* a projective coordinate read once (pow's argument is grafted,
     * tests/mali_snir_glcel.rs) */
    refused(
        SHC_STAGE_FRAGMENT,
        "precision highp float; uniform sampler2D s; void main() { vec4 c = gl_FragCoord * 2.0; \
                 gl_FragColor = texture2DProj(s, c); }",
        "a local read once, inside a built-in's argument",
    );
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = min(max(a, 0.0), 0.5);"),
        "a min of a max with constants that GLSL's opt_algebraic makes sat(min(x, b))",
    );
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = min(max(a, -1.0), 2.0);"),
        "a min of a max with constants no saturate rule",
    );
    refused(
        SHC_STAGE_VERTEX,
        &vs("vec4 t = max(a, 0.0); gl_Position = min(t, 1.0);"),
        "a min of a max with constants through a grafted local",
    );
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = max(min(max(a, 0.0), 1.0), u);"), "a saturate in a longer tree");
    refused(
        SHC_STAGE_VERTEX,
        &vs("vec4 t = a * u; float x = t.x; gl_Position = vec4(x, (t = u).y, 0.0, 1.0);"),
        "a right-hand side the IR computes ahead of a store to a local it reads",
    );
}
