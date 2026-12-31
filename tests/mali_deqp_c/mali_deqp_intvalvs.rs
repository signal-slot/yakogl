// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intvalvs_*` (plan #387, item
//! intvalvs-refs, `docs/notes/mali-intvalvs-lowering.md`): the vertex
//! shaders of `dEQP-GLES2.functional.uniform_api.*` that refuse "an integer
//! or boolean value" after train 3c, all at one place, the product of
//! compare results `v_vtxOut *= compare_T(..)` whose join order no model of
//! `nir.rs` `vs_chain_step` holds (mixed scalar compares and products past
//! the third factor, more than four products, a scalar `bool == false`
//! beside a vector's `==`, a vector's `==` in a mixed chain).
//! `tests/mali_ref` does the compare. Every pair is the one dEQP-GLES2
//! (VK-GL-CTS 93bca01) writes, verbatim from the `.qpa` of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh` run at fbdede7b5; every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's
//! G610 drm-shim through `tools/mali/drm_shim_ref.sh`), with
//! `--uniform-values` except `rnd82` (`--zero-uniforms`); the three `tex_*`
//! needed struct-member samplers bound (the note, section 6). `rnd2` and
//! `rnd83` (plan #494 fix-vs-chain-member16) are the pairs of the
//! `tools/cts/deqp-es2-programs.sh` cache at da11eb6b, drawn the same way
//! with `--uniform-values`: chains beside a struct's mediump matrix member
//! that nir/chain_step.rs now gives to the mixed worklist model.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_intvalvs_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`] in the same commit, drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the word count of the varying program the note quotes ([`VARYING_WORDS`]).
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_intvalvs::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_intvalvs_` prefix: IVS1's struct-member float chains, IVS2's
/// chains of bool and bvec4 compares and IVS3's chains of mixed kinds.
const LOWERED: &[&str] = &[
    "bb_ais8",
    "bb_nsa9",
    "bb_sia6_fff",
    "bb_sia6_tff",
    "bb_struct2",
    "fv_ais8",
    "fv_nsa9",
    "fv_sia6",
    "multi_basic",
    "multi_nsa27",
    "rnd64",
    "rnd76",
    /* Plan #387 mali-train-5d, step F2C-5: the fragment shader's product
     * of a `mat3` compare and a `bvec4` mask (nir_fs.rs
     * `Fs::mix_product`, two masks). */
    "rnd90",
    /* plan #494 fix-cf2a-mixmask: the fragment shader's three `mat4`
     * compares then `bool == true` (`Fs::mix_measured`;
     * tests/mali_deqp_a/mali_deqp_cf2a_mixmask.rs `random71`) */
    "rnd71",
    /* plan #435 intval-lower-i1b: the struct-member samplers' fp16
     * look-ups and Mesa's order of their descriptors (nir.rs
     * `vs_tex_to_medium_local`, `vs_sampler_key`; the same pairs as
     * tests/mali_deqp_nir/mali_deqp_intval_i1.rs `structinarr`, `arrinstruct`, `nested`) */
    "tex_ais8",
    "tex_nsa9",
    "tex_sia6",
    /* plan #494 fix-vs-chain-member16: a chain beside a struct's `mat2`
     * members in the mixed worklist model */
    "rnd83",
    /* plan #494 sf-vs-boolchain: a bvec's own `inot` before the `ieq`
     * beside it (nir/bool_chain.rs `vs_reduction_inot_first`) */
    "rnd2",
];

/// The [`LOWERED`] and [`SNIR_LOWERED`] references whose vertex shader reads
/// a cube: a build
/// that reports ES 2.0 reads it as the 2D array of its faces
/// (`cube_noseam`), other words than the reference's, so their tests are
/// ignored there, `contract` only checks that they compile, and the ES 3.0
/// rows pin them.
const VS_CUBE: &[&str] = &["tex_ais8", "tex_nsa9", "tex_sia6", "rnd82"];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["rnd75", "rnd82", "rnd94"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// Drawn with their struct members set (`--uniform-values`) and not in
/// `mali_ref::STRUCT_VALUES`, so the tests and `contract` say so.
const MEMBERS_SET: &[&str] = &["rnd75", "rnd94"];

/// [`mali_ref::assert_matches`] of one of [`MEMBERS_SET`].
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members_but_cap(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// The words of each reference's `vs.varying` region (Mesa's varying
/// program, the one that holds the product of compares).
const VARYING_WORDS: &[(&str, usize)] = &[
    ("bb_ais8", 35),
    ("bb_nsa9", 36),
    ("bb_sia6_fff", 21),
    ("bb_sia6_tff", 28),
    ("bb_struct2", 9),
    ("fv_ais8", 58),
    ("fv_nsa9", 65),
    ("fv_sia6", 48),
    ("multi_basic", 39),
    ("multi_nsa27", 152),
    ("rnd64", 32),
    ("rnd71", 80),
    ("rnd75", 79),
    ("rnd76", 22),
    ("rnd82", 38),
    ("rnd90", 30),
    ("rnd94", 74),
    ("rnd2", 76),
    ("rnd83", 226),
    ("tex_ais8", 101),
    ("tex_nsa9", 110),
    ("tex_sia6", 79),
];

/// `uniform_api.info_query.array_in_struct.bool_bvec4_vertex`: a struct of a
/// bool, a bvec4, a `bool[3]` and a `bvec4[3]`: eight compares (OV).
#[test]
fn bb_ais8() {
    mali_ref::assert_matches("deqp_intvalvs_bb_ais8");
}

/// `uniform_api.info_query.nested_structs_arrays.bool_bvec4_vertex`: the
/// nested structs with bool and bvec4 leaves: nine compares (OV).
#[test]
fn bb_nsa9() {
    mali_ref::assert_matches("deqp_intvalvs_bb_nsa9");
}

/// `uniform_api.value.initial.get_uniform.struct_in_array.bool_bvec4_vertex`:
/// the same three structs with every expected value false: Mesa's one `ior`
/// chain under a select with swapped arms (OV).
#[test]
fn bb_sia6_fff() {
    mali_ref::assert_matches("deqp_intvalvs_bb_sia6_fff");
}

/// `uniform_api.info_query.struct_in_array.bool_bvec4_vertex`: three structs
/// of a bool and a bvec4, the bools compared with true, false, false (OV).
#[test]
fn bb_sia6_tff() {
    mali_ref::assert_matches("deqp_intvalvs_bb_sia6_tff");
}

/// `uniform_api.value.initial.render.basic_struct.bool_bvec4_vertex`: a struct
/// of a `bool` and a `bvec4`, both compared with false: `compare_bool(..,
/// false)` then `compare_bvec4(.., bvec4(false))` (OV).
#[test]
fn bb_struct2() {
    mali_ref::assert_matches("deqp_intvalvs_bb_struct2");
}

/// `uniform_api.info_query.array_in_struct.float_vec4_vertex`: a struct of a
/// float, a vec4, a `float[3]` and a `vec4[3]`: eight compares, scalars and
/// products mixed (MX).
#[test]
fn fv_ais8() {
    mali_ref::assert_matches("deqp_intvalvs_fv_ais8");
}

/// `uniform_api.info_query.nested_structs_arrays.float_vec4_vertex`: the
/// nested structs with arrays of float and vec4 leaves: nine compares (MX).
#[test]
fn fv_nsa9() {
    mali_ref::assert_matches("deqp_intvalvs_fv_nsa9");
}

/// `uniform_api.info_query.struct_in_array.float_vec4_vertex`: three structs
/// of a `mediump float` and a `mediump vec4` in an array: six compares, a
/// scalar and a `compare_vec4` product in turn (condition MX).
#[test]
fn fv_sia6() {
    mali_ref::assert_matches("deqp_intvalvs_fv_sia6");
}

/// `uniform_api.info_query.multiple_basic.vertex`: `compare_float`,
/// `compare_ivec3`, `compare_mat3`, `compare_bvec2` of four plain uniforms
/// (MV).
#[test]
fn multi_basic() {
    mali_ref::assert_matches("deqp_intvalvs_multi_basic");
}

/// `uniform_api.info_query.multiple_nested_structs_arrays.vertex`: three
/// nested struct uniforms of float, int and bool leaves: 27 compares in one
/// statement chain (first refused as MX at its fourth).
#[test]
fn multi_nsa27() {
    mali_ref::assert_matches("deqp_intvalvs_multi_nsa27");
}

/// `uniform_api.random.64`: a struct of `ivec2`, `ivec4`, a nested `vec2`
/// array, `ivec3[]` and `bvec2` (MV, no scalar bool).
#[test]
fn rnd64() {
    mali_ref::assert_matches("deqp_intvalvs_rnd64");
}

/// `uniform_api.random.71`: three `compare_mat4` of an array then
/// `compare_bool(.., true)` (MX).
#[test]
fn rnd71() {
    mali_ref::assert_matches("deqp_intvalvs_rnd71");
}

/// `uniform_api.random.75`: `compare_vec3`, two `compare_mat4`, three
/// `compare_vec4`: products only, more than four (NP).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rnd75() {
    assert_matches_members("deqp_intvalvs_rnd75");
}

