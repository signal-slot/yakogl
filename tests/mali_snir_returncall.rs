// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on functions that
//! return a call as it is: `return g(x);` of a function of the shader's own,
//! where the front end has one value for both calls and Mesa a `<name>_retval`
//! for each, and `return clamp(...);` before the function's end, where the
//! built-in's `<b>_retval` is stored before the result slot
//! (src/shaderc/online/nir/from_ir/user_calls.rs `returned_call`,
//! `bare_retval`). FemtoVG's fragment shader, with which Slint draws, has
//! both. The path is the only one of an arch-7 Mali.
//!
//! Each `tests/fixtures/mali_snir_returncall/<name>.expect.json` is Mesa
//! 26.2.1's, drawn with `tools/mali/deqp_ref.sh <vert> <frag> <out>
//! --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_snir_returncall
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_returncall/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_returncall");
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

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// through the back end's entry points the program is byte-equal to Mesa's
/// words in every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(&r, &pair);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// `return dither(mix(...));`: a vec4 constructor's value through two
/// functions.
#[test]
fn a_vector_returned_through_two_functions() {
    assert_taken_and_mesa("returncall_vec4");
}

/// Three functions deep, and the innermost also called by itself.
#[test]
fn a_value_returned_through_three_functions() {
    assert_taken_and_mesa("returncall_chain");
}

/// The function returned from has a return before its end.
#[test]
fn a_call_with_an_early_return_returned() {
    assert_taken_and_mesa("returncall_early");
}

/// A built-in returned bare before the function's end.
#[test]
fn a_built_in_returned_before_the_end() {
    assert_taken_and_mesa("returncall_mask");
}

/// The same of a function of no parameter, whose body starts where its call
/// does.
#[test]
fn a_built_in_returned_by_a_function_of_no_parameter() {
    assert_taken_and_mesa("returncall_no_parameter");
}

/// The 16-bit forms, a function's call and a built-in's returned bare before
/// the end (`tools/mali/testdata/plain_ret_*`).
#[test]
fn the_mediump_forms_are_mesa_s() {
    let _one = serial();
    for name in ["plain_ret_call_m", "plain_ret_call_exp_early_m"] {
        let r = mali_ref::Reference::load(name);
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
        let m = mali_ref::measure(&r.vs, &r.fs, Some(&r.json), mali_ref::Rule::Either);
        assert_eq!(m.verdict, "EQUAL", "{name}: {}", m.detail);
    }
}
