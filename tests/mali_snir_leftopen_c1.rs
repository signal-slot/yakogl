// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The left-open dEQP programs that the Mali shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251) already
//! compiles to Mesa's words (plan #494, snir-map-leftopen contract 1). The
//! old path's tests leave each of them open behind an `#[ignore]`:
//!
//! * `cf7m_mul_mat4_mat4_dyn_lp`: `matrix.mul.dynamic_lowp_mat4_mat4_fragment`,
//!   refused by the old path's colour-lane site (tests/mali_s3b_cf7m.rs
//!   `mul_mat4_mat4_dyn_lp`).
//! * `vminmax_<op>_<precision>_<shape>`:
//!   `operator.common_functions.<op>.<precision>_<shape>_vertex`; the old
//!   path's vector shapes differ (tests/mali_c1_vminmax.rs
//!   `the_vector_shapes_match_mesa`).
//! * `vredchain_rnd_conditionals_<stage>_<n>`:
//!   `random.conditionals.<stage>.<n>`; the old path differs outside the
//!   reduction chain on five of them (tests/mali_c1_vredchain.rs
//!   `the_other_random_programs_match_mesa`), vertex 20 and 88 are its
//!   equal ones. `combined.84` is not here: its words are Mesa's, but its
//!   vertex shader writes a flat varying, which `product::compile_program`
//!   still refuses ("the frame's provoking-vertex rule", plan item
//!   flat-vary-b).
//!
//! Each source is the dEQP-GLES2 text (VK-GL-CTS 93bca01) of the
//! reference it names in its `.license` file; Mesa 26.2.1's words are in
//! tools/mali/testdata/deqp_snir_lo1_*.expect.json (tools/mali/deqp_ref.sh
//! --instrument shim, `--uniform-values`). Each compiles to Mesa's words on
//! the path itself (`product::compile_program`, the FAU words aside, which
//! the product's record fills) and in the product.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_leftopen_c1
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The references (`deqp_snir_lo1_<name>`).
fn references() -> Vec<String> {
    let mut v = vec!["deqp_snir_lo1_cf7m_mul_mat4_mat4_dyn_lp".to_string()];
    for op in ["max", "min"] {
        v.push(format!("deqp_snir_lo1_vminmax_{op}_lowp_float"));
        for shape in ["vec2", "vec2_float", "vec3", "vec3_float", "vec4", "vec4_float"] {
            v.push(format!("deqp_snir_lo1_vminmax_{op}_mediump_{shape}"));
        }
    }
    for n in ["vertex_5", "vertex_15", "vertex_17", "vertex_20", "vertex_44", "vertex_88", "combined_59"] {
        v.push(format!("deqp_snir_lo1_vredchain_rnd_conditionals_{n}"));
    }
    v
}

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
fn each_left_open_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in references() {
        match path_differences(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
