// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsarr_*` (plan #435, item
//! fsarr-refs): the `_both` and `initial.get_uniform` pairs of the
//! dEQP-GLES2 `uniform_api` cases whose struct holds arrays of `sampler2D`
//! and `samplerCube`. They were refused as `TexArrayElement`
//! (`textureCube(u_var.m3[k])`, k != 0); since plan #494 item
//! fix-tex-arrayelem the look-up reads Mesa's descriptor index, the
//! elements of an array numbered together (`nir_fs/instr_tex.rs`
//! `sampler_desc_index`), and on the old walks the pairs meet the
//! compare harness's `gl_FragColor` lane refusal. The pairs are verbatim
//! from the program set of
//! `tools/cts/deqp-es2-programs.sh` (`tools/mali/testdata/deqp_shapes/fsarr_*`);
//! every reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, each struct-member sampler its own unit).
//! `tests/mali_ref` does the compare.
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] are byte-equal and their tests run. A
//! reference the compiler refuses is `#[ignore]`d and listed in
//! [`REFUSED`]; `refusals_pinned` holds it to a gap's refusal or Mesa's words.
//! The lowering step that lifts one moves it to [`LOWERED`] (byte-equal) or
//! [`DIFFERS`] in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file and the line of Mesa's disassembly
//! that decides each form ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fsarr::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fsarr_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every reference the old walks refuse (their tests are ignored there) with
/// the `MaliError` message that refused it when written (printed only).
const REFUSED: &[(&str, &str)] = &[
    ("arrstruct_both", FRAG_LANE),
    ("init_arrstruct_both", FRAG_LANE),
    ("init_arrstruct_frag", FRAG_LANE),
    ("unused_both", FRAG_LANE),
];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] = &["arrstruct_both", "init_arrstruct_both", "init_arrstruct_frag", "unused_both"];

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

const FRAG_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// Per reference: the region, one line of Mesa's disassembly that decides
/// the form and how often it stands there.
const MESA_WORDS: &[(&str, &str, &str, usize)] = &[
    (
        "arrstruct_both",
        "fs.fragment",
        "TEX_SINGLE.slot2.skip.reserved.16.cube.computed.wait2 @r4:r5, @r4:r5, [r6^:r7^]",
        1,
    ),
    (
        "init_arrstruct_both",
        "fs.fragment",
        "TEX_SINGLE.slot2.skip.reserved.16.cube.computed.wait2 @r4:r5, @r4:r5, [r6^:r7^]",
        1,
    ),
    (
        "init_arrstruct_frag",
        "fs.fragment",
        "TEX_SINGLE.slot1.skip.reserved.16.cube.computed.wait1 @r4:r5, @r2:r3, [r4^:r5^]",
        1,
    ),
    (
        "unused_both",
        "fs.fragment",
        "TEX_SINGLE.slot1.skip.reserved.16.cube.computed.wait1 @r0:r1, @r4:r5, [r0^:r1^]",
        1,
    ),
];

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.info_query.array_in_struct.sampler2D_samplerCube_both`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
#[cfg_attr(
    all(mali_snir, feature = "report-es2"),
    ignore = "ES 2.0 reads the vertex cube look-ups as array layers; refusals_pinned compares the fragment stage"
)]
fn arrstruct_both() {
    mali_ref::assert_matches("deqp_fsarr_arrstruct_both");
}

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.value.initial.get_uniform.array_in_struct.sampler2D_samplerCube_both`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
#[cfg_attr(
    all(mali_snir, feature = "report-es2"),
    ignore = "ES 2.0 reads the vertex cube look-ups as array layers; refusals_pinned compares the fragment stage"
)]
fn init_arrstruct_both() {
    mali_ref::assert_matches("deqp_fsarr_init_arrstruct_both");
}

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.value.initial.get_uniform.array_in_struct.sampler2D_samplerCube_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn init_arrstruct_frag() {
    mali_ref::assert_matches("deqp_fsarr_init_arrstruct_frag");
}

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.info_query.unused_uniforms.sampler2D_samplerCube_both`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
#[cfg_attr(
    all(mali_snir, feature = "report-es2"),
    ignore = "ES 2.0 reads the vertex cube look-ups as array layers; refusals_pinned compares the fragment stage"
)]
fn unused_both() {
    mali_ref::assert_matches("deqp_fsarr_unused_both");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fsarr_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "MESA_WORDS does not list every deqp_fsarr_* reference");
    let mut bad = Vec::new();
    for (name, reg, line, count) in MESA_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fsarr_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fsarr_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fsarr_{name}.trace"));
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

/// The differences `d` of `name` that this build compares. A build that
/// reports ES 2.0 reads the cube look-ups of a vertex shader (the `_both`
/// programs') as six array layers (docs/notes/mali-cube-noseam.md): other
/// vertex words than Mesa's, so the fragment stage alone is compared there.
fn stages_compared(name: &str, d: Vec<String>) -> Vec<String> {
    let layered = cfg!(feature = "report-es2") && mali_ref::Reference::load(name).vs.contains("textureCube");
    d.into_iter().filter(|d| !layered || d.starts_with("fs")).collect()
}

/// Each reference of [`REFUSED`] is refused as a gap or compiles to Mesa's
/// words (`mali_ref::unlowered_change`: printed), each of [`DIFFERS`]
/// compiles or is a gap, each of [`LOWERED`] is
/// byte-equal, and the lists ([`SNIR_LOWERED`] on the shader NIR path)
/// cover every `deqp_fsarr_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> =
        lowered().into_iter().chain(DIFFERS.iter().copied()).chain(refused_here().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fsarr_* reference has no outcome here");
    let mut changed = Vec::new();
    /* a refused reference is Mesa's words or a gap (printed) */
    for (name, refused) in refused_here() {
        let name = format!("deqp_fsarr_{name}");
        let got = mali_ref::outcome(&name).map(|d| stages_compared(&name, d));
        changed.extend(mali_ref::unlowered_change(&name, &got, mali_ref::Product::Equal, refused));
    }
    for name in DIFFERS {
        let name = format!("deqp_fsarr_{name}");
        changed.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Differs, ""));
    }
    for name in lowered() {
        let r = mali_ref::Reference::load(&format!("deqp_fsarr_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = stages_compared(&format!("deqp_fsarr_{name}"), mali_ref::differences(&r, &pair));
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
