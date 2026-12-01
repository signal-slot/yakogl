// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intvalvs_*` (plan #387, item
//! intvalvs-refs, `docs/notes/mali-intvalvs-lowering.md`): the vertex
//! shaders of `dEQP-GLES2.functional.uniform_api.*` that refuse "an integer
//! or boolean value" after train 3c, all at one place, the product of
//! compare results `v_vtxOut *= compare_T(..)` whose join order no model of
//! `nir.rs` `vs_chain_step` holds (mixed scalar compares and products past
//! the third factor, more than four products, a scalar `bool == false`
//! beside a vector's `==`, a vector's `==` in a mixed chain).
//! `tests/mali_ref` does the compare. Every pair is the one dEQP-GLES2
//! (VK-GL-CTS 93bca01) writes, verbatim from the `.qpa` of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh` run at fbdede7b5; every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's
//! G610 drm-shim through `tools/mali/drm_shim_ref.sh`), with
//! `--uniform-values` except `rnd82` (`--zero-uniforms`); the three `tex_*`
//! needed struct-member samplers bound (the note, section 6).
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit, drops its `#[ignore]` and updates the
//! note. `references_parse` checks every file and the word count of the
//! varying program the note quotes ([`VARYING_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_intvalvs
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_intvalvs_` prefix. None yet.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message: the vertex
/// shader's, from `nir.rs` `vs_chain_step`, except `rnd75`, whose vertex
/// shader a later lowering took and whose refusal is now the fragment
/// shader's ([`TEXT_FRAGCOLOR_LANE`]).
const REFUSED: &[(&str, &str)] = &[
    ("bb_ais8", TEXT_INT),
    ("bb_nsa9", TEXT_INT),
    ("bb_sia6_fff", TEXT_INT),
    ("bb_sia6_tff", TEXT_INT),
    ("bb_struct2", TEXT_INT),
    ("fv_ais8", TEXT_INT),
    ("fv_nsa9", TEXT_INT),
    ("fv_sia6", TEXT_INT),
    ("multi_basic", TEXT_INT),
    ("multi_nsa27", TEXT_INT),
    ("rnd64", TEXT_INT),
    ("rnd71", TEXT_INT),
    ("rnd75", TEXT_FRAGCOLOR_LANE),
    ("rnd76", TEXT_INT),
    ("rnd82", TEXT_INT),
    ("rnd90", TEXT_INT),
    ("rnd94", TEXT_INT),
    ("tex_ais8", TEXT_INT),
    ("tex_nsa9", TEXT_INT),
    ("tex_sia6", TEXT_INT),
];

const TEXT_INT: &str = "Valhall: an integer or boolean value is not lowered yet";
const TEXT_FRAGCOLOR_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The words of each reference's `vs.varying` region (Mesa's varying
/// program, the one that holds the product of compares).
const VARYING_WORDS: &[(&str, usize)] = &[
    ("bb_ais8", 35),
    ("bb_nsa9", 36),
    ("bb_sia6_fff", 21),
    ("bb_sia6_tff", 28),
    ("bb_struct2", 9),
    ("fv_ais8", 58),
    ("fv_nsa9", 65),
    ("fv_sia6", 48),
    ("multi_basic", 39),
    ("multi_nsa27", 152),
    ("rnd64", 32),
    ("rnd71", 80),
    ("rnd75", 79),
    ("rnd76", 22),
    ("rnd82", 38),
    ("rnd90", 30),
    ("rnd94", 74),
    ("tex_ais8", 101),
    ("tex_nsa9", 110),
    ("tex_sia6", 79),
];

/// `uniform_api.info_query.array_in_struct.bool_bvec4_vertex`: a struct of a
/// bool, a bvec4, a `bool[3]` and a `bvec4[3]`: eight compares (OV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bb_ais8() {
    mali_ref::assert_matches("deqp_intvalvs_bb_ais8");
}

/// `uniform_api.info_query.nested_structs_arrays.bool_bvec4_vertex`: the
/// nested structs with bool and bvec4 leaves: nine compares (OV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bb_nsa9() {
    mali_ref::assert_matches("deqp_intvalvs_bb_nsa9");
}

/// `uniform_api.value.initial.get_uniform.struct_in_array.bool_bvec4_vertex`:
/// the same three structs with every expected value false: Mesa's one `ior`
/// chain under a select with swapped arms (OV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bb_sia6_fff() {
    mali_ref::assert_matches("deqp_intvalvs_bb_sia6_fff");
}

/// `uniform_api.info_query.struct_in_array.bool_bvec4_vertex`: three structs
/// of a bool and a bvec4, the bools compared with true, false, false (OV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bb_sia6_tff() {
    mali_ref::assert_matches("deqp_intvalvs_bb_sia6_tff");
}

/// `uniform_api.value.initial.render.basic_struct.bool_bvec4_vertex`: a struct
/// of a `bool` and a `bvec4`, both compared with false: `compare_bool(..,
/// false)` then `compare_bvec4(.., bvec4(false))` (OV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn bb_struct2() {
    mali_ref::assert_matches("deqp_intvalvs_bb_struct2");
}

