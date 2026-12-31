// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_texcoord_*` (plan #387, item
//! texcoord-design, `docs/notes/mali-texcoord-lowering.md`): the dEQP-GLES2
//! shapes the "texture coordinate" refusal (`MaliError::TexCoord`) blocks that
//! the four `deqp_fmaloc_tc_*` references (`tests/mali_deqp_b/mali_deqp_fmaloc.rs`) do not
//! cover: the `uniform_api` constant cube directions beside other look-ups,
//! the `shaders.discard` texture coordinate, and the `shaders.random.texture`
//! cube directions (implicit level and bias) and computed 2D coordinates.
//! `tests/mali_ref` does the compare. Every pair is verbatim from the .qpa of
//! `tools/mali/deqp-host-measure.sh` (HOST-ONLY run at 6e9e515c) and was drawn
//! with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`); the five `uapi_*` pairs with a scratch
//! `gl_ref.py` that gives each struct-member sampler its own unit (the note,
//! section 3: the words are the same with the units reversed).
//! The four `ta1_*` pairs are not dEQP's text: they are the look-up of `uniform_api`'s
//! sampler arrays alone, an element other than the first
//! (plan #494 item fix-tex-arrayelem, cause TA1; the `uapi_*` pairs that read
//! one meet the compare harness's colour first), drawn the same way.
//!
//! A reference the old walks alone refuse is `#[ignore]`d on them and listed in
//! [`SNIR_LOWERED`] ([`ARITH_SNIR_LOWERED`]). `contract` checks every
//! `deqp_texcoord_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`], drops its `#[ignore]` and updates
//! the note. `references_parse` checks every file and the fragment word count
//! the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_texcoord::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_texcoord_` prefix.
const LOWERED: &[&str] = &[
    /* TC-TC2 (plan #387 mali-train-5c): a cube direction of three
     * constants at the implicit level, the cube rows on those words
     * (nir_fs.rs `cube_dir_measured`) */
    "rnd_add_const",
    "rnd_swizzle_const",
    /* TC-TC3 (plan #387 mali-train-5c): a 2D coordinate that is a sum over
     * a varying nothing else reads (nir_fs.rs `varying_coord_sum`) */
    "rnd_2d_const_sub",
    "rnd_2d_splat_mul",
    "rnd_2d_vec_sub",
    /* fix-tex-cube-lanes (plan #494): a cube direction of scalar lanes,
     * an int uniform's `S32_TO_F32`, `float(int(v))`'s `FROUND.f32.rtz`, a
     * uniform's `F16_TO_F32`, raw varying lanes and constants
     * (lanes.rs `cube_scalar_lane`) */
    "rnd_bias_ivec",
    "rnd_int_lane",
    /* fix-tex-cube-arith (plan #494): a cube direction of fp16 vector
     * arithmetic, x and y one fp16 pair and z alone, each widened
     * (instr_tex.rs `cube_dir_measured`'s `arith`); `b - b` no bias */
    "rnd_bias_const",
    "rnd_bias_mul",
    /* lower-irindex3 (plan #402): the colour lane of the load the computed
     * coordinate's pair is converted from stands at the load
     * (nir_fs.rs `conversion_order`'s `coord_load`, `varying_coord_tree`'s
     * shared pair; docs/notes/mali-deqp-irindex.md 5.10) */
    "disc_texture",
    /* TA1 (plan #494 fix-tex-arrayelem): a cube look-up of a sampler-array
     * element other than the first reads Mesa's descriptor index, the
     * array's elements numbered together
     * (nir_fs/instr_tex.rs `sampler_desc_index`) */
    "ta1_cube_elem",
    "ta1_cube_elem_bias",
    "ta1_cube_struct_elem",
    "ta1_2d_two_arrays",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Byte-equal on the shader NIR path only; the old walks refuse them.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "uapi_array_in_struct",
    "uapi_struct_cube",
    "uapi_struct_cube_both",
    "uapi_struct_in_array",
    "uapi_unused_cube_elem",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("disc_texture", 17),
    ("rnd_2d_const_sub", 14),
    ("rnd_2d_splat_mul", 14),
    ("rnd_2d_vec_sub", 15),
    ("rnd_add_const", 18),
    ("rnd_bias_const", 30),
    ("rnd_bias_ivec", 26),
    ("rnd_bias_mul", 26),
    ("rnd_int_lane", 19),
    ("rnd_swizzle_const", 19),
    ("ta1_2d_two_arrays", 13),
    ("ta1_cube_elem", 17),
    ("ta1_cube_elem_bias", 18),
    ("ta1_cube_struct_elem", 17),
    ("uapi_array_in_struct", 104),
    ("uapi_struct_cube", 38),
    ("uapi_struct_cube_both", 40),
    ("uapi_struct_in_array", 82),
    ("uapi_unused_cube_elem", 38),
];

