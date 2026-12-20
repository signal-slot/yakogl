// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The built-in bodies of the `deqp_snbody_*` references (acos, asin,
//! atan, faceforward, refract and tan; tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The path builds each body as glsl_to_nir has it (snir/builtins/):
//! `acos` is `nir_acos`, `M_PI_2f - build_asin(x, false)` (a mediump one
//! through `f2f32` and `f2f16`, as asin's); `tan` is GLSL's
//! `sin(theta) / cos(theta)`, each operand with its own copy of the
//! argument; `faceforward` and `refract` are their builtin_functions.cpp
//! bodies.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`PATH_ONLY`]: the path gives Mesa's words; the product refuses the
//!   program at the gap it names (`mali_ref::refusal_change`: a gap that
//!   closes or moves is printed, not a failure).
//! - [`DIFFERS`]: the path compiles the program, not to Mesa's words yet;
//!   the differences are printed, a refusal is a failure, Mesa's words
//!   are printed as a move to [`LOWERED`].
//! - [`REFUSED`]: the path refuses the program with the text it is pinned
//!   with; one it compiles is printed (a body another item lowers).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_snir_bodies
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snbody_acos_fs_highp_float",
    "deqp_snbody_acos_vs_mediump_float",
    "deqp_snbody_asin_vs_highp_vec3",
    "deqp_snbody_refract_fs_mediump_vec3",
    "deqp_snbody_refract_vs_highp_float",
    "deqp_snbody_tan_fs_highp_vec3",
    "deqp_snbody_tan_fs_mediump_float",
    "deqp_snbody_tan_vs_highp_float",
    "deqp_snbody_tan_vs_mediump_vec4",
];

/// The programs the path compiles to Mesa's words while the product
/// refuses them, each with the product's gap.
const PATH_ONLY: &[(&str, &str)] =
    &[("deqp_snbody_asin_fs_mediump_vec3", "a gl_FragColor lane other than the varying's own lane or a constant")];

/// The programs the path compiles, not to Mesa's words yet; what differs,
/// when the test was written, in the comment.
const DIFFERS: &[&str] = &[
    /* the path's NIR reads Nref's argument before I's, as the grafted
     * `dot(Nref, I)` does; the words load the attributes (vertex) or the
     * varyings (fragment) of I and Nref in the other order than Mesa's */
    "deqp_snbody_faceforward_fs_mediump_vec2",
    "deqp_snbody_faceforward_vs_highp_vec2",
];

/// atan's body is not built on the path.
const ATAN: &str = "a call to atan (Mesa's body is not translated yet, S10c)";

/// The programs the path refuses, each with its refusal's text.
const REFUSED: &[(&str, &str)] = &[
    ("deqp_snbody_atan_fs_highp_float", ATAN),
    ("deqp_snbody_atan_fs_mediump_atan2vec3", ATAN),
    ("deqp_snbody_atan_vs_highp_atan2float", ATAN),
    ("deqp_snbody_atan_vs_mediump_vec4", ATAN),
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_path_only_pair_is_mesa_s_words_on_the_path_and_stays_at_its_product_gap() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in PATH_ONLY {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_differing_pair_compiles_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in DIFFERS {
        match path_differences(name) {
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => println!("{name}: the path differs:\n  {}", d.join("\n  ")),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_stays_refused_with_its_text() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, why) in REFUSED {
        match path_differences(name) {
            Err(e) if e.contains(why) => {}
            Err(e) => bad.push(format!("{name}: the path refuses with another text: {e} (pinned: {why})")),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => println!("{name}: the path compiles it now, not to Mesa's words: {}", d[0]),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
