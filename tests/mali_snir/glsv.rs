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
//! - every other `deqp_glsv_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!   The product of a [`DIFFERS`] one may be other words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_glsv
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::product;

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_glsv_blinn_phong_inf",
    "deqp_glsv_bump_highpoly",
    "deqp_glsv_phong",
    /* a grafted local whose right-hand side is a built-in of a matrix
     * product (glsl_ir.rs `arg_product`) */
    "deqp_glsv_build",
    "deqp_glsv_gouraud",
    /* a look-up that reads a local, grafted (glsl_ir.rs `grafts`) */
    "deqp_glsv_jellyfish",
    "deqp_glsv_shadow",
    "deqp_glsv_bump_normals",
    /* a grafted local as the vector of a matrix product (matrix.rs) */
    "deqp_glsv_terrain",
    /* a local grafted past `refract`'s `if` (cf.rs `ends_a_block`) */
    "deqp_glsv_refract",
];

/// The programs whose product was measured to be other words than Mesa's
/// (the old walks'): not compared.
const DIFFERS: &[&str] = &[];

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
        Err(e) => return Err(mali_ref::path_refusal(e)),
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
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

#[test]
fn no_pair_is_refused_at_a_shared_argument_value() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in mali_ref::on_disk("deqp_glsv_") {
        if let Err(e) = path_differences(&name) {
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

/// A `deqp_glsv_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_glsv_", LOWERED, DIFFERS, path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