/// `texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7` before a `discard`, `v_coords` a mediump vec4 varying whose load Mesa shares with `v_color` (`shaders.discard.basic_texture`).
#[test]
fn disc_texture() {
    mali_ref::assert_matches("deqp_texcoord_disc_texture");
}

/// `texture2D(a, vec2(false, true) - b)`, `b` a mediump vec2 varying: one `FADD.v2f16` of the constant pair minus the converted pair (`shaders.random.texture.fragment.43`).
#[test]
fn rnd_2d_const_sub() {
    mali_ref::assert_matches("deqp_texcoord_rnd_2d_const_sub");
}

/// `texture2D(k, vec2(g, g) * l)` with `g` the constant 2: Mesa's `FADD.v2f16 r0, r0^, r0^` of the converted pair (`shaders.random.texture.fragment.85`).
#[test]
fn rnd_2d_splat_mul() {
    mali_ref::assert_matches("deqp_texcoord_rnd_2d_splat_mul");
}

/// `texture2D(a, vec2(d, c) - vec2(false, b))`: a scalar varying and a constant int lane paired by `MKVEC.v2i16` with a pushed fp16 word, then `FADD_IMM.v2f16` (`shaders.random.texture.fragment.11`).
#[test]
fn rnd_2d_vec_sub() {
    mali_ref::assert_matches("deqp_texcoord_rnd_2d_vec_sub");
}

/// `textureCube(a, b + vec3(4.75, 0, 1.5))` whose direction folds to constants and one uniform lane: `CUBEFACE1` of an `IADD_IMM` constant, `-1.0` and `u2.w0` (`shaders.random.texture.fragment.134`).
#[test]
fn rnd_add_const() {
    mali_ref::assert_matches("deqp_texcoord_rnd_add_const");
}

/// `textureCube(a, d - vec3(0, c, b), 6.5)`: a vec3 varying minus a vector of a constant and two scalar varyings, a constant bias (`.computed_bias`; `shaders.random.texture.fragment.8`).
#[test]
fn rnd_bias_const() {
    mali_ref::assert_matches("deqp_texcoord_rnd_bias_const");
}

/// `textureCube(a, vec3(e, d, c), b + b)`: an int global, an int uniform and a float uniform as the direction (`S32_TO_F32`, `F16_TO_F32`), a varying sum as the bias (`shaders.random.texture.fragment.0`).
#[test]
fn rnd_bias_ivec() {
    mali_ref::assert_matches("deqp_texcoord_rnd_bias_ivec");
}

/// `textureCube(a, d * vec3(1, c, b), b - b)`: a vec3 varying times a vector of a constant, a global and a varying; the bias `b - b` folds (`shaders.random.texture.fragment.92`).
#[test]
fn rnd_bias_mul() {
    mali_ref::assert_matches("deqp_texcoord_rnd_bias_mul");
}

/// `textureCube(a, vec3(d, c, int(b)))`: an int uniform, a varying and `int()` of a varying (`FROUND.f32.rtz`) as the three lanes (`shaders.random.texture.fragment.38`).
#[test]
fn rnd_int_lane() {
    mali_ref::assert_matches("deqp_texcoord_rnd_int_lane");
}

/// `textureCube(a, vec4(e, d, c, b).arg)` of constants and int globals: the direction is constant words and one pushed word (`shaders.random.texture.fragment.22`).
#[test]
fn rnd_swizzle_const() {
    mali_ref::assert_matches("deqp_texcoord_rnd_swizzle_const");
}

/// `textureCube(u_var[1], v_dir)` of `uniform samplerCube u_var[3]`: Mesa numbers the array's elements together, so the look-up reads descriptor index 1 (handle `0x20011801`), not the first sampler read.
#[test]
fn ta1_cube_elem() {
    mali_ref::assert_matches("deqp_texcoord_ta1_cube_elem");
}

/// `textureCube(u_var[2], v_dir, 1.0)` after a `sampler2D` nothing reads: the unread sampler takes no index, the element is index 2 on `cube.computed_bias`.
#[test]
fn ta1_cube_elem_bias() {
    mali_ref::assert_matches("deqp_texcoord_ta1_cube_elem_bias");
}

/// `textureCube(u_var.m1[1], v_dir)` of `struct { sampler2D m0; samplerCube m1[3]; }`: a struct's sampler members all keep their indices, so the element is index 2 though nothing reads `m0` or `m1[0]`.
#[test]
fn ta1_cube_struct_elem() {
    mali_ref::assert_matches("deqp_texcoord_ta1_cube_struct_elem");
}

