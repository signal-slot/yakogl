// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The posvaryres programs of the Mali shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md) that
//! plan #494's item snir-map-posvaryres found Mesa-equal while
//! tests/mali_deqp_posvaryres.rs still lists them as `DIFFERS` (the old
//! path's words). Each entry is a copy of its `deqp_posvaryres_*` reference
//! (Mesa's words) as `tools/mali/testdata/deqp_snir_pvr_*`; the path, reached
//! through `snir::product::compile_program`, must give those words byte for
//! byte. The FAU words are the product's record's, made after the path, so
//! they are not compared here (as tests/mali_snir_invtrig.rs). Includes
//! var_vec3_static, whose `DIFFERS` entry is stale.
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
/// Each program, without the `deqp_snir_pvr_` prefix.
const PROGRAMS: &[&str] = &[
    "mat2_dyn",
    "mat2_sloop",
    "mat3_dyn",
    "mat3_sloop",
    "mat3_static",
    "mat4_dyn",
    "mat4_sloop",
    "mat4_static",
    "tmp_float_dyn",
    "tmp_float_sloop",
    "tmp_float_static",
    "tmp_vec2_dyn",
    "tmp_vec2_sloop",
    "tmp_vec2_static",
    "tmp_vec3_dyn",
    "tmp_vec3_sloop",
    "tmp_vec3_static",
    "tmp_vec4_dyn",
    "tmp_vec4_sloop",
    "var_vec3_static",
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
        let r = mali_ref::Reference::load(&format!("deqp_snir_pvr_{name}"));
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
