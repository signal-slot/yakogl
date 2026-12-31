// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclres_*` (plan #387, item
//! fclres-refs, `docs/notes/mali-fclres-lowering.md`): the residue of the
//! refusal "a gl_FragColor lane other than the varying's own lane or a
//! constant" after fclane-lower-1, the shapes the earlier `deqp_fclane_*`,
//! `deqp_fclane2_*` and other pinned references do not already cover.
//! `tests/mali_ref` does the compare. Every pair is a dEQP-GLES2 case's
//! verbatim (the host `deqp-gles2` .qpa of `tools/mali/deqp-host-measure.sh`),
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`). The shape letters (S1..S11) are the note's.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_fclres_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`] in the same commit, drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count the note quotes ([`FS_WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fclres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fclres_` prefix.
/// `swz_max_vec4_mp` since plan #387 mali-train-3c (opform O4): a `max`
/// whose bound is one varying lane in both halves (nir_fs.rs `vectorise`'s
/// `Fmax | Fmin` arm).
const LOWERED: &[&str] = &[
    "swz_max_vec4_mp",
    /* Plan #387 mali-train-5a, step FC-R1: a constant then a computed lane as
     * an operation's operand (nir_fs.rs `vectorise`, `const_then_lane`), the
     * lanes of a product of unaligned varying lanes each alone
     * (`split_product`), and the negated `vec2` of a constant and a uniform's
     * lane. */
    "k0_min_vec2_mp",
    "k0_mul_vec2_lp",
    "k0_sub_vec2_mp",
    "kneg_random",
    /* Plan #387 mali-train-5a, step FC-R2: the lanes of a vector operation on
     * a swizzled varying paired as nir_opt_vectorize pairs its scalar
     * operations (nir_fs.rs `vector_mates`); `div_vec3_lp` (a step FC-R3
     * reference) is the same pairing of a quotient's products. */
    "swz_add_vec4_lp",
    "swz_inc_vec4_mp",
    "div_vec3_lp",
    /* Plan #387 mali-train-5d, step FC-R5: an `ffma` of three constants is
     * folded at fp16, the product and the sum each rounded (nir_fs.rs
     * `walk_nodes`' `Ffma` arm, `fold_const16`): the product of two constant
     * matrices and its column sum are two FAU words. */
    "mat3_mul_const_mp",
    /* Plan #387 mali-train-5d, step FC-R6: a varying's lane, then the float
     * of two int uniforms' sum, as the colour's second word (nir_fs.rs
     * `Leaf::MkInt`'s `add`); and the colour's second word a lane of the
     * first word's pair again and the constant alpha, the lane read as the
     * pair conversion's half (`vectorise`, `lane_srcs`). */
    "link_conv_random",
    "struct_local_int",
    /* Plan #387 mali-train-5d, step FC-R4a (docs/notes/mali-fcr4-lowering.md
     * 10.3): the lanes of a mediump `mat2` varying's two columns, each
     * column's operation on its own conversion pair and the colour's word
     * the `vec2` of the results' halves (nir_fs.rs `column_lanes`,
     * `scalar_pair`, `mates`). */
    "mat2_add_mp",
    "vec2_mat2_mul_mp",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] = &["f2f32_swizzle", "link_dup_mat2", "matsub_loop", "vecsub_loop"];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("ceil_vec4_mp", 17),
    ("div_vec3_lp", 16),
    ("exp_vec4_mp", 30),
    ("f2f32_swizzle", 17),
    ("k0_min_vec2_mp", 15),
    ("k0_mul_vec2_lp", 18),
    ("k0_sub_vec2_mp", 18),
    ("kneg_random", 12),
    ("link_conv_random", 7),
    ("link_dup_mat2", 7),
    ("mat2_add_mp", 12),
    ("mat3_add_hp", 27),
    ("mat3_mul_const_mp", 7),
    ("matsub_loop", 22),
    ("mod_vec3_mp", 32),
    ("sign_vec4_mp", 26),
    ("struct_local_int", 12),
    ("swz_add_vec4_lp", 15),
    ("swz_inc_vec4_mp", 17),
    ("swz_max_vec4_mp", 15),
    ("vec2_mat2_mul_mp", 17),
    ("vecsub_loop", 14),
];

/// `ceil(in0)` of a mediump vec4 in the operator harness (`.yzwx` swizzle): a pair of `Fceil` lanes (S8, `FROUND.v2f16.rtp`).
#[test]
fn ceil_vec4_mp() {
    mali_ref::assert_matches("deqp_fclres_ceil_vec4_mp");
}

/// `in0 /= in1` of a lowp vec3 by a float: a pair of `Frcp` of the one scalar (S8, `FRCP.f16` once, `.h00` twice).
#[test]
fn div_vec3_lp() {
    mali_ref::assert_matches("deqp_fclres_div_vec3_lp");
}

/// `exp(in0)` of a mediump vec4: a pair of `Fexp2` lanes (S8, fp32 `FEXP.f32` per lane, then pair converts).
#[test]
fn exp_vec4_mp() {
    mali_ref::assert_matches("deqp_fclres_exp_vec4_mp");
}

/// shaders.random.swizzle.fragment.26: a pair of `F2f32` lanes of mediump arithmetic (S8).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn f2f32_swizzle() {
    mali_ref::assert_matches("deqp_fclres_f2f32_swizzle");
}

