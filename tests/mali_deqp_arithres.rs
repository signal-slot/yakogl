// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_arithres_*` (plan #387, item
//! arithres-refs, `docs/notes/mali-arithres-lowering.md`): the forms of the
//! `MaliError::Arithmetic` residue (fragment and vertex) that no earlier
//! design draws, measured at the integration tip `7183f6713` after trains 2,
//! 3a and 3b. Fragment vectors of a built-in kernel on a mediump varying's
//! lanes (`fsvec_*`, step AR1), vertex vec3/vec4 kernels (`vswide_*`, AR2),
//! the reciprocal of a computed mediump lane (`fsrcp_*`, AR3), a highp `mat3`
//! divided in a fragment shader (`matdiv_*`, AR4), a vertex `ivecN ==` against
//! a constant of zero and non-zero lanes (`vsmixz_*`, AR5) and, as a reference
//! arith step 6 lacked, a vertex float vector `!=` (`vsfne_*`).
//! `tests/mali_ref` does the compare. Every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`); the pairs are the dEQP-GLES2 programs verbatim (the
//! host measure's `.qpa`), but for `fsrcp_*`, written after the operator
//! template (their `.frag.license` says so).
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit, drops its `#[ignore]` and updates the
//! note. A reference the compiler already compiles byte-equal is in [`LOWERED`]
//! and its test runs. `references_parse` checks every file and the fragment
//! word count the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_arithres
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal (or that were byte-equal when
/// drawn), without the `deqp_arithres_` prefix.
const LOWERED: &[&str] = &[
    "fsrcp_diff",
    /* plan #387 mali-train-5a, step AR-AR1: `sin`, `cos`, `log2` of a
     * varying's lanes as a vector, each lane's kernel on the load's fp32 word,
     * the results narrowed in the pairs nir_opt_vectorize makes (nir_fs.rs
     * `vector_mates`, `Leaf::RawPair`) or alone */
    "fsvec_cos_vec3",
    "fsvec_log2_vec3",
    "fsvec_log_vec2",
    "fsvec_sin_lowp_vec3",
    "fsvec_sin_vec2",
    /* plan #387 mali-train-5a, step AR-AR3: `FRCP.f16` of a product of two
     * mediump lanes (nir_fs.rs `walk_nodes`' `Frcp` arm) */
    "fsrcp_prod",
    /* plan #387 mali-train-5b, step AR-AR5: an int vector `==` against a
     * constant with one zero lane, the lane's `ieq(x, 0)` in the chain of
     * the non-zero ones (nir.rs `vs_reduce`) */
    "vsmixz_random77",
    "vsmixz_struct_ivec4",
    /* plan #387 mali-train-5b, step AR-AR2: a mediump `sin`, `cos` of a
     * vec3 or vec4 and `exp2`, `log2` of a vec4 of one attribute's lanes,
     * the kernels in Mesa's narrowing groups (nir.rs `vs_kernel_groups`,
     * `vs_narrow_kernels`) */
    "vswide_cos_vec4",
    "vswide_exp2_vec4",
    "vswide_log2_vec4",
    "vswide_sin_vec3",
    "vswide_sin_vec4",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("fsvec_pow_vec4", ARITH),
    ("fsvec_tan_vec4", ARITH),
    ("matdiv_hp_mat3_float", ARITH),
    ("matdiv_hp_mat3_mat3", ARITH),
    ("vsfne_mediump_vec2", ARITH),
    ("vswide_tan_vec3", ARITH),
];

/// `MaliError::Arithmetic`.
const ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("fsrcp_diff", 11),
    ("fsrcp_prod", 11),
    ("fsvec_cos_vec3", 41),
    ("fsvec_log2_vec3", 26),
    ("fsvec_log_vec2", 26),
    ("fsvec_pow_vec4", 46),
    ("fsvec_sin_lowp_vec3", 41),
    ("fsvec_sin_vec2", 29),
    ("fsvec_tan_vec4", 70),
    ("matdiv_hp_mat3_float", 21),
    ("matdiv_hp_mat3_mat3", 27),
    ("vsfne_mediump_vec2", 7),
    ("vsmixz_random77", 10),
    ("vsmixz_struct_ivec4", 10),
    ("vswide_cos_vec4", 7),
    ("vswide_exp2_vec4", 7),
    ("vswide_log2_vec4", 7),
    ("vswide_sin_vec3", 7),
    ("vswide_sin_vec4", 7),
    ("vswide_tan_vec3", 7),
];

/// `1.0 / (in0.x - in0.y)` of a mediump varying's lanes (AR3's boundary): the
/// difference is `smoothstep`'s denominator form (`FADD.v2f16`, `FRCP.f16`), byte-equal.
#[test]
fn fsrcp_diff() {
    mali_ref::assert_matches("deqp_arithres_fsrcp_diff");
}

/// `1.0 / (in0.x * in0.y)`: `FRCP.f16` of a computed mediump lane (a product).
#[test]
fn fsrcp_prod() {
    mali_ref::assert_matches("deqp_arithres_fsrcp_prod");
}

