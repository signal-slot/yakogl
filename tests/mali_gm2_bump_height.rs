// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 scene 11 (`bump:bump-render=height`), fragment shader 77c5, on
//! the Mali (plan #508 fix-tex-bump; docs/notes/mali-tex-multi.md section
//! 6): three look-ups of a height map at a highp varying and at the varying
//! plus a step in x and in y, in a mediump shader whose colour bends a
//! normal varying along two other varyings, normalises it and lights it
//! (two clamped dots with constant directions, `pow(.., 100.0)`). It was
//! refused as TEX_MULTI; it now takes the lone-look-up route (`select`),
//! each tap's `FADD_IMM.f32` lanes made at its look-up (`nir_fs::hp_multi`).
//!
//! Checked against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_bumph_1..3` (study-tex-bump, drawn with
//! `--uniform-values`; gm2_bumph_3's fragment program is 77c5's). All three
//! compile, every region but `fs.fragment` is Mesa's, and the fragment
//! programs hold Mesa's instructions (the taps at the load's words, the
//! bend's `FMA.v2f16` with the step's `.neg.h00` and the tangent's
//! `MKVEC.v2i16` across two conversions, `FRSQ.f16`, `.clamp_0_inf`, the
//! fp32 `pow` island). They are not byte-equal yet, and the first
//! differing word is pinned:
//!
//! - gm2_bumph_1 (37 words, as Mesa's): from word 7 our pre-RA scheduler
//!   (`bi_pressure_schedule`, sched.rs) moves the loads and conversions the
//!   bend reads before the second and third taps, where Mesa keeps its
//!   program order. Our order before that pass has every load and
//!   conversion of the bend's statement before the taps grafted into it
//!   (one key for the whole statement).
//! - gm2_bumph_2, _3: from word 4 Mesa's scheduler moves the three taps
//!   before the bend's conversions and ours keeps the program order (which
//!   is Mesa's gm2_bumph_1 order); after the bend, `(N.z * rsq) * C` where
//!   Mesa propagates the constant up the chain, `(N.z * C) * rsq`
//!   (nir_opt_algebraic.py:2394), the constant-product family that
//!   `tests/mali_487d.rs` pins for gm2_texswz_8, and in _3 the two dots
//!   made apart, not as one pair.
//!
//! When those land, each becomes `mali_ref::assert_matches`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_bump_height
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Reference `name` compiles and differs from Mesa only in `fs.fragment`,
/// first at word `first`, with `words` of ours against Mesa's; returns our
/// fragment instructions' text, in order.
fn compiled_up_to(name: &str, first: &str, words: &str) -> Vec<String> {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name} is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    let text = d.join("\n");
    assert!(d.iter().all(|l| l.starts_with("fs.fragment")), "{name}: a region other than fs.fragment differs:\n{text}");
    assert!(text.contains(words), "{name}: the word counts moved:\n{text}");
    let at = text.find("*[").map(|i| &text[i..i + 5]);
    assert_eq!(at, Some(first), "{name}: the first differing word moved:\n{text}");
    text.lines()
        .filter_map(|l| l.split_once("] ours ").map(|(_, w)| w.get(17..).unwrap_or("").trim().to_string()))
        .collect()
}

/// `ins` holds `want`, an instruction's text start, `n` times.
fn count(ins: &[String], want: &str) -> usize {
    ins.iter().filter(|i| i.starts_with(want)).count()
}

/// The taps of section 5 at the start: the first look-up at the packed
/// load's first two words (`uv` beside the normal's x and y, one `.v4`),
/// each step one `FADD_IMM.f32` of the load's word.
fn taps(name: &str, ins: &[String]) {
    assert!(ins[0].starts_with("LD_VAR_BUF_IMM.f32.slot0.v4"), "{name}: {ins:?}");
    assert!(ins[3].starts_with("TEX_SINGLE") && ins[3].contains("@r0:r1"), "{name}: {ins:?}");
    assert_eq!(count(ins, "TEX_SINGLE"), 3, "{name}: {ins:?}");
    let steps = ins.iter().filter(|i| i.starts_with("FADD_IMM.f32") && i.contains("#0x3A800EAE")).count();
    assert_eq!(steps, 2, "{name}: {ins:?}");
}

/// The bend `n - 13.0 * dx * t - 13.0 * dy * b`: each term one `FMA.v2f16`
/// with the step's `.neg.h00`, the tangent's x and y one `MKVEC.v2i16`
/// across the two conversions that hold them, four pair conversions (the
/// bitangent's z narrowed alone, `FADD.f32 .h0`).
fn bend(name: &str, ins: &[String]) {
    let mk = |i: &&String| i.starts_with("MKVEC.v2i16") && i.contains(".h1, ") && i.ends_with(".h0");
    assert_eq!(ins.iter().filter(mk).count(), 1, "{name}: {ins:?}");
    let neg = ins.iter().filter(|i| i.starts_with("FMA.v2f16") && i.contains(".neg.h00, ")).count();
    assert!(neg >= 4, "{name}: {ins:?}");
    assert_eq!(count(ins, "V2F32_TO_V2F16"), 4, "{name}: {ins:?}");
}