/// `uniform_api.info_query.array_in_struct.float_vec4_vertex`: a struct of a
/// float, a vec4, a `float[3]` and a `vec4[3]`: eight compares, scalars and
/// products mixed (MX).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn fv_ais8() {
    mali_ref::assert_matches("deqp_intvalvs_fv_ais8");
}

/// `uniform_api.info_query.nested_structs_arrays.float_vec4_vertex`: the
/// nested structs with arrays of float and vec4 leaves: nine compares (MX).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn fv_nsa9() {
    mali_ref::assert_matches("deqp_intvalvs_fv_nsa9");
}

/// `uniform_api.info_query.struct_in_array.float_vec4_vertex`: three structs
/// of a `mediump float` and a `mediump vec4` in an array: six compares, a
/// scalar and a `compare_vec4` product in turn (condition MX).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn fv_sia6() {
    mali_ref::assert_matches("deqp_intvalvs_fv_sia6");
}

/// `uniform_api.info_query.multiple_basic.vertex`: `compare_float`,
/// `compare_ivec3`, `compare_mat3`, `compare_bvec2` of four plain uniforms
/// (MV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn multi_basic() {
    mali_ref::assert_matches("deqp_intvalvs_multi_basic");
}

/// `uniform_api.info_query.multiple_nested_structs_arrays.vertex`: three
/// nested struct uniforms of float, int and bool leaves: 27 compares in one
/// statement chain (first refused as MX at its fourth).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn multi_nsa27() {
    mali_ref::assert_matches("deqp_intvalvs_multi_nsa27");
}

/// `uniform_api.random.64`: a struct of `ivec2`, `ivec4`, a nested `vec2`
/// array, `ivec3[]` and `bvec2` (MV, no scalar bool).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd64() {
    mali_ref::assert_matches("deqp_intvalvs_rnd64");
}

/// `uniform_api.random.71`: three `compare_mat4` of an array then
/// `compare_bool(.., true)` (MX).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd71() {
    mali_ref::assert_matches("deqp_intvalvs_rnd71");
}

/// `uniform_api.random.75`: `compare_vec3`, two `compare_mat4`, three
/// `compare_vec4`: products only, more than four (NP).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd75() {
    mali_ref::assert_matches("deqp_intvalvs_rnd75");
}

/// `uniform_api.random.76`: `compare_bvec2`, `compare_int`, `compare_float`,
/// `compare_ivec2`, `compare_mat2`, expected values all zero (MV: `umax`, 16-
/// and 32-bit masks in one chain).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd76() {
    mali_ref::assert_matches("deqp_intvalvs_rnd76");
}

/// `uniform_api.random.82`: `compare_bvec4`, `compare_bvec2`,
/// `compare_bool(.., true)`, a cube look-up and `compare_int` (MV). Drawn with
/// `--zero-uniforms` (a sampler array in a struct).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd82() {
    mali_ref::assert_matches("deqp_intvalvs_rnd82");
}

/// `uniform_api.random.90`: `compare_mat3` then `compare_bvec4` (MV, two
/// factors).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd90() {
    mali_ref::assert_matches("deqp_intvalvs_rnd90");
}

/// `uniform_api.random.94`: `compare_ivec2`, `compare_mat4`, `compare_mat2`
/// and a `compare_vec4` of a look-up (MV).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn rnd94() {
    mali_ref::assert_matches("deqp_intvalvs_rnd94");
}

/// `uniform_api.info_query.array_in_struct.sampler2D_samplerCube_vertex`: a
/// struct of samplers and sampler arrays: eight `compare_vec4` of look-ups
/// (NP). Drawn as `tex_sia6`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn tex_ais8() {
    mali_ref::assert_matches("deqp_intvalvs_tex_ais8");
}

///
/// `uniform_api.info_query.nested_structs_arrays.sampler2D_samplerCube_vertex`:
/// the nested structs with sampler leaves: nine `compare_vec4` of look-ups
/// (NP). Drawn as `tex_sia6`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn tex_nsa9() {
    mali_ref::assert_matches("deqp_intvalvs_tex_nsa9");
}

/// `uniform_api.info_query.struct_in_array.sampler2D_samplerCube_vertex`:
/// three structs of a `sampler2D` and a `samplerCube`: six `compare_vec4` of
/// vertex texture look-ups, products only (NP). Drawn with struct-member
/// samplers bound (the note, section 6).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn tex_sia6() {
    mali_ref::assert_matches("deqp_intvalvs_tex_sia6");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_intvalvs_")?.strip_suffix(".expect.json").map(str::to_string))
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
/// prefix), `vs.position`, `vs.varying` and `fs.fragment` have 64-bit hex
/// words, and `vs.varying` has the count of [`VARYING_WORDS`].
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = VARYING_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "VARYING_WORDS does not list every deqp_intvalvs_* reference");
    let mut bad = Vec::new();
    for (name, vs_words) in VARYING_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_intvalvs_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_intvalvs_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_intvalvs_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if region == "vs.varying" && n != *vs_words {
                        bad.push(format!("{name}: vs.varying has {n} words, VARYING_WORDS says {vs_words}"));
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
/// lists cover every `deqp_intvalvs_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_intvalvs_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_intvalvs_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_intvalvs_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_intvalvs_{name}"));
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
