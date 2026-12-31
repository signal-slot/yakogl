// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_texmiscres_*` (plan #387, item
//! texmiscres-refs, `docs/notes/mali-texmiscres-lowering.md`): the dEQP-GLES2
//! shapes whose first refusal at the tips `7183f671`, `14a8225c` and
//! `f7b9a2229` (the last four references, drawn at that tip) is
//! `MaliError::TexVertex`, `MaliError::TexKind` or `MaliError::FragCoordMediump`
//! and that no `deqp_texmisc_*` or `deqp_fmaloc_*` reference covers. Every
//! reference was drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa
//! 26.2.1's G610 drm-shim, `--uniform-values`) from the pair the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` logs (VK-GL-CTS 93bca01); each `.license`
//! sidecar names the case, and `tools/mali/nir_refs.sh` wrote each `.nir.sha`.
//! `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_texmiscres_*` reference on disk (`mali_ref::assert_contract`): each
//! of [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other
//! words than Mesa's) keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering step
//! that lifts one moves it to [`LOWERED`] or [`DIFFERS`], drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count the note quotes ([`FS_WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_texmiscres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_texmiscres_` prefix.
const LOWERED: &[&str] = &[
    /* the projection's divide of raw lanes and a varying bias's 8.8 word
     * (plan #435 texlook-lower, nir_fs.rs `TexLookup::proj`, `bias_word`) */
    "tk_proj_vec3_bias",
    "tk_proj_vec4_bias",
    /* fix-tex-bias: an fp16 bias widened at the look-up (instr_tex.rs
     * `bias_fp16`) and a raw pair's fp32 bias before a projection's
     * divide (`bias_pair`) */
    "tk_rnd_cube_bias_const",
    "tk_rnd_proj_bias_whole",
    /* fix-tex-2d-computed: a biased 2D look-up at a computed coordinate
     * (instr_tex.rs `computed_2d`): the pair `vec2(e, d) + c` with the
     * fp16 bias `b + b` (lanes.rs `varying_coord_rnd`), and two constants
     * with a bias that folds to zero, the plain look-up */
    "tk_rnd_bias_sum_dead_cubes",
    "tk_rnd_bias_zero_dead_cube",
    /* fix-tex-proj-computed: a projection's lanes each in its form
     * (nir_fs/proj.rs `proj_lanes`): fp16 trees widened at the look-up,
     * constants folded into the divide (`proj_rows`) */
    "tk_allf_proj_fma",
    "tk_rnd_bias_dead_proj",
    "tk_rnd_proj_const_lane",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[
    /* fix-tex-bias: the fragment shader byte-equal (a raw pair's fp32
     * bias, `bias_pair`); the vertex shader still stores the varying `f`
     * that Mesa's link removes (it does so with no bias too) */
    "fcm_rnd_cube_bias_neg",
];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &[
    "fcm_bool_ivec2_to_vec3",
    "fcm_int_to_mat3",
    "fcm_int_to_mat4",
    "fcm_rnd_cmp_ops",
    "fcm_rnd_cube_bias_neg",
    "fcm_rnd_exp_int_lanes",
    "tk_allf_proj_atan",
    "tk_rnd_cube_bias_dead2d",
    "tk_rnd_proj_bias_comp",
    "tk_rnd_proj_mul",
    "tk_rnd_proj_sub_int",
    "tv_rnd_2d_ivec",
    "tv_rnd_cube_ivec2",
    "tv_rnd_cube_mixed",
];

/// `LOWERED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [LOWERED, snir].concat()
}

