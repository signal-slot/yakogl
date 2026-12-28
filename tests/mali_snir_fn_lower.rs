// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the shader's own functions that the front end's call record
//! (src/shaderc/online/lower.rs `call_refusal`, `ir::UserCall::refused`)
//! refused, as Mesa 26.2.1's glsl_to_nir and `gl_nir_inline_functions`
//! have them:
//!
//! - a function that returns a structure by one final `return e`, `e` a
//!   variable, a member of one or the structure's constructor
//!   (shaders.struct.local.return_*, functions.datatypes.struct_struct_*
//!   and struct_nested_struct_*): lower_jumps' return value, glsl_to_nir's
//!   `return_tmp` and `<name>_retval` are copies of the whole structure
//!   (glsl_to_nir.cpp:870-891, :1885-1890) that `nir_split_var_copies`,
//!   `nir_lower_var_copies` and `nir_lower_vars_to_ssa` leave no trace of.
//!   The front end fills the caller's structure from `e`, and the stores
//!   keep the marks of that `e` (a copy, a constructor's `record_ctor`).
//!   The path refused it with "a function that returns a matrix, a
//!   structure or an array (not built)".
//! - a structure constructor with a structure variable as an argument, or
//!   whose last argument is a structure (`Line(p, Pos(-p.a, -p.b,
//!   -p.c))`): the argument's own `record_ctor`, or the variable, copied
//!   whole to the outer `record_ctor`'s field after every argument is made
//!   (ast_function.cpp:1965-1992; src/shaderc/online/nir/from_ir/
//!   aggregates.rs `ctor_copies`). Both were refused by name.
//! - a function with a path that ends without a `return`
//!   (functions.misc.missing_returns_*): `return_tmp` is not written on
//!   that path, which `nir_lower_vars_to_ssa` reads as an undefined value.
//!   The front end gives the result slot a zero first, a store that the
//!   origin table now names (`ir::Origin::NoReturn`) and the translation
//!   does not make. The path refused it with "a function that ends
//!   without returning a value (not built)".
//!
//! The seven dEQP programs of these shapes with a reference under
//! tools/mali/testdata/ (`deqp_snfr_*`) are tests/mali_snir_snfr.rs's.
//! The fixtures here are `tests/fixtures/mali_snir_fn_lower/<name>.{vert,
//! frag,expect.json}`, each `expect.json` drawn with `tools/mali/
//! deqp_ref.sh <vert> <frag> tests/fixtures/mali_snir_fn_lower/<name>
//! --instrument shim`: the three dEQP programs of the group without a
//! `deqp_snfr_*` reference, verbatim (the case is named in each
//! `.license`), and pairs written for the shapes the lowering takes
//! beside them.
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

/// The path's verdict on a vertex shader `vs` beside a fragment shader
/// that reads `v_c`.
fn verdict_of_vertex(vs: &str) -> String {
    let _one = serial();
    path_verdict(vs, "varying mediump vec4 v_c;\nvoid main() { gl_FragColor = v_c; }\n")
}

/// `S myFunc() { S s = S(..); s.b = T(..); return s; }` with a nested
/// structure member, in a vertex shader: the returned variable's copy.
#[test]
fn a_structure_variable_returned() {
    assert_taken_and_mesa("return_nested_vertex");
}

/// `Line func(Pos p) { return Line(p, Pos(-p.a, -p.b, -p.c)); }` in a
/// vertex shader, `Pos func(Pos p) { return Pos(-p.a, -p.b, -p.c); }`
/// assigned to its own argument (`p = func(p)`) in a fragment shader: the
/// returned constructor, its structure arguments a parameter and a
/// constructor of its own.
#[test]
fn a_structure_constructor_returned() {
    assert_taken_and_mesa("struct_nested_struct_vertex");
    assert_taken_and_mesa("struct_struct_fragment");
}

/// `S inner(N n) { ..; return n.s; }`: a member of a parameter returned.
#[test]
fn a_member_of_a_structure_returned() {
    assert_taken_and_mesa("return_member");
}

/// `N n = N(a_pos.w, S(a_pos.x, a_pos.yz));` and `N n = N(s, a_pos.w,
/// s);` with no function: the constructor's last argument a structure, and
/// a structure variable as an argument.
#[test]
fn structure_arguments_of_a_structure_constructor() {
    assert_taken_and_mesa("ctor_last_struct");
    assert_taken_and_mesa("ctor_struct_variable");
}

/// `Q q = Q(P(p.c, p.b, p.a), a_pos.w, P(p.a, p.b, p.c));`: arguments
/// that are constructors of a structure variable's members, in another
/// order (a `record_ctor` of its own) and in the variable's own (which the
/// IR does not tell from the variable's copy, and which is the same
/// words).
#[test]
fn constructors_of_a_structure_variable_s_members() {
    assert_taken_and_mesa("ctor_member_reads");
}

/// `float func(float f) { if (f > 0.0) return -f; f = f * 2.0; }`: the
/// path that ends without a `return` reads an undefined value.
#[test]
fn a_path_that_ends_without_a_return() {
    assert_taken_and_mesa("missing_return_tail");
}

/// What the record still names: a structure returned before the function's
/// end, by another call or by a selection, and a function with no
/// `return` at all.
#[test]
fn the_function_shapes_not_built_are_refused_by_name() {
    const AGG: &str = "glsl_to_nir: a function that returns a matrix, a structure or an array (not built)";
    const NORET: &str = "glsl_to_nir: a function that ends without returning a value (not built)";
    let vs = |decls: &str, body: &str| {
        format!(
            "attribute highp vec4 a_pos;\nvarying mediump vec4 v_c;\nstruct S {{ float a; vec2 b; }};\n{decls}\n\
             void main() {{ {body} gl_Position = a_pos; }}\n"
        )
    };
    let cases = [
        (
            vs(
                "S f(vec4 p) { if (p.x > 0.0) return S(p.x, p.yz); return S(p.w, p.xy); }",
                "S s = f(a_pos); v_c = vec4(s.a, s.b, 1.0);",
            ),
            AGG,
        ),
        (
            vs(
                "S g(vec4 p) { return S(p.x, p.yz); } S f(vec4 p) { return g(p); }",
                "S s = f(a_pos); v_c = vec4(s.a, s.b, 1.0);",
            ),
            AGG,
        ),
        (vs("float f(float x) { v_c = vec4(x); }", "f(a_pos.x);"), NORET),
    ];
    for (src, want) in cases {
        assert_eq!(verdict_of_vertex(&src), want, "{src}");
    }
}
