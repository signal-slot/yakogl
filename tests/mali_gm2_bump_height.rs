// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 bump (11, `bump:bump-render=height`) fs 77c5's lit colour beside
//! its three height taps on the Mali (plan #508 fix-tex-bump, TEX_MULTI),
//! against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_bumph_*` (docs/notes/mali-tex-multi.md section
//! 6). The taps are section 5's (`tests/mali_77c5.rs`: a highp coordinate,
//! `FADD_IMM.f32` of the load's word); the colour reads three mediump
//! `vec3` varyings beside them:
//!
//! - the conversions are the pairs of the packed slots (n.x and n.y; n.z
//!   and t.x; t.y and t.z; b.x and b.y), b.z narrowed alone;
//! - `n - s * t` is one `FMA.v2f16` with the scalar negated for x and y,
//!   over the `MKVEC.v2i16` of t.x and t.y that two conversions made, and
//!   one for z;
//! - written to the colour as it is (gm2_bumph_1) the whole sum is grafted
//!   into the store, so `v_n`'s conversions stand before the second
//!   look-up; under `normalize` (gm2_bumph_2, _3, and 77c5) the taps and
//!   their differences keep their statements, before `v_n`;
//! - `pow(x, 100.0)` is the fp32 island between `F16_TO_F32` and the
//!   narrowing `FADD.f32 r1.h0`.
//!
//! gm2_bumph_3's fragment program is 77c5's (section 6).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_bump_height
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The taps and the bent normal written as it is: byte for byte in every
/// region.
#[test]
fn gm2_bumph_1_bent_normal_beside_the_taps_matches_its_reference() {
    mali_ref::assert_matches("gm2_bumph_1");
}

/// `name` compiles, only the fragment program differs from its reference,
/// and the first differing word is `word`.
fn matches_up_to(name: &str, word: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name} is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    let text = d.join("\n");
    assert!(d.iter().all(|l| l.starts_with("fs.fragment")), "{name}: a region other than fs.fragment differs:\n{text}");
    let first = text.find("*[").map(|i| &text[i..i + 5]);
    assert!(first.is_none_or(|w| w == word), "{name}: the first differing word moved ({first:?}):\n{text}");
}

/// The bent normal normalised and lit by one constant direction. The
/// vertex regions and the fragment program's first 34 words (the taps, the
/// bend, the squares' sum and `FRSQ.f16`) are Mesa's; from word 34 on Mesa
/// has taken `normalize`'s `rsq` out of the dot, `(N.z * L.z) * rsq` for
/// our `(N.z * rsq) * L.z` (nir_opt_algebraic.py:2394, "Propagate
/// constants up multiplication chains"): the constant-product family that
/// `tests/mali_487d.rs` pins for gm2_texswz_8. When that lands this
/// becomes `mali_ref::assert_matches("gm2_bumph_2")`.
#[test]
fn gm2_bumph_2_lambert_matches_its_reference_up_to_the_constant_product() {
    matches_up_to("gm2_bumph_2", "*[34]");
}

/// 77c5's whole form: the half-vector dot beside the light's as one pair
/// (the highlight's the low lane), `pow(.., 100.0)` and the two-constant
/// highlight colour. Mesa's up to word 35, the same reorder.
#[test]
fn gm2_bumph_3_whole_form_matches_its_reference_up_to_the_constant_product() {
    matches_up_to("gm2_bumph_3", "*[35]");
}

const VS: &str = "attribute vec4 a_pos; attribute vec2 a_uv; attribute vec3 a_n; attribute vec3 a_t; \
                  varying vec2 v_uv; varying vec2 v_st; varying vec3 v_n; varying vec3 v_t; \
                  void main() { v_uv = a_uv; v_st = a_pos.xy; v_n = a_n; v_t = a_t; gl_Position = a_pos; }";

/// What no gm2_bumph reference draws stays refused as TEX_MULTI (section
/// 6.5): a mediump computed coordinate beside a lit colour, a uniform in
/// the colour, and two textures.
///
/// The shader NIR path (feature `mali-shader-nir`) takes the first, the
/// mediump computed coordinate (plan #557 invariance-snir: `c` read in
/// `dx`'s right-hand side, from_ir glsl_ir.rs `grafts`): measured out of
/// the tree against Mesa 26.2.1's drm-shim draw (tools/mali/deqp_ref.sh,
/// `--uniform-values`), every region is Mesa's to the byte. The other two (a
/// uniform in the colour, two textures) are byte-equal on the path too:
/// with the feature the three are pinned against their references
/// gm2_bumpbody_1..3.
#[test]
fn forms_without_a_reference_stay_refused() {
    let head = "precision mediump float; uniform sampler2D s; uniform sampler2D s1; uniform float u; \
                varying highp vec2 v_uv; varying vec2 v_st; varying vec3 v_n; varying vec3 v_t; void main() {";
    let bodies = [
        "float c = texture2D(s, v_st).x; float dx = texture2D(s, v_st + vec2(0.125, 0.0)).x - c; \
         gl_FragColor = vec4(v_n - 13.0 * dx * v_t, 1.0);",
        "float c = texture2D(s, v_uv).x; float dx = texture2D(s, v_uv + vec2(0.125, 0.0)).x - c; \
         gl_FragColor = vec4(v_n - u * dx * v_t, 1.0);",
        "float c = texture2D(s, v_uv).x; float dx = texture2D(s1, v_uv + vec2(0.125, 0.0)).x - c; \
         gl_FragColor = vec4(v_n - 13.0 * dx * v_t, 1.0);",
    ];
    for (i, b) in bodies.into_iter().enumerate() {
        let fs = format!("{head} {b} }}");
        if cfg!(mali_snir) {
            // Mesa's words of each body are gm2_bumpbody_1..3 (drawn with
            // tools/mali/deqp_ref.sh, --uniform-values); the path is
            // byte-equal on all three.
            mali_ref::assert_matches(&format!("gm2_bumpbody_{}", i + 1));
            continue;
        }
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles, but no reference draws it"),
            Err(e) => assert!(mali_ref::is_gap(&e), "`{b}`: {e}"),
        }
    }
}
