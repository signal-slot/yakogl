// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.conversions` (scalar, vector and matrix
//! constructors and combines, a second cross-section after `mali_snir_pin_algorithm`).
//! They compile to Mesa's words in the
//! stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_algorithm2/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_algorithm2/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_algorithm2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_algorithm2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_algorithm2");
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

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The shader NIR path takes the program; without a kept loop's pass
/// counter (`mali_ref::route_without_loop_cap`) it is Mesa's words, and the
/// product's program is Mesa's but for that counter (the back end's one
/// deliberate deviation, docs/notes/mali-loop-board-failures.md).
fn gives_mesas_words(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences_members(&r, &plain, true);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members_but_cap(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference but for the loop cap:\n{}", d.join("\n"));
}

#[test]
fn matrix_combine_bool_bvec2_int_vec4_bool_to_mat3_fragment() {
    gives_mesas_words("matrix_combine_bool_bvec2_int_vec4_bool_to_mat3_fragment");
}

#[test]
fn matrix_combine_bool_float_int_vec2_bool_bvec2_float_to_mat3_vertex() {
    gives_mesas_words("matrix_combine_bool_float_int_vec2_bool_bvec2_float_to_mat3_vertex");
}

#[test]
fn matrix_combine_bvec4_bvec4_bvec4_bvec4_to_mat4_vertex() {
    gives_mesas_words("matrix_combine_bvec4_bvec4_bvec4_bvec4_to_mat4_vertex");
}

#[test]
fn matrix_combine_float_ivec3_bvec3_vec4_ivec2_float_vec2_to_mat4_fragment() {
    gives_mesas_words("matrix_combine_float_ivec3_bvec3_vec4_ivec2_float_vec2_to_mat4_fragment");
}

#[test]
fn matrix_combine_int_ivec2_int_to_mat2_vertex() {
    gives_mesas_words("matrix_combine_int_ivec2_int_to_mat2_vertex");
}

#[test]
fn matrix_combine_vec2_ivec2_float_float_int_bool_bool_to_mat3_fragment() {
    gives_mesas_words("matrix_combine_vec2_ivec2_float_float_int_bool_bool_to_mat3_fragment");
}

#[test]
fn matrix_combine_vec2_vec2_to_mat2_vertex() {
    gives_mesas_words("matrix_combine_vec2_vec2_to_mat2_vertex");
}

#[test]
fn matrix_combine_vec3_vec3_vec3_to_mat3_vertex() {
    gives_mesas_words("matrix_combine_vec3_vec3_vec3_to_mat3_vertex");
}

#[test]
fn matrix_to_matrix_mat2_to_mat3_fragment() {
    gives_mesas_words("matrix_to_matrix_mat2_to_mat3_fragment");
}

#[test]
fn matrix_to_matrix_mat3_to_mat2_vertex() {
    gives_mesas_words("matrix_to_matrix_mat3_to_mat2_vertex");
}

#[test]
fn matrix_to_matrix_mat3_to_mat4_fragment() {
    gives_mesas_words("matrix_to_matrix_mat3_to_mat4_fragment");
}

#[test]
fn matrix_to_matrix_mat4_to_mat2_fragment() {
    gives_mesas_words("matrix_to_matrix_mat4_to_mat2_fragment");
}

#[test]
fn matrix_to_matrix_mat4_to_mat3_vertex() {
    gives_mesas_words("matrix_to_matrix_mat4_to_mat3_vertex");
}

#[test]
fn scalar_to_matrix_bool_to_mat2_vertex() {
    gives_mesas_words("scalar_to_matrix_bool_to_mat2_vertex");
}

#[test]
fn scalar_to_matrix_bool_to_mat4_fragment() {
    gives_mesas_words("scalar_to_matrix_bool_to_mat4_fragment");
}

#[test]
fn scalar_to_matrix_float_to_mat3_fragment() {
    gives_mesas_words("scalar_to_matrix_float_to_mat3_fragment");
}

#[test]
fn scalar_to_matrix_float_to_mat4_fragment() {
    gives_mesas_words("scalar_to_matrix_float_to_mat4_fragment");
}

#[test]
fn scalar_to_matrix_int_to_mat4_fragment() {
    gives_mesas_words("scalar_to_matrix_int_to_mat4_fragment");
}

#[test]
fn scalar_to_scalar_bool_to_bool_vertex() {
    gives_mesas_words("scalar_to_scalar_bool_to_bool_vertex");
}

#[test]
fn scalar_to_scalar_float_to_bool_fragment() {
    gives_mesas_words("scalar_to_scalar_float_to_bool_fragment");
}

#[test]
fn scalar_to_scalar_float_to_float_vertex() {
    gives_mesas_words("scalar_to_scalar_float_to_float_vertex");
}

#[test]
fn scalar_to_scalar_int_to_bool_vertex() {
    gives_mesas_words("scalar_to_scalar_int_to_bool_vertex");
}

#[test]
fn scalar_to_scalar_int_to_int_fragment() {
    gives_mesas_words("scalar_to_scalar_int_to_int_fragment");
}

#[test]
fn scalar_to_vector_bool_to_bvec3_vertex() {
    gives_mesas_words("scalar_to_vector_bool_to_bvec3_vertex");
}

#[test]
fn scalar_to_vector_bool_to_ivec3_vertex() {
    gives_mesas_words("scalar_to_vector_bool_to_ivec3_vertex");
}

#[test]
fn scalar_to_vector_bool_to_vec4_vertex() {
    gives_mesas_words("scalar_to_vector_bool_to_vec4_vertex");
}

#[test]
fn scalar_to_vector_float_to_bvec4_vertex() {
    gives_mesas_words("scalar_to_vector_float_to_bvec4_vertex");
}

#[test]
fn scalar_to_vector_float_to_vec2_fragment() {
    gives_mesas_words("scalar_to_vector_float_to_vec2_fragment");
}

#[test]
fn scalar_to_vector_int_to_bvec2_fragment() {
    gives_mesas_words("scalar_to_vector_int_to_bvec2_fragment");
}

#[test]
fn scalar_to_vector_int_to_ivec2_fragment() {
    gives_mesas_words("scalar_to_vector_int_to_ivec2_fragment");
}

#[test]
fn scalar_to_vector_int_to_vec2_fragment() {
    gives_mesas_words("scalar_to_vector_int_to_vec2_fragment");
}

#[test]
fn vector_combine_bool_bool_to_bvec2_vertex() {
    gives_mesas_words("vector_combine_bool_bool_to_bvec2_vertex");
}

#[test]
fn vector_combine_bool_float_int_to_vec3_fragment() {
    gives_mesas_words("vector_combine_bool_float_int_to_vec3_fragment");
}

#[test]
fn vector_combine_bool_ivec2_to_vec3_vertex() {
    gives_mesas_words("vector_combine_bool_ivec2_to_vec3_vertex");
}

#[test]
fn vector_combine_bvec2_float_to_vec3_vertex() {
    gives_mesas_words("vector_combine_bvec2_float_to_vec3_vertex");
}

#[test]
fn vector_combine_bvec3_float_to_vec4_fragment() {
    gives_mesas_words("vector_combine_bvec3_float_to_vec4_fragment");
}

#[test]
fn vector_combine_float_float_float_to_bvec3_vertex() {
    gives_mesas_words("vector_combine_float_float_float_to_bvec3_vertex");
}

#[test]
fn vector_combine_float_int_to_ivec2_vertex() {
    gives_mesas_words("vector_combine_float_int_to_ivec2_vertex");
}

#[test]
fn vector_combine_int_int_int_int_to_ivec4_fragment() {
    gives_mesas_words("vector_combine_int_int_int_int_to_ivec4_fragment");
}

#[test]
fn vector_combine_int_int_to_bvec2_vertex() {
    gives_mesas_words("vector_combine_int_int_to_bvec2_vertex");
}

#[test]
fn vector_combine_vec2_bool_to_bvec3_fragment() {
    gives_mesas_words("vector_combine_vec2_bool_to_bvec3_fragment");
}

#[test]
fn vector_combine_vec2_ivec2_to_bvec4_vertex() {
    gives_mesas_words("vector_combine_vec2_ivec2_to_bvec4_vertex");
}

#[test]
fn vector_combine_vec3_float_to_bvec4_fragment() {
    gives_mesas_words("vector_combine_vec3_float_to_bvec4_fragment");
}

#[test]
fn vector_to_scalar_bvec2_to_float_vertex() {
    gives_mesas_words("vector_to_scalar_bvec2_to_float_vertex");
}

#[test]
fn vector_to_scalar_bvec3_to_int_fragment() {
    gives_mesas_words("vector_to_scalar_bvec3_to_int_fragment");
}

#[test]
fn vector_to_scalar_bvec4_to_int_fragment() {
    gives_mesas_words("vector_to_scalar_bvec4_to_int_fragment");
}

#[test]
fn vector_to_scalar_ivec2_to_int_fragment() {
    gives_mesas_words("vector_to_scalar_ivec2_to_int_fragment");
}

#[test]
fn vector_to_scalar_ivec4_to_bool_fragment() {
    gives_mesas_words("vector_to_scalar_ivec4_to_bool_fragment");
}

#[test]
fn vector_to_scalar_vec2_to_float_fragment() {
    gives_mesas_words("vector_to_scalar_vec2_to_float_fragment");
}

#[test]
fn vector_to_scalar_vec3_to_float_fragment() {
    gives_mesas_words("vector_to_scalar_vec3_to_float_fragment");
}

#[test]
fn vector_to_scalar_vec4_to_float_fragment() {
    gives_mesas_words("vector_to_scalar_vec4_to_float_fragment");
}

#[test]
fn vector_to_vector_bvec3_to_bvec2_fragment() {
    gives_mesas_words("vector_to_vector_bvec3_to_bvec2_fragment");
}

#[test]
fn vector_to_vector_bvec4_to_bvec2_fragment() {
    gives_mesas_words("vector_to_vector_bvec4_to_bvec2_fragment");
}

#[test]
fn vector_to_vector_bvec4_to_vec2_fragment() {
    gives_mesas_words("vector_to_vector_bvec4_to_vec2_fragment");
}

#[test]
fn vector_to_vector_ivec3_to_bvec2_fragment() {
    gives_mesas_words("vector_to_vector_ivec3_to_bvec2_fragment");
}

#[test]
fn vector_to_vector_ivec4_to_bvec2_fragment() {
    gives_mesas_words("vector_to_vector_ivec4_to_bvec2_fragment");
}

#[test]
fn vector_to_vector_ivec4_to_vec2_fragment() {
    gives_mesas_words("vector_to_vector_ivec4_to_vec2_fragment");
}

#[test]
fn vector_to_vector_vec2_to_vec2_vertex() {
    gives_mesas_words("vector_to_vector_vec2_to_vec2_vertex");
}

#[test]
fn vector_to_vector_vec3_to_vec3_vertex() {
    gives_mesas_words("vector_to_vector_vec3_to_vec3_vertex");
}

#[test]
fn vector_to_vector_vec4_to_vec2_fragment() {
    gives_mesas_words("vector_to_vector_vec4_to_vec2_fragment");
}
