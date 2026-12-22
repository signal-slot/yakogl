// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 scene 10 (`bump:bump-render=normals`), fragment shader 487d, on
//! the Mali: one lane of a vector operation on an fp16 look-up's texels in
//! both lanes of an operation's source (the TEX_SWIZZLE family of plan
//! #367, docs/notes/mali-tex-swizzle.md). 487d's `NormalMatrix * vec4(n,
//! 1.0)` with `n = texture2D(NormalMap, TextureCoord).xyz * 2.0 - 1.0`
//! multiplies each column by `n.x`, `n.y`, `n.z` alone. Mesa keeps `n` one
//! operation of two lanes (x, y: `FMA.v2f16 r0, r0^, 0x40000000.h11, ..`)
//! and one of its own for z (`FMA.v2f16 r1, r1^.h00, ..`), and each column's
//! product reads `r0.h11`, `r0.h00`, `r1.h00`.
//! Against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_texswz_7` (the matrix product alone, byte for
//! byte in every region, `tests/mali_ref/mod.rs`) and `gm2_texswz_8`
//! (487d's lighting, an original reduction: byte-equal up to the constant
//! product lower-constprod-rest owns, below).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_487d
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `u_m * vec4(t.xyz * 2.0 - 1.0, 1.0)`: each column's pair times one
/// texel's half in both lanes.
#[test]
fn gm2_texswz_7_matrix_times_texel_lanes_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_texswz_7");
}

/// 487d's shape: the normal through the matrix, normalised, lit by a
/// constant direction and a constant half vector with a power of 100.
/// The vertex regions and the fragment program's first 17 words (the
/// look-up, the matrix product of its texel lanes, `normalize`'s `FRSQ.f16`
/// and the x, y pair's product) are Mesa's; from word 17 on Mesa has
/// reordered `(n.z * rsq) * L.z` into `(n.z * L.z) * rsq`
/// (nir_opt_algebraic.py:2394, "Propagate constants up multiplication
/// chains"), the constant-product family of lower-constprod-rest, as in
/// gm2_nonfin_1 (tests/mali_nonfinite_const.rs). When that lands this
/// becomes `mali_ref::assert_matches_unset("gm2_texswz_8")`.
#[test]
fn gm2_texswz_8_bump_normals_lighting_matches_its_reference_up_to_the_constant_product() {
    let r = mali_ref::Reference::load_unset("gm2_texswz_8");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("gm2_texswz_8 is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    let text = d.join("\n");
    assert!(
        d.iter().all(|l| l.starts_with("fs.fragment")),
        "gm2_texswz_8: a region other than fs.fragment differs:\n{text}"
    );
    let first = text.find("*[").map(|i| &text[i..i + 5]);
    assert!(first.is_none_or(|w| w == "*[17]"), "gm2_texswz_8: the first differing word moved ({first:?}):\n{text}");
}

/// 487d's shape with uniform light vectors (gm2_fsarith_6, refused at the
/// texel lanes before): the same instructions as Mesa's, with the
/// look-up's descriptor word, `pow`'s exponent 100.0 and its scale 24 as
/// immediates where Mesa pushes them as FAU words (one word more, 55
/// against 54: Mesa reads the exponent as the `FMA_RSCALE`'s operand), so
/// the first differing word is word 1, `IADD_IMM.i32 r2, 0x0, #0x20001800`
/// against `MOV.i32 r2, u8.w0`. The values are the same bit for bit
/// (docs/notes/mali-tex-swizzle.md section 3). Byte-equal, it is printed,
/// not a failure.
#[test]
fn gm2_fsarith_6_compiles_with_immediates_where_mesa_pushes_constants() {
    let r = mali_ref::Reference::load_unset("gm2_fsarith_6");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("gm2_fsarith_6 is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    if d.is_empty() {
        println!("gm2_fsarith_6 is byte-equal now: pin it with assert_matches_unset");
        return;
    }
    let text = d.join("\n");
    assert!(
        d.iter().all(|l| l.starts_with("fs.fragment")),
        "gm2_fsarith_6: a region other than fs.fragment differs:\n{text}"
    );
    assert!(
        text.contains("*[ 1] ours 0110c220001800c0") && text.contains("ref  0091c20000000090"),
        "gm2_fsarith_6: the first differing word moved:\n{text}"
    );
    let first = text.find("*[").map(|i| &text[i..i + 5]);
    assert_eq!(first, Some("*[ 1]"), "gm2_fsarith_6: the first differing word moved:\n{text}");
}

const VS: &str = "attribute vec4 a_pos; attribute vec2 a_uv; varying vec2 v_uv; \
                  void main() { v_uv = a_uv; gl_Position = a_pos; }";

/// The texel-lane output words no reference draws stay refused: a texel
/// alone beside a constant or another lane in a colour word (`vec4(t.xyz,
/// 1.0)`, `vec4(t.z, 1.0, ..)`).
#[test]
fn texel_lane_output_words_stay_refused() {
    let fs = |body: &str| {
        format!(
            "precision mediump float; varying vec2 v_uv; uniform sampler2D u_s0; \
             void main() {{ vec4 t = texture2D(u_s0, v_uv); {body} }}"
        )
    };
    let lanes = "a texture result's lanes other than its own pairs in order";
    mali_ref::assert_gap_or_compiles(VS, &fs("gl_FragColor = vec4(t.xyz, 1.0);"), lanes);
    mali_ref::assert_gap_or_compiles(VS, &fs("gl_FragColor = vec4(t.z, 1.0, 0.0, 1.0);"), lanes);
}
