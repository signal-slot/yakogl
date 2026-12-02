// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fcr4_*` (plan #387, item fcr4-refs,
//! `docs/notes/mali-fcr4-lowering.md`): step FC-R4 of
//! `docs/notes/mali-fclres-lowering.md`, the varying layout of the `mat2` /
//! `mat3` columns and of a vertex output written to two lanes (the
//! refusal "a gl_FragColor lane other than the varying's own lane or a
//! constant" at `vectorise`'s two-loads arm, shapes S2, S11b and S14a).
//! `tests/mali_ref` does the compare. Every `deqp_` pair is a dEQP-GLES2
//! `shaders.matrix` case's verbatim (the host `deqp-gles2` .qpa of
//! `tools/mali/deqp-host-measure.sh`), drawn with Mesa 26.2.1's G610
//! drm-shim, `--uniform-values` **and `--mat-columns`** (dEQP enables every
//! column of a matrix attribute; without the option an attribute declared
//! after a matrix takes the location of the matrix's second column and
//! Mesa's vertex program reads that column for it). The three `p_*` pairs
//! are constructed probes, not dEQP shaders: the colour reads each lane as
//! its own, so the pair compiles and measures the layout alone.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`TEXT_LANE`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit, drops its `#[ignore]` and
//! updates the note. `references_parse` checks every file and the fragment
//! word count the note quotes ([`FS_WORDS`]); `vertex_layout_pinned` checks
//! that the vertex shader compiled alone is already byte-equal to Mesa's
//! `vs.position` and `vs.varying` except for the two references of
//! [`VS_VARYING_DIFFERS`] (S14a: Mesa keeps the duplicated lane).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fcr4
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

/// The references a lowering step made byte-equal, without the
/// `deqp_fcr4_` prefix: the probes, which compile today (so the layout of
/// a matrix's columns, as the fragment shader loads them, is Mesa's).
const LOWERED: &[&str] = &["p_mat2_cols_mp", "p_mat3_cols_hp", "p_mat3_float_mp"];

/// The references that compile with other words than Mesa's (hazards).
/// `q_comp_noconst_mp`: the pair compiles (no fragment lane refusal: the four
/// lanes are the varying's own) but the vertex shader merges the equal lanes
/// that Mesa keeps, and its mediump arithmetic is not Mesa's either.
const DIFFERS: &[&str] = &["q_comp_noconst_mp"];

/// Every ignored reference is refused with this whole `MaliError` message.
const TEXT_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The references whose vertex shader, compiled alone, differs from Mesa's
/// `vs.varying`: (name, our words, Mesa's words). The vertex shader of every
/// other reference is byte-equal in both regions (the packing is Mesa's).
const VS_VARYING_DIFFERS: &[(&str, usize, usize)] = &[
    ("q_attr_const_mp", 12, 16),
    ("q_comp_const_mp", 14, 20),
    ("q_comp_noconst_mp", 9, 19),
    ("vdup_vec2_mat2_const_lp", 16, 21),
    ("vdup_vec2_mat2_dyn_mp", 18, 27),
];

/// Every ignored reference.
const REFUSED: &[&str] = &[
    "q_attr_const_mp",
    "q_comp_const_mp",
    "mat2_float_add_mp",
    "mat2_float_mul_lp",
    "mat2_mat2_div_lp",
    "mat2_neg_mp",
    "mat2_postinc_lp",
    "mat3_addassign_hp",
    "mat3_float_div_lp",
    "mat3_float_mul_mp",
    "mat3_mat3_cmult_hp",
    "mat3_mat3_mul_lp",
    "mat3_mat3_mul_mp",
    "mat3_mulassign_mp",
    "mat3_vec3_mul_mp",
    "mat4_mat4_mul_mp",
    "vdup_mat2_vec2_uni_hp",
    "vdup_vec2_mat2_const_lp",
    "vdup_vec2_mat2_dyn_mp",
    "vec2_mat2_mul_lp",
    "vec3_mat3_mul_mp",
    "vec4_mat4_mul_mp",
];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("q_attr_const_mp", 7),
    ("q_comp_const_mp", 7),
    ("q_comp_noconst_mp", 7),
    ("mat2_float_add_mp", 14),
    ("mat2_float_mul_lp", 17),
    ("mat2_mat2_div_lp", 18),
    ("mat2_neg_mp", 14),
    ("mat2_postinc_lp", 18),
    ("mat3_addassign_hp", 27),
    ("mat3_float_div_lp", 21),
    ("mat3_float_mul_mp", 20),
    ("mat3_mat3_cmult_hp", 21),
    ("mat3_mat3_mul_lp", 32),
    ("mat3_mat3_mul_mp", 32),
    ("mat3_mulassign_mp", 32),
    ("mat3_vec3_mul_mp", 21),
    ("mat4_mat4_mul_mp", 56),
    ("p_mat2_cols_mp", 7),
    ("p_mat3_cols_hp", 8),
    ("p_mat3_float_mp", 12),
    ("vdup_mat2_vec2_uni_hp", 7),
    ("vdup_vec2_mat2_const_lp", 7),
    ("vdup_vec2_mat2_dyn_mp", 7),
    ("vec2_mat2_mul_lp", 17),
    ("vec3_mat3_mul_mp", 24),
    ("vec4_mat4_mul_mp", 37),
];

