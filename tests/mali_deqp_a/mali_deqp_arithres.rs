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
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_arithres_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other
//! words than Mesa's) keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering step
//! that lifts one moves it to [`LOWERED`] or [`DIFFERS`], drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count the note quotes ([`FS_WORDS`]).
//!
//! The references of [`SNIR_LOWERED`] are byte-equal on the shader NIR path
//! (`cfg(mali_snir)`, the default) alone: their tests are ignored on the old
//! walks (`mali-old-walks`), and `contract` holds them byte-equal on the path.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_arithres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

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
    /* plan #494 fix-fs-frcp32-hp, step AR-AR4: a highp `mat3` over a float
     * or a `mat3` in the highp walk, its uniform's columns loaded at the
     * front end's stride (uniforms.rs `uniform_load`), the column sums
     * factored over the reciprocal in nir_search's order (fs_alu32.rs
     * `shared_factor32`) */
    "matdiv_hp_mat3_float",
    "matdiv_hp_mat3_mat3",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &["fsvec_tan_vec4", "vswide_tan_vec3"];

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
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn fsvec_tan_vec4() {
    mali_ref::assert_matches("deqp_arithres_fsvec_tan_vec4");
}

/// highp `mat3 / float` of uniforms in a fragment shader: one `FRCP.f32`, the
/// column sum factored over it.
#[test]
fn matdiv_hp_mat3_float() {
    mali_ref::assert_matches("deqp_arithres_matdiv_hp_mat3_float");
}

/// highp `mat3 / mat3` of uniforms in a fragment shader: nine `FRCP.f32`, fused
/// into the column sums' `FMA.f32` chains.
#[test]
fn matdiv_hp_mat3_mat3() {
    mali_ref::assert_matches("deqp_arithres_matdiv_hp_mat3_mat3");
}

/// vertex `in0 != in1` of two mediump `vec2` attributes: two fp32
/// `FCMP_OR.f32.ne.m1`, the second lane's result the first's accumulator.
#[test]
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
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn vswide_tan_vec3() {
    mali_ref::assert_matches("deqp_arithres_vswide_tan_vec3");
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

/// The contract of every `deqp_arithres_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    let lowered = [LOWERED, snir].concat();
    let differs: Vec<&str> = DIFFERS.iter().copied().filter(|n| !snir.contains(n)).collect();
    mali_ref::assert_contract("deqp_arithres_", &lowered, &differs);
}
