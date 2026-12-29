// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the matrix constructors of dEQP-GLES2 `shaders.conversions` that it
//! refused (snir_deqp.py at fa70b037, groups 1 and 23):
//!
//! - `glsl_to_nir: a matrix constructor (GLSL's mat_ctor and mat_ctor_vec
//!   temporaries; ...)`: an argument converted from bool or int
//!   (`mat2(bvec2, bvec2)`, `mat3(bool, float, int, ...)`, `mat3(int)`).
//!   GLSL converts each argument whole (ast_function.cpp:2416-2435,
//!   `convert_component`), so `mat_ctor_vec = b2f(x)` or `i2f(x)`, which
//!   tree grafting moves into the column's store when the argument fills
//!   one column. The translation (from_ir/mat_ctor.rs) now reads a
//!   conversion of a variable's whole read as an argument, made in the
//!   argument's own statement.
//! - `a matrix constructor of mediump and highp arguments`: `mat_ctor` is
//!   highp when any argument is (lower_precision.cpp:593-606), and each
//!   mediump argument's `mat_ctor_vec` is 16-bit, read into the 32-bit
//!   column through `lowerp = f2f32(mat_ctor_vec)` (:1225-1252), which
//!   tree grafting moves into the store. `matN(m)` of a matrix of the
//!   same size (`matrix_to_matrix.mat2_to_mat2_vertex`) is GLSL's
//!   `mat_ctor_mat` copy (ast_function.cpp:1789-1890), as for a matrix of
//!   another size.
//!
//! The fixtures are `tests/fixtures/mali_snir_matctor/<case>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! <prefix> --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_matctor
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_matctor/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_matctor");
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

/// The shader NIR path takes fixture `name`, and through the back end's
/// entry points it is Mesa's words in every region.
fn assert_mesa_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// `mat2(in0, in1)` of two bvec2 locals: `b2f` of each, one column each,
/// a highp `mat_ctor`.
#[test]
fn bool_vectors_converted_whole() {
    assert_mesa_words("bvec2_bvec2_to_mat2_vertex");
}

/// `mat4` of four ivec4 locals at mediump: `i2f` of each into a mediump
/// `mat_ctor`.
#[test]
fn int_vectors_converted_whole() {
    assert_mesa_words("ivec4_ivec4_ivec4_ivec4_to_mat4_vertex");
}

/// `mat3(in0)` of an int: `i2f` of it on the diagonal.
#[test]
fn int_scalar_on_the_diagonal() {
    assert_mesa_words("int_to_mat3_fragment");
}

/// `mat2(vec2, bvec2)`: a mediump argument and a highp one, a highp
/// `mat_ctor` and the mediump argument's `f2f32(f2fmp(in0))`.
#[test]
fn mediump_and_highp_arguments() {
    assert_mesa_words("vec2_bvec2_to_mat2_vertex");
}

/// `mat2(bvec3, float)`: the bvec3's `mat_ctor_vec` spans two columns and
/// stays; the float's mediump one is read through `f2f32`.
#[test]
fn converted_argument_across_two_columns() {
    assert_mesa_words("bvec3_float_to_mat2_fragment");
}

/// `mat3(bool, float, int, vec2, bool, bvec2, float)`: scalars and vectors
/// of every kind, some across a column's end.
#[test]
fn seven_arguments_of_every_kind() {
    assert_mesa_words("bool_float_int_vec2_bool_bvec2_float_to_mat3_fragment");
}

/// `mat2(in0)` and `mat4(in0)` of a mediump matrix attribute of the same
/// size: GLSL's `mat_ctor_mat` copy, all mediump.
#[test]
fn matrix_of_the_same_size() {
    assert_mesa_words("mat2_to_mat2_vertex");
    assert_mesa_words("mat4_to_mat4_vertex");
}
