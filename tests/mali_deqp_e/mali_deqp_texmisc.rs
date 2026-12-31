// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_texmisc_*` (plan #387, item
//! texmisc-ref: the dEQP-GLES2 cases whose first refusal at the tip
//! `ca7cdc52` is `MaliError::TexVertex`, `MaliError::TexKind` or
//! `MaliError::FragCoordMediump`; see `docs/notes/mali-deqp-texmisc.md`).
//! One test per reference:
//!
//! - `TexVertex` (vertex shaders, the `compare_vec4` harness of
//!   `uniform_api` on a mediump sampler's texels): `tv_2d_compare`,
//!   `tv_cube_compare`, `tv_2d_array_compare`
//!   (`uniform_api.value.initial.render.{basic,basic_array}.sampler*_vertex`),
//!   `tv_rnd_2d` (`uniform_api.random.30`), `tv_rnd_cube_array` (`.33`);
//! - `TexKind` (fragment shaders, the cases new at the tip; the 27 of
//!   `37305608` are `deqp_fmaloc_tk_*`, pinned in `tests/mali_deqp_b/mali_deqp_fmaloc.rs`):
//!   `tk_rnd_proj_swizzle` (`shaders.random.texture.fragment.131`),
//!   `tk_rnd_proj_sum` (`.142`), `tk_rnd_bias_fragcolor` (`.124`),
//!   `tk_rnd_bias_two` (`.41`), `tk_rnd_bias_proj` (`.108`),
//!   `tk_rnd_cube_bias` (`.121`);
//! - `FragCoordMediump` (fragment shaders that never read `gl_FragCoord`:
//!   the fp16 vector of int-converted lanes): `fcm_int_to_float`,
//!   `fcm_ivec2_to_vec2`, `fcm_int_bool_to_vec2`, `fcm_int_to_mat2`
//!   (`shaders.conversions.*`), `fcm_rnd_int_lanes`
//!   (`shaders.random.texture.fragment.88`), `fcm_eval_order`
//!   (`shaders.functions.misc.argument_eval_order_1_fragment`).
//!
//! The dEQP pairs are verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca01); each `.license`
//! sidecar names the case.
//!
//! `tk_rnd_bias_proj` compiles (byte-equal since plan #387's
//! mali-train-3c), `tv_2d_compare`, `tv_2d_array_compare` and `tv_rnd_2d`
//! since mali-train-5h-v step TV1 and `tv_cube_compare` since its step TV1c
//! ([`MATCHED`]); each other test is ignored, and `vertex_words_lowered`
//! byte-compares the vertex shader of a pair still refused by its fragment
//! shader ([`VS_LOWERED`]). `contract` checks every `deqp_texmisc_*` reference
//! on disk (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal
//! and every other one compiles or is refused as a gap, never a back-end defect
//! or a panic; the lowering removes the `ignore` and adds the reference to
//! `MATCHED`.
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_texmisc::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Byte-equal since plan #387's mali-train-5h-v step TV1 (nir.rs
/// `vs_tex_read16` through the inlined parameter, the texel pair in
/// `vs_vectorize16`).
#[test]
fn texmisc_tv_2d_compare() {
    mali_ref::assert_matches("deqp_texmisc_tv_2d_compare");
}

/// Byte-equal since plan #387's mali-train-5h-v step TV1c (the texel
/// compare after the unfolded constant-direction cube sequence).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-up of this vertex shader with other words than the ES 3.0 build's (the varying two words longer), whose reference this test pins; the ES 3.0 rows pin it"
)]
fn texmisc_tv_cube_compare() {
    mali_ref::assert_matches("deqp_texmisc_tv_cube_compare");
}

/// Byte-equal since plan #387's mali-train-5h-v step TV1 (nir.rs
/// `vs_tex_read16` through the inlined parameter, the texel pair in
/// `vs_vectorize16`).
#[test]
fn texmisc_tv_2d_array_compare() {
    mali_ref::assert_matches("deqp_texmisc_tv_2d_array_compare");
}

/// Byte-equal since plan #387's mali-train-5h-v step TV1 (nir.rs
/// `vs_tex_read16` through the inlined parameter, the texel pair in
/// `vs_vectorize16`).
#[test]
fn texmisc_tv_rnd_2d() {
    mali_ref::assert_matches("deqp_texmisc_tv_rnd_2d");
}

/// Its vertex shader is byte-equal since mali-train-5h-v step TV1c
/// (`vertex_words_lowered`); its fragment shader's cube look-up through the
/// sampler array's second element refuses the pair.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
#[cfg_attr(
    all(mali_snir, feature = "report-es2"),
    ignore = "a build that reports ES 2.0 compiles the cube look-up of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn texmisc_tv_rnd_cube_array() {
    mali_ref::assert_matches("deqp_texmisc_tv_rnd_cube_array");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn texmisc_tk_rnd_proj_swizzle() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_proj_swizzle");
}

/// Byte-equal since fix-tex-proj-computed (nir_fs/proj.rs: the fp16 pair
/// and the divisor's lane widened at the look-up, then the fp32 divide).
#[test]
fn texmisc_tk_rnd_proj_sum() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_proj_sum");
}

/// `texture2D(a, b * b, gl_FragColor.y)`, the bias a constant sum. The old
/// walks compile it since fix-tex-2d-computed (the coordinate's product,
/// lanes.rs `varying_coord_rnd`) with two differences from Mesa, neither
/// in the look-up: the load is `.v2` where Mesa's is `.v4` (the varyings
/// `e` and `h`, read only by lanes NIR drops, stay in Mesa's packed slot),
/// and the bias word is `0x1cd` where Mesa's is `0x1cc` (the front end
/// rounds `-3.7` to fp16 before the constant sum, Mesa after it).
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: compiles with other words than Mesa's (the load's width, the folded bias word); checked by contract"
)]
fn texmisc_tk_rnd_bias_fragcolor() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_bias_fragcolor");
}

