// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2-es2's scene programs the shader NIR path once refused at a
//! built-in's argument with a shared value (src/shaderc/online/nir/
//! from_ir/call.rs `mark_arg`; the `deqp_glsv_*` references,
//! tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words) on the
//! Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! No pair stops at that refusal any more
//! ([`no_pair_is_refused_at_a_shared_argument_value`]); the pairs it held
//! are sorted by where they stand now:
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`PATH_REFUSED`]: the product gives Mesa's words (through the old
//!   walks); the path refuses the program at a step of its own, or gives
//!   Mesa's words.
//! - [`OPEN`]: the path refuses the program at a step of its own, or gives
//!   Mesa's words; the product's state is printed, not asserted (it
//!   differs from Mesa's words or refuses).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_glsv
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_glsv_blinn_phong_inf",
    "deqp_glsv_bump_highpoly",
    "deqp_glsv_phong",
    /* a grafted local whose right-hand side is a built-in of a matrix
     * product (glsl_ir.rs `arg_product`) */
    "deqp_glsv_build",
    "deqp_glsv_gouraud",
    "deqp_glsv_shadow",
];

/// The programs the product compiles to Mesa's words that the path still
/// refuses; its step, when the test was written, in the comment.
const PATH_REFUSED: &[&str] = &[];

/// The programs the path refuses whose product is not Mesa's words; the
/// path's step and the product's state, when the test was written, in the
/// comment.
const OPEN: &[&str] = &[
    /* the path: a mediump matrix product; the product: the fragment
     * program two words longer */
    "deqp_glsv_bump_normals",
    /* the path: a grafted right-hand side whose look-up reads a local;
     * the product: both programs differ */
    "deqp_glsv_jellyfish",
    /* the path: a call to distance, faceforward or refract with a
     * constant argument; the product: the fragment program one word
     * longer */
    "deqp_glsv_refract",
    /* the path: a grafted local read by a matrix product; the product
     * refuses (a gl_FragColor lane other than the varying's own lane or a
     * constant) */
    "deqp_glsv_terrain",
];

/// The refusal this file's references were made for.
const SHARED_ARGUMENT: &str = "a built-in's argument with a shared value";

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

/// The path refuses `name` (printed) or gives Mesa's words; a program it
/// compiles to other words is in `bad`.
fn path_stays_or_matches(name: &str, bad: &mut Vec<String>) {
    match path_differences(name) {
        Err(e) => println!("{name}: the path refuses: {e}"),
        Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
        Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
    }
}

#[test]
fn no_pair_is_refused_at_a_shared_argument_value() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED.iter().chain(PATH_REFUSED).chain(OPEN) {
        if let Err(e) = path_differences(name) {
            if e.contains(SHARED_ARGUMENT) {
                bad.push(format!("{name}: the path refuses: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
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
fn each_path_refused_pair_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in PATH_REFUSED {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
        path_stays_or_matches(name, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_open_pair_stays_refused_on_the_path_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in OPEN {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => println!("{name}: the product gives Mesa's words now"),
            Ok(d) => println!("{name}: the product differs in {} region(s)", d.len()),
            Err(e) => println!("{name}: the product refuses: {e}"),
        }
        path_stays_or_matches(name, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
