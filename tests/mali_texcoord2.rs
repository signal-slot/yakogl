// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! TEX_COORD2 on the Mali (plan #367 lower-train-2, from proto-texcoord2): a
//! lone look-up at two computed lanes of a wider varying, against the Mesa
//! 26.2.1 drm-shim references `tools/mali/testdata/gm2_nbshrf_3..5`, byte
//! for byte (docs/notes/mali-tex-coords.md, section "TEX_COORD2"):
//!
//! - gm2_nbshrf_4, `texture2D(m, sc.st * 0.5 + 0.5)` of a `vec4 sc`: the
//!   load `.v4`, `V2F32_TO_V2F16 r0, r0^, r1^` of lanes 0 and 1, one
//!   `FMA.v2f16 r0, r0^, 0x38000000.h11, 0x38000000.h11`, then
//!   `F16_TO_F32` of each half and the two moves into the staging pair;
//! - gm2_nbshrf_3 (`sc / sc.w`) and _5 (shadow's whole test): byte-equal
//!   since plan #367 lower-train-4 (vec-div), their `FMA.v2f16 r0, r0^,
//!   r1^.h00, 0x0.neg` coordinate of the reciprocal's splat.
//!
//! And a cube direction that is a `vec3` varying less a mediump `vec3`
//! uniform, lane for lane (plan #543 texcoord), against
//! `tools/mali/testdata/deqp_texcoord2_cube_sub_uni` (Mesa 26.2.1 drm-shim,
//! dEQP-GLES2 `shaders.random.texture.fragment.111`'s pair):
//!
//! - `textureCube(a, c - b)`: x and y of the `.v3` load narrowed as one
//!   pair (`V2F32_TO_V2F16`), z alone (`FADD.f32 r1.h0, r2^, 0x0.neg`),
//!   the uniform's x and y subtracted as one pair (`FADD.v2f16 r0, r0^,
//!   u2.w0.neg`), its z alone (`FADD.v2f16 r1, r1^.h00, u2.w1.neg.h00`),
//!   then each lane widened into the cube rows (`cube_uniform_difference`,
//!   `src/shaderc/online/mali/nir_fs/instr_tex.rs`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_texcoord2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// A vec4 varying's first two lanes in one multiply-add of splat constants.
/// Drawn with `--uniform-values` (931d5325); its fragment program reads no
/// uniform, so the draw without the option gives the same words.
#[test]
fn gm2_nbshrf_4_matches_its_reference() {
    mali_ref::assert_matches("gm2_nbshrf_4");
}

/// _3 and _5 divide the varying by its w first: since plan #367
/// lower-train-4 (vec-div) both are byte-equal, their coordinate
/// `FMA.v2f16 r0, r0^, r1^.h00, 0x0.neg` of the reciprocal's splat
/// (`tests/mali_vec_div.rs`, docs/notes/mali-vec-div.md).
#[test]
fn gm2_nbshrf_3_matches_its_reference() {
    mali_ref::assert_matches("gm2_nbshrf_3");
}

#[test]
fn gm2_nbshrf_5_matches_its_reference() {
    mali_ref::assert_matches("gm2_nbshrf_5");
}

/// The neighbours of nbshrf_4 that no reference draws keep the `TexCoord`
/// refusal: a sum alone (Mesa's `FADD_IMM.v2f16`, gm2_constfold_5's form),
/// a product alone, a constant pair of two values, lanes 2 and 3, a
/// uniform, a negation, and the colour reading another lane of the load.
#[test]
fn unmeasured_varying_coordinates_stay_refused() {
    const VS: &str = "attribute vec4 p; varying vec4 v; void main() { gl_Position = p; v = p; }";
    let tc = "a texture coordinate other than a vec2 varying read whole or two constants";
    for body in [
        "texture2D(s, v.st + 0.25)",
        "texture2D(s, v.st * 0.5)",
        "texture2D(s, v.st * vec2(0.5, 0.25) + 0.5)",
        "texture2D(s, v.st * 0.5 + vec2(0.5, 0.25))",
        "texture2D(s, v.zw * 0.5 + 0.5)",
        "texture2D(s, v.st * u)",
        "texture2D(s, -v.st)",
        "texture2D(s, v.st * 0.5 + 0.5) * v.z",
    ] {
        let fs = format!(
            "precision mediump float; uniform sampler2D s; uniform vec2 u; varying vec4 v; \
             void main() {{ gl_FragColor = {body}; }}"
        );
        mali_ref::assert_gap_or_compiles(VS, &fs, tc);
    }
}

/// `textureCube(a, c - b)` of a `vec3` varying and a mediump `vec3`
/// uniform (dEQP-GLES2 shaders.random.texture.fragment.111).
#[test]
fn deqp_texcoord2_cube_sub_uni_matches_its_reference() {
    mali_ref::assert_matches("deqp_texcoord2_cube_sub_uni");
}

/// The neighbours of the varying-less-uniform direction that no reference
/// draws keep a gap: the uniform first (`b - c`), a sum (`c + b`), a
/// bias, a second varying beside the direction's, the uniform's lanes
/// swizzled, and three float uniforms in a row in its place. Each is
/// refused as a gap or compiles, never a defect.
#[test]
fn unmeasured_cube_uniform_directions_stay_gaps() {
    let tc = "a texture coordinate other than a vec2 varying read whole or two constants";
    for (decl, body) in [
        ("varying vec3 c;", "textureCube(a, b - c)"),
        ("varying vec3 c;", "textureCube(a, c + b)"),
        ("varying vec3 c; varying float w;", "textureCube(a, c - b, w)"),
        ("varying vec3 c; varying float w;", "textureCube(a, c - b) * w"),
        ("varying vec3 c;", "textureCube(a, c - b.zxy)"),
        ("varying vec3 c; uniform float f, g, h;", "textureCube(a, c - vec3(f, g, h))"),
    ] {
        let vs = format!(
            "attribute vec4 p; {decl} void main() {{ gl_Position = p; c = p.xyz;{} }}",
            if decl.contains(" w;") { " w = p.w;" } else { "" }
        );
        let fs = format!(
            "precision mediump float; uniform samplerCube a; uniform mediump vec3 b; {decl} \
             void main() {{ gl_FragColor = {body}; }}"
        );
        mali_ref::assert_gap_or_compiles(&vs, &fs, tc);
    }
}
