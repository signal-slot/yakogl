// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_newtext_*` (plan #387, item
//! newtexts-refs, `docs/notes/mali-newtext-lowering.md`): the shapes of the
//! small refusal texts that no step owned at `e9033663` (section 19.1 of
//! `docs/notes/mali-deqp-families.md`), measured again at `070608e37`: the
//! link refusal "varying at different offsets", `Defect(LaneCycle)`,
//! `UboFallback`, `FragmentTooLarge`, `TexLanes`, `TooManyValues`,
//! `PrecisionUnknown`, `TexHighp` and `Fp16Inexact`. A shape an earlier
//! reference already draws has no reference here (the note's section 3).
//! `tests/mali_ref` does the compare.
//!
//! Each pair is verbatim from the `.qpa` of `deqp-gles2` (VK-GL-CTS 93bca01)
//! that `tools/mali/deqp-host-measure.sh` logged; each reference was drawn
//! with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`), except the two of [`ZERO_UNIFORMS`]
//! (`--zero-uniforms`: a sampler in a struct, which gl_ref.py does not set).
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_newtext_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other
//! words than Mesa's) keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering step
//! that lifts one moves it to [`LOWERED`] or [`DIFFERS`], drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file
//! and the fragment word count the note quotes ([`FS_WORDS`]). A reference
//! only the shader NIR path compiles (`cfg(mali_snir)`) has its `#[ignore]`
//! and its [`LOWERED`] entry under that cfg: `mali-old-walks` refuses it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_newtext::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_newtext_` prefix. The eight `link_*` since plan #387 mali-train-3c
/// (mixprec2 M2-1): the link's reads leave out a varying only a replaced
/// `gl_FragColor` store loads (nir_fs.rs `live_values`), so both stages
/// place the varyings as Mesa's link does. Two of them compiled other
/// words behind the link's refusal, and are Mesa's with the same step:
/// `link_bexpr85`'s `c.zw + (3.0, -5.5)` is one `FADD_IMM.v2f16` (a
/// straddling constant pair no rule folds stays a pair, `walk_nodes`), and
/// `link_cmp41`'s `int(j) - -7 - 6` one `IADD_IMM.i32 #0x1` (the constants
/// of an add chain reassociated, `Fs::int_lane`).
/// `link_seq_side_highp_vec4` since the same item (mixprec2 M2-3): a whole
/// store of a local that a later one replaces is dead as well, so the link
/// reads no `v_in0` (`replaced_stores`).
const LOWERED: &[&str] = &[
    "link_bexpr53",
    "link_bexpr85",
    "link_bexpr9",
    "link_cmp41",
    "link_cmp45",
    "link_conv32",
    "link_conv53",
    "link_seq_side_highp_vec4",
    "link_tex4",
    /* plan #387 mali-train-5e (VR2): a store of local lanes nothing reads
     * is no store, so the link reads no `g` (nir_fs.rs `live_values`) */
    "link_cond41",
    /* plan #377 lower-texlanes (NT4): two texels of one fp16 look-up from
     * different words are each a lane, the word their `MKVEC.v2i16`
     * (nir_fs.rs `vectorise`'s texel arm) */
    "texlanes_tex44",
    "texlanes_tex55",
    /* plan #402 lower-fsint3: a store after every load of its local is no
     * store (nir_fs.rs `late_stores`), so `d = gl_FragColor` reads no
     * `e` and the link places `c` at offset 0 (`link_*17`); `a = c.s *
     * ..` after the last read of `a` (`lanecycle_tex83`) */
    "lanecycle_tex83",
    "link_cmp17",
    "link_conv17",
    "link_swz17",
    /* plan #377 lower-texlanes-nested (NT4): a texel beside an int
     * uniform's float is a lane each (nir_fs.rs `Leaf::IntLane`), and the
     * struct's fp32 words narrowed in the pairs `nir_opt_vectorize` makes
     * (`wide_mate`: `s.b.b.x` with `s.a`, `s.b.b.y` alone) */
    "texlanes_struct_sampler_nested",
    /* plan #435 fclane-uapi-lower (step A of the uniform_api lowering): a
     * chain of struct members' checks, the members' narrowings paired by
     * Mesa's packed words and each vector's checks one operation of two
     * lanes (nir_fs.rs `pair_members16`) */
    "ftl_struct_in_array_fs",
    /* its constant float `if`-condition folds before the walks (issue
     * #11309, cfdead.rs through `nir::fold_f32`) */
    "link_cond47",
    /* plan #494 ubo-ldpka (NT3): a load past the FAU's 128 words stays an
     * `LD_PKA` from uniform buffer 0 (fau.rs `push_ubo`, `keep_loads`) */
    "ubo_light_10omni",
    "ubo_light_12omni",
    "ubo_light_14omni",
    "ubo_light_16dir",
    /* plan #494 fix-ftl-zero-pairs: a member lane that checks ±0.0 is the
     * `fabs` of its narrowing, and the lane beside it keeps the pair's one
     * `fadd`, where its vector's other checks stand (`pair_members16`) */
    "ftl_struct_in_array_both",
    /* plan #630 arena-ssa: the translation takes a call's variables to SSA
     * when the call is built, and the program fits the scratch */
    #[cfg(mali_snir)]
    "values_random79",
    /* the shader NIR path compiles a fragment colour of this many compares
     * and a folded constant that reaches `asin`; the old walks refuse both */
    #[cfg(mali_snir)]
    "ftl_random20",
    #[cfg(mali_snir)]
    "precision_trig51",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// The references drawn with every uniform 0 (`deqp_ref.sh --zero-uniforms`).
const ZERO_UNIFORMS: &[&str] = &["texlanes_struct_sampler_nested", "values_random79"];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("fp16_sub_highp_mat3", 7),
    ("ftl_nested_initial", 152),
    ("ftl_random20", 153),
    ("ftl_struct_in_array_both", 131),
    ("ftl_struct_in_array_fs", 128),
    ("lanecycle_tex83", 10),
    ("link_bexpr53", 7),
    ("link_bexpr85", 12),
    ("link_bexpr9", 11),
    ("link_cmp17", 9),
    ("link_cmp41", 11),
    ("link_cmp45", 9),
    ("link_cond41", 9),
    ("link_cond47", 9),
    ("link_conv17", 9),
    ("link_conv32", 8),
    ("link_conv53", 7),
    ("link_seq_side_highp_vec4", 25),
    ("link_swz17", 9),
    ("link_tex4", 19),
    ("precision_trig51", 52),
    ("texhighp_sampler_value", 11),
    ("texlanes_struct_sampler_nested", 20),
    ("texlanes_tex44", 11),
    ("texlanes_tex55", 11),
    ("ubo_light_10omni", 8),
    ("ubo_light_12omni", 8),
    ("ubo_light_14omni", 8),
    ("ubo_light_16dir", 8),
    ("values_random79", 825),
];

