// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `shaders.random.conditionals.combined.15` (dEQP-GLES2) on the Mali's
//! shader NIR path (feature `mali-shader-nir`, src/shaderc/online/mali/snir/,
//! issue #11251, docs/notes/mali-shader-nir.md).
//!
//! The old fragment walk refuses the program at `f != float(b)`: a mediump
//! uniform lane against the constant 1.0 the link folds for the varying
//! `b` (the `fne_mixed`/`fne_lane` arms of nir_fs/instr_builtin.rs; the old
//! path's test is tests/mali_deqp_vconst_varying.rs). Mesa compiles it as
//! `FCMP_OR.v2f16.ne` of the uniform's FAU half against the constant's
//! FAU half. The owner's rule of 2026-12-20 leaves the old walk as it is.
//! The shader NIR path already selects that compare (an `fneu` of two
//! fp16 sources, one a uniform's FAU half, one a constant's), so the
//! program is Mesa's words there with no lowering of its own; this test
//! pins it, the path's words and the product's (the GL core's compile and
//! link under `mali-shader-nir`, `mali_ref::outcome`).
//!
//! The reference `deqp_snir_comb15_cc` (tools/mali/testdata/, Mesa 26.2.1's
//! G610 drm-shim, `--uniform-values`) was drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_comb15_cc --instrument shim`
//! from the sources of the program set of tools/cts/deqp-es2-programs.sh.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_comb15
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const NAME: &str = "deqp_snir_comb15_cc";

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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn conditionals_combined_15_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let r = mali_ref::Reference::load(NAME);
    let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: the path refuses: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{NAME}: the path differs:\n  {}", d.join("\n  "));
}

#[test]
fn conditionals_combined_15_is_mesa_s_words_in_the_product() {
    let _one = serial();
    match mali_ref::outcome(NAME) {
        Ok(d) => assert!(d.is_empty(), "{NAME}: the product differs:\n  {}", d.join("\n  ")),
        Err(e) => panic!("{NAME}: the product refuses: {e}"),
    }
}