/// Its biased look-ups are stored to locals a later store replaces (plan
/// #387 mali-train-3c, mixprec2 M2-3: nir_fs.rs `replaced_stores`); the
/// colour's own form is next.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn texmisc_tk_rnd_bias_two() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_bias_two");
}

/// Its biased and projected look-ups are in `gl_FragColor` stores a later
/// one replaces (plan #387 mali-train-3c, mixprec2 M2-1: nir_fs.rs
/// `replaced_stores`).
#[test]
fn texmisc_tk_rnd_bias_proj() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_bias_proj");
}

/// `textureCube(a, vec3(e, int(true), d), c + b)`: the bias `c + b` of two
/// raw varying lanes in fp32 (`FADD.f32 r0, r1^, r0^`), then the 8.8 pack
/// and `cube.computed_bias` (fix-tex-bias, nir_fs/instr_tex.rs
/// `bias_pair`).
#[test]
fn texmisc_tk_rnd_cube_bias() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_cube_bias");
}

#[test]
fn texmisc_fcm_int_to_float() {
    mali_ref::assert_matches("deqp_texmisc_fcm_int_to_float");
}

#[test]
fn texmisc_fcm_ivec2_to_vec2() {
    mali_ref::assert_matches("deqp_texmisc_fcm_ivec2_to_vec2");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles with other words than Mesa's; checked by contract")]
fn texmisc_fcm_int_bool_to_vec2() {
    mali_ref::assert_matches("deqp_texmisc_fcm_int_bool_to_vec2");
}

#[test]
fn texmisc_fcm_int_to_mat2() {
    mali_ref::assert_matches("deqp_texmisc_fcm_int_to_mat2");
}

#[test]
fn texmisc_fcm_rnd_int_lanes() {
    mali_ref::assert_matches("deqp_texmisc_fcm_rnd_int_lanes");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn texmisc_fcm_eval_order() {
    mali_ref::assert_matches("deqp_texmisc_fcm_eval_order");
}

/// The references that compile byte-equal (their tests run).
const MATCHED: &[&str] = &[
    "deqp_texmisc_tk_rnd_bias_proj",
    /* mali-train-5h-v, TV1 */
    "deqp_texmisc_tv_2d_compare",
    "deqp_texmisc_tv_2d_array_compare",
    "deqp_texmisc_tv_rnd_2d",
    /* mali-train-5h-v, TV1c */
    "deqp_texmisc_tv_cube_compare",
    /* fix-tex-bias: a raw pair's fp32 bias (instr_tex.rs `bias_pair`) */
    "deqp_texmisc_tk_rnd_cube_bias",
    /* fix-tex-proj-computed: a projection of fp16 lanes (nir_fs/proj.rs
     * `proj_lanes`) */
    "deqp_texmisc_tk_rnd_proj_sum",
];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &[
    "deqp_texmisc_tv_rnd_cube_array",
    "deqp_texmisc_tk_rnd_proj_swizzle",
    "deqp_texmisc_tk_rnd_bias_fragcolor",
    "deqp_texmisc_tk_rnd_bias_two",
    "deqp_texmisc_fcm_int_bool_to_vec2",
    "deqp_texmisc_fcm_eval_order",
];

/// `MATCHED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [MATCHED, snir].concat()
}

/// The references whose vertex shader a lowering step made byte-equal while
/// the pair is still refused by its fragment shader: their
/// vertex regions are compared with the vertex shader linked to
/// [`PASS_FS`] (`vertex_words_lowered`).
const VS_LOWERED: &[&str] = &[/* mali-train-5h-v, TV1c (TV-R2) */ "deqp_texmisc_tv_rnd_cube_array"];

/// A fragment shader that reads the harness's varying alone: the link
/// [`VS_LOWERED`]'s vertex shaders are compiled against.
const PASS_FS: &str = "varying mediump float v_vtxOut;\nvoid main()\n{\n    gl_FragColor = vec4(v_vtxOut);\n}\n";

/// The contract of every `deqp_texmisc_*` reference (`mali_ref::assert_contract`).
/// A build that reports ES 2.0 compiles the cube look-ups of
/// `tv_cube_compare` and `tv_rnd_cube_array` with other words
/// (`texmisc_tv_cube_compare`): there they only compile.
#[test]
fn contract() {
    let cube = ["deqp_texmisc_tv_cube_compare", "deqp_texmisc_tv_rnd_cube_array"];
    let es2_words = |n: &&str| cfg!(feature = "report-es2") && cube.contains(n);
    let (differs, lowered): (Vec<&str>, Vec<&str>) = lowered().into_iter().partition(es2_words);
    mali_ref::assert_contract("deqp_texmisc_", &lowered, &differs);
}

/// The vertex shader of each of [`VS_LOWERED`], linked to [`PASS_FS`], is
/// byte-equal to the reference's vertex regions (their words, FAU words and facts).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of these vertex shaders with other words than the ES 3.0 build's (the varying two to four words longer), whose references this test pins; the ES 3.0 rows pin them"
)]
fn vertex_words_lowered() {
    let mut bad = Vec::new();
    for name in VS_LOWERED {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, PASS_FS) {
            Ok(pair) => {
                for d in mali_ref::differences(&r, &pair) {
                    if !d.starts_with("fs") {
                        bad.push(format!("{name}: {d}"));
                    }
                }
            }
            Err(e) => bad.push(format!("{name}: the vertex shader is refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
