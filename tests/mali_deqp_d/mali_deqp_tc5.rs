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
//! A reference the old walks alone refuse is `#[ignore]`d on them and listed in
//! [`SNIR_LOWERED`]. `contract` checks every
//! `deqp_tc5_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering step that lifts one moves it to [`LOWERED`] or
//! [`DIFFERS`], drops its `#[ignore]` and updates the note. `references_parse`
//! checks every file and the fragment word count the note quotes
//! ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_tc5::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_tc5_` prefix.
const LOWERED: &[&str] = &[
    /* fix-tex-2d-computed (plan #494): the live look-up is the 2D one at
     * `vec2(d, c) * b`, a lane-and-zero word times a varying's pair
     * (lanes.rs `varying_coord_rnd`); Mesa drops the cube look-up as dead */
    "rnd_148",
    /* fix-tex-cube-lanes (plan #494): cube directions of scalar lanes, a
     * uniform's `F16_TO_F32`, `float(int(v))`'s `FROUND.f32.rtz`, raw
     * varying lanes and constants (lanes.rs `cube_scalar_lane`) */
    "rnd_3", "rnd_39", "rnd_149",
    /* fix-tex-cube-arith (plan #494): three constant lanes beside a varying
     * bias, its load sunk after the cube rows (rnd_20); the fp16 lane's
     * `f2f32` before the bias's tree (rnd_58); x and y one fp16 pair, z an
     * fp32 sum of the loads' words (rnd_117, rnd_126) */
    "rnd_20", "rnd_58", "rnd_117", "rnd_126",
    /* row6-cubecoord (plan #336): `vec3(-2, -5.25, m) - l` of an int local
     * `m`, which keeps Mesa's whole sum fp32: the integer's highp tree
     * (int_high.rs `to_cube`) subtracts the load's words at fp32 */
    "rnd_135",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Byte-equal on the shader NIR path only; the old walks refuse it.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["rnd_74"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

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
fn rnd_3() {
    mali_ref::assert_matches("deqp_tc5_rnd_3");
}

/// `textureCube(a, c, float(b))`: direction a vec3 varying read whole, bias float(int) (`shaders.random.texture.fragment.20`).
#[test]
fn rnd_20() {
    mali_ref::assert_matches("deqp_tc5_rnd_20");
}

/// `textureCube(d, vec3(f, float(false), int(e)), e)`: lanes from a bool constant and int(float), the bias a varying (`shaders.random.texture.fragment.39`).
#[test]
fn rnd_39() {
    mali_ref::assert_matches("deqp_tc5_rnd_39");
}

/// `textureCube(q, vec3(-1, 0, 6) + vec3(-3, false, l), c - l)`: a constant vector plus a vector with one varying lane, bias a difference (`shaders.random.texture.fragment.58`).
#[test]
fn rnd_58() {
    mali_ref::assert_matches("deqp_tc5_rnd_58");
}

/// `textureCube(a, vec3(b, float(e), -4), vec4(d, 9, c, b).p)`: lanes from varyings and a constant, bias a swizzled component (`shaders.random.texture.fragment.74`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_74() {
    mali_ref::assert_matches("deqp_tc5_rnd_74");
}

/// `textureCube(a, d + c, float(b))`: a varying sum as the direction, a bias float(int) (`shaders.random.texture.fragment.117`).
#[test]
fn rnd_117() {
    mali_ref::assert_matches("deqp_tc5_rnd_117");
}

/// `textureCube(b, vec3(-3, h, j) + i, vec4(h, g, f, true).s)` and a second `textureCube(b, vec3(e, c, d), float(c)).yxwz`: two bias look-ups (`shaders.random.texture.fragment.126`).
#[test]
fn rnd_126() {
    mali_ref::assert_matches("deqp_tc5_rnd_126");
}

/// `textureCube(k, vec3(-2, -5.25, m) - l, float(b))`: constants and a scalar minus a vec3 varying, bias float(int) (`shaders.random.texture.fragment.135`).
#[test]
fn rnd_135() {
    mali_ref::assert_matches("deqp_tc5_rnd_135");
}

/// `textureCube(e, g, float(f) - float(c))`: direction a varying read whole, bias the difference of two converted ints (`shaders.random.texture.fragment.148`).
/// That look-up is dead: a later `texture2D(a, vec2(d, c) * b)` replaces
/// it, byte-equal since fix-tex-2d-computed.
#[test]
fn rnd_148() {
    mali_ref::assert_matches("deqp_tc5_rnd_148");
}

/// `textureCube(c, vec3(g, int(f), e), float(d) * float(-10))`: mixed lanes with int(float), bias a product with a constant (`shaders.random.texture.fragment.149`).
#[test]
fn rnd_149() {
    mali_ref::assert_matches("deqp_tc5_rnd_149");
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

/// The contract of every `deqp_tc5_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_tc5_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
