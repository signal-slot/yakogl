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
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

/// The references a lowering step made byte-equal, without the
/// `deqp_fcr4_` prefix: the probes, which compile today (so the layout of
/// a matrix's columns, as the fragment shader loads them, is Mesa's).
const LOWERED: &[&str] = &[
    "p_mat2_cols_mp",
    "p_mat3_cols_hp",
    "p_mat3_float_mp",
    /* Plan #387 mali-train-5d, step FC-R4d, landed with fclres step FC-R6
     * (one mechanism): the colour's second word a lane of the first word's
     * pair again and the constant alpha is the pair conversion's half and
     * the constant's (nir_fs.rs `vectorise`: `MKVEC.v2i16 r1, r0.h0,
     * u2.w0.h0`). */
    "vdup_mat2_vec2_uni_hp",
    /* Plan #387 mali-train-5d, step FC-R4a: the colour's first word a lane
     * of each of a mediump `mat2`'s two columns is the `vec2` of the
     * halves of each column's own operation (nir_fs.rs `column_lanes`), a
     * dot product's two chains each one lane (`scalar_pair`), the lanes of
     * a matrix varying mated only in one aligned pair (`mates`), and the
     * matrix's load first (`select`). `mat3_float_mul_mp`, a step FC-R4b
     * reference, is byte-equal with the same `mates` rule. */
    "mat2_float_add_mp",
    "mat2_float_mul_lp",
    "mat2_mat2_div_lp",
    "mat2_neg_mp",
    "vec2_mat2_mul_lp",
    "mat3_float_mul_mp",
    /* Plan #387 mali-train-5d, step FC-R4b: a mediump `mat3` varying
     * beside a `float` or a `vec3`. A `vec3` operation on a column has no
     * fourth lane and stands instruction by instruction (nir_fs.rs
     * `Fs::pair_lane`, `column_origin`); a dot product's chain of three
     * lanes is one lane (`dot_chain`); a slot with matrix lanes is
     * converted at its load (`conversion_order`); the factored sum of the
     * columns over a float is one product by the reciprocal
     * (`divided_pair`). */
    "mat3_float_div_lp",
    "mat3_vec3_mul_mp",
    "vec3_mat3_mul_mp",
];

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
    /* `a_coords * 2.0` of two lanes is fp16 since CONST_FOLD G3 (plan #435
     * cfold3-lower, nir.rs `vs_fmul16_input_ok`): Mesa's `V2F32_TO_V2F16`,
     * `FADD.v2f16`, `F16_TO_F32` per lane; the merged equal lanes remain */
    ("q_comp_const_mp", 16, 20),
    ("q_comp_noconst_mp", 11, 19),
    ("vdup_vec2_mat2_const_lp", 16, 21),
    ("vdup_vec2_mat2_dyn_mp", 18, 27),
];

/// The design's step (`docs/notes/mali-fcr4-lowering.md` section 10) that
/// lifts each reference of [`REFUSED`] and [`DIFFERS`]; `control` is a
/// `mat4` control that no FC-R4 step lifts. The refusal site measured at
/// `37c926741` is the note's table 10.2. The step's commit moves its
/// references to [`LOWERED`] and runs `cargo test ... -- --ignored
/// step_pins` with its id in `FCR4_STEP` (the `#[ignore]`d [`step_pins`]).
const STEPS: &[(&str, &[&str])] = &[
    ("FC-R4a", &["mat2_postinc_lp"]),
    ("FC-R4b", &["mat3_mat3_mul_lp", "mat3_mat3_mul_mp", "mat3_mulassign_mp"]),
    ("FC-R4c", &["mat3_addassign_hp", "mat3_mat3_cmult_hp"]),
    ("FC-R4e", &["q_attr_const_mp"]),
    ("FC-R4f", &["q_comp_const_mp", "q_comp_noconst_mp", "vdup_vec2_mat2_const_lp", "vdup_vec2_mat2_dyn_mp"]),
    ("control", &["mat4_mat4_mul_mp", "vec4_mat4_mul_mp"]),
];