/// [`mali_ref::outcome`], and for `tv_rnd_cube_mixed`, whose draw set its
/// struct members (`--uniform-values`) and which is not in
/// `mali_ref::STRUCT_VALUES`, compared with the members' values.
fn outcome(name: &str) -> mali_ref::Outcome {
    if name != "deqp_texmiscres_tv_rnd_cube_mixed" {
        return mali_ref::outcome(name);
    }
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// The references whose vertex shader a lowering step made byte-equal while
/// the pair is still refused by its fragment shader: their
/// `vs.position` and `vs.varying` regions are compared with the vertex
/// shader linked to [`PASS_FS`] (`vertex_words_lowered`).
const VS_LOWERED: &[&str] = &[
    /* mali-train-5h-v, TV1 (TV-R4: the texel compare beside the `ivecN ==`
     * chain) */
    "tv_rnd_2d_ivec",
    /* mali-train-5h-v, TV1c (TV-R4: the cube compare beside an `ivec2 ==`
     * and a float compare) */
    "tv_rnd_cube_ivec2",
];

/// A fragment shader that reads the harness's varying alone: the link
/// [`VS_LOWERED`]'s vertex shaders are compiled against (the varying's
/// store and layout are those of the reference's own pair).
const PASS_FS: &str = "varying mediump float v_vtxOut;\nvoid main()\n{\n    gl_FragColor = vec4(v_vtxOut);\n}\n";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("fcm_bool_ivec2_to_vec3", 32),
    ("fcm_int_to_mat3", 26),
    ("fcm_int_to_mat4", 33),
    ("fcm_ivec3_to_vec3", 35),
    ("fcm_ivec4_to_vec4", 40),
    ("fcm_rnd_cmp_ops", 9),
    ("fcm_rnd_conv_const", 13),
    ("fcm_rnd_cube_bias_neg", 29),
    ("tk_allf_proj_fma", 25),
    ("tk_proj_vec3_bias", 18),
    ("tk_proj_vec4_bias", 15),
    ("tk_rnd_bias_dead_proj", 19),
    ("tk_rnd_bias_zero", 11),
    ("tk_rnd_bias_zero_dead_cube", 9),
    ("tk_rnd_cube_bias_const", 27),
    ("tk_rnd_cube_bias_dead2d", 31),
    ("tk_rnd_proj_bias_comp", 25),
    ("tk_rnd_proj_bias_whole", 19),
    ("tk_rnd_proj_const_lane", 12),
    ("tk_rnd_proj_mul", 18),
    ("tv_rnd_2d_ivec", 41),
    ("tv_rnd_cube_ivec2", 36),
    ("tv_rnd_cube_mixed", 10),
    ("tk_rnd_proj_sub_int", 15),
    ("tk_allf_proj_atan", 45),
    ("tk_rnd_bias_sum_dead_cubes", 22),
    ("fcm_rnd_exp_int_lanes", 32),
];

/// `shaders.conversions.vector_combine.bool_ivec2_to_vec3_fragment`: a three-lane fp16 harness of a bool lane and two `ftrunc` lanes (step 2, width 3).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles with other words than Mesa's; checked by contract")]
fn fcm_bool_ivec2_to_vec3() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_bool_ivec2_to_vec3");
}

/// `shaders.conversions.scalar_to_matrix.int_to_mat3_fragment`: `mat3(int)`, the `ftrunc` lane beside zero halves, the column distances joined by `FMAX.v2f16` (step 2, width 3).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles with other words than Mesa's; checked by contract")]
fn fcm_int_to_mat3() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_int_to_mat3");
}

/// `shaders.conversions.scalar_to_matrix.int_to_mat4_fragment`: `mat4(int)`, refused at the pair arm with no texel or narrowed operand (`nir_fs.rs:3951`; step 2).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles with other words than Mesa's; checked by contract")]
fn fcm_int_to_mat4() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_int_to_mat4");
}

/// `shaders.conversions.vector_to_vector.ivec3_to_vec3_fragment`: three `F16_TO_S32.rtz` / `S32_TO_F32` lanes, the harness as a pair and a lone lane (step 2, width 3).
#[test]
fn fcm_ivec3_to_vec3() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_ivec3_to_vec3");
}

/// `shaders.conversions.vector_to_vector.ivec4_to_vec4_fragment`: four int round-trip lanes, two pair harnesses joined by `LSHIFT_AND.v2i16` (step 2, width 4).
#[test]
fn fcm_ivec4_to_vec4() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_ivec4_to_vec4");
}

