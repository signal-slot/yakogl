// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The mediump vertex `atan` and `atan(y, x)` on the Mali's shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The old vertex walk refuses them: Mesa
//! builds them at 16 bits, two lanes at a time (`FMA.v2f16`, `FRCP.f16`,
//! `MUX.v2i16`). The programs are the committed references of
//! tests/mali_vs_fma_atan.rs, tests/mali_deqp_fmavs.rs,
//! tests/mali_deqp_fmavs_trig.rs, tests/mali_deqp_fmares2.rs and
//! tests/mali_deqp_kfold.rs (tools/mali/testdata/<name>.expect.json, Mesa
//! 26.2.1's words); those tests pin the old path and stay as they are.
//!
//! What the path does as Mesa does:
//!
//! - `atan(x)` is glsl_to_nir's `nir_atan` and `atan(y, x)` its
//!   `nir_atan2` (nir/builtins/atan.rs), the latter's operations each
//!   preserving signed zeros and infinities, the nested `nir_atan` too, at
//!   the lowered copy's 16 bits.
//! - A local read once inside a built-in's argument (`mediump float in0 =
//!   a_in0.z; res = atan(in0);`) is grafted into the body, as GLSL's
//!   `do_tree_grafting` does after `lower_builtins` inlined it
//!   (nir/from_ir/glsl_ir.rs `grafts`).
//! - `nir_copysign`'s `iand` and `ior` of a 16-bit pair select
//!   `LSHIFT_AND.v2i16` and `LSHIFT_OR.v2i16` of whole pairs
//!   (mali/snir/rows.rs, mali/emit.rs `emit_nir`).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words.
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
    /* `atan(x)`: nir_atan at 16 bits, the argument a grafted local */
    "deqp_fmavs_atan_mediump_float",
    "deqp_fmavs2_trig_atan_mediump_vec2",
    "deqp_fmavs2_trig_atan_mediump_vec3",
    "deqp_fmavs2_trig_atan_mediump_vec4",
    "deqp_fmares2_k11_atan_mediump_vec4",
    "deqp_kfold_k5_atan_mediump_vec2_vs",
    /* `atan(y, x)` of floats: nir_atan2 at 16 bits */
    "deqp_fmavs2_trig_atan2_mediump_float",
    "deqp_kfold_k5_atan2_mediump_vs",
];

/// The product's gap of each program still refused (the old vertex walk's).
const ARITH: &str =
    "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* the path: va_lower_isel's `CSEL.v2u16` of a 16-bit `bcsel` of a
     * pair (nir_atan2's selects), which the BIR does not have (mali/opt.rs
     * `lower_isel`) */
    ("deqp_fmavs2_trig_atan2_mediump_vec2", ARITH),
    ("deqp_fmavs2_trig_atan2_mediump_vec3", ARITH),
    ("deqp_fmavs2_trig_atan2_mediump_vec4", ARITH),
    ("deqp_fmares2_k11_atan2_mediump_vec3", ARITH),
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
