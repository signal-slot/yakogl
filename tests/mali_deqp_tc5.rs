// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_tc5_*` (plan #387, item tc5-refs,
//! `docs/notes/mali-tc5-lowering.md`): the `shaders.random.texture.fragment`
//! shapes of step TC5 of `mali-texcoord-lowering.md`, a `textureCube` with a
//! computed bias, that the three `deqp_texcoord_rnd_bias_*` references do not
//! cover. Every pair is verbatim from the .qpa of
//! `tools/mali/deqp-host-measure.sh` (HOST-ONLY run at 758a4bb0a, VK-GL-CTS
//! 93bca01) and was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`). `tests/mali_ref` does
//! the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit, drops its `#[ignore]` and updates
//! the note. `references_parse` checks every file and the fragment word count
//! the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_tc5
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_tc5_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("rnd_3", TEXT_TC),
    ("rnd_20", TEXT_TC),
    ("rnd_39", TEXT_TC),
    ("rnd_58", TEXT_TC),
    ("rnd_74", TEXT_TC),
    ("rnd_117", TEXT_TC),
    ("rnd_126", TEXT_TC),
    ("rnd_135", TEXT_TC),
    ("rnd_148", TEXT_TC),
    ("rnd_149", TEXT_TC),
];

const TEXT_TC: &str =
    "Valhall: a texture coordinate other than a vec2 varying read whole or two constants is not lowered yet";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("rnd_3", 24),
    ("rnd_20", 22),
    ("rnd_39", 26),
    ("rnd_58", 28),
    ("rnd_74", 27),
    ("rnd_117", 26),
    ("rnd_126", 31),
    ("rnd_135", 21),
    ("rnd_148", 16),
    ("rnd_149", 28),
];

/// `textureCube(a, vec3(c, d, float(c)), b.g)` beside a dead `texture2D`: a lane tuple, bias a varying component (`shaders.random.texture.fragment.3`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_3() {
    mali_ref::assert_matches("deqp_tc5_rnd_3");
}

/// `textureCube(a, c, float(b))`: direction a vec3 varying read whole, bias float(int) (`shaders.random.texture.fragment.20`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_20() {
    mali_ref::assert_matches("deqp_tc5_rnd_20");
}

/// `textureCube(d, vec3(f, float(false), int(e)), e)`: lanes from a bool constant and int(float), the bias a varying (`shaders.random.texture.fragment.39`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_39() {
    mali_ref::assert_matches("deqp_tc5_rnd_39");
}

/// `textureCube(q, vec3(-1, 0, 6) + vec3(-3, false, l), c - l)`: a constant vector plus a vector with one varying lane, bias a difference (`shaders.random.texture.fragment.58`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_58() {
    mali_ref::assert_matches("deqp_tc5_rnd_58");
}

/// `textureCube(a, vec3(b, float(e), -4), vec4(d, 9, c, b).p)`: lanes from varyings and a constant, bias a swizzled component (`shaders.random.texture.fragment.74`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_74() {
    mali_ref::assert_matches("deqp_tc5_rnd_74");
}

/// `textureCube(a, d + c, float(b))`: a varying sum as the direction, a bias float(int) (`shaders.random.texture.fragment.117`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_117() {
    mali_ref::assert_matches("deqp_tc5_rnd_117");
}

/// `textureCube(b, vec3(-3, h, j) + i, vec4(h, g, f, true).s)` and a second `textureCube(b, vec3(e, c, d), float(c)).yxwz`: two bias look-ups (`shaders.random.texture.fragment.126`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_126() {
    mali_ref::assert_matches("deqp_tc5_rnd_126");
}

/// `textureCube(k, vec3(-2, -5.25, m) - l, float(b))`: constants and a scalar minus a vec3 varying, bias float(int) (`shaders.random.texture.fragment.135`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_135() {
    mali_ref::assert_matches("deqp_tc5_rnd_135");
}

/// `textureCube(e, g, float(f) - float(c))`: direction a varying read whole, bias the difference of two converted ints (`shaders.random.texture.fragment.148`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_148() {
    mali_ref::assert_matches("deqp_tc5_rnd_148");
}

/// `textureCube(c, vec3(g, int(f), e), float(d) * float(-10))`: mixed lanes with int(float), bias a product with a constant (`shaders.random.texture.fragment.149`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd_149() {
    mali_ref::assert_matches("deqp_tc5_rnd_149");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_tc5_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_tc5_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_tc5_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_tc5_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_tc5_{name}.trace"));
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
/// lists cover every `deqp_tc5_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_tc5_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_tc5_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_tc5_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_tc5_{name}"));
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