/// `shaders.random.comparison_ops.fragment.26`: no int word left in Mesa's program, a pair of uniform halves (`nir_fs.rs:3951`; step 6; `scalar_conversion.{fragment,combined}.26` have the same Mesa words).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fcm_rnd_cmp_ops() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_rnd_cmp_ops");
}

/// `shaders.random.scalar_conversion.fragment.40`: `S32_TO_F32` of an int uniform beside a constant half (`nir_fs.rs:3956`; step 6).
#[test]
fn fcm_rnd_conv_const() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_rnd_conv_const");
}

/// `shaders.random.texture.fragment.37`: a lone fp16 `Fneg` (`nir_fs.rs:4015`) before a cube look-up with a computed bias (step 6, then step 5). Compiles since fix-tex-bias; its vertex shader keeps a varying Mesa's link removes ([`DIFFERS`]).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles with other vertex words than Mesa's; checked by contract")]
fn fcm_rnd_cube_bias_neg() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_rnd_cube_bias_neg");
}

/// `shaders.random.all_features.fragment.60`: `texture2DProj(k, n + m * l.yxz)`, the coordinate as two `FMA.v2f16` (step 3, computed coordinate).
#[test]
fn tk_allf_proj_fma() {
    mali_ref::assert_matches("deqp_texmiscres_tk_allf_proj_fma");
}

/// `shaders.texture_functions.fragment.texture2dproj_vec3_bias`: projection and a varying bias, `2d.computed_bias` (step 4, projection with bias).
#[test]
fn tk_proj_vec3_bias() {
    mali_ref::assert_matches("deqp_texmiscres_tk_proj_vec3_bias");
}

/// `shaders.texture_functions.fragment.texture2dproj_vec4_bias`: the same with a `vec4` coordinate (step 4).
#[test]
fn tk_proj_vec4_bias() {
    mali_ref::assert_matches("deqp_texmiscres_tk_proj_vec4_bias");
}

/// `shaders.random.texture.fragment.99`: a dead bias look-up before a live projection of `c + vec3(true, b, -5)` (step 4 dead look-up, then step 3).
#[test]
fn tk_rnd_bias_dead_proj() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_bias_dead_proj");
}

/// `shaders.random.texture.fragment.70`: `texture2DProj(.., float(bool(b)))` whose bias folds to 0.0: Mesa's plain `2d.computed` (TM1).
#[test]
fn tk_rnd_bias_zero() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_bias_zero");
}

/// `shaders.random.texture.fragment.26`: a dead cube look-up and a bias `float(false) * x` that folds to 0.0 on a constant coordinate (TM1).
/// Byte-equal since fix-tex-2d-computed.
#[test]
fn tk_rnd_bias_zero_dead_cube() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_bias_zero_dead_cube");
}

/// `shaders.random.texture.fragment.77`: `textureCube(a, vec3(d, c, -3), b + 0.75)` after a dead 2D look-up (step 5; byte-equal since fix-tex-bias).
#[test]
fn tk_rnd_cube_bias_const() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_cube_bias_const");
}

/// `shaders.random.texture.fragment.139`: a dead 2D projection with bias, then a cube look-up of a computed direction and bias (step 5).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn tk_rnd_cube_bias_dead2d() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_cube_bias_dead2d");
}

/// `shaders.random.texture.fragment.76`: `texture2DProj(a, e - vec3(d, b, c), b - -8.25)`, computed coordinate and bias (step 4).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn tk_rnd_proj_bias_comp() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_proj_bias_comp");
}

/// `shaders.random.texture.fragment.81`: `texture2DProj(a, d, c + b)`, a varying read whole and a bias sum (step 4; byte-equal since fix-tex-bias).
#[test]
fn tk_rnd_proj_bias_whole() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_proj_bias_whole");
}

/// `shaders.random.texture.fragment.123`: `texture2DProj(a, vec3(c, true, b))`, a constant lane in the coordinate (step 3).
#[test]
fn tk_rnd_proj_const_lane() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_proj_const_lane");
}