/// `texture2D(u_a[0], v_coord) + texture2D(u_b[1], v_coord)` of two `sampler2D [2]` arrays: Mesa's link cuts `u_a` after its last element read, so `u_b[1]` is index 2 (two cube look-ups in one shader are another gap, so the 2D look-up shows the index both kinds share).
#[test]
fn ta1_2d_two_arrays() {
    mali_ref::assert_matches("deqp_texcoord_ta1_2d_two_arrays");
}

/// `uniform_api`'s compare harness over a struct of `sampler2D`, `samplerCube` and arrays of both, every look-up at `vec2(0.0)` / `vec3(0.0)`: Mesa computes the constant cube sequence once and every cube look-up reads it (`uniform_api.info_query.array_in_struct.sampler2D_samplerCube_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn uapi_array_in_struct() {
    mali_ref::assert_matches("deqp_texcoord_uapi_array_in_struct");
}

/// The compare harness over `struct { sampler2D m0; samplerCube m1; }`: one 2D look-up at `vec2(0.0)`, one cube look-up at `vec3(0.0)` (`uniform_api.info_query.basic_struct.sampler2D_samplerCube_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn uapi_struct_cube() {
    mali_ref::assert_matches("deqp_texcoord_uapi_struct_cube");
}

/// `uapi_struct_cube` with the same look-ups in the vertex shader too (`..._both`; the fragment shader reads the vertex result through `v_vtxOut`).
/// A build that reports ES 2.0 reads that vertex cube as six array layers
/// (`vertex_cubes_as_layers`, docs/notes/mali-cube-noseam.md): its vertex
/// stage is that read, not Mesa's, and its fragment stage is Mesa's.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn uapi_struct_cube_both() {
    let name = "deqp_texcoord_uapi_struct_cube_both";
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = stages_compared(&r, mali_ref::differences_but_cap(&r, &pair));
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
    if layered_cube(&r) {
        let code: String = pair
            .vs
            .code
            .iter()
            .map(|w| {
                let mut s = String::new();
                yakogl::shaderc::online::mali::isa::describe_word(*w, &mut s).expect("a word of the vertex stage");
                s + "\n"
            })
            .collect();
        for op in ["CUBEFACE1", "CUBEFACE2", "CUBE_SSEL", "CUBE_TSEL", "RSHIFT_OR", "U32_TO_F32", ".2d.array_enable"] {
            assert!(code.contains(op), "{name}: no {op} in the layered vertex cube read:\n{code}");
        }
        assert!(!code.contains("MUX"), "{name}: the face is still packed above S:\n{code}");
    }
}

/// Whether this build reads a cube of `r`'s vertex shader as six layers.
fn layered_cube(r: &mali_ref::Reference) -> bool {
    cfg!(feature = "report-es2") && r.vs.contains("textureCube")
}

/// The differences `d` from `r` that this build compares: the fragment
/// stage's alone for a program of [`layered_cube`], every one otherwise.
fn stages_compared(r: &mali_ref::Reference, d: Vec<String>) -> Vec<String> {
    let layered = layered_cube(r);
    d.into_iter().filter(|d| !layered || d.starts_with("fs")).collect()
}

/// [`mali_ref::outcome`] with the differences this build compares
/// ([`stages_compared`]). The ES 3.0 rows pin the whole pair.
fn outcome(name: &str) -> mali_ref::Outcome {
    mali_ref::outcome(name).map(|d| stages_compared(&mali_ref::Reference::load(name), d))
}

/// The compare harness over `structType u_var[3]`, a 2D and a cube look-up per element (`uniform_api.info_query.struct_in_array.sampler2D_samplerCube_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn uapi_struct_in_array() {
    mali_ref::assert_matches("deqp_texcoord_uapi_struct_in_array");
}

/// The compare harness reading `u_var.m0` and the cube array element `u_var.m3[1]` only (`uniform_api.info_query.unused_uniforms.sampler2D_samplerCube_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn uapi_unused_cube_elem() {
    mali_ref::assert_matches("deqp_texcoord_uapi_unused_cube_elem");
}

/// The `deqp_texcube_lane_*` references a lowering step made byte-equal,
/// without the prefix: cube directions of scalar lanes, each a value of
/// its own at fp32 (plan #494 fix-tex-cube-lanes; lanes.rs
/// `cube_scalar_lane`).
const LANE_LOWERED: &[&str] = &["2", "82"];

/// `textureCube(a, vec3(false, d, c), b.x)` of a constant, an int (`int d =
/// e`, an int uniform) and a float uniform beside a dead `textureCube`: the
/// constant a cube row's operand, `S32_TO_F32` and `F16_TO_F32` of the
/// uniforms, the bias `b.x` the load's word (`shaders.random.texture.fragment.2`).
#[test]
fn texcube_lane_2() {
    mali_ref::assert_matches("deqp_texcube_lane_2");
}

