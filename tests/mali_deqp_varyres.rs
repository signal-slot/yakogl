// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_varyres_*` (plan #387, item
//! varyres-refs, `docs/notes/mali-varyres-lowering.md`): the dEQP-GLES2
//! shapes whose first refusal at `349f989f` is `FsVaryingLoad` ("a fragment
//! varying load or conversion of a form no reference draws") and that no
//! earlier reference pins: the highp varyings packed across a slot beside a
//! mediump colour (steps VR1a-VR1c, `nir_fs.rs` `layout`), a colour read
//! through a function's dead return (VR2, `colour_keeps_whole`), and the
//! random, unary and varying-array shapes that `varyload-lower-1`
//! (`conversion_order`) reaches. `tests/mali_ref` does the compare. Every
//! reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`) from the verbatim
//! shaders of a HOST-ONLY `tools/mali/deqp-host-measure.sh` run; each
//! `.license` names its case, and `tools/mali/nir_refs.sh` wrote the
//! `.nir.sha`.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit, drops its `#[ignore]` and updates the
//! note. `references_parse` checks every file and the fragment word count the
//! note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_varyres
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_varyres_` prefix.
/// `rnd_cmp15` and `rnd_swz47` since plan #402's lower-mixprec3 on the
/// tip after mali-train-3c (its replaced stores, nir_fs.rs `live_values`).
/// The eight `st_*` below since plan #402's lower-mixprec5 (VR1a-VR1c: the
/// highp varying kept whole beside one whose read lanes alone are kept,
/// packed in one slot as Mesa's link does, nir_fs.rs `layout`).
const LOWERED: &[&str] = &[
    /* a varying's swapped pair as a colour word: plan #494
     * attrloc-refusal, fsopform step FO5 (nir_fs.rs `conversion_order`'s
     * swapped conversion) */
    "ret_never",
    "interact17",
    "mp_vec3_postinc",
    "vary_array_vec2",
    "rnd_cmp15",
    "rnd_swz47",
    "st_clamp_vec2",
    "st_clamp_vec3",
    "st_float_vec2",
    "st_int_ivec3",
    "st_ivec2_int",
    "st_ivec3_int",
    "st_vec2_float",
    "st_vec3_float",
    /* VR3 (plan #387 mali-train-5e): the pair of two variables converted
     * with its odd lane low when the fp16 tree reads that variable first */
    "rnd_basic71",
    "rnd_cmp6",
    "rnd_sconv6",
    "rnd_sconv65",
];

/// The references that compile with other words than Mesa's (hazards):
/// what VR3 of mali-train-5e left (`docs/notes/mali-varyres-lowering.md`
/// section 8 names the differing words of each).
/// `rnd_cmp0` (issue #25309) differs in two folds the walk does not make:
/// Mesa's `-1.25 * e` beside `d` is one `FMA.v2f16` by `(-1.0, 1.0)`, and
/// its `c.xy - (8.0, 5.5) + (2.5, -8.0)` one `FADD_IMM.v2f16`; its `vec2`
/// of `-1.25 * e` and `d` is Mesa's word ([`rnd_cmp0_reads_d_high`]).
/// `rnd_cond75` since its constant float `if`-condition folds before the
/// link (issue #11309, cfdead.rs through `nir::fold_f32`): it links, and
/// its fragment program holds the colour's two FAU constant pairs in the
/// other order than Mesa's (words 1-4, `V2F32_TO_V2F16` and two
/// `MKVEC.v2i16`).
const DIFFERS: &[&str] = &["rnd_basic30", "rnd_cmp0", "rnd_cond75", "rnd_sconv42", "rnd_swz15", "rnd_swz36"];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    /* past their varying loads since plan #402's lower-mixprec5 */
    ("st_mix_vec2", TEXT_MIX),
    ("st_mix_vec3", TEXT_OPERAND),
    ("st_smooth_vec2", TEXT_FORM),
];

const TEXT_OPERAND: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";
const TEXT_MIX: &str = "Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet";
const TEXT_FORM: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("interact17", 10),
    ("mp_vec3_postinc", 14),
    ("ret_never", 8),
    ("rnd_basic30", 14),
    ("rnd_basic71", 15),
    ("rnd_cmp0", 17),
    ("rnd_cmp15", 14),
    ("rnd_cmp6", 11),
    ("rnd_cond75", 11),
    ("rnd_sconv42", 12),
    ("rnd_sconv6", 11),
    ("rnd_sconv65", 8),
    ("rnd_swz15", 18),
    ("rnd_swz36", 9),
    ("rnd_swz47", 11),
    ("st_clamp_vec2", 19),
    ("st_clamp_vec3", 19),
    ("st_float_vec2", 13),
    ("st_int_ivec3", 25),
    ("st_ivec2_int", 19),
    ("st_ivec3_int", 23),
    ("st_mix_vec2", 19),
    ("st_mix_vec3", 19),
    ("st_smooth_vec2", 26),
    ("st_vec2_float", 14),
    ("st_vec3_float", 16),
    ("vary_array_vec2", 14),
];

/// `fragment_ops.interaction.basic_shader.17` (varyload-lower-1, byte-equal with lower-mixprec3).
#[test]
fn interact17() {
    mali_ref::assert_matches("deqp_varyres_interact17");
}

/// `shaders.operator.unary_operator.post_increment_result.mediump_vec3_fragment` (varyload-lower-1, byte-equal with lower-mixprec3).
#[test]
fn mp_vec3_postinc() {
    mali_ref::assert_matches("deqp_varyres_mp_vec3_postinc");
}

/// `shaders.return.conditional_return_never_fragment` (VR2).
#[test]
fn ret_never() {
    mali_ref::assert_matches("deqp_varyres_ret_never");
}

/// `shaders.random.basic_expression.fragment.30` (VR3, compiles with lower-mixprec3 but differs).
#[test]
#[ignore = "compiles with other words than Mesa's; pinned by refusals_pinned"]
fn rnd_basic30() {
    mali_ref::assert_matches("deqp_varyres_rnd_basic30");
}

/// `shaders.random.basic_expression.fragment.71` (VR3, byte-equal with mali-train-5e).
#[test]
fn rnd_basic71() {
    mali_ref::assert_matches("deqp_varyres_rnd_basic71");
}

/// `shaders.random.comparison_ops.fragment.0` (and
/// `scalar_conversion.fragment.0`, the same program; issue #25309): compiles
/// with other words than Mesa's ([`DIFFERS`]).
#[test]
#[ignore = "compiles with other words than Mesa's; pinned by refusals_pinned"]
fn rnd_cmp0() {
    mali_ref::assert_matches("deqp_varyres_rnd_cmp0");
}

/// `rnd_cmp0`'s colour word (z, w) is `vec4(.., e * -1.25, d)` plus `c.zw`
/// minus constants. `d` and `e` are packed in one slot as x, y and
/// converted with the odd lane low (`V2F32_TO_V2F16 r0, r1^, r0^`), so `d`
/// is the conversion's high half. The `vec2` of `-1.25 * e` and `d` is an
/// operand of the sum (a `Leaf::Pack` read by an operation, nir_fs.rs
/// `pack_lane`), and must read `d` as `r0.h1`, as Mesa's `MKVEC.v2i16 r0,
/// r4^.h0, r0^.h1` does; reading `.h0` gave `e` in the colour's w
/// (the board's Fail of both cases at f00ec7b5).
#[test]
fn rnd_cmp0_reads_d_high() {
    const MESA_MKVEC: u64 = 0x00a1_c000_0405_4044; // MKVEC.v2i16 r0, r4^.h0, r0^.h1
    let r = mali_ref::Reference::load("deqp_varyres_rnd_cmp0");
    assert!(r.json.contains(&format!("\"{MESA_MKVEC:016x}\"")), "Mesa's fragment program has the MKVEC");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("rnd_cmp0 compiles");
    assert!(
        pair.fs.code.contains(&MESA_MKVEC),
        "no `MKVEC.v2i16 r0, r4^.h0, r0^.h1` in ours:\n{}",
        mali_ref::word_diff("fs", &pair.fs.code, &[]).unwrap_or_default()
    );
}