/// `shaders.random.texture.fragment.119`: `texture2DProj(a, vec3(e, d, c) * b)` with an int lane, fp32 products (step 3).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn tk_rnd_proj_mul() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_proj_mul");
}

/// `uniform_api.random.55`: one 2D `compare_vec4` beside `ivec4`, `ivec3` and `ivec2` `==` compares, Mesa's `ICMP_OR`/`ICMP_AND` chain joined to the fp16 texel compare (step 1, TV-R4). Its vertex shader is byte-equal since TV1 (`vertex_words_lowered`); the fragment shader's `gl_FragColor` lane refuses the pair.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn tv_rnd_2d_ivec() {
    mali_ref::assert_matches("deqp_texmiscres_tv_rnd_2d_ivec");
}

/// `uniform_api.random.96`: one cube `compare_vec4` at the constant direction beside an `ivec2` `==` and a float compare (step 1, TV1c, TV-R4). Its vertex shader is byte-equal since TV1c (`vertex_words_lowered`); the fragment shader's `gl_FragColor` lanes refuse the pair.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
#[cfg_attr(
    all(mali_snir, feature = "report-es2"),
    ignore = "a build that reports ES 2.0 compiles the cube look-up of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn tv_rnd_cube_ivec2() {
    mali_ref::assert_matches("deqp_texmiscres_tv_rnd_cube_ivec2");
}