/// `uniform_api.random.76`: `compare_bvec2`, `compare_int`, `compare_float`,
/// `compare_ivec2`, `compare_mat2`, expected values all zero (MV: `umax`, 16-
/// and 32-bit masks in one chain).
#[test]
fn rnd76() {
    mali_ref::assert_matches("deqp_intvalvs_rnd76");
}

/// `uniform_api.random.82`: `compare_bvec4`, `compare_bvec2`,
/// `compare_bool(.., true)`, a cube look-up and `compare_int` (MV). Drawn with
/// `--zero-uniforms` (a sampler array in a struct).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
#[cfg_attr(
    all(feature = "report-es2", mali_snir),
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn rnd82() {
    mali_ref::assert_matches("deqp_intvalvs_rnd82");
}

/// `uniform_api.random.90`: `compare_mat3` then `compare_bvec4` (MV, two
/// factors).
#[test]
fn rnd90() {
    mali_ref::assert_matches("deqp_intvalvs_rnd90");
}

/// `uniform_api.random.94`: `compare_ivec2`, `compare_mat4`, `compare_mat2`
/// and a `compare_vec4` of a look-up (MV).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn rnd94() {
    assert_matches_members("deqp_intvalvs_rnd94");
}

/// `rnd94`'s vertex shader is byte-equal to Mesa's position and varying
/// programs, their facts and FAU words; the old walks refuse its fragment
/// shader (the gl_FragColor lane text), so a plain one stands in. The
/// `ivec2`'s `ICMP_OR.u32.eq` stands before the products'
/// `FCMP_OR.v2f16.lt` that the `LSHIFT_AND.v2i16` reads first
/// (nir/model_mixed.rs `move_compares16_late`).
#[test]
fn rnd94_vertex_matches() {
    let r = mali_ref::Reference::load("deqp_intvalvs_rnd94");
    let fs = "varying mediump float v_vtxOut;\n\
        void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";
    let pair = mali_ref::compile_pair(&r.vs, fs).unwrap_or_else(|e| panic!("the vertex shader is refused: {e}"));
    /* drawn with its struct members set (`--uniform-values`) */
    let d: Vec<String> =
        mali_ref::differences_members(&r, &pair, true).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "rnd94's vertex shader differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.random.2`: bool and `bvecN` compares, `ivecN == 0`, float
/// compares and a struct's `mat3` member, twelve factors. The `inot` of the `bvec2`'s own
/// `ior` stands before the last factor's `ivec3 == ivec3(0)`, which one
/// `iand` reads with it, as Mesa's two `nir_move_comparisons` runs leave
/// them (`LSHIFT_OR.i32 .. .not`, then `ICMP_OR.u32.eq`; nir/bool_chain.rs
/// `vs_reduction_inot_first`).
#[test]
fn rnd2() {
    mali_ref::assert_matches("deqp_intvalvs_rnd2");
}

/// `uniform_api.random.83`: `bvec4`, float, `vec4`, `vec3`, `vec2` and bool
/// compares beside a struct's eleven `mat2` members, 27 factors.
#[test]
fn rnd83() {
    mali_ref::assert_matches("deqp_intvalvs_rnd83");
}

/// `uniform_api.info_query.array_in_struct.sampler2D_samplerCube_vertex`: a
/// struct of samplers and sampler arrays: eight `compare_vec4` of look-ups
/// (NP). Drawn as `tex_sia6`.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn tex_ais8() {
    mali_ref::assert_matches("deqp_intvalvs_tex_ais8");
}

