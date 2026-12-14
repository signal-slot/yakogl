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
//! and `reflect` of floats (`is_reflect1`). The fp32 trigonometric forms
//! (`acos`, `asin`, highp `atan`, `atan2`) and highp `refract` are lowered
//! by fmavs-lower-trig (`tests/mali_deqp_fmavs_trig.rs`); the mediump `atan`
//! (fp16 in Mesa) and the invariant highp `refract` stay refused.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file and one line of Mesa's disassembly
//! for each form ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fmavs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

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
    /* the vertex trig built-ins at fp32 (plan #435 fmavs-lower-trig, nir.rs
     * `is_asin_term`, `is_atan_term`, `is_refract`, `vs_builtin_tail`) */
    "acos_highp_float",
    "asin_highp_vec4",
    "random_allfeat51",
    "refract_highp_float_float",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[
    /* scalar `atan(y, x)`: every word Mesa's but where the `a_in0` load
     * stands (Mesa puts it after the `x <= 0.0` compare; T2b of the trig
     * design) */
    "atan2_highp_float",
];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[("atan_mediump_float", TEXT_FMA), ("inv_hp_sub_lowp", TEXT_FMA)];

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
#[ignore = "differs: the a_in0 load stands before the flip compare (T2b); pinned by refusals_pinned"]
fn atan2_highp_float() {
    mali_ref::assert_matches("deqp_fmavs_atan2_highp_float");
}

/// `atan(in0)` of a mediump float
/// (`operator.angle_and_trigonometry.atan.mediump_float_vertex`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn atan_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs_atan_mediump_float");
}

/// `refract` and `distance` in lowp and highp under `invariant
/// gl_Position` (`invariance.highp.subexpression_precision_lowp`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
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

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_fmavs_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fmavs_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fmavs_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fmavs_{name}"));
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