/// `uniform_api.random.6`: the cube `compare_vec4` harness joined with int, bvec4, vec3 and struct mat4 uniform compares (step 1). Past its texels since TV1c; its uniform compares refuse the vertex shader (`IntValue`, with or without the look-up).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles with other words than Mesa's; checked by contract")]
#[cfg_attr(
    all(mali_snir, feature = "report-es2"),
    ignore = "a build that reports ES 2.0 compiles the cube look-up of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn tv_rnd_cube_mixed() {
    let name = "deqp_texmiscres_tv_rnd_cube_mixed";
    let d = outcome(name).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.random.texture.fragment.45`: `texture2DProj(a, vec3(e, d, c) - vec3(-3.25, true, b))`, fp32 differences beside an int uniform lane and a constant lane (step 3, computed coordinate).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn tk_rnd_proj_sub_int() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_proj_sub_int");
}

/// `shaders.random.all_features.fragment.74`: `atan(texture2DProj(a, b))`, the projection of a varying read whole and Mesa's fp16 `atan` kernel on the four texel lanes (step 3, then the arithmetic family's `atan`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn tk_allf_proj_atan() {
    mali_ref::assert_matches("deqp_texmiscres_tk_allf_proj_atan");
}

/// `shaders.random.texture.fragment.73`: two dead cube look-ups with a bias, then `texture2D(a, vec2(e, d) + c, b + float(b))`: an fp16 coordinate sum, the bias `b + b` in fp16 and the 8.8 pack (step 4).
/// Byte-equal since fix-tex-2d-computed.
#[test]
fn tk_rnd_bias_sum_dead_cubes() {
    mali_ref::assert_matches("deqp_texmiscres_tk_rnd_bias_sum_dead_cubes");
}

/// `shaders.random.exponential.fragment.15`: `exp` of a vec4 of two `ftrunc` lanes and two zeros, refused at `alu16`'s catch-all (`Fexp2`, 4 lanes); Mesa's fp32 `FEXP` kernel per lane between fp16 words (TM2).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fcm_rnd_exp_int_lanes() {
    mali_ref::assert_matches("deqp_texmiscres_fcm_rnd_exp_int_lanes");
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
/// prefix), `vs.position` and `fs.fragment` have 64-bit hex words, and
/// `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_texmiscres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_texmiscres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_texmiscres_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None if region == "vs.varying" => {}
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if region == "fs.fragment" && n != *fs_words {
                        bad.push(format!("{name}: fs.fragment has {n} words, FS_WORDS says {fs_words}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The vertex shader of each of [`VS_LOWERED`], linked to [`PASS_FS`], is
/// byte-equal to the reference's vertex regions (their words, FAU words and
/// facts).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of these vertex shaders with other words than the ES 3.0 build's (the varying two to four words longer), whose references this test pins; the ES 3.0 rows pin them"
)]
fn vertex_words_lowered() {
    let mut bad = Vec::new();
    for name in VS_LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_texmiscres_{name}"));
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

/// The contract of every `deqp_texmiscres_*` reference (`mali_ref::assert_contract`).
/// A build that reports ES 2.0 compiles the cube look-ups of the two
/// `tv_rnd_cube_*` vertex shaders with other words: there they only compile.
#[test]
fn contract() {
    let cube = ["tv_rnd_cube_ivec2", "tv_rnd_cube_mixed"];
    let es2_words = |n: &&str| cfg!(feature = "report-es2") && cube.contains(n);
    let (es2_differs, lowered): (Vec<&str>, Vec<&str>) = lowered().into_iter().partition(es2_words);
    mali_ref::assert_contract_with("deqp_texmiscres_", &lowered, &[DIFFERS, &es2_differs].concat(), outcome);
}

/* ---- fix-tex-bias: the references `tools/mali/testdata/deqp_texbias_*` ---- */

/// The `deqp_texbias_*` references (fix-tex-bias, drawn with
/// `tools/mali/deqp_ref.sh --instrument shim` from the pairs of a host
/// measure at `4d948036`) that compile byte-equal, without the prefix.
const TEXBIAS_LOWERED: &[&str] = &["tk_rnd_cube_const", "tk_rnd_proj_const", "tk_rnd_proj_const_sat"];

/// `shaders.random.texture.fragment.147`: `textureCube(i, j.tsp, f)`, the constant bias 1.0 as its folded 8.8 word (`0x100`) pushed.
#[test]
fn texbias_tk_rnd_cube_const() {
    mali_ref::assert_matches("deqp_texbias_tk_rnd_cube_const");
}

/// `shaders.random.texture.fragment.6`: `texture2DProj(a, b, float(false) + 8.75)`, a projection with the constant bias 8.75 (`0x8C0`).
#[test]
fn texbias_tk_rnd_proj_const() {
    mali_ref::assert_matches("deqp_texbias_tk_rnd_proj_const");
}

/// `shaders.random.texture.fragment.29`: `texture2DProj(d, f, float(e))` of the constant 210.0, clamped to 16.0 in the folded word (`0x1000`).
#[test]
fn texbias_tk_rnd_proj_const_sat() {
    mali_ref::assert_matches("deqp_texbias_tk_rnd_proj_const_sat");
}

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const TEXBIAS_SNIR_LOWERED: &[&str] = &["tk_rnd_2d_sum_shared"];

/// `TEXBIAS_LOWERED`, and [`TEXBIAS_SNIR_LOWERED`] with the shader NIR path.
fn texbias_lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { TEXBIAS_SNIR_LOWERED } else { &[] };
    [TEXBIAS_LOWERED, snir].concat()
}

/// `shaders.random.texture.fragment.84`: `texture2D(a, d, float(c) + b)`, the fp16 bias `19.0 + b` of a lane in the coordinate's own `.v3` load; refused as `TexCoordShared` (the coordinate's load holds a converted lane).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn texbias_tk_rnd_2d_sum_shared() {
    mali_ref::assert_matches("deqp_texbias_tk_rnd_2d_sum_shared");
}

/// The contract of every `deqp_texbias_*` reference (`mali_ref::assert_contract`).
#[test]
fn texbias_contract() {
    mali_ref::assert_contract("deqp_texbias_", &texbias_lowered(), &[]);
}

/* ---- fix-tex-2d-computed: the references `tools/mali/testdata/deqp_tex2dc_*` ---- */

/// The `deqp_tex2dc_*` references (plan #494 fix-tex-2d-computed, drawn
/// with `tools/mali/deqp_ref.sh --instrument shim`; the `rnd_*` pairs are
/// `shaders.random.texture.fragment` cases, each `.license` names its
/// case) that compile byte-equal, without the prefix.
const TEX2DC_LOWERED: &[&str] = &[
    "rnd_sum_bias_lane",
    "rnd_consts_bias_fp16",
    "rnd_diff_bias_shared",
    "rnd_part_bias_fp16",
    "rnd_consts_bias_const",
    "rnd_consts_bias_lane",
    "rnd_int_lane",
    "uni_bias_const_lane",
];

