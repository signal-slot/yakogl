// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) takes a `return` before the end of
//! `main`: the front end keeps it in its branch (lower.rs, with the origin
//! table), the translation makes glsl_to_nir's `nir_jump_return` of it
//! (from_ir/cf.rs) and runs `nir_lower_returns` last, as
//! `gl_nir_inline_functions` does (src/shaderc/online/mali/snir/
//! lower_returns.rs). Each program here is a dEQP-GLES2
//! `shaders.return.output_write_*` program, and the path's words and
//! facts are Mesa 26.2.1's (the FAU words are the product's record's, made
//! after the path) (`tools/mali/testdata/<name>.expect.json`,
//! drawn by tools/mali/deqp_ref.sh). The old path compiles these programs
//! too, so the product keeps its own words for them; the path is reached
//! here through `snir::product::compile_program`.
//!
//! The returns the front end rewrites with its own flag (in a loop, in a
//! branch that returns on some paths only) stay refused by name, and so
//! does an `if` whose returning branch holds a nested return, which Mesa
//! predicates and the front end restructures another way.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_returns
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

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
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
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

/// A return in a loop of `main`, and one in a branch that returns on
/// some paths only: the front end's own flag, refused by the classifier.
#[test]
fn a_return_the_front_end_flags_is_refused_by_name() {
    let _one = serial();
    const FLAG: &str =
        "scope::owns: control flow: a return before the end of main in a loop or in a branch that returns on some \
         paths only";
    let in_loop = fs("    for (int i = 0; i < 2; i++) { if (v_coords.x > 0.0) return; gl_FragColor *= 0.5; }");
    assert_eq!(program(VS, &in_loop).err().as_deref(), Some(FLAG));
    let sometimes = fs("    if (v_coords.x > 0.0) { if (v_coords.y > 0.0) return; gl_FragColor *= 0.5; }\n    \
                        gl_FragColor *= 0.25;");
    assert_eq!(program(VS, &sometimes).err().as_deref(), Some(FLAG));
}

/// An `if` whose branch returns on every path through a nested `if`:
/// Mesa predicates what follows it on the `return` variable, the front end
/// moved it into the other branch; refused by name.
#[test]
fn a_nested_return_mesa_predicates_is_refused_by_name() {
    let _one = serial();
    let nested = fs("    if (v_coords.x > 0.0) { if (v_coords.y > 0.0) return; else return; }\n    \
                     gl_FragColor *= 0.25;");
    let got = program(VS, &nested).err().unwrap_or_default();
    assert!(got.starts_with("nir_lower_returns: an if whose branch returns after a nested return"), "{got}");
}