/// `mat2 + float`, mediump: `v_mat2` and `v_coords` (5 lanes) beside each other.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat2_float_add_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_float_add_mp");
}

/// `mat2 * float`, lowp.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat2_float_mul_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_float_mul_lp");
}

/// `v_mat2 / v_mat2b`-shape: `mat2 / mat2` of lowp.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat2_mat2_div_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_mat2_div_lp");
}

/// `-v_mat2` of a mediump `mat2` (the unary shapes: negation, pre/post increment and decrement, unary plus).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat2_neg_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_neg_mp");
}

/// `v_mat2++` of a lowp `mat2`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat2_postinc_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_postinc_lp");
}

/// `mat3 += mat3`, highp.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_addassign_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_addassign_hp");
}

/// `mat3 / float`, lowp.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_float_div_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_float_div_lp");
}

/// `mat3 * float`, mediump (10 lanes).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_float_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_float_mul_mp");
}

/// `matrixCompMult` of highp `mat3`s.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_mat3_cmult_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mat3_cmult_hp");
}

/// `mat3 * mat3`, lowp.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_mat3_mul_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mat3_mul_lp");
}

/// `mat3 * mat3`, mediump.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_mat3_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mat3_mul_mp");
}

/// `mat3 *= mat3`, mediump.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_mulassign_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mulassign_mp");
}

/// `mat3 * vec3`, mediump: `v_mat3` and `v_coords` (12 lanes).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat3_vec3_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_vec3_mul_mp");
}

/// `mat4 * mat4`, mediump (control: four whole `v4` slots, no packing).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat4_mat4_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat4_mat4_mul_mp");
}

/// S14a vertex: `mat2 * vec2` of highp uniforms, `v_color = vec4(res.x, res.y, res.x, 1.0)`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vdup_mat2_vec2_uni_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vdup_mat2_vec2_uni_hp");
}

/// S14a vertex: `vec2 * mat2` with a constant lowp matrix, `vec4(res.x, res.y, res.x, 1.0)`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vdup_vec2_mat2_const_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vdup_vec2_mat2_const_lp");
}

/// S14a vertex: `vec2 * mat2` of mediump attributes, `vec4(res.x, res.y, res.x, 1.0)`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vdup_vec2_mat2_dyn_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vdup_vec2_mat2_dyn_mp");
}

/// `vec2 * mat2` in the fragment shader, lowp.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vec2_mat2_mul_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vec2_mat2_mul_lp");
}

/// `vec3 * mat3`, mediump.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vec3_mat3_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vec3_mat3_mul_mp");
}

/// `vec4 * mat4`, mediump (control).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vec4_mat4_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vec4_mat4_mul_mp");
}

/// constructed probe, not dEQP: `vec4(v_mat2[0], v_mat2[1])`, every lane its own.
#[test]
fn p_mat2_cols_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_p_mat2_cols_mp");
}

/// constructed probe, not dEQP: `vec4(v_mat3[0].x, v_mat3[1].y, v_mat3[2].z, 1.0)` of a highp `mat3`.
#[test]
fn p_mat3_cols_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_p_mat3_cols_hp");
}

/// constructed probe, not dEQP: `vec4(v_mat3[0].x, v_mat3[1].y, v_mat3[2].z, v_coords)`.
#[test]
fn p_mat3_float_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_p_mat3_float_mp");
}

/// Probe: `vec4(a_coords.x, a_coords.y, a_coords.x, 1.0)` of a mediump attribute: Mesa keeps both lanes of the repeated value.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn q_attr_const_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_q_attr_const_mp");
}

/// Probe: `res = a_coords * 2.0; vec4(res.x, res.y, res.x, 1.0)`, mediump: the S14a vertex shape with a computed value.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn q_comp_const_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_q_comp_const_mp");
}

/// Probe: `res = a_coords * 2.0; vec4(res.x, res.y, res.x, res.y)`, mediump: no constant lane, four own lanes; Mesa still keeps all four.
#[test]
#[ignore = "differs; pinned by refusals_pinned"]
fn q_comp_noconst_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_q_comp_noconst_mp");
}