/// The `deqp_tex2dc_*` references that compile with other words than
/// Mesa's on the old walks: `rnd_prod_bias_lane`'s fragment shader is byte-equal
/// (`tex2dc_rnd_prod_bias_lane_fragment`); its vertex shader still stores
/// the varying `c` that Mesa's link removes (as `fcm_rnd_cube_bias_neg`'s).
const TEX2DC_DIFFERS: &[&str] = &["rnd_prod_bias_lane"];

/// Byte-equal in both stages on the shader NIR path; the old walks differ
/// in the vertex shader ([`TEX2DC_DIFFERS`]).
const TEX2DC_SNIR_LOWERED: &[&str] = &["rnd_prod_bias_lane"];

/// `TEX2DC_LOWERED`, and [`TEX2DC_SNIR_LOWERED`] with the shader NIR path.
fn tex2dc_lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { TEX2DC_SNIR_LOWERED } else { &[] };
    [TEX2DC_LOWERED, snir].concat()
}

/// `shaders.random.texture.fragment.13`: `texture2D(a, vec2(b, e) + d, c * float(b))`, a constant pair plus a varying's pair (`FADD_IMM.v2f16`), each half widened, and the bias a raw lane of the same `.v3` load.
#[test]
fn tex2dc_rnd_sum_bias_lane() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_sum_bias_lane");
}

/// `shaders.random.texture.fragment.14`: `texture2D(a, vec3(d, c, c).tp, b + b)`, two constants as the coordinate's words and the fp16 bias `b + b` (`FADD.v2f16 r0, r0^.h00, r0^.h00`).
#[test]
fn tex2dc_rnd_consts_bias_fp16() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_consts_bias_fp16");
}

/// `shaders.random.texture.fragment.17`: `texture2D(a, vec2(b, d) - vec2(b, c), b)`, the difference of two lane-and-constant words (the second negated whole) and the bias the raw word of the lane they convert.
#[test]
fn tex2dc_rnd_diff_bias_shared() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_diff_bias_shared");
}

/// `shaders.random.texture.fragment.31`: `texture2D(a, d.yz, c - float(b))`, two raw lanes of a load whose first lane is the bias's, converted for the fp16 `c - 1.0`.
#[test]
fn tex2dc_rnd_part_bias_fp16() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_part_bias_fp16");
}

/// `shaders.random.texture.fragment.59`: `texture2D(a, vec2(float(c), true), float(b))`, two constants and a constant bias: three words, the bias's folded 8.8 word first.
#[test]
fn tex2dc_rnd_consts_bias_const() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_consts_bias_const");
}

/// `shaders.random.texture.fragment.63`: `texture2D(a, vec2(d, c), float(b))`, two constants and the bias a varying's raw lane.
#[test]
fn tex2dc_rnd_consts_bias_lane() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_consts_bias_lane");
}

/// `shaders.random.texture.fragment.125`: `texture2D(l, vec2(e, d), ..)` of a varying's raw lane and an int uniform's float (`S32_TO_F32`), the load sunk after the conversion; a constant bias.
#[test]
fn tex2dc_rnd_int_lane() {
    mali_ref::assert_matches("deqp_tex2dc_rnd_int_lane");
}

/// `texture2D(a, vec2(b, 3.0), u)` of a mediump uniform `u` (no dEQP case): the coordinate's load stands after the bias's 8.8 chain, at the look-up.
#[test]
fn tex2dc_uni_bias_const_lane() {
    mali_ref::assert_matches("deqp_tex2dc_uni_bias_const_lane");
}