/// The references whose program's vertex shader (`compile_vs_linked`) is
/// measured against Mesa's `vs.varying` with a stand-in fragment shader
/// that reads every lane of every varying ([`reads_every_lane`]): the
/// dEQP fragment shaders of these read every lane too, so Mesa's link
/// keeps the same lanes. The note's section 10.1 (all byte-equal at
/// `37c926741`); `mat4_*` are left out (the stand-in has more ifs than the
/// back end takes), `p_mat3_cols_hp` too (its Mesa vertex shader is
/// compacted to the three lanes its own fragment shader reads).
const LINKED: &[&str] = &[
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
    "p_mat2_cols_mp",
    "p_mat3_float_mp",
    "vec2_mat2_mul_lp",
    "vec3_mat3_mul_mp",
];

/// Every ignored reference.
const REFUSED: &[&str] = &[
    "q_attr_const_mp",
    "q_comp_const_mp",
    "mat2_postinc_lp",
    "mat3_addassign_hp",
    "mat3_mat3_cmult_hp",
    "mat3_mat3_mul_lp",
    "mat3_mat3_mul_mp",
    "mat3_mulassign_mp",
    "mat4_mat4_mul_mp",
    "vdup_vec2_mat2_const_lp",
    "vdup_vec2_mat2_dyn_mp",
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
fn mat2_float_add_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_float_add_mp");
}

/// `mat2 * float`, lowp.
#[test]
fn mat2_float_mul_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_float_mul_lp");
}

/// `v_mat2 / v_mat2b`-shape: `mat2 / mat2` of lowp.
#[test]
fn mat2_mat2_div_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_mat2_div_lp");
}

/// `-v_mat2` of a mediump `mat2` (the unary shapes: negation, pre/post increment and decrement, unary plus).
#[test]
fn mat2_neg_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_neg_mp");
}

/// `v_mat2++` of a lowp `mat2`.
#[test]
#[ignore = "FC-R4a: refused; pinned by refusals_pinned"]
fn mat2_postinc_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat2_postinc_lp");
}

/// `mat3 += mat3`, highp.
#[test]
#[ignore = "FC-R4c: refused; pinned by refusals_pinned"]
fn mat3_addassign_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_addassign_hp");
}

/// `mat3 / float`, lowp.
#[test]
fn mat3_float_div_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_float_div_lp");
}

/// `mat3 * float`, mediump (10 lanes).
#[test]
fn mat3_float_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_float_mul_mp");
}

/// `matrixCompMult` of highp `mat3`s.
#[test]
#[ignore = "FC-R4c: refused; pinned by refusals_pinned"]
fn mat3_mat3_cmult_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mat3_cmult_hp");
}

/// `mat3 * mat3`, lowp.
#[test]
#[ignore = "FC-R4b: refused; pinned by refusals_pinned"]
fn mat3_mat3_mul_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mat3_mul_lp");
}

/// `mat3 * mat3`, mediump.
#[test]
#[ignore = "FC-R4b: refused; pinned by refusals_pinned"]
fn mat3_mat3_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mat3_mul_mp");
}

/// `mat3 *= mat3`, mediump.
#[test]
#[ignore = "FC-R4b: refused; pinned by refusals_pinned"]
fn mat3_mulassign_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_mulassign_mp");
}

/// `mat3 * vec3`, mediump: `v_mat3` and `v_coords` (12 lanes).
#[test]
fn mat3_vec3_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat3_vec3_mul_mp");
}

/// `mat4 * mat4`, mediump (control: four whole `v4` slots, no packing).
#[test]
#[ignore = "control, not FC-R4: refused; pinned by refusals_pinned"]
fn mat4_mat4_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_mat4_mat4_mul_mp");
}

