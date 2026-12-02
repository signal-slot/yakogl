// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vrinflow_*` (plan #387, item
//! vrinflow-refs, `docs/notes/mali-vrinflow-lowering.md`): the dEQP-GLES2
//! cases of schedule 5.6b's "VR1 inflow" (11 cases, 10 distinct programs:
//! `random.comparison_ops.fragment.0` and `random.scalar_conversion.fragment.0`
//! are one program). `tests/mali_ref` does the compare. Every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`) from the verbatim shaders of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh --cases` run at `758a4bb0a`; each
//! `.license` names its case, and `tools/mali/nir_refs.sh` wrote the `.nir.sha`.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit, drops its `#[ignore]` and updates the
//! note. `references_parse` checks every file and the fragment word count the
//! note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vrinflow
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const LOWERED: &[&str] = &["basic18", "sconv0", "step_vec3"];
const DIFFERS: &[&str] = &["basic30", "cmp0", "cond75", "swz27"];
const REFUSED: &[(&str, &str)] = &[("refract_vec2", TEXT_LOAD), ("refract_vec3", TEXT_LOAD), ("step_vec2", TEXT_LANE)];

const TEXT_LOAD: &str = "Valhall: a fragment varying load or conversion of a form no reference draws (a colour lane of unmeasured precision beside a mediump varying, an aligned pair converted apart, lanes converted out of Mesa's order) is not lowered yet";
const TEXT_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The words of each reference's `fs.fragment` region.
const FS_WORDS: &[(&str, usize)] = &[
    ("basic18", 10),
    ("basic30", 15),
    ("cmp0", 17),
    ("cond75", 9),
    ("refract_vec2", 31),
    ("refract_vec3", 36),
    ("sconv0", 7),
    ("step_vec2", 16),
    ("step_vec3", 18),
    ("swz27", 8),
];

/// `shaders.random.basic_expression.vertex.18`.
#[test]
fn basic18() {
    mali_ref::assert_matches("deqp_vrinflow_basic18");
}

/// `shaders.random.basic_expression.combined.30`.
#[test]
#[ignore = "compiles, differs; pinned by refusals_pinned"]
fn basic30() {
    mali_ref::assert_matches("deqp_vrinflow_basic30");
}

/// `shaders.random.comparison_ops.fragment.0 and random.scalar_conversion.fragment.0 (one program)`.
#[test]
#[ignore = "compiles, differs; pinned by refusals_pinned"]
fn cmp0() {
    mali_ref::assert_matches("deqp_vrinflow_cmp0");
}

/// `shaders.random.conditionals.combined.75`.
#[test]
#[ignore = "compiles, differs; pinned by refusals_pinned"]
fn cond75() {
    mali_ref::assert_matches("deqp_vrinflow_cond75");
}

/// `shaders.operator.geometric.refract.highp_vec2_float_fragment`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refract_vec2() {
    mali_ref::assert_matches("deqp_vrinflow_refract_vec2");
}

/// `shaders.operator.geometric.refract.highp_vec3_float_fragment`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refract_vec3() {
    mali_ref::assert_matches("deqp_vrinflow_refract_vec3");
}

/// `shaders.random.scalar_conversion.combined.0`.
#[test]
fn sconv0() {
    mali_ref::assert_matches("deqp_vrinflow_sconv0");
}

/// `shaders.operator.common_functions.step.highp_float_vec2_fragment`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn step_vec2() {
    mali_ref::assert_matches("deqp_vrinflow_step_vec2");
}

/// `shaders.operator.common_functions.step.highp_float_vec3_fragment`.
#[test]
fn step_vec3() {
    mali_ref::assert_matches("deqp_vrinflow_step_vec3");
}

/// `shaders.random.swizzle.vertex.27`.
#[test]
#[ignore = "compiles, differs; pinned by refusals_pinned"]
fn swz27() {
    mali_ref::assert_matches("deqp_vrinflow_swz27");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_vrinflow_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_vrinflow_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_vrinflow_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_vrinflow_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_vrinflow_{name}.trace"));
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
/// lists cover every `deqp_vrinflow_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_vrinflow_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_vrinflow_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_vrinflow_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_vrinflow_{name}"));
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
