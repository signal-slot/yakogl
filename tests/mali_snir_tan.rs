// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) builds a call to `tan` as Mesa's GLSL
//! compiler does: the body of builtin_functions.cpp's `_tan`,
//! `sin(theta) / cos(theta)`, each read of `theta` a copy of the argument
//! (snir/builtins.rs `Body::Tan`), which glsl_to_nir makes `fdiv(fsin(x),
//! fcos(x))`; the passes after (bifrost's `fdiv` and `fsin`/`fcos`
//! lowerings, the rules, the selection) are the path's own.
//!
//! Each program here is a dEQP-GLES2 fragment program whose first stop on
//! the path was `glsl_to_nir: a call to tan` (plan #494 item snir-tan, the
//! TAN class of snir-map-farith): the `operator.angle_and_trigonometry.tan`
//! cases of every precision and width and the `random.trigonometric`
//! programs that compile to Mesa's words once tan is built. The words and
//! facts are Mesa 26.2.1's (`tools/mali/testdata/<name>.expect.json`,
//! drawn by tools/mali/deqp_ref.sh through tools/mali/corpus_diff.py; the
//! FAU words are the product's record's, made after the path, so they are
//! not compared here). The path is reached through
//! `snir::product::compile_program`, whatever the old path does with the
//! program.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_tan
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs, each a reference pair (the case in the .license files).
const PROGRAMS: &[&str] = &[
    /* operator.angle_and_trigonometry.tan.<prec>_<type>_fragment */
    "deqp_snir_tan_op_lowp_float",
    "deqp_snir_tan_op_lowp_vec2",
    "deqp_snir_tan_op_lowp_vec3",
    "deqp_snir_tan_op_lowp_vec4",
    "deqp_snir_tan_op_mediump_float",
    "deqp_snir_tan_op_mediump_vec2",
    "deqp_snir_tan_op_mediump_vec3",
    "deqp_snir_tan_op_mediump_vec4",
    "deqp_snir_tan_op_highp_float",
    "deqp_snir_tan_op_highp_vec2",
    "deqp_snir_tan_op_highp_vec3",
    "deqp_snir_tan_op_highp_vec4",
    /* random.trigonometric.fragment.<n> */
    "deqp_snir_tan_rnd_trig1",
    "deqp_snir_tan_rnd_trig7",
    "deqp_snir_tan_rnd_trig14",
    "deqp_snir_tan_rnd_trig20",
    "deqp_snir_tan_rnd_trig46",
    "deqp_snir_tan_rnd_trig48",
    "deqp_snir_tan_rnd_trig53",
    "deqp_snir_tan_rnd_trig62",
    "deqp_snir_tan_rnd_trig66",
    "deqp_snir_tan_rnd_trig86",
    "deqp_snir_tan_rnd_trig89",
    "deqp_snir_tan_rnd_trig90",
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the FAU words are not compared: no rows */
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
fn each_tan_program_is_mesa_s_words_on_the_path() {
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

/// A tan of a computed vector at each precision is no longer refused by
/// its name (whatever later step may still stop the program).
#[test]
fn a_tan_of_a_computed_value_is_not_refused_by_name() {
    let _one = serial();
    const VS: &str =
        "attribute highp vec4 a_position;\nattribute highp vec4 a_coords;\nvarying mediump vec4 v_coords;\n\
                      void main() { gl_Position = a_position; v_coords = a_coords; }\n";
    for prec in ["lowp", "mediump", "highp"] {
        let fs = format!(
            "precision {prec} float;\nvarying mediump vec4 v_coords;\n\
             void main() {{ gl_FragColor = vec4(tan(v_coords.xyz * 0.5 + 0.25), 1.0); }}\n"
        );
        if let Err(e) = program(VS, &fs) {
            assert!(!e.contains("a call to tan"), "{prec}: {e}");
        }
    }
}