/// `shaders.random.texture.fragment.7`: `texture2D(a, g * f, vec4(e, d, c, b).t)`, the product of two varyings' pairs, each half widened, then the bias's load and its 8.8 chain. The fragment shader is byte-equal; on the old walks the pair differs by its vertex shader ([`TEX2DC_DIFFERS`]).
#[test]
fn tex2dc_rnd_prod_bias_lane_fragment() {
    let d = mali_ref::outcome("deqp_tex2dc_rnd_prod_bias_lane").unwrap_or_else(|e| panic!("refused: {e}"));
    let fs: Vec<&String> = d.iter().filter(|d| d.starts_with("fs")).collect();
    assert!(fs.is_empty(), "the fragment shader differs from its reference:\n{fs:?}");
}

/// The contract of every `deqp_tex2dc_*` reference (`mali_ref::assert_contract`).
#[test]
fn tex2dc_contract() {
    mali_ref::assert_contract("deqp_tex2dc_", &tex2dc_lowered(), TEX2DC_DIFFERS);
}

/* ---- fix-tex-proj-computed: the references `tools/mali/testdata/deqp_texproj_*` ---- */

/// The `deqp_texproj_*` references (plan #494 fix-tex-proj-computed, drawn
/// with `tools/mali/deqp_ref.sh --instrument shim`; each is a
/// `shaders.random.texture.fragment` case its `.license` names) that
/// compile byte-equal, without the prefix: `texture2DProj` of a computed
/// coordinate (nir_fs/proj.rs).
const TEXPROJ_LOWERED: &[&str] = &[
    "rnd_cdiv_raw",
    "rnd_cdiv_int_const",
    "rnd_cdiv_prod",
    "rnd_const_t",
    "rnd_diff_const",
    "rnd_prod_dead",
    "rnd_bias_zero_lane",
    "rnd_bias_ones",
    "rnd_diff_dead_bias",
    "rnd_prod_const",
    "rnd_prod_dead_cube",
    "rnd_sum_dead_cube",
];

/// `shaders.random.texture.fragment.94`: `texture2DProj(a, vec3(c, b, -2.5))`, a constant divisor beside two raw lanes: no `FRCP`, each lane one `FMA.f32` by the folded reciprocal's FAU word.
#[test]
fn texproj_rnd_cdiv_raw() {
    mali_ref::assert_matches("deqp_texproj_rnd_cdiv_raw");
}

/// `shaders.random.texture.fragment.69`: `texture2DProj(a, vec3(int(c), b, 0.75))`, s 1.0 and a constant divisor: s is the folded reciprocal's FAU word itself, t the raw lane by it.
#[test]
fn texproj_rnd_cdiv_int_const() {
    mali_ref::assert_matches("deqp_texproj_rnd_cdiv_int_const");
}

/// `shaders.random.texture.fragment.136`: `texture2DProj(a, vec3(b, e, d) * vec3(c, b, 0.5))`, the divisor folds to a constant, s and t fp16 products widened at the look-up.
#[test]
fn texproj_rnd_cdiv_prod() {
    mali_ref::assert_matches("deqp_texproj_rnd_cdiv_prod");
}

/// `shaders.random.texture.fragment.61`: `texture2DProj(a, vec3(c, true, b))`, a raw s and divisor, t the reciprocal itself (`1.0 * rcp`).
#[test]
fn texproj_rnd_const_t() {
    mali_ref::assert_matches("deqp_texproj_rnd_const_t");
}

/// `shaders.random.texture.fragment.97`: `texture2DProj(a, vec3(d, c, 5) - b)`, the difference of a lane-and-constant word and a varying's pair (`MKVEC.v2i16`, the pair negated), each lane widened.
#[test]
fn texproj_rnd_diff_const() {
    mali_ref::assert_matches("deqp_texproj_rnd_diff_const");
}

/// `shaders.random.texture.fragment.34`: `texture2DProj(c, vec3(f, f, e) * d)`, a lane-and-constant word times a varying's lanes, after a dead projection and a dead cube look-up.
#[test]
fn texproj_rnd_prod_dead() {
    mali_ref::assert_matches("deqp_texproj_rnd_prod_dead");
}