/// The compiler's scratch arena is process-wide and the harness runs tests
/// on threads: `mali_ref::route` takes its own lock, the plain `compile` of
/// [`vs_alone`] has none, so every test here holds this one.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fcr4_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// The words of `region` in an expect.json, or None when the region is
/// absent; a word that is not 16 hex digits is an error.
fn region_words(json: &str, region: &str) -> Option<Result<Vec<u64>, String>> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at..];
    let words = match rest.find("\"words\": [") {
        Some(w) => &rest[w + "\"words\": [".len()..],
        None => return Some(Err(format!("{region}: no words"))),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut v = Vec::new();
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        match u64::from_str_radix(w, 16) {
            Ok(x) if w.len() == 16 => v.push(x),
            _ => return Some(Err(format!("{region}: {w:?} is not a 64-bit hex word"))),
        }
    }
    Some(Ok(v))
}

/// Every reference on disk parses: both shaders are there and not empty,
/// the trace is the reference's own, `vs.position` and `fs.fragment` have
/// 64-bit hex words, and `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = FS_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_fcr4_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fcr4_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fcr4_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fcr4_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None if region == "vs.varying" => {}
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(w)) if w.is_empty() => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(w)) => {
                    if region == "fs.fragment" && w.len() != *fs_words {
                        bad.push(format!("{name}: fs.fragment has {} words, FS_WORDS says {fs_words}", w.len()));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The vertex shader compiled alone: its words, and the offsets of the
/// varying program and of the position program without the point size.
fn vs_alone(src: &str) -> (Vec<u64>, Option<u32>, Option<u32>) {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 4096];
    let z = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size announced.
    let rc = unsafe { f(SHC_STAGE_VERTEX, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the vertex shader is refused");
    let code = out.usc_words().chunks(2).map(|c| c[0] as u64 | (c[1] as u64) << 32).collect();
    let m = MaliShader::of(&out).expect("a Mali record");
    (code, m.secondary.map(|s| s.offset), m.no_psiz_offset)
}

fn trimmed(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// The vertex shader of every reference, compiled alone (the plain
/// `compile`, no fragment shader behind it), against Mesa's `vs.position`
/// and `vs.varying`: byte-equal everywhere but [`VS_VARYING_DIFFERS`], whose
/// words are the ones in the table. The note's claim that the vertex-side
/// packing of a `mat2`/`mat3` varying, with or without a scalar beside it,
/// is already Mesa's (nothing in step FC-R4 changes it) is this test.
#[test]
fn vertex_layout_pinned() {
    let _one = serial();
    let mut bad = Vec::new();
    /* the probes read some columns only: their vertex shader is compacted by
     * the link, so they are compared as pairs (`refusals_pinned`) */
    for name in REFUSED.iter().chain(DIFFERS) {
        let r = mali_ref::Reference::load(&format!("deqp_fcr4_{name}"));
        let (code, secondary, no_psiz) = vs_alone(&r.vs);
        let end = secondary.map_or(code.len(), |o| o as usize / 8);
        let start = no_psiz.map_or(0, |o| o as usize / 8);
        let pos = trimmed(&code[start..end]);
        let var = trimmed(&code[end..]);
        let want_pos = region_words(&r.json, "vs.position").and_then(Result::ok).unwrap_or_default();
        let want_var = region_words(&r.json, "vs.varying").and_then(Result::ok).unwrap_or_default();
        if pos != want_pos {
            bad.push(format!("{name}: vs.position differs"));
        }
        let known = VS_VARYING_DIFFERS.iter().find(|d| d.0 == *name);
        match known {
            Some(&(_, ours, mesa)) => {
                if var == want_var || var.len() != ours || want_var.len() != mesa {
                    bad.push(format!(
                        "{name}: vs.varying is {} words (Mesa {}), the table says {ours} (Mesa {mesa}){}",
                        var.len(),
                        want_var.len(),
                        if var == want_var { ": now byte-equal; drop it from VS_VARYING_DIFFERS" } else { "" }
                    ));
                }
            }
            None if var != want_var => {
                bad.push(format!("{name}: vs.varying differs ({} words, Mesa {})", var.len(), want_var.len()))
            }
            None => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each refused reference is refused with exactly [`TEXT_LANE`] (the whole
/// `MaliError` message, not a substring), each of [`DIFFERS`] compiles and
/// differs, each of [`LOWERED`] is byte-equal, and the three lists cover
/// every `deqp_fcr4_*` reference on disk.
#[test]
fn refusals_pinned() {
    let _one = serial();
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).chain(REFUSED).copied().collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fcr4_* reference has no outcome here");
    let mut changed = Vec::new();
    for name in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fcr4_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != TEXT_LANE {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_fcr4_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fcr4_{name}"));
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
