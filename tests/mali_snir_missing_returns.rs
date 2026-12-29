// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 missing_returns programs and the shapes beside them: a
//! function of a value type with a path that ends without a `return`.
//!
//! GLSL ES 1.00 section 6.1 leaves the value of such a call undefined, and
//! Mesa 26.2.1 builds it as follows: `lower_jumps` gives the function its
//! `return_tmp` and stores to it only on the paths that return,
//! glsl_to_nir copies it to `<name>_retval`, `nir_inline_functions` and
//! `nir_lower_returns` make the body structured, and
//! `nir_lower_vars_to_ssa` reads `return_tmp` on a path that stored
//! nothing as an undefined value (`nir_undef`), which the algebraic and
//! the phi passes then fold into the other path's value. The front end
//! zeroes the result slot first; that store is marked
//! `ir::Origin::NoReturn` (lower.rs `inline_with_slot`) and the
//! translation does not make it (from_ir/user_calls.rs `unreturned`), so
//! the slot is undefined where Mesa's is. The front end refused such a
//! call by name before ("a function that ends without returning a
//! value").
//!
//! Two defects showed on the pairs beside the dEQP programs, fixed with
//! this test:
//!
//! - the zero is made after the body and put before it, so it has later
//!   value ids than the body. `user_calls::expand` (`Emit::list`) emitted every parameter read
//!   whose next value lay below the zero's ahead of the zero, all at once,
//!   and the body's operations then took each other's reads: a mediump
//!   compare got the 32-bit read that `return x` stores to `return_tmp`
//!   ("a 32-bit operand of a 16-bit operation"). The zero's nodes now take
//!   no reads, and each read goes before its own reader, as glsl_to_nir's
//!   `load_deref` of `param` does (fs_isok, the `else if` returning `x`).
//! - an `int` or a `bool` function's call has no precision class, and its
//!   zero was made under no context: the front end's precision table left
//!   it to the Unknown rule (precision.rs's corpus test counts that). The
//!   zero is made at the slot's width now, High, as the slot's read after
//!   the body is (lower.rs `inline_with_slot`).
//!
//! - [`the_dEQP_missing_returns_programs`]: the two programs
//!   (functions.misc.missing_returns_{vertex,fragment},
//!   tools/mali/testdata/deqp_snfr_missing_returns_{vs,fs}), and
//!   missing_return_tail: a statement after the `if`.
//! - the other tests: pairs written for the same shape where the path
//!   that does not return is an `else if`'s end, an `if`'s other branch,
//!   an inner `if`, a loop's end, a vector, an int or a bool result, a
//!   function called twice, and a fragment shader beside an `isOk`.
//!
//! Each fixture is `tests/fixtures/mali_snir_missing_returns/<name>.{vert,
//! frag,expect.json}`, its `expect.json` drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tests/fixtures/mali_snir_missing_returns/<name>
//! --instrument shim`. A function with no `return` at all is not a
//! program: Mesa's front end rejects it ("has non-void return type ...,
//! but no return statement").
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_missing_returns
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::{Path, PathBuf};

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The reference `name` (`<name>.vert`, `.frag`, `.expect.json`) of `dir`
/// under the crate.
fn load(dir: &str, name: &str) -> mali_ref::Reference {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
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

/// The reference is the shader NIR path's (it refuses nothing of it), and
/// through the back end's entry points byte-equal to Mesa's words in every
/// region.
fn assert_taken_and_mesa(r: &mali_ref::Reference) {
    let _one = serial();
    let name = &r.name;
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences_members(r, &pair, true);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// A fixture of tests/fixtures/mali_snir_missing_returns/.
fn fixture(name: &str) {
    assert_taken_and_mesa(&load("tests/fixtures/mali_snir_missing_returns", name));
}

/// `float func(float f) { if (f > 0.0) return -f; }` in either stage, the
/// dEQP programs verbatim, and the same with a statement after the `if`.
#[test]
#[allow(non_snake_case)]
fn the_dEQP_missing_returns_programs() {
    for name in ["deqp_snfr_missing_returns_vs", "deqp_snfr_missing_returns_fs"] {
        assert_taken_and_mesa(&load("tools/mali/testdata", name));
    }
    fixture("missing_return_tail");
}

/// `if (x > 0.5) return x * 2.0; else if (x > 0.0) return -x;`: the path
/// past the inner `else` returns nothing.
#[test]
fn the_end_of_an_else_if() {
    fixture("else_if");
}

/// `if (x <= 0.0) x = x + 1.0; else return -x;`: the `then` branch is the
/// path without a return.
#[test]
fn the_branch_that_does_not_return() {
    fixture("in_else");
}

/// `if (x > 0.0) { if (y > 0.0) return x * y; }`: two paths without a
/// return, one from each `if`.
#[test]
fn an_inner_if() {
    fixture("nested_if");
}

/// `for (int i = 0; i < 3; i++) { if (x > float(i)) return x - float(i); }`:
/// the loop's end is the path without a return.
#[test]
fn the_end_of_a_loop() {
    fixture("loop");
}

/// A `vec3`, an `int` and a `bool` function, and a `vec4` one in a
/// fragment shader: the undefined slot of each type.
#[test]
fn results_of_other_types() {
    fixture("vec3");
    fixture("int");
    fixture("bool");
    fixture("fs_vec4");
}

/// The function called twice, each call's slot its own.
#[test]
fn a_function_called_twice() {
    fixture("two_calls");
}

/// A mediump fragment shader in the dEQP's form: an `else if` without a
/// final return, its value compared by `isOk` to a uniform.
#[test]
fn a_fragment_shader_beside_is_ok() {
    fixture("fs_isok");
}
