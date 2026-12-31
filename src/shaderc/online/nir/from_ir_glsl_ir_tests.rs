// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shapes GLSL's own passes change that the translation refuses by name
//! (from_ir/glsl_ir.rs).

use super::from_ir_tests::{nir_text, refused, vs};
use crate::shaderc::SHC_STAGE_VERTEX;

#[test]
fn shapes_outside_the_rules_are_refused_by_name() {
    refused(
        SHC_STAGE_VERTEX,
        &vs("vec4 t = a * u; gl_Position = vec4(t.x * 2.0, (t = u).y, 0.0, 1.0);"),
        "a right-hand side the IR computes ahead of a store to a local it reads",
    );
}

/// The trees of mins and maxes that from_ir/minmax.rs does not build.
#[test]
fn trees_of_mins_and_maxes_outside_the_rules_are_refused_by_name() {
    for (e, want) in [
        ("a * max(min(u, 0.5), 1.0)", "leaves a constant"),
        ("clamp(max(max(a, u), u.wzyx), 0.0, 1.0)", "three or more mins or maxes of one kind"),
    ] {
        refused(SHC_STAGE_VERTEX, &vs(&format!("gl_Position = {e};")), want);
    }
}

/// A vector's tree that the pass leaves with floats alone, for which Mesa
/// has no words (ir_validate.cpp:781): every operation of the source is made.
#[test]
fn a_tree_left_with_floats_alone_is_made_as_written() {
    for (e, count) in [("max(clamp(vec2(0.0), a.x, u.x), vec2(0.5))", [2, 1]), ("clamp(a.xy, 0.5, 0.25)", [1, 1])] {
        let src = vs(&format!("vec2 r = {e}; gl_Position = vec4(r, 0.0, 1.0);"));
        let text = nir_text(SHC_STAGE_VERTEX, &src, None).unwrap_or_else(|x| panic!("{e}: {x:?}"));
        assert_eq!(["fmax", "fmin"].map(|op| text.matches(&format!("= {op} ")).count()), count, "{e}:\n{text}");
    }
}
