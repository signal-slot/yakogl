// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vector read or written at a run-time index on the Mali shader NIR
//! path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): the `indexing.vector_subscript.*_vertex`
//! programs of the posvaryres references that plan #494's item
//! snir-map-posvaryres found refused there (contract 1). The translation
//! builds the front end's lane selects (lower.rs `vector_lane_select` and
//! the lane write) as glsl_to_nir builds GLSL's `vector_extract` and
//! `vector_insert` (`nir_vector_extract`'s `ilt`/`bcsel` tree,
//! `nir_vector_insert`'s `bcsel(ieq(i, (0, 1, ..)), x, v)`;
//! src/shaderc/online/nir/from_ir/lanes.rs).
//!
//! Each entry is the dEQP pair of its `deqp_posvaryres_*` reference with
//! Mesa 26.2.1's words drawn again (`tools/mali/deqp_ref.sh --instrument
//! shim`) as `tools/mali/testdata/deqp_snir_vecidx_*`; the path, reached
//! through `snir::product::compile_program`, must give those words byte
//! for byte. The FAU words are the product's record's, made after the
//! path, so they are not compared here (as tests/mali_snir_posvaryres.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vec_idx
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Each program, without the `deqp_snir_vecidx_` prefix, and its dEQP-GLES2
/// case under `functional.shaders.indexing.vector_subscript.`.
const PROGRAMS: &[(&str, &str)] = &[
    ("vec2_direct", "vec2_dynamic_subscript_write_direct_read_vertex"),
    ("vec2_dyn", "vec2_dynamic_subscript_write_dynamic_subscript_read_vertex"),
    ("vec2_sloop", "vec2_dynamic_subscript_write_static_loop_subscript_read_vertex"),
    ("vec2_static", "vec2_dynamic_subscript_write_static_subscript_read_vertex"),
    ("vec3_comp", "vec3_dynamic_subscript_write_component_read_vertex"),
    ("vec3_direct", "vec3_dynamic_subscript_write_direct_read_vertex"),
    ("vec3_dyn", "vec3_dynamic_subscript_write_dynamic_subscript_read_vertex"),
    ("vec3_sloop", "vec3_dynamic_subscript_write_static_loop_subscript_read_vertex"),
    ("vec3_static", "vec3_dynamic_subscript_write_static_subscript_read_vertex"),
    ("vec4_comp", "vec4_dynamic_subscript_write_component_read_vertex"),
    ("vec4_direct", "vec4_dynamic_subscript_write_direct_read_vertex"),
    ("vec4_dyn", "vec4_dynamic_subscript_write_dynamic_subscript_read_vertex"),
    ("vec4_sloop", "vec4_dynamic_subscript_write_static_loop_subscript_read_vertex"),
    ("vec4_static", "vec4_dynamic_subscript_write_static_subscript_read_vertex"),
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
    for (name, case) in PROGRAMS {
        let r = mali_ref::Reference::load(&format!("deqp_snir_vecidx_{name}"));
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name} ({case}):\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name} ({case}): refused: {e}")),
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
