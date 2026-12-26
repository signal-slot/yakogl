// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 programs whose calls of the shader's own functions the
//! front end recorded as a shape not built (lower.rs `inline`,
//! `inline_body`, `inline_with_slot`; the record is
//! src/shaderc/online/nir/from_ir/user_calls.rs's):
//!
//! - a `return` before the end of a `void` function
//!   (shaders.return.output_write_in_func_{always,dynamic,never}_*): no
//!   value is stored where it stands, so the front end now lowers it in its
//!   flag form when it records origins; the translation reads the flag's
//!   stores as GLSL's `ir_return`s, `do_lower_jumps` drops what follows a
//!   return, and `nir_lower_returns` makes the `return` variable, false at
//!   the callee's top and true where the body returned
//!   (nir_lower_returns.c:212-232). The store of `false` ends a statement:
//!   the body's first constructor stores its constant lanes after it
//!   (assign.rs `ctor_constants`). The path refused it with "a return
//!   before the end of a void function (not built)".
//! - a function that can end without returning a value
//!   (shaders.functions.misc.missing_returns_*): the result slot is
//!   glsl_to_nir's `return_tmp`, which nothing stores on the path that
//!   falls off the end, so the call's value is undefined there (Mesa's phi
//!   of an undef). With origins the front end no longer stores a zero in
//!   the slot first. The path refused it with "a function that ends
//!   without returning a value (not built)".
//! - a function that returns a structure (shaders.struct.local.return_*,
//!   return_nested_*, shaders.functions.datatypes.struct_struct_*): the
//!   body's `return e` copies `e` whole to glsl_to_nir's `return_tmp`
//!   (glsl_to_nir.cpp:870-891), `<name>_retval` is copied whole from it at
//!   the call's end (:1885-1890; ast_function.cpp:672-693) and the
//!   caller's destination whole from that. The front end makes both runs
//!   (ir::UserCall::result); the translation gives them the roles of the
//!   call's variables, so GLSL's tree grafting does not take them
//!   (aggregate_select.rs). The path refused it with "a function that
//!   returns a matrix, a structure or an array (not built)".
//!
//! shaders.functions.datatypes.struct_nested_struct_* (`return Line(p,
//! Pos(-p.a, -p.b, -p.c));`) get past the call and stop at the
//! constructor of a structure whose fields are structures, the first a
//! variable (aggregates.rs `ctor_fields`), a shape of the structure
//! constructors and no call's: the test checks only that the call is no
//! longer what the path refuses.
//!
//! The fixtures are `tests/fixtures/mali_snir_fn_lower/<name>.{vert,frag,
//! expect.json}`: each pair a dEQP program verbatim (the case is named in
//! each `.license`), each `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_fn_lower/<name> --instrument
//! shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fn_lower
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

/// Fixture `name` of `tests/fixtures/mali_snir_fn_lower/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_fn_lower");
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
/// through the back end's entry points byte-equal to Mesa's words in every
/// region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences_members(&r, &pair, true);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// `if (c) return;` in a void function, `c` a run-time value: the
/// `return` variable, the rest in the `else`.
#[test]
fn a_void_function_that_returns_on_a_run_time_condition() {
    assert_taken_and_mesa("write_in_func_dynamic_vertex");
    assert_taken_and_mesa("write_in_func_dynamic_fragment");
}

/// `if (true) return;` and `if (false) return;`: GLSL's
/// do_if_simplification leaves a return that ends the body, or none.
#[test]
fn a_void_function_that_returns_on_a_constant_condition() {
    assert_taken_and_mesa("write_in_func_always_vertex");
    assert_taken_and_mesa("write_in_func_always_fragment");
    assert_taken_and_mesa("write_in_func_never_vertex");
    assert_taken_and_mesa("write_in_func_never_fragment");
}

/// `float func(float f) { if (f > 0.0) return -f; }`: the value is
/// undefined on the path without a return.
#[test]
fn a_function_that_can_end_without_returning() {
    assert_taken_and_mesa("missing_returns_vertex");
    assert_taken_and_mesa("missing_returns_fragment");
}

/// `S myFunc() { S s = S(..); s.b = ..; return s; }`, of flat members
/// and of a nested structure: `return_tmp`, `<name>_retval` and the
/// declaration's copy.
#[test]
fn a_function_that_returns_a_structure_local() {
    assert_taken_and_mesa("struct_local_return_vertex");
    assert_taken_and_mesa("struct_local_return_fragment");
    assert_taken_and_mesa("struct_local_return_nested_vertex");
    assert_taken_and_mesa("struct_local_return_nested_fragment");
}

/// `p = func(p);` with `return Pos(-p.a, -p.b, -p.c);`: a structure
/// parameter and a constructor returned, assigned to the argument's own
/// variable.
#[test]
fn a_function_that_returns_a_structure_constructor() {
    assert_taken_and_mesa("struct_struct_vertex");
    assert_taken_and_mesa("struct_struct_fragment");
}

/// `Line line = func(p);` with `return Line(p, Pos(..));`: the call is
/// no longer what the path refuses (the constructor of structure fields
/// is aggregates.rs's).
#[test]
fn a_function_that_returns_a_nested_structure_gets_past_the_call() {
    let _one = serial();
    for name in ["struct_nested_struct_vertex", "struct_nested_struct_fragment"] {
        let r = load(name);
        let v = path_verdict(&r.vs, &r.fs);
        assert!(!v.contains("a function that returns"), "{name}: {v}");
        assert!(!v.contains("(not built)") || !v.contains("function"), "{name}: {v}");
    }
}
