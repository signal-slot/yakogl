// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) takes a `return` of the shader's own
//! function inside a loop, or in an `if` that returns on some paths only:
//! `nir_lower_returns`' full form (nir_lower_returns.c), which
//! `gl_nir_inline_functions` runs on each function before inlining it
//! (gl_nir_linker.c:142-151).
//!
//! GLSL IR keeps such a `return` (Mesa 26.2.1's `do_lower_jumps` lowers no
//! return, lower_jumps.cpp:287-297) and glsl_to_nir makes it a
//! `nir_jump_return`. `nir_lower_returns` then stores `true` in its
//! `return` variable where the jump was, breaks out of the loop the
//! return was in, breaks again after each inner loop that returned
//! (`if (return) break`), and puts what follows the outermost one in the
//! else branch of `if (return)` (`predicate_following`). The front end's
//! own flag form (lower.rs `lower_run`, the `ret` context) has that
//! structure already; the translation names its flag Mesa's `return`
//! variable, gives GLSL's passes the returns as returns and lowers them
//! as `nir_lower_returns` does after `do_lower_jumps`
//! (src/shaderc/online/nir/from_ir/cf.rs, `call_returns` and
//! `lower_returns`).
//!
//! Each fixture is a dEQP-GLES2 program the path refused before with "a
//! return inside a loop, or in an if that returns on some paths": it is
//! now the path's own and Mesa 26.2.1's in words, FAU words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_retloop/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_retloop/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_retloop
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_retloop/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_retloop");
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

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// Each fixture of `names` is the shader NIR path's (it refuses nothing of
/// it), and through the back end's entry points the program is byte-equal
/// to Mesa's words in every region, a kept loop's pass counter (the back
/// end's one deliberate deviation, src/shaderc/online/mali/snir/
/// loop_cap.rs) left out (`mali_ref::differences_but_cap`).
fn assert_taken_and_mesa(names: &[&str]) {
    let _one = serial();
    let mut bad = Vec::new();
    for name in names {
        let r = load(name);
        let v = path_verdict(&r.vs, &r.fs);
        if v != "ok" {
            bad.push(format!("{name}: refused on the shader NIR path: {v}"));
            continue;
        }
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences_but_cap(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}: differs from its reference:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the pair is refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `dEQP-GLES2.functional.shaders.return.return_in_{static,dynamic}_loop_
/// {always,never,dynamic}_{vertex,fragment}`: `getCoords()` returns from
/// inside a loop of a constant or a uniform bound, under `if (true)`,
/// `if (false)` (GLSL's do_if_simplification removes it with the return:
/// no `return` variable) or a varying's test.
#[test]
fn a_return_in_a_static_or_dynamic_loop() {
    assert_taken_and_mesa(&[
        "static_loop_always_fs",
        "static_loop_always_vs",
        "static_loop_never_fs",
        "static_loop_never_vs",
        "static_loop_dynamic_fs",
        "static_loop_dynamic_vs",
        "dynamic_loop_always_fs",
        "dynamic_loop_always_vs",
        "dynamic_loop_never_fs",
        "dynamic_loop_never_vs",
        "dynamic_loop_dynamic_fs",
        "dynamic_loop_dynamic_vs",
    ]);
}

/// `dEQP-GLES2.functional.shaders.return.return_in_infinite_loop_*`: the
/// loop's body is the return alone, its step a uniform's.
#[test]
fn a_return_in_an_infinite_loop() {
    assert_taken_and_mesa(&["infinite_loop_fs", "infinite_loop_vs"]);
}

/// `dEQP-GLES2.functional.shaders.functions.control_flow.return_in_loop_*`,
/// `return_in_loop_if_*` and `return_in_nested_loop_*`: a return as the
/// loop's body, two returns in an `if` and `else if` of a loop, and a
/// return in an inner loop (`if (return) break` after it) beside one in
/// the outer loop.
#[test]
fn a_return_in_a_function_s_loop() {
    assert_taken_and_mesa(&[
        "cf_return_in_loop_fs",
        "cf_return_in_loop_vs",
        "cf_return_in_loop_if_fs",
        "cf_return_in_loop_if_vs",
        "cf_return_in_nested_loop_fs",
        "cf_return_in_nested_loop_vs",
    ]);
}

/// `dEQP-GLES2.functional.shaders.functions.control_flow.
/// mixed_return_break_continue_*`: a return beside a `continue` (do_lower_
/// jumps' execute flag) and a `break` in one loop.
#[test]
fn a_return_beside_a_break_and_a_continue() {
    assert_taken_and_mesa(&["cf_mixed_return_break_continue_fs", "cf_mixed_return_break_continue_vs"]);
}

/// `dEQP-GLES2.functional.shaders.scoping.valid.local_variable_in_inner_
/// scope_hides_function_parameter_*`: `{ int x = 5; return inp + x - 5; }`,
/// a return in a block at the function's end, which GLSL IR has at the
/// end of the function: no `return` variable.
#[test]
fn a_return_in_a_block_at_the_function_s_end() {
    assert_taken_and_mesa(&["scope_hides_param_fs", "scope_hides_param_vs"]);
}
