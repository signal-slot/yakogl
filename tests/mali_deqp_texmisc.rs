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
//!   `37305608` are `deqp_fmaloc_tk_*`, pinned in `tests/mali_deqp_fmaloc.rs`):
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
//! ([`MATCHED`]); each other test is ignored with its refusal quoted, and
//! `vertex_words_lowered` byte-compares the vertex shader of a pair still
//! refused by its fragment shader ([`VS_LOWERED`]);
//! the lowering removes the `ignore` and the reference's entry in
//! `REFUSALS` together, and adds it to `MATCHED`. `refusals_pinned` runs
//! now: it asserts each ignored reference's exact current refusal, names
//! every one that moved, and fails for a `deqp_texmisc_*` reference in
//! neither list.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_texmisc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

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
#[ignore = "refused: a cube map look-up through a sampler array element other than the first"]
fn texmisc_tv_rnd_cube_array() {
    mali_ref::assert_matches("deqp_texmisc_tv_rnd_cube_array");
}

#[test]
#[ignore = "refused: a texture result's lanes other than its own pairs in order (a swizzle, a lane alone)"]
fn texmisc_tk_rnd_proj_swizzle() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_proj_swizzle");
}

#[test]
#[ignore = "refused: a texture coordinate other than a vec2 varying read whole or two constants"]
fn texmisc_tk_rnd_proj_sum() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_proj_sum");
}

#[test]
#[ignore = "refused: a texture coordinate other than a vec2 varying read whole or two constants"]
fn texmisc_tk_rnd_bias_fragcolor() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_bias_fragcolor");
}

/// Its biased look-ups are stored to locals a later store replaces (plan
/// #387 mali-train-3c, mixprec2 M2-3: nir_fs.rs `replaced_stores`); the
/// colour's own form is next.
#[test]
#[ignore = "refused: a gl_FragColor lane other than the varying's own lane or a constant"]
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

#[test]
#[ignore = "refused: a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, a size query)"]
fn texmisc_tk_rnd_cube_bias() {
    mali_ref::assert_matches("deqp_texmisc_tk_rnd_cube_bias");
}

#[test]
#[ignore = "refused: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y"]
fn texmisc_fcm_int_to_float() {
    mali_ref::assert_matches("deqp_texmisc_fcm_int_to_float");
}

#[test]
#[ignore = "refused: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y"]
fn texmisc_fcm_ivec2_to_vec2() {
    mali_ref::assert_matches("deqp_texmisc_fcm_ivec2_to_vec2");
}

#[test]
#[ignore = "refused: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y"]
fn texmisc_fcm_int_bool_to_vec2() {
    mali_ref::assert_matches("deqp_texmisc_fcm_int_bool_to_vec2");
}

#[test]
#[ignore = "refused: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y"]
fn texmisc_fcm_int_to_mat2() {
    mali_ref::assert_matches("deqp_texmisc_fcm_int_to_mat2");
}

#[test]
#[ignore = "refused: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y"]
fn texmisc_fcm_rnd_int_lanes() {
    mali_ref::assert_matches("deqp_texmisc_fcm_rnd_int_lanes");
}

#[test]
#[ignore = "refused: fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y"]
fn texmisc_fcm_eval_order() {
    mali_ref::assert_matches("deqp_texmisc_fcm_eval_order");
}

const CUBE_ARRAY: &str = "a cube map look-up through a sampler array element other than the first";
const TEX_KIND: &str = "a texture look-up other than texture2D(sampler2D, coordinate) (a bias, a level, a projection, a cube map, a size query)";
/* the projection and bias look-ups are lowered (plan #435 texlook-lower,
 * tests/mali_deqp_texlook.rs); these three now stop at their coordinate or
 * their texel lanes */
const TEX_COORD: &str = "a texture coordinate other than a vec2 varying read whole or two constants";
const TEX_LANES: &str = "a texture result's lanes other than its own pairs in order (a swizzle, a lane alone)";
const FRAG_COLOR: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
const FRAG_COORD: &str = "fp16 arithmetic on gl_FragCoord other than on x and y as a pair, a compare of one lane, or floor and fract of x and y";

/// Every ignored reference above and the refusal the compiler gives it now.
const REFUSALS: &[(&str, &str)] = &[
    ("deqp_texmisc_tv_rnd_cube_array", CUBE_ARRAY),
    ("deqp_texmisc_tk_rnd_proj_swizzle", TEX_LANES),
    ("deqp_texmisc_tk_rnd_proj_sum", TEX_COORD),
    ("deqp_texmisc_tk_rnd_bias_fragcolor", TEX_COORD),
    ("deqp_texmisc_tk_rnd_bias_two", FRAG_COLOR),
    ("deqp_texmisc_tk_rnd_cube_bias", TEX_KIND),
    ("deqp_texmisc_fcm_int_to_float", FRAG_COORD),
    ("deqp_texmisc_fcm_ivec2_to_vec2", FRAG_COORD),
    ("deqp_texmisc_fcm_int_bool_to_vec2", FRAG_COORD),
    ("deqp_texmisc_fcm_int_to_mat2", FRAG_COORD),
    ("deqp_texmisc_fcm_rnd_int_lanes", FRAG_COORD),
    ("deqp_texmisc_fcm_eval_order", FRAG_COORD),
];

/// The references that compile byte-equal (their tests run).
const MATCHED: &[&str] = &[
    "deqp_texmisc_tk_rnd_bias_proj",
    /* mali-train-5h-v, TV1 */
    "deqp_texmisc_tv_2d_compare",
    "deqp_texmisc_tv_2d_array_compare",
    "deqp_texmisc_tv_rnd_2d",
    /* mali-train-5h-v, TV1c */
    "deqp_texmisc_tv_cube_compare",
];

/// The references whose vertex shader a lowering step made byte-equal while
/// the pair is still refused by its fragment shader ([`REFUSALS`]): their
/// vertex regions are compared with the vertex shader linked to
/// [`PASS_FS`] (`vertex_words_lowered`).
const VS_LOWERED: &[&str] = &[/* mali-train-5h-v, TV1c (TV-R2) */ "deqp_texmisc_tv_rnd_cube_array"];

/// A fragment shader that reads the harness's varying alone: the link
/// [`VS_LOWERED`]'s vertex shaders are compiled against.
const PASS_FS: &str = "varying mediump float v_vtxOut;\nvoid main()\n{\n    gl_FragColor = vec4(v_vtxOut);\n}\n";

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.starts_with("deqp_texmisc_"))
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut named: Vec<&str> = REFUSALS.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).collect();
    named.sort();
    assert_eq!(on_disk, named, "a deqp_texmisc_* reference is neither pinned nor matched here");
    let moved: Vec<String> = REFUSALS.iter().filter_map(|(name, text)| mali_ref::refusal_change(name, text)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// Each of [`VS_LOWERED`] is refused as a pair ([`REFUSALS`] holds why) and
/// its vertex shader, linked to [`PASS_FS`], is byte-equal to the
/// reference's vertex regions (their words, FAU words and facts).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of these vertex shaders with other words than the ES 3.0 build's (the varying two to four words longer), whose references this test pins; the ES 3.0 rows pin them"
)]
fn vertex_words_lowered() {
    let mut bad = Vec::new();
    for name in VS_LOWERED {
        if !REFUSALS.iter().any(|(n, _)| n == name) {
            bad.push(format!("{name}: not in REFUSALS; a pair that compiles is pinned whole"));
        }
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
