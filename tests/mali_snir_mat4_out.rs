// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A `mat4` varying output on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251).
//! `nir_lower_io_vars_to_temporaries` (snir/io_vs.rs
//! `lower_outputs_to_temporaries`) makes the output a temporary and copies
//! it to a new output at the end; `nir_split_var_copies` splits a matrix
//! copy as an array's (`split_deref_copy_instr`, an array wildcard) and
//! `nir_lower_var_copies` copies it column by column, each column its own
//! slot, as Mesa does.
//!
//! The programs are dEQP-GLES2's
//! `shaders.matrix.matrixcompmult.dynamic_<precision>_mat4_mat4_fragment`,
//! from the DEQP_ES2_PROGRAMS harvest: the vertex shader passes the
//! attribute `a_mat4` through a `mat4` varying and the fragment shader
//! takes `matrixCompMult` of it (tests/mali_snir_matcompmult.rs has the
//! other sizes and stages). Mesa 26.2.1's words are in
//! tools/mali/testdata/deqp_snir_mat4o_*.expect.json (tools/mali/deqp_ref.sh
//! --instrument shim, `--uniform-values`). Each compiles to Mesa's words on
//! the path itself (`product::compile_program`, the FAU words aside, which
//! the product's record fills) and in the product.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_mat4_out
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The references (`deqp_snir_mat4o_<name>`): `dyn_<precision>_mat4_fs` is
/// `matrix.matrixcompmult.dynamic_<precision>_mat4_mat4_fragment`.
const LOWERED: &[&str] =
    &["deqp_snir_mat4o_dyn_lp_mat4_fs", "deqp_snir_mat4o_dyn_mp_mat4_fs", "deqp_snir_mat4o_dyn_hp_mat4_fs"];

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
fn each_mat4_varying_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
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
