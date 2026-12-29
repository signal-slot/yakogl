// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_sncm_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa's words) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/nir/, issue #11251, docs/notes/mali-shader-nir.md).
//!
//! They are the programs only the shader NIR path refused at refusal site 2,
//! src/shaderc/online/nir/glsl_const.rs ("a constant expression of an
//! operation the IR does not keep (a matrix product, ++ or --)"): matrix
//! products in `matrix.mul.*` and the `mathmat` pair, whose `const`
//! matrices initialized by a product GLSL folds whole.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product is byte-equal to the reference in every region.
//! - every other `deqp_sncm_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sncm
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::product;

/// The refusal text of site 2.
const SITE: &str =
    "glsl_const: a constant expression of an operation the IR does not keep (a matrix product, ++ or --)";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    /* a `const` matrix initialized by a product of constructors, folded
     * whole (glsl_const.rs `const_matrix`); the fragment reference is the
     * shim's (deqp_ref.sh --instrument shim): pan_shc's SPIR-V path
     * schedules its first two instructions the other way round */
    "deqp_sncm_mathmat_fs",
    "deqp_sncm_mathmat_vs",
    "deqp_sncm_mul_highp_m2_fs",
    "deqp_sncm_mul_highp_m2_vs",
    "deqp_sncm_mul_highp_m3_vs",
    "deqp_sncm_mul_highp_m4_fs",
    "deqp_sncm_mul_highp_m4_vs",
    "deqp_sncm_mul_low_m4_fs",
    "deqp_sncm_mul_med_m2_fs",
    "deqp_sncm_mul_med_m3_vs",
];

/// What the product (the GL core's compile and link) gives for a pair.
/// No refused pair now; kept for a pair the path refuses again.
#[allow(dead_code)]
enum Product {
    /// Mesa's words, byte for byte.
    Equal,
    /// It compiles the pair, but not to Mesa's words.
    Differs,
}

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

/// The site stays pinned: LOWERED pairs are not refused at it.
#[test]
fn no_lowered_reference_is_refused_at_the_site() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the site:\n{}", bad.join("\n"));
}

/// A `deqp_sncm_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_sncm_", LOWERED, &[], path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