/// `shaders.random.comparison_ops.fragment.15` (VR3, byte-equal with lower-mixprec3).
#[test]
fn rnd_cmp15() {
    mali_ref::assert_matches("deqp_varyres_rnd_cmp15");
}

/// `shaders.random.comparison_ops.fragment.6` (varyload-lower-1; byte-equal with mali-train-5e's VR3).
#[test]
fn rnd_cmp6() {
    mali_ref::assert_matches("deqp_varyres_rnd_cmp6");
}

/// `shaders.random.conditionals.fragment.75` (varyload-lower-1; links since
/// its constant `if` folds, issue #11309): compiles with other words than
/// Mesa's ([`DIFFERS`]).
#[test]
#[ignore = "compiles with other words than Mesa's; pinned by refusals_pinned"]
fn rnd_cond75() {
    mali_ref::assert_matches("deqp_varyres_rnd_cond75");
}

/// `shaders.random.scalar_conversion.combined.42` (VR3, compiles with lower-mixprec3 but differs).
#[test]
#[ignore = "compiles with other words than Mesa's; pinned by refusals_pinned"]
fn rnd_sconv42() {
    mali_ref::assert_matches("deqp_varyres_rnd_sconv42");
}

/// `shaders.random.scalar_conversion.fragment.6` (varyload-lower-1; byte-equal with mali-train-5e's VR3).
#[test]
fn rnd_sconv6() {
    mali_ref::assert_matches("deqp_varyres_rnd_sconv6");
}

