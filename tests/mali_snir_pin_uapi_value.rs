// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `functional.uniform_api.value` programs: `initial` and
//! `assigned` (by_pointer) get_uniform cases over basic, basic_array,
//! basic_struct, struct_in_array, array_in_struct, nested_structs_arrays and
//! multiple_basic uniforms, with sampler variants. Each compiles to Mesa's
//! words. `uniform_api.random` is `snir-uapi-random`'s, `info_query` is
//! another item's.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_uapi_value/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_uapi_value/<name> --instrument shim` (plus
//! `--zero-uniforms` for the structure uniforms listed in `ZERO_UNIFORMS`).
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_uapi_value
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

use std::path::PathBuf;

/// The references drawn with `--zero-uniforms`: their structure uniforms hold
/// members the harness does not set, so every uniform word is 0.
const ZERO_UNIFORMS: &[&str] = &[
    "uv_initial_array_in_struct_float_vec4_both",
    "uv_initial_basic_struct_mat4_mat2_both",
    "uv_initial_nested_structs_arrays_int_ivec4_vertex",
    "uv_initial_struct_in_array_float_vec4_both",
    "uv_initial_array_in_struct_float_vec4_both",
    "uv_initial_basic_struct_mat4_mat2_both",
    "uv_initial_nested_structs_arrays_int_ivec4_vertex",
    "uv_initial_struct_in_array_float_vec4_both",
];

/// Fixture `name` of `tests/fixtures/mali_snir_pin_uapi_value/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_uapi_value");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: !ZERO_UNIFORMS.contains(&name),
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

/// Of the differences `d` from reference `r`, those this build has to
/// answer for: in a build that reports ES 2.0 the fragment stage's alone for
/// a program whose vertex shader looks up a cube (read as six array layers
/// there, docs/notes/mali-cube-noseam.md); else every one.
fn es2_compared(r: &mali_ref::Reference, mut d: Vec<String>) -> Vec<String> {
    let layered = cfg!(feature = "report-es2") && r.vs.contains("textureCube");
    d.retain(|d| !layered || d.starts_with("fs"));
    d
}

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region
/// ([`es2_compared`]).
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = es2_compared(&r, mali_ref::differences(&r, &pair));
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_basic_mat3_vertex() {
    gives_mesas_words("uv_initial_basic_mat3_vertex");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_basic_sampler2D_both() {
    gives_mesas_words("uv_initial_basic_sampler2D_both");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_basic_array_vec4_fragment() {
    gives_mesas_words("uv_initial_basic_array_vec4_fragment");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_basic_array_sampler2D_fragment() {
    gives_mesas_words("uv_initial_basic_array_sampler2D_fragment");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_basic_struct_mat4_mat2_both() {
    gives_mesas_words("uv_initial_basic_struct_mat4_mat2_both");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_struct_in_array_float_vec4_both() {
    gives_mesas_words("uv_initial_struct_in_array_float_vec4_both");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_array_in_struct_float_vec4_both() {
    gives_mesas_words("uv_initial_array_in_struct_float_vec4_both");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_nested_structs_arrays_int_ivec4_vertex() {
    gives_mesas_words("uv_initial_nested_structs_arrays_int_ivec4_vertex");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_multiple_basic_both() {
    gives_mesas_words("uv_initial_multiple_basic_both");
}

#[test]
#[allow(non_snake_case)]
fn uv_assigned_by_pointer_basic_bvec3_api_int_vertex() {
    gives_mesas_words("uv_assigned_by_pointer_basic_bvec3_api_int_vertex");
}

#[test]
#[allow(non_snake_case)]
fn uv_assigned_by_pointer_basic_array_bool_api_float_vertex() {
    gives_mesas_words("uv_assigned_by_pointer_basic_array_bool_api_float_vertex");
}

#[test]
#[allow(non_snake_case)]
fn uv_initial_struct_in_array_sampler2D_samplerCube_both() {
    gives_mesas_words("uv_initial_struct_in_array_sampler2D_samplerCube_both");
}
