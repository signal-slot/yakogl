// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two or more fragment float `!=` compares of computed fp16 lanes in one
//! colour vector, on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md); plan #494 item snir-fne-order, after
//! the read-only item site-fne-order.
//!
//! The old fragment walk (nir_fs/) places each compare at its own lane's
//! IR statement, so it emits FADD, FCMP, FADD, FCMP where Mesa emits every
//! lane's operand first and then the compares in lane order
//! (`nir_opt_move` with `nir_move_comparisons` sinks each `fneu` to its
//! `bcsel`); tests/mali_deqp_fne_computed.rs holds that case as DIFFERS.
//! The owner's rule of 2026-12-20 leaves the old walk as it is. The shader
//! NIR path runs Mesa's NIR order, so these programs are Mesa's words there
//! with no lowering of their own; this test pins that, the path's words
//! and the product's (the GL core's compile and link under
//! `mali-shader-nir`, `mali_ref::outcome`).
//!
//! The references (tools/mali/testdata/, Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`) were drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/<name> --instrument shim`
//! from hand-written pairs:
//!
//! - `deqp_snir_fneord_swapped`: `vec4(-1.5 != a - b, c != a * 2.0, 0.0,
//!   1.0)`, the pair of `deqp_fne_comp_swapped`: two FADD.v2f16, then two
//!   FCMP_OR.v2f16.ne.
//! - `deqp_snir_fneord_three`: a third lane `0.25 != a + b`: three
//!   FADD.v2f16, then three compares in lane order.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fne_order
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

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

fn on_the_path(name: &str) {
    let _one = serial();
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
}

fn in_the_product(name: &str) {
    let _one = serial();
    match mali_ref::outcome(name) {
        Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
        Err(e) => panic!("{name}: the product refuses: {e}"),
    }
}

#[test]
fn two_compares_are_mesa_s_words_on_the_path() {
    on_the_path("deqp_snir_fneord_swapped");
}

#[test]
fn two_compares_are_mesa_s_words_in_the_product() {
    in_the_product("deqp_snir_fneord_swapped");
}

#[test]
fn three_compares_are_mesa_s_words_on_the_path() {
    on_the_path("deqp_snir_fneord_three");
}

#[test]
fn three_compares_are_mesa_s_words_in_the_product() {
    in_the_product("deqp_snir_fneord_three");
}
