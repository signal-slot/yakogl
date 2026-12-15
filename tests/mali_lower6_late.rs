// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Phong's lighting at mediump on the Mali (plan #367 lower-train-6 step
//! 3): glmark2 shading fs 8a64's shape, reduced, against the Mesa 26.2.1
//! drm-shim references `tools/mali/testdata/gm2_l6late_1` .. `_3`, drawn
//! without `--uniform-values` (docs/notes/mali-lower6-late.md).
//!
//! `e = normalize(-p)` is `fneg(fmul(p, rsq))` by Mesa's rule
//! (nir_opt_algebraic.py:2387), its negation after every pair's product.
//! `dot(r, e)`, grafted into the same expression, reads that negation as a
//! source modifier: the selection placed the negation after its reader and
//! refused the shader (FS_OPERAND). It is made at the reader now. With
//! steps 1 and 2 (the dot's operand order, `reflect`'s doubling) the whole
//! program is Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_lower6_late
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const VS: &str = "attribute vec4 pos; attribute vec3 nrm; uniform mat4 mvp; varying vec4 vp; varying vec3 vn; \
                  void main() { vp = mvp * pos; vn = nrm; gl_Position = vp; }";
const HEAD: &str = "vec3 e = normalize(-vp.xyz); vec3 l = normalize(vec3(0.0, 1.0, 0.0) - vp.xyz / vp.w); \
                    vec3 n = normalize(vn);";
const SPECULAR: &str = "vec3 r = reflect(-l, n); float s = pow(max(0.0, dot(r, e)), 100.0);";
const DIFFUSE: &str = "float d = max(0.0, dot(n, l));";
const COLOUR: &str =
    "gl_FragColor = vec4(0.8, 0.8, 0.8, 1.0) * s + vec4(0.02, 0.02, 0.02, 1.0) + vec4(0.0, 0.0, 0.8, 1.0) * d;";

fn fs(body: &str) -> String {
    format!("precision mediump float; varying vec4 vp; varying vec3 vn; void main() {{ {HEAD} {body} }}")
}

/// Phong's specular and diffuse terms: the eye vector's negation a modifier
/// of the dot that reads it (`FMA.v2f16 r1, r2.neg.h11, r3.h11,
/// r1^.neg.h00`, `FMA.v2f16.clamp_0_inf r1, r2^.neg.h00, r3^.h00,
/// r1^.h00`).
#[test]
fn gm2_l6late_1_phongs_lighting_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6late_1");
}

/// The diffuse dot written `dot(l, n)`: the words of gm2_l6late_1's
/// fragment program.
#[test]
fn gm2_l6late_2_the_diffuse_dot_written_the_other_way_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6late_2");
    let (a, b) = (mali_ref::Reference::load_unset("gm2_l6late_1"), mali_ref::Reference::load_unset("gm2_l6late_2"));
    let pa = mali_ref::compile_pair(&a.vs, &a.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let pb = mali_ref::compile_pair(&b.vs, &b.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(pa.fs.code, pb.fs.code);
}

/// The specular term without its `pow`.
#[test]
fn gm2_l6late_3_without_the_pow_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_l6late_3");
}

/// The text of gm2_l6late_1 built here compiles to the reference's words
/// (the constants of this file are the reference's shader).
#[test]
fn the_text_of_this_file_is_the_reference() {
    let r = mali_ref::Reference::load_unset("gm2_l6late_1");
    let a = mali_ref::compile_pair(VS, &fs(&format!("{SPECULAR} {DIFFUSE} {COLOUR}")))
        .unwrap_or_else(|e| panic!("refused: {e}"));
    let b = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(a.digest(), b.digest());
}

/// Without the diffuse term Mesa fuses `dot(N, I)`'s last product and pairs
/// the negated ones (docs/notes/mali-lower6-dot.md, the guard): refused, as
/// before. With the diffuse dot written before the reflection, Mesa grafts
/// both into the colour's expression, the specular term first (its
/// reference is gm2_l6late_1's program); the walk sees the diffuse dot
/// first and has its products in the source's order: refused as before as
/// well, not compiled to other words.
#[test]
fn the_forms_no_reference_draws_stay_refused() {
    let no_diffuse = format!("{SPECULAR} gl_FragColor = vec4(0.8, 0.8, 0.8, 1.0) * s + vec4(0.02, 0.02, 0.02, 1.0);");
    mali_ref::assert_gap_or_compiles(VS, &fs(&no_diffuse), OPERAND);
    let diffuse_first = format!("{DIFFUSE} {SPECULAR} {COLOUR}");
    mali_ref::assert_gap_or_compiles(VS, &fs(&diffuse_first), OPERAND);
}
