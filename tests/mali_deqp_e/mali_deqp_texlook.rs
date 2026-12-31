// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_texlook_*` (plan #435, items
//! texlook-refs and texlook-lower): the fragment shaders of the host
//! refusals "a texture look-up other than texture2D(sampler2D, coordinate)"
//! (`MaliError::TexKind`) and "a texture coordinate other than a vec2
//! varying read whole or two constants" (`MaliError::TexCoord`), ten
//! dEQP-GLES2 cases (`texture_functions.fragment.*`, `texture.mipmap.2d
//! .bias.linear_linear`, `shaders.random.texture.fragment.*`). The pairs are
//! verbatim from the `.qpa` of `tools/mali/deqp-host-measure.sh`
//! (`tools/mali/testdata/deqp_shapes/texlook_*`); every reference was drawn
//! with `tools/mali/deqp_ref.sh` (Mesa 26.2.1's G610 drm-shim). `tests/mali_ref`
//! does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d and listed in
//! [`REFUSED`] with the gap that refused it when written (printed only);
//! `refusals_pinned` holds it to a gap's refusal or Mesa's words. The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file and the line of Mesa's disassembly
//! that decides each form ([`MESA_WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_texlook::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_texlook_` prefix.
const LOWERED: &[&str] = &[
    /* `texture2D(s, uv, bias)` at `COMPUTED_BIAS`, the bias's 8.8 word
     * third: a mediump uniform's half widened, the coordinate's load sunk
     * after its chain (mip_bias_ll), or a varying's fp32 word packed in the
     * coordinate's load (tf_2d_bias); nir_fs.rs `bias_src`, `bias_word` */
    "mip_bias_ll",
    "tf_2d_bias",
    /* `textureCube(s, dir, bias)` of raw lanes, the bias a varying's fp32
     * word (nir_fs.rs `bias_lane`) */
    "tf_cube_bias",
    /* `texture2DProj` of a varying's raw lanes: `FRCP.f32` of the divisor,
     * s and t by it at fp32 (`TexLookup::proj`); with a bias, the front
     * end's divide recognised (nir_fs.rs `proj_divide`) */
    "tf_proj_vec3",
    "tf_proj_vec4_bias",
    /* `textureCube(a, vec3(e, d, c))` of a constant, an int uniform and a
     * float uniform: `S32_TO_F32`, `F16_TO_F32` (plan #494
     * fix-tex-cube-lanes; lanes.rs `cube_scalar_lane`) */
    "rnd_cube0",
    /* a cube direction of fp16 vector arithmetic: x and y one fp16 pair,
     * z an fp32 operation of the loads' words (`d + c`, `d.z * b`), each
     * widened; `b - b` is no bias (plan #494 fix-tex-cube-arith;
     * selection.rs `CubeDir::PairWide`, instr_tex.rs `bias_taken`) */
    "rnd_cube117",
    "rnd_cube92",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every reference the old walks refuse (its test ignored there) with the
/// `MaliError` message that refused it when written (printed only).
#[cfg(not(mali_snir))]
const REFUSED: &[(&str, &str)] = &[("rnd_cube10", TEXT_COORD), ("rnd_proj98", TEXT_COORD)];

#[cfg(mali_snir)]
const REFUSED: &[(&str, &str)] = &[];

#[cfg(not(mali_snir))]
const TEXT_COORD: &str =
    "Valhall: a texture coordinate other than a vec2 varying read whole or two constants is not lowered yet";

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["rnd_cube10", "rnd_proj98"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// Per reference: the region, one line of Mesa's disassembly that decides
/// the form and how often it stands there.
const MESA_WORDS: &[(&str, &str, &str, usize)] = &[
    /* the uniform bias's chain before the coordinate's load */
    (
        "mip_bias_ll",
        "fs.fragment",
        "TEX_SINGLE.slot1.skip.reserved.16.2d.computed_bias.wait1 @r0:r1, @r2:r3:r4, [r0^:r1^]",
        1,
    ),
    /* `vec3(e, d, c)` of constant, int-uniform and uniform lanes as cube
     * operands; the bias `b + b` an fp16 sum widened */
    ("rnd_cube0", "fs.fragment", "FADD.v2f16 r2, r2^.h00, r2^.h00", 1),
    /* the computed `c - b`: x and y one fp16 pair, z alone */
    ("rnd_cube10", "fs.fragment", "FADD.v2f16 r0, r0^, r1^.neg", 1),
    /* `d + c`: x and y an fp16 pair, z an fp32 sum of the raw words; the
     * constant bias 0 dropped (`.computed`) */
    ("rnd_cube117", "fs.fragment", "FADD.f32 r1, r5^, r2^", 1),
    /* `d * vec3(1, c, b)`: y and z an fp16 pair, x by b at fp32; `b - b`
     * folded to no bias (`.computed`) */
    ("rnd_cube92", "fs.fragment", "FMA.f32 r0, r3^, r0^, 0x0.neg", 1),
    /* `vec3(false, int(c), -3)`: the divide folded to t's product by -1/3 */
    ("rnd_proj98", "fs.fragment", "FROUND.f32.rtz r0, r0^", 1),
    /* the bias's fp32 word the load's third */
    (
        "tf_2d_bias",
        "fs.fragment",
        "TEX_SINGLE.slot1.skip.reserved.16.2d.computed_bias.wait0126 @r0:r1, @r0:r1:r2, [r4^:r5^]",
        1,
    ),
    (
        "tf_cube_bias",
        "fs.fragment",
        "TEX_SINGLE.slot1.skip.reserved.16.cube.computed_bias.wait0126 @r0:r1, @r4:r5:r6, [r0^:r1^]",
        1,
    ),
    ("tf_proj_vec3", "fs.fragment", "FRCP.f32 r2, r2^", 1),
    ("tf_proj_vec4_bias", "fs.fragment", "FRCP.f32 r2, r2^", 1),
];

/// `texture2D(u_sampler, v_texCoord, u_bias) * u_colorScale + u_colorBias`
/// (`texture.mipmap.2d.bias.linear_linear`).
#[test]
fn mip_bias_ll() {
    mali_ref::assert_matches("deqp_texlook_mip_bias_ll");
}

/// `textureCube(a, vec3(e, d, c), b + b)` (`shaders.random.texture.fragment.0`).
#[test]
fn rnd_cube0() {
    mali_ref::assert_matches("deqp_texlook_rnd_cube0");
}

/// `textureCube(a, c - b)` of a computed `c` (`shaders.random.texture.fragment.10`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn rnd_cube10() {
    mali_ref::assert_matches("deqp_texlook_rnd_cube10");
}

/// `textureCube(a, d + c, float(b))` (`shaders.random.texture.fragment.117`).
#[test]
fn rnd_cube117() {
    mali_ref::assert_matches("deqp_texlook_rnd_cube117");
}

/// `textureCube(a, d * vec3(1, c, b), b - b)` (`shaders.random.texture.fragment.92`).
#[test]
fn rnd_cube92() {
    mali_ref::assert_matches("deqp_texlook_rnd_cube92");
}

/// `texture2DProj(a, vec3(false, int(c), b))` (`shaders.random.texture.fragment.98`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn rnd_proj98() {
    mali_ref::assert_matches("deqp_texlook_rnd_proj98");
}

