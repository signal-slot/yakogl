// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A reduction (`Ball`, `Bany`) of no compare of its own (the shader NIR
//! path's refusal in from_ir/int_bool.rs `int_bool`, "a reduction (Ball,
//! Bany) of no compare of its own (not GLSL's == or !=)", at
//! snir/from_ir/int_bool.rs:237 when the references were drawn) on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md; the path's front half is the crate
//! yakogl-shaderc-nir, src/shaderc/online/nir/). The programs are the
//! `deqp_snse_*` references (tools/mali/testdata/<name>.expect.json, Mesa
//! 26.2.1's words drawn by `tools/mali/deqp_ref.sh --instrument shim`), each
//! a dEQP-GLES2 random conditionals or all-features program verbatim (the
//! case is named in each `.license`).
//!
//! The `==` or `!=` of vectors the site refused is, in each program, a value
//! GLSL drops: an expression statement (`exp(v) == m;`), or a compare in a
//! branch an `if` of a constant condition does not take. Its compare had no
//! use left, and the site refused it. int_bool now leaves a reduction GLSL
//! drops alone (`Chain::Dead`, the deqp_snsd_* lowering of the same site),
//! so no program of this file stops at the site any more.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words (the FAU
//!   words, which the product's record fills after the path, left out), and
//!   the product (the GL core's compile and link, `mali_ref::assert_matches`)
//!   is byte-equal to the reference in every region.
//! - every other `deqp_snse_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snse
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::product;

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_snse_cond_cb13",
    "deqp_snse_cond_cb43",
    "deqp_snse_cond_cb78",
    "deqp_snse_cond_cb86_vs",
    "deqp_snse_cond_fs13",
    "deqp_snse_cond_fs43",
    "deqp_snse_cond_fs78",
    "deqp_snse_cond_fs86",
    "deqp_snse_cond_fs94",
    /* a built-in's call inside an if's condition, two in one (cf.rs,
     * glcfif) */
    "deqp_snse_allf_fs66",
    "deqp_snse_cond_cb10_vs",
    "deqp_snse_cond_cb94",
];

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
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for &name in LOWERED {
        mali_ref::assert_matches(name);
    }
}

/// A `deqp_snse_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_snse_", LOWERED, &[], path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
