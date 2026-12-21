// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) builds a call to `tan` as Mesa's body:
//! `sin(theta) / cos(theta)` (builtin_functions.cpp:6511-6519), which
//! glsl_to_nir makes an `fdiv` of `fsin` and `fcos`, each reading its own
//! copy of the argument's expression (src/shaderc/online/mali/snir/
//! builtins.rs, `Body::Tan`). Each program here is a dEQP-GLES2 fragment
//! program, `shaders.operator.angle_and_trigonometry.tan.*_fragment` or
//! `shaders.random.trigonometric.fragment.*`, and the path's words and
//! facts are Mesa 26.2.1's (the FAU words are the product's record's, made
//! after the path) (`tools/mali/testdata/<name>.expect.json`, drawn by
//! the gather and ref stages of tools/mali/corpus_diff.py). The path is
//! reached here through `snir::product::compile_program`.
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

/// The dEQP-GLES2 programs that call `tan`, each a reference pair.
const PROGRAMS: &[&str] = &[
    /* shaders.operator.angle_and_trigonometry.tan.<prec>_<type>_fragment:
     * `tan` of a varying at each precision and width */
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
    /* shaders.random.trigonometric.fragment.<n>: `tan` among the other
     * trigonometric built-ins, of computed arguments */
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
    /* the uniform rows are the record's, like the FAU words: none here */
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
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path), not the
                 * path's: every other difference */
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

const VS: &str = "attribute highp vec4 a_position;\nattribute highp vec4 a_coords;\nvarying mediump vec4 v_coords;\n\
                  void main() { gl_Position = a_position; v_coords = a_coords; }\n";

/// A computed `tan` at each precision is built, not refused by the
/// built-in's name.
#[test]
fn a_computed_tan_is_not_refused_by_name() {
    let _one = serial();
    for prec in ["lowp", "mediump", "highp"] {
        let fs = format!(
            "precision {prec} float;\nvarying mediump vec4 v_coords;\n\
             void main() {{ {prec} vec4 x = v_coords * 0.5; gl_FragColor = tan(x); }}\n"
        );
        if let Err(e) = program(VS, &fs) {
            assert!(!e.contains("a call to tan"), "{prec}: {e}");
        }
    }
}
