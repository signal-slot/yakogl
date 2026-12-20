// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsarr_*` (plan #435, item
//! fsarr-refs): the `_both` and `initial.get_uniform` pairs of the
//! dEQP-GLES2 `uniform_api` cases whose struct holds arrays of `sampler2D`
//! and `samplerCube`, refused as `TexArrayElement` at
//! `nir_fs/instr_tex.rs` (`textureCube(u_var.m3[k])`, k != 0): Mesa numbers
//! the elements of an array together, `nir_fs/layout.rs` ranks only the
//! samplers that are read. The pairs are verbatim from the program set of
//! `tools/cts/deqp-es2-programs.sh` (`tools/mali/testdata/deqp_shapes/fsarr_*`);
//! Since the element numbering (plan #494 fix-tex-arrayelem, carried by
//! plan #435 item fsarr-lower: `nir_fs/instr_tex.rs` `sampler_desc_index`)
//! the four pass the look-up and are refused at the compare harness's
//! `gl_FragColor` lane (`ColourForm`, cause CF1), pinned as [`COLOUR_LANE`].
//! every reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, each struct-member sampler its own unit).
//! `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d and listed in
//! [`REFUSED`]; `refusals_pinned` holds it to a gap's refusal or a compile.
//! The lowering step that lifts one moves it to [`LOWERED`] (byte-equal) or
//! [`DIFFERS`] in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file and the line of Mesa's disassembly
//! that decides each form ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsarr
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fsarr_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("arrstruct_both", COLOUR_LANE),
    ("init_arrstruct_both", COLOUR_LANE),
    ("init_arrstruct_frag", COLOUR_LANE),
    ("unused_both", COLOUR_LANE),
];

const COLOUR_LANE: &str =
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
#[ignore = "refused; pinned by refusals_pinned"]
fn arrstruct_both() {
    mali_ref::assert_matches("deqp_fsarr_arrstruct_both");
}

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.value.initial.get_uniform.array_in_struct.sampler2D_samplerCube_both`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn init_arrstruct_both() {
    mali_ref::assert_matches("deqp_fsarr_init_arrstruct_both");
}

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.value.initial.get_uniform.array_in_struct.sampler2D_samplerCube_fragment`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn init_arrstruct_frag() {
    mali_ref::assert_matches("deqp_fsarr_init_arrstruct_frag");
}

/// `textureCube(u_var.m3[k])` of an array of samplerCube
/// (`uniform_api.info_query.unused_uniforms.sampler2D_samplerCube_both`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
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

/// Each refused reference of [`REFUSED`] is refused as a gap or compiles
/// (`mali_ref::refusal_change`: a refusal that moves, or a compile, is
/// printed), each of [`DIFFERS`] compiles, each of [`LOWERED`] is
/// byte-equal, and the three
/// lists cover every `deqp_fsarr_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fsarr_* reference has no outcome here");
    let mut changed = Vec::new();
    /* a refused reference is a gap's: refused as one, or compiling (printed) */
    for (name, refused) in REFUSED {
        changed.extend(mali_ref::refusal_change(&format!("deqp_fsarr_{name}"), refused));
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_fsarr_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    println!("{name}: now byte-equal; move it to LOWERED");
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_fsarr_{name}"));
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
