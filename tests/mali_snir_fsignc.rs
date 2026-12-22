// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Highp `asin` of vertex vectors with constant lanes (the
//! `deqp_fsignc_*` references, tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words; the old walk refuses them as arithmetic it does not
//! lower) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The path takes `asin` as glsl_to_nir does (snir/builtins/asin.rs,
//! `Body::Asin`: GLSL's `ir_unop_asin`, made with `nir_asin`'s
//! `build_asin(x, true)`, nir_builtin_builder.c:184-237; a mediump one
//! through `f2f32` and `f2f16`).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`PATH_ONLY`]: the path gives Mesa's words; the product does not
//!   reach the path yet (its classifier, snir/scope.rs, refuses the
//!   stage) and refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure).
//! - [`REFUSED`]: the product refuses the program at the gap it names; the
//!   path refuses it at a step of its own, or, when it compiles the
//!   program, gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fsignc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_fsignc_trig_vertex_5",
    "deqp_fsignc_trig_vertex_61",
    "deqp_fsignc_trig_vertex_74",
    "deqp_fsignc_trig_vertex_93",
    "deqp_fsignc_allf_vertex_83",
];

/// The product's gap of each program it still refuses (the old walk's).
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The programs the path compiles to Mesa's words while the product
/// refuses them, each with the product's gap; why the product does not
/// take the path, when the test was written, in the comment.
const PATH_ONLY: &[(&str, &str)] = &[
    /* scope::owns: a read of the local v_color has no precision class
     * (Prec::Unknown) */
    ("deqp_fsignc_trig_vertex_64", ARITH),
    /* a flat varying: the path gives Mesa's words (compile_program takes
     * it since flat-vary-b); the product's old walk still refuses it */
    ("deqp_fsignc_trig_vertex_28", ARITH),
];

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* the path: a call to tan (Mesa's body is not translated yet) */
    ("deqp_fsignc_trig_vertex_26", ARITH),
    /* the path: a grafted right-hand side with a shared value */
    ("deqp_fsignc_trig_vertex_51", ARITH),
    /* the path: glsl_const, a folded constant read through a swizzle */
    ("deqp_fsignc_allf_vertex_26", ARITH),
    /* the path: a call to tan */
    ("deqp_fsignc_allf_vertex_28", ARITH),
    /* the path: glsl_const, a folded constant read through a swizzle */
    ("deqp_fsignc_allf_vertex_58", ARITH),
    /* the path: a call to tan */
    ("deqp_fsignc_allf_vertex_93", ARITH),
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
fn each_refused_pair_stays_at_a_gap_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in REFUSED {
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
        match path_differences(name) {
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
