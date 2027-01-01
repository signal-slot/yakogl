// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump `dot` with a negated operand on the Mali (plan #367
//! lower-train-6 step 1), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_l6dot_1` .. `_4`, drawn without
//! `--uniform-values` (docs/notes/mali-lower6-dot.md).
//!
//! Mesa's `lower_fdot` makes each lane an `fmul`; a negated operand goes
//! through `fmul(fneg(a), b)` -> `fneg(fmul(a, b))` (nir_opt_algebraic.py:
//! 2387) with the negated operand as `a` wherever it stood, the late fusion
//! keeps that order (`ffma(fneg(a), b, c)`), and a later dot of the same
//! vectors reads the earlier products (`nir_opt_cse`). Until this step the
//! walk kept the source's operand order and the four programs compiled to
//! words that were not Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_lower6_dot
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row), which runs Mesa's passes, the plain dot written first
//! compiles to gm2_l6dot_1's words as Mesa does
//! (`the_plain_dot_written_first_keeps_its_own_order`).
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const VS: &str = "attribute vec4 pos; attribute vec3 nrm; uniform mat4 mvp; varying vec4 vp; varying vec3 vn; \
                  void main() { vp = mvp * pos; vn = nrm; gl_Position = vp; }";

fn fs(body: &str) -> String {
    format!(
        "precision mediump float; varying vec4 vp; varying vec3 vn; void main() {{ \
         vec3 n = normalize(vn); vec3 l = normalize(vec3(0.0, 1.0, 0.0) - vp.xyz / vp.w); {body} }}"
    )
}

const BOTH: &str =
    "gl_FragColor = vec4(0.8, 0.8, 0.8, 1.0) * s + vec4(0.02, 0.02, 0.02, 1.0) + vec4(0.0, 0.0, 0.8, 1.0) * d;";

/// `dot(n, -l)` then `dot(n, l)`, `l` a normalized difference whose z is a
/// negation itself: `FMA.v2f16 r3, r2.neg.h11, r0.h11, r1.h00` (the negated
/// operand first), and the diffuse dot reading `l` first as well (`FMA.v2f16
/// r1, r2.h11, r0.h11, r1^.neg.h00`).
#[test]
fn gm2_l6dot_1_a_negated_dot_and_its_plain_twin_match_their_reference() {
    mali_ref::assert_matches_unset("gm2_l6dot_1");
}

/// The same two dots of `l = normalize(vp.xyz)`: every lane's product
/// negated.
#[test]
fn gm2_l6dot_2_every_lane_negated_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6dot_2");
}

/// `pow(max(0.0, dot(n, -l)), 100.0)` beside the diffuse dot.
#[test]
fn gm2_l6dot_3_under_a_pow_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6dot_3");
}

/// `dot(-l, n)`, the negation written first: the same words as
/// gm2_l6dot_3's fragment program.
#[test]
fn gm2_l6dot_4_the_negation_written_first_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6dot_4");
    let (a, b) = (mali_ref::Reference::load_unset("gm2_l6dot_3"), mali_ref::Reference::load_unset("gm2_l6dot_4"));
    let pa = mali_ref::compile_pair(&a.vs, &a.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let pb = mali_ref::compile_pair(&b.vs, &b.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(pa.fs.code, pb.fs.code);
}

/// The form is Mesa's only while a later instruction reads the last lane's
/// product (the late fusion then leaves it alone). With no later dot of the
/// same vectors Mesa fuses that product into the chain and pairs the
/// negated ones (gm2_cprod_2's `FMA.v2f16 r6, r4.h10, r0.h10, 0x0.neg`): the
/// old walks have no lowering and refuse by name. The shader NIR path gives
/// Mesa's words for gm2_cprod_2.
#[test]
fn a_negated_dot_whose_last_product_has_no_later_reader_is_refused() {
    let alone =
        "float s = max(0.0, dot(n, -l)); gl_FragColor = vec4(0.8, 0.8, 0.8, 1.0) * s + vec4(0.02, 0.02, 0.02, 1.0);";
    mali_ref::assert_gap_or_compiles(VS, &fs(alone), OPERAND);
    if cfg!(mali_snir) {
        mali_ref::assert_matches_unset("gm2_cprod_2");
    } else {
        mali_ref::assert_gap_or_compiles_ref("gm2_cprod_2", OPERAND);
    }
}

/// The plain dot written first takes its products in the source's order and
/// the negated dot after it reads them (the walk's order; Mesa grafts both
/// into the colour's expression, the negated one first, which this walk
/// does not see): compiled as before this step, to words that are not
/// gm2_l6dot_1's. The shader NIR path grafts as Mesa does: gm2_l6dot_1's
/// fragment words.
#[test]
fn the_plain_dot_written_first_keeps_its_own_order() {
    let first = format!("float d = max(0.0, dot(n, l)); float s = max(0.0, dot(n, -l)); {BOTH}");
    let a = mali_ref::compile_pair(VS, &fs(&first)).unwrap_or_else(|e| panic!("refused: {e}"));
    let r = mali_ref::Reference::load_unset("gm2_l6dot_1");
    let b = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(a.fs.code.len(), b.fs.code.len());
    if cfg!(mali_snir) {
        assert_eq!(a.fs.code, b.fs.code);
    } else {
        assert_ne!(a.fs.code, b.fs.code);
    }
}