/// S14a vertex: `mat2 * vec2` of highp uniforms, `v_color = vec4(res.x, res.y, res.x, 1.0)` (step FC-R4d: byte-equal).
#[test]
fn vdup_mat2_vec2_uni_hp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vdup_mat2_vec2_uni_hp");
}

/// S14a vertex: `vec2 * mat2` with a constant lowp matrix, `vec4(res.x, res.y, res.x, 1.0)`.
#[test]
#[ignore = "FC-R4f: refused; pinned by refusals_pinned"]
fn vdup_vec2_mat2_const_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vdup_vec2_mat2_const_lp");
}

/// S14a vertex: `vec2 * mat2` of mediump attributes, `vec4(res.x, res.y, res.x, 1.0)`.
#[test]
#[ignore = "FC-R4f: refused; pinned by refusals_pinned"]
fn vdup_vec2_mat2_dyn_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vdup_vec2_mat2_dyn_mp");
}

/// `vec2 * mat2` in the fragment shader, lowp.
#[test]
fn vec2_mat2_mul_lp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vec2_mat2_mul_lp");
}

/// `vec3 * mat3`, mediump.
#[test]
fn vec3_mat3_mul_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_vec3_mat3_mul_mp");
}

/// `vec4 * mat4`, mediump (control).
#[test]
#[ignore = "control, not FC-R4: refused; pinned by refusals_pinned"]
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
#[ignore = "FC-R4e: refused; pinned by refusals_pinned"]
fn q_attr_const_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_q_attr_const_mp");
}

/// Probe: `res = a_coords * 2.0; vec4(res.x, res.y, res.x, 1.0)`, mediump: the S14a vertex shape with a computed value.
#[test]
#[ignore = "FC-R4f: refused; pinned by refusals_pinned"]
fn q_comp_const_mp() {
    let _one = serial();
    mali_ref::assert_matches("deqp_fcr4_q_comp_const_mp");
}

/// Probe: `res = a_coords * 2.0; vec4(res.x, res.y, res.x, res.y)`, mediump: no constant lane, four own lanes; Mesa still keeps all four.
#[test]
#[ignore = "FC-R4f: differs; pinned by refusals_pinned"]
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
    let mut stepped: Vec<&str> = STEPS.iter().flat_map(|(_, n)| n.iter().copied()).collect();
    stepped.sort_unstable();
    let mut open: Vec<&str> = REFUSED.iter().chain(DIFFERS).copied().collect();
    open.sort_unstable();
    assert_eq!(stepped, open, "STEPS does not name the step of every refused or differing reference");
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

/// The lanes of every varying `vs` declares, in declaration order (a
/// matrix by columns): `name`, `name.x`, `name[1].y`.
fn varying_lanes(vs: &str) -> Vec<(String, String)> {
    let mut v = Vec::new();
    for l in vs.lines() {
        let t: Vec<&str> = l.split_whitespace().collect();
        if t.first() != Some(&"varying") || t.len() < 3 {
            continue;
        }
        let (ty, name) = (t[t.len() - 2], t[t.len() - 1].trim_end_matches(';'));
        let n = ty.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse::<usize>().unwrap_or(1);
        let comp = ["x", "y", "z", "w"];
        let lanes: Vec<String> = match &ty[..3] {
            "vec" => (0..n).map(|i| format!("{name}.{}", comp[i])).collect(),
            "mat" => (0..n * n).map(|i| format!("{name}[{}].{}", i / n, comp[i % n])).collect(),
            _ => vec![name.to_string()],
        };
        v.extend(lanes.into_iter().map(|l| (name.to_string(), l)));
    }
    v
}

