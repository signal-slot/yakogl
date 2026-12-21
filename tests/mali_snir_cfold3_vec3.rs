// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vec3 varying-array shapes of cfold3 on the Mali's shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251).
//! The old vertex walk refuses them (tests/mali_deqp_cfold3.rs); by the
//! owner's rule of 2026-12-20 the shape is lowered on this path only.
//!
//! The programs are dEQP-GLES2's `shaders.indexing` cases with a mediump
//! `vec3` computed from a highp attribute: Mesa loads the attribute as a v3,
//! narrows x and y with one V2F32_TO_V2F16 and the lone z lane with
//! `FADD.f32 .h0`, and packs the z products of two constants into one
//! `FMA.v2f16` whose FAU word holds both halves. `idx_vecsub_vec3_direct`
//! writes a lane at a loop index (`tmp[i] = coords.x`): the front end's
//! select is GLSL's `vector_insert` (ir.rs `Origin::LaneStore`), which the
//! translation makes `nir_vector_insert`'s `bcsel(ieq(i, (0, 1, 2)), x,
//! tmp)` and the loop's unrolling folds. Mesa 26.2.1's words are in
//! tools/mali/testdata/deqp_snir_cf3v3_*.expect.json (the cfold3 references,
//! tools/mali/deqp_ref.sh --instrument shim). Each compiles to Mesa's words
//! on the path itself (`product::compile_program`, the FAU words aside,
//! which the product's record fills) and in the product.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_cfold3_vec3
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The references (`deqp_snir_cf3v3_<name>`): `idx_tmp_vec3_dyn_dyn` is
/// `indexing.tmp_array.vec3_dynamic_loop_write_dynamic_read_vertex`,
/// `idx_varying_vec3_dyn_static` is
/// `indexing.varying_array.vec3_dynamic_loop_write_static_read` and
/// `idx_vecsub_vec3_direct` is
/// `indexing.vector_subscript.vec3_static_loop_subscript_write_direct_read_vertex`.
const LOWERED: &[&str] = &[
    "deqp_snir_cf3v3_idx_tmp_vec3_dyn_dyn",
    "deqp_snir_cf3v3_idx_varying_vec3_dyn_static",
    "deqp_snir_cf3v3_idx_vecsub_vec3_direct",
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
fn each_vec3_cfold3_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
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
