// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) takes a `return` before the end of
//! `main`: the front end keeps it where it stands (lower.rs, with the
//! origin table), and the translation lowers it as `nir_lower_returns`
//! does (from_ir/cf.rs `lower_returns`). Each program here is a dEQP-GLES2
//! `shaders.return.output_write_*` program, and the path's words and
//! facts are Mesa 26.2.1's (the FAU words are the product's record's, made
//! after the path) (`tools/mali/testdata/<name>.expect.json`,
//! drawn by tools/mali/deqp_ref.sh). The old path compiles these programs
//! too, so the product keeps its own words for them; the path is reached
//! here through `snir::product::compile_program`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_returns
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The dEQP-GLES2 `shaders.return` programs, each a reference pair.
const PROGRAMS: &[&str] = &[
    /* output_write_dynamic_fragment: `if (v.x+v.y >= 0.0) return;`, the
     * colour after it into the else branch, `return` false and true */
    "deqp_opform_ret_dynamic",
    /* output_write_never_fragment: `if (false) return;` goes with GLSL's
     * do_if_simplification */
    "deqp_opform_ret_never",
    /* output_write_always_fragment: `if (true) return;` is the return at
     * the end, which do_lower_jumps removes with what follows it */
    "deqp_snirret_always_fs",
    /* the vertex shaders of the same three */
    "deqp_snirret_dynamic_vs",
    "deqp_snirret_never_vs",
    "deqp_snirret_always_vs",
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
    /* no program here reads a uniform: no rows */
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
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

#[test]
fn each_return_program_is_mesa_s_words_on_the_path() {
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

fn fs(body: &str) -> String {
    format!("varying mediump vec4 v_coords;\nvoid main() {{\n    gl_FragColor = v_coords;\n{body}\n}}\n")
}

/// A return in a loop of `main`, in a branch that returns on some paths
/// only, and in both branches of a nested `if`, are in the class (their
/// words against Mesa's, on arch 7 and arch 10: tools/mali/testdata/v7/returns).
#[test]
fn a_return_anywhere_in_main_is_taken() {
    let _one = serial();
    for body in [
        "    for (int i = 0; i < 2; i++) { if (v_coords.x > 0.0) return; gl_FragColor *= 0.5; }",
        "    if (v_coords.x > 0.0) { if (v_coords.y > 0.0) return; gl_FragColor *= 0.5; }\n    gl_FragColor *= 0.25;",
        "    if (v_coords.x > 0.0) { if (v_coords.y > 0.0) return; else return; }\n    gl_FragColor *= 0.25;",
    ] {
        assert_eq!(program(VS, &fs(body)).err(), None, "{body}");
    }
}

/// A call whose body has no instruction (`e`) starts and ends where its
/// caller's body ends when it is the last call of it: that closing mark is
/// not the empty body's opening one, and the caller's `return` or
/// `continue` after the outer call stays a jump. Each program is the words
/// of the same program without the calls.
#[test]
fn an_empty_body_s_call_last_in_a_callee_keeps_the_caller_s_jumps() {
    let _one = serial();
    let code = |fs: &str| program(VS, fs).unwrap_or_else(|e| panic!("{e}: {fs}")).fs.code;
    let calls = "void e(float a) {}\n\
                 void f() { if (v_coords.x > 0.5) return; gl_FragColor *= 2.0; e(v_coords.z * 2.0); }\n\
                 void g() { f(); }\n";
    let inlined = "if (!(v_coords.x > 0.5)) gl_FragColor *= 2.0;";
    let head = "precision mediump float;\nvarying mediump vec4 v_coords;\nuniform vec4 u;\n";
    for main in [
        "if (v_coords.y > 0.5) { CALL return; }\n    gl_FragColor *= 3.0;",
        "for (int i = 0; i < 2; i++) { if (v_coords.y > 0.5) { CALL continue; } gl_FragColor *= 3.0; }",
    ] {
        let main = format!("void main() {{\n    gl_FragColor = u;\n    {main}\n}}\n");
        let with = format!("{head}{calls}{}", main.replace("CALL", "g();"));
        let without = format!("{head}{}", main.replace("CALL", inlined));
        assert_eq!(code(&with), code(&without), "{with}");
    }
}

/// tools/mali/testdata/v7/returns, whose words for the G310 are in
/// tools/mali/testdata/g310/returns: returns of `main` and of functions, in
/// loops, in nested branches and beside each other.
#[test]
fn returns_before_the_end_are_mesa_s() {
    crate::compare_order::programs_are_mesa_s("returns");
}
