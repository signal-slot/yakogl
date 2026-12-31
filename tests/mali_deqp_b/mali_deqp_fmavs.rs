// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fmavs_*` (plan #435, items
//! fmavs-refs and fmavs-lower-arith): the vertex shaders that the vertex
//! walk's fused multiply-add catch-all (`MaliError::FusedMultiplyAdd`, "a
//! fused multiply-add other than a matrix product's") stops at, one per
//! form of that refusal among the dEQP-GLES2 mustpass cases. The pairs are
//! verbatim from the `.qpa` of `tools/mali/deqp-host-measure.sh`
//! (`tools/mali/testdata/deqp_shapes/fmavs_*`); every reference was drawn
//! with `tools/mali/deqp_ref.sh` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! The arithmetic forms are lowered (nir.rs): an attribute matrix times an
//! attribute vector at 16 bits (`is_attr_vec_mat_term`, `vs_mat16_inputs`)
//! and `reflect` of floats (`is_reflect1`). The trigonometric forms are
//! lowered by fmavs-trig-lower2 (nir/trig.rs, tests/mali_deqp_b/mali_deqp_fmavs_trig.rs):
//! `acos`, `asin` and `random_allfeat51` byte-equal; the mediump `atan`
//! and `inv_hp_sub_lowp` stay refused by the old walks. `atan2_highp_float`
//! is byte-equal
//! since plan #336 diff-row3 (nir_atan2's order in the front end's Mali
//! build, one `nir_opt_move` run of loads and compares, nir/opt_move.rs
//! `move_all`).
//!
//! A reference the compiler refuses is `#[ignore]`d and listed in
//! [`REFUSED`] with the gap that refused it when written (printed only);
//! `refusals_pinned` holds it to a gap's refusal or Mesa's words
//! (tests/mali_ref/mod.rs `unlowered_change`), and prints either. The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit and drops its `#[ignore]`.
//! On the shader NIR path (`cfg(mali_snir)`, the default
//! Mali build) the references of [`SNIR_LOWERED`] are byte-equal and their
//! tests run.
//! `references_parse` checks every file and one line of Mesa's disassembly
//! for each form ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fmavs::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fmavs_` prefix.
const LOWERED: &[&str] = &[
    /* a lowp attribute mat3 times a lowp attribute vec3: every column and
     * the vector narrowed whole in location order, then the front end's
     * `fmul` of column 1 and `ffma`s of columns 0 and 2 as `FMA.v2f16`, x
     * and y paired, z alone (nir.rs `is_attr_vec_mat_term`,
     * `vs_mat16_inputs`) */
    "mat_dyn_lowp_mat3_vec3",
    /* `reflect` of highp floats: `ffma(-(N + N), I * N, I)`, narrowed where
     * the mediump local takes it (nir.rs `is_reflect1`, `vs_stored_sum`) */
    "reflect_highp_float",
    /* fmavs-trig-lower2 (nir/trig.rs): `acos` and `asin` of highp lanes,
     * and `asin(tan(..))` of constants folded */
    "acos_highp_float",
    "asin_highp_vec4",
    "random_allfeat51",
    /* plan #543 fma (nir/trig.rs `refract_ffma_float`): `refract` of highp
     * floats, whose steps record one lane */
    "refract_highp_float_float",
    /* plan #336 diff-row3: `atan(y, x)` of highp floats, `a_in0`'s load
     * after the first compare (nir/opt_move.rs `move_all`) */
    "atan2_highp_float",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every reference the old walks refuse (their tests are ignored there) with
/// its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[("atan_mediump_float", TEXT_ARITH), ("inv_hp_sub_lowp", TEXT_FMA)];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] = &["atan_mediump_float", "inv_hp_sub_lowp"];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// The entries of [`REFUSED`] that hold for this build's path: without those
/// of [`SNIR_LOWERED`] when the shader NIR path is in the product.
fn refused_here() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    REFUSED.iter().filter(|(n, _)| !(cfg!(mali_snir) && SNIR_LOWERED.contains(n)))
}

const TEXT_ARITH: &str =
    "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

const TEXT_FMA: &str =
    "Valhall: a fused multiply-add other than a matrix product's (a built-in function's) is not lowered yet";

/// Per reference: the region, one line of Mesa's disassembly that shows
/// the form and how often it stands there.
const MESA_WORDS: &[(&str, &str, &str, usize)] = &[
    /* `acos`'s polynomial of `|x|`, the coefficient a FAU word */
    ("acos_highp_float", "vs.varying", "FMA.f32 r0, r2.abs, u5.w1, r0^", 1),
    /* `asin`'s `1.0 + x * ..` step of lane x */
    ("asin_highp_vec4", "vs.varying", "FMA.f32 r6, r6^, r1, 0x3F800000", 1),
    /* `atan2`'s polynomial in `t * t` */
    ("atan2_highp_float", "vs.varying", "FMA.f32 r7, u6.w1, r5, r7^", 1),
    /* the mediump `atan`'s polynomial at 16 bits */
    ("atan_mediump_float", "vs.varying", "FMA.v2f16 r4, u5.w1, r3.h00, r4^", 1),
    /* the invariant highp `refract`'s root, kept exact */
    ("inv_hp_sub_lowp", "vs.position", "FRSQ.f32 r8, r8^", 1),
    /* column 0's term over column 1's product, x and y paired */
    ("mat_dyn_lowp_mat3_vec3", "vs.varying", "FMA.v2f16 r0, r0^, r6.h00, r2^", 1),
    /* the lone `FMA_RSCALE` of `tan`'s range reduction */
    ("random_allfeat51", "vs.varying", "FMA_RSCALE.f32 r7, r0, r0, 0x0.neg, 0xFFFFFFFF", 1),
    /* `I - 2 * dot(N, I) * N` of floats: `-(N + N)` times `I * N`, plus `I` */
    ("reflect_highp_float", "vs.varying", "FMA.f32 r0, r1^.neg, r0^, r4^", 1),
    /* `refract`'s `k = 1.0 - eta * (eta * (1.0 - dot * dot))` */
    ("refract_highp_float_float", "vs.varying", "FMA.f32 r2, r7.neg, r2^, 0x3F800000", 1),
];