/// `shaders.random.scalar_conversion.fragment.65` (VR3, byte-equal with mali-train-5e).
#[test]
fn rnd_sconv65() {
    mali_ref::assert_matches("deqp_varyres_rnd_sconv65");
}

/// `shaders.random.swizzle.fragment.15` (VR3, compiles with lower-mixprec3 but differs).
#[test]
#[ignore = "compiles with other words than Mesa's; pinned by refusals_pinned"]
fn rnd_swz15() {
    mali_ref::assert_matches("deqp_varyres_rnd_swz15");
}

/// `shaders.random.swizzle.fragment.36` (VR3, compiles with lower-mixprec3 but differs).
#[test]
#[ignore = "compiles with other words than Mesa's; pinned by refusals_pinned"]
fn rnd_swz36() {
    mali_ref::assert_matches("deqp_varyres_rnd_swz36");
}

/// `shaders.random.swizzle.fragment.47` (VR3, byte-equal with lower-mixprec3).
#[test]
fn rnd_swz47() {
    mali_ref::assert_matches("deqp_varyres_rnd_swz47");
}

/// `shaders.operator.common_functions.clamp.highp_vec2_float_fragment` (VR1c, byte-equal with lower-mixprec5).
#[test]
fn st_clamp_vec2() {
    mali_ref::assert_matches("deqp_varyres_st_clamp_vec2");
}

/// `shaders.operator.common_functions.clamp.highp_vec3_float_fragment` (VR1c, byte-equal with lower-mixprec5).
#[test]
fn st_clamp_vec3() {
    mali_ref::assert_matches("deqp_varyres_st_clamp_vec3");
}

/// `shaders.operator.binary_operator.add.highp_float_vec2_fragment` (VR1b, byte-equal with lower-mixprec5).
#[test]
fn st_float_vec2() {
    mali_ref::assert_matches("deqp_varyres_st_float_vec2");
}

/// `shaders.operator.binary_operator.add.highp_int_ivec3_fragment` (VR1b, byte-equal with lower-mixprec5).
#[test]
fn st_int_ivec3() {
    mali_ref::assert_matches("deqp_varyres_st_int_ivec3");
}

/// `shaders.operator.binary_operator.add.highp_ivec2_int_fragment` (VR1a, byte-equal with lower-mixprec5).
#[test]
fn st_ivec2_int() {
    mali_ref::assert_matches("deqp_varyres_st_ivec2_int");
}

/// `shaders.operator.binary_operator.add.highp_ivec3_int_fragment` (VR1a, byte-equal with lower-mixprec5).
#[test]
fn st_ivec3_int() {
    mali_ref::assert_matches("deqp_varyres_st_ivec3_int");
}

/// `shaders.operator.common_functions.mix.highp_vec2_float_fragment` (VR1c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn st_mix_vec2() {
    mali_ref::assert_matches("deqp_varyres_st_mix_vec2");
}

/// `shaders.operator.common_functions.mix.highp_vec3_float_fragment` (VR1c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn st_mix_vec3() {
    mali_ref::assert_matches("deqp_varyres_st_mix_vec3");
}

/// `shaders.operator.common_functions.smoothstep.highp_float_vec2_fragment` (VR1c).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn st_smooth_vec2() {
    mali_ref::assert_matches("deqp_varyres_st_smooth_vec2");
}

/// `shaders.operator.binary_operator.add.highp_vec2_float_fragment` (VR1a, byte-equal with lower-mixprec5).
#[test]
fn st_vec2_float() {
    mali_ref::assert_matches("deqp_varyres_st_vec2_float");
}

/// `shaders.operator.binary_operator.add.highp_vec3_float_fragment` (VR1a, byte-equal with lower-mixprec5).
#[test]
fn st_vec3_float() {
    mali_ref::assert_matches("deqp_varyres_st_vec3_float");
}

/// `shaders.indexing.varying_array.vec2_static_write_static_read` (varyload-lower-1, byte-equal with lower-mixprec3).
#[test]
fn vary_array_vec2() {
    mali_ref::assert_matches("deqp_varyres_vary_array_vec2");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_varyres_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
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
    let names = on_disk();
    let mut listed: Vec<&str> = FS_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_varyres_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_varyres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_varyres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_varyres_{name}.trace"));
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

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_varyres_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_varyres_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_varyres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_varyres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_varyres_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