/// The reference, with `uniform_values` as it was drawn ([`ZERO_UNIFORMS`]).
fn load(name: &str) -> mali_ref::Reference {
    let r = mali_ref::Reference::load(&format!("deqp_newtext_{name}"));
    mali_ref::Reference { uniform_values: !ZERO_UNIFORMS.contains(&name), ..r }
}

/// Every difference of the compiled pair against the reference; gl_ref.py
/// set the struct members of every `--uniform-values` draw here. In a build
/// that reports ES 2.0 the fragment stage's alone for a program whose vertex
/// shader looks up a cube (`values_random79`): the cube is read as six array
/// layers there (docs/notes/mali-cube-noseam.md), other words than Mesa's.
/// The ES 3.0 rows pin the whole pair.
fn differences(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    let layered = cfg!(feature = "report-es2") && r.vs.contains("textureCube");
    let d = mali_ref::differences_members(r, pair, true);
    d.into_iter().filter(|d| !layered || d.starts_with("fs")).collect()
}

fn assert_matches(name: &str) {
    let r = load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.matrix.sub.const_highp_mat3_mat3_vertex`: Mesa's link moves the
/// constant `v_color` into the fragment shader; its x is a sum below fp16's
/// normal range, which Mesa makes -0.0 (`0x8000`).
#[test]
fn fp16_sub_highp_mat3() {
    assert_matches("fp16_sub_highp_mat3");
}

/// `uniform_api.value.initial.*.nested_structs_arrays.mat4_mat2_fragment`:
/// compares of nested struct arrays of mat4 and mat2, more pair nodes than 255.
#[test]
fn ftl_nested_initial() {
    assert_matches("ftl_nested_initial");
}

/// `uniform_api.random.20`: a fragment colour of more than 255 pair nodes.
/// The old walks refuse it (a `gl_FragColor` lane they do not lower).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn ftl_random20() {
    assert_matches("ftl_random20");
}

/// `uniform_api.*.struct_in_array.mat4_mat2_both`: the compares in both
/// stages. A column's lane that checks 0.0 has no `fadd`, so the lane beside
/// it is `FADD.v2f16 r5, r4.h11, u32.w0` of one lane, with its vector's
/// other checks (nir_fs/vector16.rs `pair_members16`).
#[test]
fn ftl_struct_in_array_both() {
    assert_matches("ftl_struct_in_array_both");
}

/// `uniform_api.*.struct_in_array.mat4_mat2_fragment`.
#[test]
fn ftl_struct_in_array_fs() {
    assert_matches("ftl_struct_in_array_fs");
}

/// `shaders.random.texture.fragment.83`: the `lane_tree`/`vectorise` cycle
/// (fix C of `docs/notes/mali-deqp-defects.md`) beside a look-up.
#[test]
fn lanecycle_tex83() {
    assert_matches("lanecycle_tex83");
}

/// `shaders.random.basic_expression.fragment.53`: the vertex outputs the
/// fragment code never reads (an overwritten colour) are dropped by Mesa's link.
#[test]
fn link_bexpr53() {
    assert_matches("link_bexpr53");
}

/// `shaders.random.basic_expression.fragment.85`.
#[test]
fn link_bexpr85() {
    assert_matches("link_bexpr85");
}

/// `shaders.random.basic_expression.fragment.9`: seven varyings, only `f` read.
#[test]
fn link_bexpr9() {
    assert_matches("link_bexpr9");
}

/// `shaders.random.comparison_ops.fragment.17`: `e` dead, `c` at offset 0.
#[test]
fn link_cmp17() {
    assert_matches("link_cmp17");
}

/// `shaders.random.comparison_ops.fragment.41`.
#[test]
fn link_cmp41() {
    assert_matches("link_cmp41");
}

/// `shaders.random.comparison_ops.fragment.45`.
#[test]
fn link_cmp45() {
    assert_matches("link_cmp45");
}

/// `shaders.random.conditionals.fragment.41` (byte-equal with mali-train-5e's VR2).
#[test]
fn link_cond41() {
    assert_matches("link_cond41");
}

/// `shaders.random.conditionals.fragment.47`.
#[test]
fn link_cond47() {
    assert_matches("link_cond47");
}

/// `shaders.random.scalar_conversion.fragment.17`.
#[test]
fn link_conv17() {
    assert_matches("link_conv17");
}

/// `shaders.random.scalar_conversion.fragment.32`.
#[test]
fn link_conv32() {
    assert_matches("link_conv32");
}

/// `shaders.random.scalar_conversion.fragment.53`.
#[test]
fn link_conv53() {
    assert_matches("link_conv53");
}

/// `shaders.operator.sequence.side_effects.highp_vec4_fragment`: `v_in0` is
/// not read, `v_in1` and `v_in2` at offsets 0 and 16.
#[test]
fn link_seq_side_highp_vec4() {
    assert_matches("link_seq_side_highp_vec4");
}

/// `shaders.random.swizzle.fragment.17`.
#[test]
fn link_swz17() {
    assert_matches("link_swz17");
}

/// `shaders.random.texture.fragment.4`.
#[test]
fn link_tex4() {
    assert_matches("link_tex4");
}

/// `shaders.random.trigonometric.fragment.51`: `asin` of folded constants
/// and a varying sum. The old walks refuse it (`PrecisionUnknown`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn precision_trig51() {
    assert_matches("precision_trig51");
}

/// `state_query.shader.uniform_value_sampler`: `vec4(texture2D(highp s, ..).x)`;
/// Mesa's look-up here is 16-bit (`TEX_SINGLE ... .16.r`).
#[test]
fn texhighp_sampler_value() {
    assert_matches("texhighp_sampler_value");
}

/// `shaders.struct.uniform.sampler_nested_fragment`: a swizzled look-up of a
/// sampler in a nested struct.
#[test]
fn texlanes_struct_sampler_nested() {
    assert_matches("texlanes_struct_sampler_nested");
}

/// `shaders.random.texture.fragment.44`: `texture2D(a, b).qspt`, Mesa's
/// `MKVEC.v2i16` of the halves.
#[test]
fn texlanes_tex44() {
    assert_matches("texlanes_tex44");
}

/// `shaders.random.texture.fragment.55`.
#[test]
fn texlanes_tex55() {
    assert_matches("texlanes_tex55");
}

/// `light_amount.10omni`: past the FAU, Mesa loads from UBO 0 (`LD_PKA`).
#[test]
fn ubo_light_10omni() {
    assert_matches("ubo_light_10omni");
}

/// `light_amount.12omni`.
#[test]
fn ubo_light_12omni() {
    assert_matches("ubo_light_12omni");
}

/// `light_amount.14omni`.
#[test]
fn ubo_light_14omni() {
    assert_matches("ubo_light_14omni");
}

/// `light_amount.16dir`.
#[test]
fn ubo_light_16dir() {
    assert_matches("ubo_light_16dir");
}

/// `uniform_api.random.79`: a vertex shader of 3272 IR values and 391
/// locals (past the old 2048 and 256; tests/mali_deqp_c/mali_deqp_irvalues.rs).
/// The old walks refuse it (more than 2048 IR values).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn values_random79() {
    assert_matches("values_random79");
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

/// Every reference on disk parses: both shaders and their `.license` are
/// there and not empty, the trace is the reference's own (`deqp_ref.sh`
/// names it after the prefix), `vs.position` and `fs.fragment` have 64-bit
/// hex words, and `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = load(name);
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        for ext in ["vert", "frag"] {
            let p = format!("tools/mali/testdata/deqp_newtext_{name}.{ext}.license");
            match std::fs::read_to_string(&p) {
                Ok(t) if t.starts_with("SPDX-License-Identifier: Apache-2.0\n") => {}
                _ => bad.push(format!("{name}: {p} is missing or has no SPDX line")),
            }
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_newtext_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_newtext_{name}.trace"));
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

/// The contract of every `deqp_newtext_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_newtext_", LOWERED, DIFFERS, |name| {
        let r = load(name.strip_prefix("deqp_newtext_").unwrap_or(name));
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| differences(&r, &pair))
    });
}