/// `textureCube(a, vec3(int(d), c, float(b)))` of an int uniform, a constant
/// int and a float varying: `S32_TO_F32 r0, u2.w0`, the constant `-3.0` a
/// pushed word, the load's word (`shaders.random.texture.fragment.82`).
#[test]
fn texcube_lane_82() {
    mali_ref::assert_matches("deqp_texcube_lane_82");
}

/// The contract of every `deqp_texcube_lane_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn texcube_lane_contract() {
    mali_ref::assert_contract("deqp_texcube_lane_", LANE_LOWERED, &[]);
}

/// The `deqp_texcube_arith_*` references a lowering step made byte-equal,
/// without the prefix: cube directions of fp16 vector arithmetic, x and y
/// one fp16 pair and z alone, each widened at the look-up, and fp32 sums
/// on the loads' words (plan #494 fix-tex-cube-arith; instr_tex.rs
/// `cube_dir_measured`, selection.rs `CubeDir::PairWide`, lanes.rs
/// `cube_wide_lane`).
const ARITH_LOWERED: &[&str] = &["51", "52", "111", "129", "allf11"];

/// The `deqp_texcube_arith_*` byte-equal on the shader NIR path only.
#[cfg(mali_snir)]
const ARITH_SNIR_LOWERED: &[&str] = &["62"];
#[cfg(not(mali_snir))]
const ARITH_SNIR_LOWERED: &[&str] = &[];

/// `textureCube(a, vec3(c, d, c) - b)` of `c = g - f` (two uniforms), a
/// float varying and a vec3 varying: one `FADD.v2f16` of the uniforms'
/// difference, the pair `(c, d) - b.xy` of two `MKVEC.v2i16`, z `c - b.z`
/// alone (`shaders.random.texture.fragment.51`).
#[test]
fn texcube_arith_51() {
    mali_ref::assert_matches("deqp_texcube_arith_51");
}

/// `textureCube(a, f * vec3(e, d, c), b)` of a vec3 varying, a constant and
/// a float varying also read as the bias: the pair `(f.x, f.y) * (-2.0, b)`,
/// z the constant 0, the bias the load's word that the pair converts too
/// (`shaders.random.texture.fragment.52`, `TexCoordShared` before).
#[test]
fn texcube_arith_52() {
    mali_ref::assert_matches("deqp_texcube_arith_52");
}

/// `textureCube(l, vec3(-1, k, j) - vec3(m, -1.25, j), float(true) -
/// float(m))` of an int uniform `j`: Mesa folds `float(j) - float(j)` to 0
/// and keeps `k + 1.25` fp32 (`FADD_IMM.f32`); the old walks keep the int
/// uniform's difference as an fp32 lane minus a widened fp16 negation and
/// refuse the direction (`shaders.random.texture.fragment.62`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by texcube_arith_contract")]
fn texcube_arith_62() {
    mali_ref::assert_matches("deqp_texcube_arith_62");
}

/// `textureCube(a, c - b)` of a vec3 varying and a mediump vec3 uniform:
/// the pair `c.xy - b.xy` and z `c.z - b.z`, both fp16
/// (`shaders.random.texture.fragment.111`).
#[test]
fn texcube_arith_111() {
    mali_ref::assert_matches("deqp_texcube_arith_111");
}

/// `textureCube(a, d + vec3(c, 8.0, c), b.t)`: the pair `d.xy + (c, 8.0)`,
/// z `d.z + c` an fp32 sum of the loads' words, `c`'s word also the
/// pair's conversion (`shaders.random.texture.fragment.129`).
#[test]
fn texcube_arith_129() {
    mali_ref::assert_matches("deqp_texcube_arith_129");
}

/// `textureCube(a, vec3(float(-2.0), bool(1), int(c)).gbr + b)`: the int
/// conversion keeps the sum fp32, three sums on the loads' words after
/// `FROUND.f32.rtz` (`shaders.random.all_features.fragment.11`).
#[test]
fn texcube_arith_allf11() {
    mali_ref::assert_matches("deqp_texcube_arith_allf11");
}

/// The contract of every `deqp_texcube_arith_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn texcube_arith_contract() {
    mali_ref::assert_contract("deqp_texcube_arith_", &[ARITH_LOWERED, ARITH_SNIR_LOWERED].concat(), &[]);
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
        let r = mali_ref::Reference::load(&format!("deqp_texcoord_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_texcoord_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_texcoord_{name}.trace"));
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

/// The contract of every `deqp_texcoord_*` reference (`mali_ref::assert_contract_with`, [`outcome`]).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_texcoord_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS, outcome);
}
