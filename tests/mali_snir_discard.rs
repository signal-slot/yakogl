// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) on the dEQP-GLES2 `shaders.discard.*`
//! programs it refused at 45f9f772b. `discard` itself was already taken
//! (glsl_to_nir's `demote` / `demote_if`, `bi_discard_f32` /
//! `bi_discard_b32`, snir/select.rs); what kept these six programs out was
//! the place of the `discard`:
//!
//! - in an `if` whose condition reads a look-up,
//!   `if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard;` (in
//!   `main`, in a function, in a static or a dynamic loop): GLSL's inlining
//!   of the built-in leaves `texture2D_retval = <look-up>` before the `if`
//!   and the condition reads the variable; the translation now builds that
//!   statement for a look-up as it did for a float operation
//!   (from_ir/cf.rs `calls_in_conds`, `Tx::cond_retval`);
//! - `if (false) discard;` alone in a function: GLSL's
//!   do_if_simplification removes it before the inlining, so the call
//!   inlines nothing; a call body of which nothing is left is no longer
//!   refused (from_ir/cf.rs `group_calls`).
//!
//! Each program is Mesa 26.2.1's in words and facts (the FAU words are
//! the product's record's, made after the path), the kept loop of
//! `dynamic_loop_texture` without its pass counter
//! (`snir::loop_cap::without`, the back end's one deliberate deviation,
//! docs/notes/mali-loop-board-failures.md). The fixtures are
//! `tests/fixtures/mali_snir_discard/<name>.{vert,frag,expect.json}`: each
//! pair verbatim from the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml;
//! the case is named in its `.license`), each `expect.json` drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <out> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_discard
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::mali::snir::{loop_cap, product, PassError};

/// The six programs, by their dEQP-GLES2 `shaders.discard` case name.
const PROGRAMS: &[&str] = &[
    "basic_texture",
    "function_texture",
    "static_loop_texture",
    "dynamic_loop_texture",
    "function_static_loop_texture",
    "function_never",
];

/// Fixture `name` of `tests/fixtures/mali_snir_discard/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_discard");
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

/// The path's program of `vs` and `fs` (with the kept loops' pass counter
/// when `cap`), or its refusal's text.
fn program(vs: &str, fs: &str, cap: bool) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let compile = || product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a);
    let p = match if cap { compile() } else { loop_cap::without(compile) } {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the programs read no uniform but the sampler: no rows */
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

/// Every program is taken, with and without the loop cap, and without it
/// is Mesa's words.
#[test]
fn each_discard_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = load(name);
        if let Err(e) = program(&r.vs, &r.fs, true) {
            bad.push(format!("{name}: refused with the loop cap: {e}"));
        }
        match program(&r.vs, &r.fs, false) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path) */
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

/// A bool built-in read inside a discard's condition stays refused by name
/// (its `_retval` is not built).
#[test]
fn a_bool_built_in_in_a_discard_s_condition_is_refused_by_name() {
    let _one = serial();
    let fs =
        "uniform mediump float u;\nvarying mediump vec4 v_coords;\nvoid main() {\n    gl_FragColor = v_coords;\n    \
              if (!any(lessThan(v_coords.xy, vec2(u)))) discard;\n}\n";
    let got = program(VS, fs, true).err().unwrap_or_default();
    assert!(got.contains("a built-in's call of an int or a bool inside an if's condition"), "{got}");
}