/// `shaders.random.texture.fragment.70`: `texture2DProj(a, vec3(float(d), false, c), float(bool(b)))`, a bias that folds to zero and a zero t (`MOV.i32` of `0x0`) beside raw lanes.
#[test]
fn texproj_rnd_bias_zero_lane() {
    mali_ref::assert_matches("deqp_texproj_rnd_bias_zero_lane");
}

/// `shaders.random.texture.fragment.143`: `texture2DProj(b, vec3(true, e, d).tsp, c)`, s and t both 1.0, the reciprocal itself in both staging words, and a varying's bias.
#[test]
fn texproj_rnd_bias_ones() {
    mali_ref::assert_matches("deqp_texproj_rnd_bias_ones");
}

/// `shaders.random.texture.fragment.78`: `texture2DProj(a, vec3(d, c, true) - b)`, the difference form after a dead projection with a bias.
#[test]
fn texproj_rnd_diff_dead_bias() {
    mali_ref::assert_matches("deqp_texproj_rnd_diff_dead_bias");
}

/// `shaders.random.texture.fragment.80`: `texture2DProj(a, c * vec3(-10, b, 0.5))`, a varying's lanes times a constant-and-lane word.
#[test]
fn texproj_rnd_prod_const() {
    mali_ref::assert_matches("deqp_texproj_rnd_prod_const");
}

/// `shaders.random.texture.fragment.115`: `texture2DProj(p, vec3(h, n, n) * vec3(n, n, -0.25))`, a product of two lane words, before a dead cube look-up with a bias.
#[test]
fn texproj_rnd_prod_dead_cube() {
    mali_ref::assert_matches("deqp_texproj_rnd_prod_dead_cube");
}

/// `shaders.random.texture.fragment.102`: `texture2DProj(a, vec3(-13, d, c) + b)`, a constant-and-lane word plus a varying's lanes, after a dead cube look-up.
#[test]
fn texproj_rnd_sum_dead_cube() {
    mali_ref::assert_matches("deqp_texproj_rnd_sum_dead_cube");
}

/// The contract of every `deqp_texproj_*` reference (`mali_ref::assert_contract`).
#[test]
fn texproj_contract() {
    mali_ref::assert_contract("deqp_texproj_", TEXPROJ_LOWERED, &[]);
}

/// A bias that folds to the constant 0.0 is Mesa's plain look-up, `.computed`
/// with no bias word (`deqp_texmiscres_tk_rnd_bias_zero`): the fragment
/// shader compiles to the words of the same look-up with no bias, for a 2D
/// look-up at a whole `vec2` varying and for a cube look-up
/// (instr_tex.rs `bias_taken`).
#[test]
fn zero_bias_is_the_plain_look_up() {
    const VS: &str = "attribute vec4 a_pos;\nattribute vec4 a_uv;\nvarying mediump vec2 v_uv;\nvarying mediump vec3 v_dir;\nvoid main()\n{\n    gl_Position = a_pos;\n    v_uv = a_uv.xy;\n    v_dir = a_uv.xyz;\n}\n";
    let fs = |look_up: &str| {
        format!(
            "precision mediump float;\nuniform sampler2D s;\nuniform samplerCube c;\nvarying mediump vec2 v_uv;\nvarying mediump vec3 v_dir;\nconst bool z = false;\nvoid main()\n{{\n    gl_FragColor = {look_up};\n}}\n"
        )
    };
    for (biased, plain) in [
        ("texture2D(s, v_uv, float(z) * 3.0)", "texture2D(s, v_uv)"),
        ("textureCube(c, v_dir, float(z))", "textureCube(c, v_dir)"),
    ] {
        let a = mali_ref::compile_pair(VS, &fs(biased)).unwrap_or_else(|e| panic!("{biased}: refused: {e}"));
        let b = mali_ref::compile_pair(VS, &fs(plain)).unwrap_or_else(|e| panic!("{plain}: refused: {e}"));
        assert_eq!(a.fs.code, b.fs.code, "{biased}: other fragment words than {plain}");
        assert_eq!(a.digest(), b.digest(), "{biased}: another program than {plain}");
    }
}
