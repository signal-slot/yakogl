// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! loops whose body ends in a `break`: the dEQP-GLES2
//! `shaders.loops.*_iterations.unconditional_break_*` and
//! `*.infinite_with_unconditional_break_{first,last}_*` programs, a `for`,
//! `while` or `do`-`while` loop at a constant, uniform or dynamic iteration
//! count whose body ends in a `break` (after GLSL's `do_lower_jumps`).
//!
//! glsl_to_nir gives the loop a continue construct and
//! `nir_lower_continue_constructs` (glsl_to_nir.cpp:192) simplifies it: the
//! jump flag of `nir_simplify_loop`, stored `false` at the head of the body
//! and never read, and the continue construct deleted with its
//! instructions (a `for` loop's step, a `do`-`while` loop's test), since
//! its block has no predecessor (src/shaderc/online/nir/from_ir/
//! loop_jumps.rs). The translation refused both shapes by name before
//! ("a loop whose body ends in a break ...").
//!
//! Each program is the path's own (`product::compile_program` refuses
//! nothing of it) and Mesa 26.2.1's in words, FAU words and facts: without
//! a kept loop's pass counter (`mali_ref::route_without_loop_cap`)
//! byte-equal to the reference, and the product's program equal to it but
//! for that counter (`mali_ref::differences_but_cap`; the counter is the
//! back end's one deliberate deviation, docs/notes/mali-loop-board-
//! failures.md).
//!
//! The fixtures are `tests/fixtures/mali_snir_loopbrk/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_loopbrk/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_loopbrk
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

/// Fixture `name` of `tests/fixtures/mali_snir_loopbrk/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_loopbrk");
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

/// Fixture `name` is the shader NIR path's, Mesa's words without the loop
/// cap, and the product's program Mesa's but for the cap's counter.
fn assert_taken_and_mesa(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_but_cap(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference but for the loop cap:\n{}", d.join("\n"));
}

/// One test of each loop kind and iteration count, both stages and every
/// shape of the family.
macro_rules! programs {
    ($($test:ident: $name:literal;)*) => {
        $(
            #[test]
            fn $test() {
                assert_taken_and_mesa(concat!($name, "_vs"));
                assert_taken_and_mesa(concat!($name, "_fs"));
            }
        )*
    };
}

programs! {
    /* `for (...) { res = res.yzwx; break; }`: the step goes with the
     * continue construct */
    for_constant_unconditional_break: "for_constant_brk";
    for_uniform_unconditional_break: "for_uniform_brk";
    for_dynamic_unconditional_break: "for_dynamic_brk";
    /* `for (;;) { if (i == n) break; ...; break; }` and the like */
    for_constant_infinite_with_unconditional_break_first: "for_constant_inf_brk_first";
    for_constant_infinite_with_unconditional_break_last: "for_constant_inf_brk_last";
    for_dynamic_infinite_with_unconditional_break_first: "for_dynamic_inf_brk_first";
    for_dynamic_infinite_with_unconditional_break_last: "for_dynamic_inf_brk_last";
    /* `while`: no continue instructions */
    while_constant_unconditional_break: "while_constant_brk";
    while_uniform_unconditional_break: "while_uniform_brk";
    while_dynamic_unconditional_break: "while_dynamic_brk";
    while_constant_infinite_with_unconditional_break_first: "while_constant_inf_brk_first";
    while_constant_infinite_with_unconditional_break_last: "while_constant_inf_brk_last";
    while_dynamic_infinite_with_unconditional_break_first: "while_dynamic_inf_brk_first";
    while_dynamic_infinite_with_unconditional_break_last: "while_dynamic_inf_brk_last";
    /* `do`-`while`: the test goes with the continue construct */
    do_while_constant_unconditional_break: "do_while_constant_brk";
    do_while_uniform_unconditional_break: "do_while_uniform_brk";
    do_while_dynamic_unconditional_break: "do_while_dynamic_brk";
    do_while_constant_infinite_with_unconditional_break_first: "do_while_constant_inf_brk_first";
    do_while_constant_infinite_with_unconditional_break_last: "do_while_constant_inf_brk_last";
    do_while_dynamic_infinite_with_unconditional_break_first: "do_while_dynamic_inf_brk_first";
    do_while_dynamic_infinite_with_unconditional_break_last: "do_while_dynamic_inf_brk_last";
}