///
/// `uniform_api.info_query.nested_structs_arrays.sampler2D_samplerCube_vertex`:
/// the nested structs with sampler leaves: nine `compare_vec4` of look-ups
/// (NP). Drawn as `tex_sia6`.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn tex_nsa9() {
    mali_ref::assert_matches("deqp_intvalvs_tex_nsa9");
}

/// `uniform_api.info_query.struct_in_array.sampler2D_samplerCube_vertex`:
/// three structs of a `sampler2D` and a `samplerCube`: six `compare_vec4` of
/// vertex texture look-ups, products only (NP). Drawn with struct-member
/// samplers bound (the note, section 6).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn tex_sia6() {
    mali_ref::assert_matches("deqp_intvalvs_tex_sia6");
}

/// The words of `region` in an expect.json, or None when the region is
/// absent; a word that is not 16 hex digits is an error.
fn region_words(json: &str, region: &str) -> Option<Result<usize, String>> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at..];
    let words = match rest.find("\"words\": [") {
        Some(w) => &rest[w + "\"words\": [".len()..],
        None => return Some(Err(format!("{region}: no words"))),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(Err(format!("{region}: {w:?} is not a 64-bit hex word")));
        }
        n += 1;
    }
    Some(Ok(n))
}

/// Every reference on disk parses: both shaders are there and not empty,
/// the trace is the reference's own (`deqp_ref.sh` names it after the
/// prefix), `vs.position`, `vs.varying` and `fs.fragment` have 64-bit hex
/// words, and `vs.varying` has the count of [`VARYING_WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, vs_words) in VARYING_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_intvalvs_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_intvalvs_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_intvalvs_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if region == "vs.varying" && n != *vs_words {
                        bad.push(format!("{name}: vs.varying has {n} words, VARYING_WORDS says {vs_words}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The contract of every `deqp_intvalvs_*` reference
/// (`mali_ref::assert_contract_with`), [`MEMBERS_SET`] compared with their
/// struct members set.
#[test]
fn contract() {
    let mut lowered = [LOWERED, SNIR_LOWERED].concat();
    let mut differs = DIFFERS.to_vec();
    if cfg!(feature = "report-es2") {
        differs.extend(lowered.iter().copied().filter(|n| VS_CUBE.contains(n)));
        lowered.retain(|n| !VS_CUBE.contains(n));
    }
    mali_ref::assert_contract_with("deqp_intvalvs_", &lowered, &differs, |name| {
        let short = name.strip_prefix("deqp_intvalvs_").unwrap_or(name);
        if !MEMBERS_SET.contains(&short) {
            return mali_ref::outcome(name);
        }
        let r = mali_ref::Reference::load(name);
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
    });
}