/// `cos` of a mediump `vec3` (`v_in0.zxy`): three fp32 kernels on the load's words.
#[test]
fn fsvec_cos_vec3() {
    mali_ref::assert_matches("deqp_arithres_fsvec_cos_vec3");
}

/// `log2` of a mediump `vec3`: three fp32 `log2` kernels, z narrowed alone, x and y as a pair.
#[test]
fn fsvec_log2_vec3() {
    mali_ref::assert_matches("deqp_arithres_fsvec_log2_vec3");
}

/// `log` of a mediump `vec2`: two `log2` kernels, narrowed, times ln 2 at fp16.
#[test]
fn fsvec_log_vec2() {
    mali_ref::assert_matches("deqp_arithres_fsvec_log_vec2");
}

/// `pow` of two mediump `vec4`s: four `log2`/`exp2` kernel pairs.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn fsvec_pow_vec4() {
    mali_ref::assert_matches("deqp_arithres_fsvec_pow_vec4");
}

/// `sin` of a lowp `vec3`: the mediump form (lowp is mediump in Mesa).
#[test]
fn fsvec_sin_lowp_vec3() {
    mali_ref::assert_matches("deqp_arithres_fsvec_sin_lowp_vec3");
}

/// `sin` of a mediump `vec2` (`v_in0.wy` into `color.yz`): two kernels, each lane narrowed alone.
#[test]
fn fsvec_sin_vec2() {
    mali_ref::assert_matches("deqp_arithres_fsvec_sin_vec2");
}

/// `tan` of a mediump `vec4`: four shared sin/cos reductions and `FRCP.f16` of each cosine.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn fsvec_tan_vec4() {
    mali_ref::assert_matches("deqp_arithres_fsvec_tan_vec4");
}

/// highp `mat3 / float` of uniforms in a fragment shader: one `FRCP.f32`, the
/// column sum factored over it.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn matdiv_hp_mat3_float() {
    mali_ref::assert_matches("deqp_arithres_matdiv_hp_mat3_float");
}

/// highp `mat3 / mat3` of uniforms in a fragment shader: nine `FRCP.f32`, fused
/// into the column sums' `FMA.f32` chains.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn matdiv_hp_mat3_mat3() {
    mali_ref::assert_matches("deqp_arithres_matdiv_hp_mat3_mat3");
}

/// vertex `in0 != in1` of two mediump `vec2` attributes: two fp32
/// `FCMP_OR.f32.ne.m1`, the second lane's result the first's accumulator.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vsfne_mediump_vec2() {
    mali_ref::assert_matches("deqp_arithres_vsfne_mediump_vec2");
}

/// vertex `ivec3 ==` of four array elements, one against `ivec3(2, -9, 0)`:
/// the zero lane is one more `ICMP_AND.u32.eq.m1` of the element's chain.
#[test]
fn vsmixz_random77() {
    mali_ref::assert_matches("deqp_arithres_vsmixz_random77");
}

/// vertex `u_var.m1 == ivec4(0, 3, 7, 8)` of a struct uniform: z and w as an
/// `ICMP_OR`/`ICMP_AND` pair, then y, then x's compare with zero.
#[test]
fn vsmixz_struct_ivec4() {
    mali_ref::assert_matches("deqp_arithres_vsmixz_struct_ivec4");
}

/// vertex `cos` of a mediump `vec4`: four fp32 kernels, the lanes narrowed in pairs.
#[test]
fn vswide_cos_vec4() {
    mali_ref::assert_matches("deqp_arithres_vswide_cos_vec4");
}

/// vertex `exp2` of a mediump `vec4` (`a_in0` whole): four `FMA_RSCALE`/`F32_TO_S32`/`FEXP` kernels.
#[test]
fn vswide_exp2_vec4() {
    mali_ref::assert_matches("deqp_arithres_vswide_exp2_vec4");
}

/// vertex `log2` of a mediump `vec4`: four `log2` kernels.
#[test]
fn vswide_log2_vec4() {
    mali_ref::assert_matches("deqp_arithres_vswide_log2_vec4");
}

/// vertex `sin` of a mediump `vec3` (`a_in0.zxy`): kernels in the swizzle's order, the
/// bias word moved to a register (`MOV.i32`).
#[test]
fn vswide_sin_vec3() {
    mali_ref::assert_matches("deqp_arithres_vswide_sin_vec3");
}

/// vertex `sin` of a mediump `vec4`.
#[test]
fn vswide_sin_vec4() {
    mali_ref::assert_matches("deqp_arithres_vswide_sin_vec4");
}

/// vertex `tan` of a mediump `vec3`: three shared reductions, an `FRCP.f32` of each cosine.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn vswide_tan_vec3() {
    mali_ref::assert_matches("deqp_arithres_vswide_tan_vec3");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_arithres_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_arithres_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_arithres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_arithres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_arithres_{name}.trace"));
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
/// lists cover every `deqp_arithres_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_arithres_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_arithres_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_arithres_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_arithres_{name}"));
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
