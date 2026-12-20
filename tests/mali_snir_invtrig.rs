// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment asin and acos of the Mali shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md): GLSL's
//! `ir_unop_asin` and `ir_unop_acos`, which glsl_to_nir makes with Mesa's
//! `nir_asin` and `nir_acos` (snir/builtins/asin.rs, acos.rs; plan #494,
//! item snir-invtrig, measured with tools/mali/snir_deqp.py). Each entry is
//! a reference pair under `tools/mali/testdata/deqp_snir_invtrig_*`
//! (Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh): the dEQP-GLES2
//! programs whose first stop on the path was a call to asin and that the
//! path now compiles to Mesa's words (the harvest's program id), and shape
//! pairs of highp and mediump asin and acos of a varying (`shape_*`: a
//! mediump call is the 32-bit body between `f2f32` and `f2f16`). The path,
//! reached through `snir::product::compile_program`, must give those words
//! byte for byte. The FAU words are the product's record's, made after the
//! path, so they are not compared here (as tests/mali_snir_returns.rs).
//! This pins what the path does; it moves no class of snir/scope.rs.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_invtrig
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};
/// Each program, with the case that names it in the harvest and whether the
/// old path compiles it today, then the shape pairs.
const PROGRAMS: &[&str] = &[
    /* shaders.random.trigonometric.fragment.28 (old path: refused) */
    "deqp_snir_invtrig_770d3f23ca85471b",
    /* shaders.random.trigonometric.fragment.32 (old path: refused) */
    "deqp_snir_invtrig_f1dc19f45dceb376",
    /* shaders.random.trigonometric.fragment.36 (old path: compiles) */
    "deqp_snir_invtrig_1ddc1f7e3c8bc54b",
    /* shaders.random.trigonometric.fragment.40 (old path: refused) */
    "deqp_snir_invtrig_a3d6d2686b569d76",
    /* shaders.random.trigonometric.fragment.5 (old path: refused) */
    "deqp_snir_invtrig_822d77586f03705a",
    /* shaders.random.trigonometric.fragment.61 (old path: refused) */
    "deqp_snir_invtrig_075f9e76576dc4c7",
    /* shaders.random.trigonometric.fragment.64 (old path: refused) */
    "deqp_snir_invtrig_ccd8040d5cc5e83e",
    /* shaders.random.trigonometric.fragment.74 (old path: refused) */
    "deqp_snir_invtrig_fe7c12c56e98f5b1",
    /* shaders.random.trigonometric.fragment.93 (old path: refused) */
    "deqp_snir_invtrig_26d6c5dac01d7c93",
    /* asin_highp of a varying */
    "deqp_snir_invtrig_shape_asin_highp",
    /* asin_mediump of a varying */
    "deqp_snir_invtrig_shape_asin_mediump",
    /* acos_highp of a varying */
    "deqp_snir_invtrig_shape_acos_highp",
    /* acos_mediump of a varying */
    "deqp_snir_invtrig_shape_acos_mediump",
];
/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("keep");
    let mut buf = vec![0u8; 16 << 20];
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
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}
