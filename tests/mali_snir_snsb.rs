// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The snsite-b refusal site ("a local read once, inside a built-in's
//! argument", the glsl_ir.rs graft site) on the Mali's shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/, issue
//! #11251, docs/notes/mali-shader-nir.md): `clamp`, `exp`, `log`, `mix`,
//! `pow`, `smoothstep` and `step` of vector locals (dEQP-GLES2
//! functional.shaders.builtin_functions.{exponential,common}.*). The
//! programs are the `deqp_snsb_*` references
//! (tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words). The
//! graft of tests/mali_snir_snir206.rs and tests/mali_snir_snir206b.rs
//! (glsl_ir.rs `grafts`) lowers them.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words.
//!
//! Every `deqp_snsb_*` reference on disk is in one of the two lists.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsb
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_snsb_clamp_mediump_vec4",
    "deqp_snsb_exp_highp_vec4",
    "deqp_snsb_exp_mediump_vec3",
    "deqp_snsb_log_highp_vec4",
    "deqp_snsb_mix_highp_vec3",
    "deqp_snsb_mix_lowp_vec4_float",
    "deqp_snsb_pow_highp_vec3",
    "deqp_snsb_smoothstep_lowp_vec4",
    "deqp_snsb_step_mediump_float_vec2",
];

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment. None is left.
const REFUSED: &[(&str, &str)] = &[];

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

#[test]
fn each_lowered_pair_matches_its_reference() {
    let _one = serial();
    for &name in LOWERED {
        mali_ref::assert_matches(name);
    }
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
fn every_reference_has_an_outcome_here() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("deqp_snsb_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        LOWERED.iter().map(|n| n.to_string()).chain(REFUSED.iter().map(|(n, _)| n.to_string())).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_snsb_* reference is in no list, or a listed one is not on disk");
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