/// gm2_bumph_1: the taps and the bent normal written as it is.
#[test]
fn gm2_bumph_1_taps_and_bend_compile_with_mesas_instructions() {
    let ins = compiled_up_to("gm2_bumph_1", "*[ 7]", "37 words ours, 37 reference");
    taps("gm2_bumph_1", &ins);
    bend("gm2_bumph_1", &ins);
}

/// gm2_bumph_2: normalised (`FRSQ.f16` of the dot taken z, y, x) and one
/// clamped Lambert dot (`.clamp_0_inf`).
#[test]
fn gm2_bumph_2_normalised_lambert_compiles_with_mesas_instructions() {
    let ins = compiled_up_to("gm2_bumph_2", "*[ 4]", "49 words ours, 48 reference");
    taps("gm2_bumph_2", &ins);
    bend("gm2_bumph_2", &ins);
    assert_eq!(count(&ins, "FRSQ.f16"), 1, "{ins:?}");
    assert_eq!(count(&ins, "FMA.v2f16.clamp_0_inf"), 1, "{ins:?}");
}

/// gm2_bumph_3, 77c5's whole form: the highlight's `pow(.., 100.0)` as the
/// fp32 island (`F16_TO_F32`, `FLOGD.f32`, `FMA_RSCALE.f32`, `FEXP.f32`),
/// the colour fp16 pairs, the alpha the colour's `.h1`.
#[test]
fn gm2_bumph_3_bump_height_compiles_with_mesas_instructions() {
    let ins = compiled_up_to("gm2_bumph_3", "*[ 4]", "65 words ours, 63 reference");
    taps("gm2_bumph_3", &ins);
    bend("gm2_bumph_3", &ins);
    assert_eq!(count(&ins, "FRSQ.f16"), 1, "{ins:?}");
    assert_eq!(count(&ins, "FMA.v2f16.clamp_0_inf"), 2, "{ins:?}");
    for op in ["F16_TO_F32", "FLOGD.f32", "FMA_RSCALE.f32", "FEXP.f32"] {
        assert_eq!(count(&ins, op), 1, "{op}: {ins:?}");
    }
    assert!(ins.iter().any(|i| i.starts_with("ATEST") && i.contains("r0.h1")), "{ins:?}");
}

/// Section 5's shapes, whose colour reads no other varying, keep the
/// TEX_MULTI route and stay byte-equal (gm2_hpmulti_2's two differences one
/// lane each, which the lone-look-up route's pairs would make one
/// operation over two look-ups' texels).
#[test]
fn section_5_taps_stay_byte_equal() {
    mali_ref::assert_matches("gm2_hpmulti_1");
    mali_ref::assert_matches("gm2_hpmulti_2");
}

const VS: &str = "attribute vec4 a_pos; attribute vec2 a_uv; attribute vec3 a_n; \
                  varying vec2 v_uv; varying vec3 n; \
                  void main() { v_uv = a_uv; n = a_n; gl_Position = a_pos; }";

/// The forms section 6.4 leaves refused stay refused beside a colour that
/// reads another varying: a mediump computed coordinate, a uniform in the
/// coordinate, a cube, two textures.
#[test]
fn forms_without_a_reference_stay_refused() {
    let head = "precision mediump float; uniform sampler2D s; uniform sampler2D s2; uniform samplerCube c; \
                uniform highp vec2 u; varying highp vec2 v_uv; varying vec3 n; void main() {";
    let bodies = [
        "float h = texture2D(s, v_uv).x; float hx = texture2D(s, v_uv * 0.5).x; \
         gl_FragColor = vec4(n * (hx - h), 1.0);",
        "float h = texture2D(s, v_uv).x; float hx = texture2D(s, v_uv + u).x; \
         gl_FragColor = vec4(n * (hx - h), 1.0);",
        "float h = texture2D(s, v_uv).x; float hx = textureCube(c, n).x; \
         gl_FragColor = vec4(n * (hx - h), 1.0);",
        "float h = texture2D(s, v_uv).x; float hx = texture2D(s2, v_uv + vec2(0.125, 0.0)).x; \
         gl_FragColor = vec4(n * (hx - h), 1.0);",
    ];
    for b in bodies {
        let fs = format!("{head} {b} }}");
        assert!(mali_ref::compile_pair(VS, &fs).is_err(), "`{b}` compiles, but no reference draws it");
    }
}
