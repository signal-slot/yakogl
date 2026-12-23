// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `degrees` and `radians` of the OK3572-C S2 not-pass cases on the Mali
//! shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md; plan #494, item snir-degrad, group G5 of
//! snir-map-s2). GLSL's built-ins are a multiply by a constant
//! (builtin_functions.cpp `_radians`, `_degrees`), which the front end
//! builds as Mesa's body (src/shaderc/online/nir/builtins/radians.rs,
//! degrees.rs; commit 0cf870c93). [`G5`] holds every case of
//! `shaders.operator.angle_and_trigonometry.{degrees,radians}.*` that the
//! OK3572-C did not pass at 02d37ba7 (the not-pass rows of
//! tools/cts/log/*-ok3572-gles2-S2*-02d37ba7/cases.tsv), each with the
//! reference pair of tests/mali_snir_mathfn.rs that is its dEQP program
//! (the same vertex and fragment text as the harvest's program, Mesa
//! 26.2.1's words). tests/mali_snir_mathfn.rs checks that the path takes
//! each program and that the product's entry points give Mesa's words;
//! this test checks the path's own words, from
//! `snir::product::compile_program`, byte for byte in every region. The
//! FAU words are the product's record's, made after the path, so they are
//! not compared here (as tests/mali_snir_returns.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_degrad
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The G5 cases (dEQP-GLES2.functional.shaders.operator.
/// angle_and_trigonometry.<case>), each with its fixture of
/// tests/fixtures/mali_snir_mathfn/ and the harvest's program id.
const G5: &[(&str, &str)] = &[
    /* 5d2d3283788a7817 */
    ("degrees.highp_float_fragment", "degrees_highp_float_fragment"),
    /* 753b5f75efd2c9a2 */
    ("degrees.mediump_float_vertex", "degrees_mediump_float_vertex"),
    /* 5a65a1f32b48659a */
    ("degrees.mediump_vec2_vertex", "degrees_mediump_vec2_vertex"),
    /* 75f41c82dee22072 */
    ("degrees.mediump_vec3_fragment", "degrees_mediump_vec3_fragment"),
    /* 096d57f13be939a0 */
    ("degrees.mediump_vec4_vertex", "degrees_mediump_vec4_vertex"),
    /* cf5c6e6c92a6ccb9 */
    ("radians.highp_float_fragment", "radians_highp_float_fragment"),
    /* 9cbe367df535ecac */
    ("radians.mediump_float_vertex", "radians_mediump_float_vertex"),
    /* e1cb24c9eae6ab63 */
    ("radians.mediump_vec2_vertex", "radians_mediump_vec2_vertex"),
    /* 09dfc99a03e15092 */
    ("radians.mediump_vec3_fragment", "radians_mediump_vec3_fragment"),
    /* 397d95239ed21a3b */
    ("radians.mediump_vec4_vertex", "radians_mediump_vec4_vertex"),
];

/// Fixture `name` of tests/fixtures/mali_snir_mathfn/.
fn load(name: &str) -> mali_ref::Reference {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_mathfn");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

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
fn each_g5_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for (case, name) in G5 {
        let r = load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{case} ({name}):\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{case} ({name}): refused: {e}")),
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
