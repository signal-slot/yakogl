// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex mediump `atan` and `atan(y, x)` (dEQP-GLES2
//! functional.shaders.operator.angle_and_trigonometry.{atan,atan2}.
//! mediump_*_vertex; the lowp cases share Mesa's words) on the Mali's
//! shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The programs are the references the old
//! path's tests hold refused (tests/mali_vs_fma_atan.rs `FP16`,
//! tests/mali_deqp_fmavs.rs `atan_mediump_float`,
//! tests/mali_deqp_fmavs_trig.rs), Mesa 26.2.1's words
//! (tools/mali/testdata/<name>.expect.json).
//!
//! Mesa's `nir_atan` ends in `nir_copysign`: the operand's sign bit and
//! the polynomial's magnitude, each an `iand` with a mask, joined by an
//! `ior`. Of a mediump vector they are 16-bit pairs after
//! `nir_lower_alu_width` (`bi_vectorize_filter` keeps two 16-bit lanes
//! together), which `bi_emit_alu` selects as `LSHIFT_AND.v2i16` and
//! `LSHIFT_OR.v2i16` of whole words (bifrost_compile.c:3375-3385). The
//! selection had those rows for one lane only (snir/rows.rs; emit.rs
//! `NIR_ROWS`), so every vector `atan` stopped at `bi_emit_alu: iand`.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words. These are the `atan(y, x)`
//!   programs: the front end's shader NIR has no translation of Mesa's
//!   `atan(y, x)` body at 16 bits (src/shaderc/online/nir/from_ir/call.rs,
//!   "a call to a built-in of an overload whose Mesa body is not
//!   translated").
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_atanmp
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* one lane: the rows of one 16-bit lane (`LSHIFT_AND.v2i16 a.h00`) */
    "deqp_fmavs_atan_mediump_float",
    /* a pair, a pair and a lone lane, two pairs: `LSHIFT_AND.v2i16` and
     * `LSHIFT_OR.v2i16` of whole words */
    "deqp_fmavs2_trig_atan_mediump_vec2",
    "deqp_fmavs2_trig_atan_mediump_vec3",
    "deqp_fmavs2_trig_atan_mediump_vec4",
    "deqp_fmares2_k11_atan_mediump_vec4",
    "deqp_kfold_k5_atan_mediump_vec2_vs",
    "deqp_snbody_atan_vs_mediump_vec4",
];

/// The old path's arithmetic gap (the vertex walk), the refusal a program
/// the shader NIR path does not take keeps.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The programs still refused, each with the product's gap: `atan(y, x)`
/// of mediump operands, whose body the front end's shader NIR does not
/// translate (from_ir/call.rs).
const REFUSED: &[(&str, &str)] = &[
    ("deqp_fmavs2_trig_atan2_mediump_float", ARITH),
    ("deqp_fmavs2_trig_atan2_mediump_vec2", ARITH),
    ("deqp_fmavs2_trig_atan2_mediump_vec3", ARITH),
    ("deqp_fmavs2_trig_atan2_mediump_vec4", ARITH),
    ("deqp_fmares2_k11_atan2_mediump_vec3", ARITH),
    ("deqp_kfold_k5_atan2_mediump_vs", ARITH),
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
