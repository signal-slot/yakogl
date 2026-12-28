// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the two dEQP-GLES2 programs of `functions.datatypes.struct_nested_struct_*`
//! (harvest programs e44b7345b4d6f397 and 242f1a4c6ed10935), which the
//! round-7 ranking (issue #33872, its row 3) found refused with "a structure
//! constructor whose last argument is a structure (not built)":
//!
//! ```glsl
//! struct Pos { float a, b, c; };
//! struct Line { Pos start, end; };
//! Line func(Pos p) { return Line(p, Pos(-p.a, -p.b, -p.c)); }
//! ```
//!
//! glsl_to_nir builds GLSL's `record_ctor` (ast_function.cpp:1965-1992):
//! every argument first, then each field of the outer temporary in order,
//! a structure field as a `nir_copy_deref` of the parameter or of the
//! argument's own `record_ctor`. `nir_split_var_copies` and
//! `nir_lower_var_copies` split the copies into per-member loads and
//! stores, and `nir_lower_vars_to_ssa` leaves the member values; the
//! returned `Line` is a whole-structure copy that leaves no trace either.
//! src/shaderc/online/nir/from_ir/aggregates.rs builds the copied fields
//! that way (`FieldKind::Copy` and `FieldKind::Ctor`, the stores of the
//! plain fields after the last argument's own store).
//!
//! The fixtures are `tests/fixtures/mali_snir_struct_nested/<name>.{vert,
//! frag,expect.json}`: the two programs verbatim from the DEQP_ES2_PROGRAMS
//! harvest (the case is named in each `.license`), each `expect.json` drawn
//! with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_struct_nested/<name> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_struct_nested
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

/// Fixture `name` of `tests/fixtures/mali_snir_struct_nested/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_struct_nested");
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

/// `Line line = func(p);` in the vertex shader, its members summed into a
/// varying.
#[test]
fn struct_nested_struct_vertex() {
    assert_taken_and_mesa("struct_nested_struct_vertex");
}

/// The same function in a mediump fragment shader.
#[test]
fn struct_nested_struct_fragment() {
    assert_taken_and_mesa("struct_nested_struct_fragment");
}