/// `min(in0, in1)` of a mediump vec2 and a float: the (0.0, computed lane) word (S6, `MKVEC.v2i16 r0, 0x0.h0, r0^.h0`).
#[test]
fn k0_min_vec2_mp() {
    mali_ref::assert_matches("deqp_fclres_k0_min_vec2_mp");
}

/// `in0 *= in1` of lowp vec2s: the (0.0, computed lane) word (S6).
#[test]
fn k0_mul_vec2_lp() {
    mali_ref::assert_matches("deqp_fclres_k0_mul_vec2_lp");
}

/// `in0 -= in1` of mediump vec2s: the (0.0, computed lane) word (S6).
#[test]
fn k0_sub_vec2_mp() {
    mali_ref::assert_matches("deqp_fclres_k0_sub_vec2_mp");
}

/// shaders.random.basic_expression.combined.76: a (constant, `-uniform`) pair (S6, a uniform in a word).
#[test]
fn kneg_random() {
    mali_ref::assert_matches("deqp_fclres_kneg_random");
}

/// shaders.random.*.vertex.16: `v_color = vec4(b, a, float(a), 1.0)` and a
/// plain `gl_FragColor = v_color`, the fragment shader the program relinks
/// (S14b, step FC-R6: z is the pair's `.h1`, `MKVEC.v2i16 r1, r0.h1,
/// u2.w0.h0`).
#[test]
fn link_conv_random() {
    mali_ref::assert_matches("deqp_fclres_link_conv_random");
}

/// matrix.mul const_mediump_vec2_mat2_vertex: `v_color = vec4(res.x, res.y,
/// res.x, 1.0)`, refused when the program relinks the fragment shader (S14a:
/// Mesa loads the four lanes, two pair converts).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn link_dup_mat2() {
    mali_ref::assert_matches("deqp_fclres_link_dup_mat2");
}

/// `m0 + m1` of dynamic mediump mat2s: the colour pair reads a lane of each column's sum (S2, step FC-R4a).
#[test]
fn mat2_add_mp() {
    mali_ref::assert_matches("deqp_fclres_mat2_add_mp");
}

/// `m0 + m1` of dynamic highp mat3s: two lanes of a matrix column the link keeps as one varying (S11 lane/lane).
#[test]
fn mat3_add_hp() {
    mali_ref::assert_matches("deqp_fclres_mat3_add_hp");
}

/// `in0 * in1` of two constant mediump mat3s: the product and the column sum folded at fp16 to two FAU words (S11a, step FC-R5).
#[test]
fn mat3_mul_const_mp() {
    mali_ref::assert_matches("deqp_fclres_mat3_mul_const_mp");
}

/// indexing.matrix_subscript mat4 static loop write, static read: (y, z) of one load (S1).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn matsub_loop() {
    mali_ref::assert_matches("deqp_fclres_matsub_loop");
}

/// `mod(in0, in1)` of mediump vec3s: a pair of `Ffloor` lanes (S8).
#[test]
fn mod_vec3_mp() {
    mali_ref::assert_matches("deqp_fclres_mod_vec3_mp");
}

/// `sign(in0)` of a mediump vec4: a pair of `B2f` of compares (S8, `FCMP_OR.v2f16.lt.m1` and `MUX.v2i16`).
#[test]
fn sign_vec4_mp() {
    mali_ref::assert_matches("deqp_fclres_sign_vec4_mp");
}

/// struct.local return_nested: (a varying lane, `float(int + int)` of uniforms) (S11c, step FC-R6: `IADD.s32`, `S32_TO_F32`, the two narrowings, `MKVEC.v2i16` before ATEST).
#[test]
fn struct_local_int() {
    mali_ref::assert_matches("deqp_fclres_struct_local_int");
}

/// `in0 += in1` of a lowp vec4 (`.yzwx`) by a float: (y, z) of one load (S1).
#[test]
fn swz_add_vec4_lp() {
    mali_ref::assert_matches("deqp_fclres_swz_add_vec4_lp");
}

/// `++in0` of a mediump vec4 (`.yzwx`): (y, z) of one load (S1).
#[test]
fn swz_inc_vec4_mp() {
    mali_ref::assert_matches("deqp_fclres_swz_inc_vec4_mp");
}

/// `max(in0, in1)` of a mediump vec4 (`.yzwx`) and a float: (y, z) of one load (S1).
#[test]
fn swz_max_vec4_mp() {
    mali_ref::assert_matches("deqp_fclres_swz_max_vec4_mp");
}

/// `v * m` of a dynamic mediump vec2 and mat2: the colour pair is two dot products, each one lane (S2, step FC-R4a).
#[test]
fn vec2_mat2_mul_mp() {
    mali_ref::assert_matches("deqp_fclres_vec2_mat2_mul_mp");
}

/// indexing.vector_subscript vec4 static write, static loop read: (y, z) of one load (S1).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn vecsub_loop() {
    mali_ref::assert_matches("deqp_fclres_vecsub_loop");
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
        let r = mali_ref::Reference::load(&format!("deqp_fclres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fclres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fclres_{name}.trace"));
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

/// The contract of every `deqp_fclres_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fclres_", &lowered(), DIFFERS);
}