/// `acos(in0)` of a highp float
/// (`operator.angle_and_trigonometry.acos.highp_float_vertex`).
#[test]
fn acos_highp_float() {
    mali_ref::assert_matches("deqp_fmavs_acos_highp_float");
}

/// `asin(in0)` of a highp vec4
/// (`operator.angle_and_trigonometry.asin.highp_vec4_vertex`).
#[test]
fn asin_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs_asin_highp_vec4");
}

/// `atan(in0, in1)` of highp floats
/// (`operator.angle_and_trigonometry.atan2.highp_float_vertex`).
#[test]
fn atan2_highp_float() {
    mali_ref::assert_matches("deqp_fmavs_atan2_highp_float");
}

/// `atan(in0)` of a mediump float
/// (`operator.angle_and_trigonometry.atan.mediump_float_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn atan_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs_atan_mediump_float");
}

/// `refract` and `distance` in lowp and highp under `invariant
/// gl_Position` (`invariance.highp.subexpression_precision_lowp`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn inv_hp_sub_lowp() {
    mali_ref::assert_matches("deqp_fmavs_inv_hp_sub_lowp");
}

/// `a_mat3 * a_coords` of lowp attributes
/// (`matrix.mul.dynamic_lowp_mat3_vec3_vertex`).
#[test]
fn mat_dyn_lowp_mat3_vec3() {
    mali_ref::assert_matches("deqp_fmavs_mat_dyn_lowp_mat3_vec3");
}

/// `asin(tan(b * a).rgab)` of a global initialised by constants
/// (`random.all_features.vertex.51`).
#[test]
fn random_allfeat51() {
    mali_ref::assert_matches("deqp_fmavs_random_allfeat51");
}

/// `reflect(in0, in1)` of highp floats
/// (`operator.geometric.reflect.highp_float_vertex`).
#[test]
fn reflect_highp_float() {
    mali_ref::assert_matches("deqp_fmavs_reflect_highp_float");
}

/// `refract(in0, in1, in2)` of highp floats
/// (`operator.geometric.refract.highp_float_float_vertex`).
#[test]
fn refract_highp_float_float() {
    mali_ref::assert_matches("deqp_fmavs_refract_highp_float_float");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fmavs_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// The text of `region` in an expect.json (up to the next region), or None.
fn region(json: &str, region: &str) -> Option<String> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at + 1..];
    let end = rest.find("\n  \"").unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// The number of 64-bit words of a region's `words` list; a word that is
/// not 16 hex digits is an error.
fn region_words(text: &str) -> Result<usize, String> {
    let words = match text.find("\"words\": [") {
        Some(w) => &text[w + "\"words\": [".len()..],
        None => return Err("no words".to_string()),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("{w:?} is not a 64-bit hex word"));
        }
        n += 1;
    }
    Ok(n)
}

/// Every reference on disk parses: both shaders are there and not empty,
/// the trace is the reference's own, `vs.position` and `fs.fragment` have
/// 64-bit hex words, and the line [`MESA_WORDS`] names stands in its region
/// as often as it says.
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = MESA_WORDS.iter().map(|(n, ..)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "MESA_WORDS does not list every deqp_fmavs_* reference");
    let mut bad = Vec::new();
    for (name, reg, line, count) in MESA_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fmavs_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fmavs_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fmavs_{name}.trace"));
        }
        for want in ["vs.position", "fs.fragment"] {
            match region(&r.json, want).map(|t| region_words(&t)) {
                None => bad.push(format!("{name}: no {want}")),
                Some(Err(e)) => bad.push(format!("{name}: {want}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {want} has no words")),
                Some(Ok(_)) => {}
            }
        }
        match region(&r.json, reg) {
            None => bad.push(format!("{name}: no {reg}")),
            Some(t) => {
                let n = t.matches(&format!("\"{line}\"")).count();
                if n != *count {
                    bad.push(format!("{name}: {reg} has {line:?} {n} times, MESA_WORDS says {count}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each refused reference of [`REFUSED`] is refused as a gap or compiles
/// to Mesa's words, each of [`DIFFERS`] compiles or is refused as a gap
/// (`mali_ref::unlowered_change`), each of [`LOWERED`] is
/// byte-equal, and the
/// lists ([`SNIR_LOWERED`] on the shader NIR path) cover every
/// `deqp_fmavs_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> =
        lowered().into_iter().chain(DIFFERS.iter().copied()).chain(refused_here().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fmavs_* reference has no outcome here");
    let mut changed = Vec::new();
    /* a refused reference is a gap's: refused as one, or compiling (printed) */
    for (name, refused) in refused_here() {
        let name = format!("deqp_fmavs_{name}");
        changed.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Equal, refused));
    }
    for name in DIFFERS {
        let name = format!("deqp_fmavs_{name}");
        let got = mali_ref::outcome(&name);
        changed.extend(mali_ref::unlowered_change(&name, &got, mali_ref::Product::Differs, "differs"));
    }
    for name in lowered() {
        let r = mali_ref::Reference::load(&format!("deqp_fmavs_{name}"));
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