/// A fragment shader for `vs` that reads every lane of every varying as
/// its own: the colour the first four lanes of the varying with the most
/// lanes, every other lane one `if (lane > 0.5) discard;` (`<` for a highp
/// shader, the discard form the back end takes there).
fn reads_every_lane(vs: &str) -> String {
    let lanes = varying_lanes(vs);
    let mut count: Vec<(&str, usize)> = Vec::new();
    for (v, _) in &lanes {
        match count.iter_mut().find(|c| c.0 == v) {
            Some(c) => c.1 += 1,
            None => count.push((v, 1)),
        }
    }
    let widest = count.iter().max_by_key(|c| c.1).map_or("", |c| c.0);
    let mut colour: Vec<String> = lanes.iter().filter(|(v, _)| v == widest).take(4).map(|(_, l)| l.clone()).collect();
    let highp = vs.contains("varying highp");
    let mut body = String::new();
    for (_, l) in lanes.iter().filter(|(_, l)| !colour.contains(l)) {
        body.push_str(&format!("    if ({l} {} 0.5) discard;\n", if highp { "<" } else { ">" }));
    }
    colour.resize(4, "1.0".to_string());
    let decls: Vec<&str> = vs.lines().filter(|l| l.trim_start().starts_with("varying")).collect();
    format!(
        "precision {} float;\n{}\nvoid main (void)\n{{\n{body}    gl_FragColor = vec4({});\n}}\n",
        if highp { "highp" } else { "mediump" },
        decls.join("\n"),
        colour.join(", ")
    )
}

/// Measure of the note's section 10.1, kept as a pin for the steps that
/// edit the vertex walk (FC-R4e, FC-R4f, and trains 5b and 5f, which edit
/// `nir.rs` `walk`): the program's vertex shader of each of [`LINKED`],
/// built for a fragment shader that reads every lane, has Mesa's
/// `vs.position` and `vs.varying` words. Ignored: the stand-in fragment
/// shader is not a dEQP shader and may meet another refusal as other
/// families change; run it with `--ignored linked_vertex_layout`.
#[test]
#[ignore = "FC-R4 measure: the program's vertex packing (note 10.1)"]
fn linked_vertex_layout() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in LINKED {
        let r = mali_ref::Reference::load(&format!("deqp_fcr4_{name}"));
        let fs = reads_every_lane(&r.vs);
        let pair = match mali_ref::route(&r.vs, &fs).program {
            Ok(p) => p,
            Err(e) => {
                bad.push(format!("{name}: the stand-in pair is refused at {}: {}", e.step.name(), e.log));
                continue;
            }
        };
        let end = pair.vs.secondary.map_or(pair.vs.code.len(), |s| s.0 as usize / 8);
        let start = pair.vs.no_psiz.map_or(0, |o| o as usize / 8);
        let pos = trimmed(&pair.vs.code[start..end]);
        let var = trimmed(&pair.vs.code[end..]);
        let want_pos = region_words(&r.json, "vs.position").and_then(Result::ok).unwrap_or_default();
        let want_var = region_words(&r.json, "vs.varying").and_then(Result::ok).unwrap_or_default();
        if pos != want_pos {
            bad.push(format!("{name}: the program's vs.position differs"));
        }
        if var != want_var {
            bad.push(format!("{name}: the program's vs.varying is {} words, Mesa {}", var.len(), want_var.len()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The step pins: every reference [`STEPS`] gives to the step named in the
/// environment variable `FCR4_STEP` (`FC-R4a` .. `FC-R4f`; every step when
/// unset) is byte-equal to Mesa's. Ignored until the step lands: its commit
/// runs `FCR4_STEP=FC-R4a cargo test ... -- --ignored step_pins`.
#[test]
#[ignore = "FC-R4a..FC-R4f: byte-equal once the step lands (note 10.3)"]
fn step_pins() {
    let want = std::env::var("FCR4_STEP").ok();
    for (step, names) in STEPS.iter().filter(|(s, _)| *s != "control") {
        if want.as_deref().is_some_and(|w| w != *step) {
            continue;
        }
        for name in *names {
            mali_ref::assert_matches(&format!("deqp_fcr4_{name}"));
        }
    }
}