/// `texture2D(u_sampler, v_texCoord, v_lodBias)`
/// (`texture_functions.fragment.texture2d_bias`).
#[test]
fn tf_2d_bias() {
    mali_ref::assert_matches("deqp_texlook_tf_2d_bias");
}

/// `textureCube(u_sampler, v_texCoord, v_lodBias)`
/// (`texture_functions.fragment.texturecube_bias`).
#[test]
fn tf_cube_bias() {
    mali_ref::assert_matches("deqp_texlook_tf_cube_bias");
}

/// `texture2DProj(u_sampler, v_texCoord)` of a vec3
/// (`texture_functions.fragment.texture2dproj_vec3`).
#[test]
fn tf_proj_vec3() {
    mali_ref::assert_matches("deqp_texlook_tf_proj_vec3");
}

/// `texture2DProj(u_sampler, v_texCoord, v_lodBias)` of a vec4
/// (`texture_functions.fragment.texture2dproj_vec4_bias`).
#[test]
fn tf_proj_vec4_bias() {
    mali_ref::assert_matches("deqp_texlook_tf_proj_vec4_bias");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_texlook_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "MESA_WORDS does not list every deqp_texlook_* reference");
    let mut bad = Vec::new();
    for (name, reg, line, count) in MESA_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_texlook_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_texlook_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_texlook_{name}.trace"));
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

/// Each reference of [`REFUSED`] is refused as a gap or compiles to Mesa's
/// words, each of [`DIFFERS`] may compile to other words too
/// (`mali_ref::unlowered_change`, the text printed), each of [`LOWERED`] is
/// byte-equal, as is each of [`SNIR_LOWERED`], and the four lists cover every
/// `deqp_texlook_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> =
        LOWERED.iter().chain(SNIR_LOWERED).chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_texlook_* reference has no outcome here");
    let mut changed = Vec::new();
    /* a refused reference is a gap's: refused as one, or compiling (printed) */
    for (name, refused) in REFUSED {
        let name = format!("deqp_texlook_{name}");
        changed.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Equal, refused));
    }
    for name in DIFFERS {
        let name = format!("deqp_texlook_{name}");
        changed.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Differs, ""));
    }
    for name in LOWERED.iter().chain(SNIR_LOWERED) {
        let r = mali_ref::Reference::load(&format!("deqp_texlook_{name}"));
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
