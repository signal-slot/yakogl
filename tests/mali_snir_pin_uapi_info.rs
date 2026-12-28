// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `uniform_api.info_query` programs (basic, array, structure,
//! nested structures, several arrays, vertex and fragment, with sampler
//! variants). Each compiles to Mesa's words; this test pins programs that
//! `tests/mali_snir_uapi_infoquery.rs` does not.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_uapi_info/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_uapi_info/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_uapi_info
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_uapi_info/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_uapi_info");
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

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn array_in_struct_mat4_mat2_fragment() {
    gives_mesas_words("array_in_struct_mat4_mat2_fragment");
}

#[test]
fn basic_array_sampler2D_both() {
    gives_mesas_words("basic_array_sampler2D_both");
}

#[test]
fn basic_array_vec4_vertex() {
    gives_mesas_words("basic_array_vec4_vertex");
}

#[test]
fn basic_bool_fragment() {
    gives_mesas_words("basic_bool_fragment");
}

#[test]
fn basic_mat3_both() {
    gives_mesas_words("basic_mat3_both");
}

#[test]
fn basic_sampler2D_fragment() {
    gives_mesas_words("basic_sampler2D_fragment");
}

#[test]
fn basic_samplerCube_both() {
    gives_mesas_words("basic_samplerCube_both");
}

#[test]
fn basic_struct_float_vec4_fragment() {
    gives_mesas_words("basic_struct_float_vec4_fragment");
}

#[test]
fn basic_struct_int_ivec4_vertex() {
    gives_mesas_words("basic_struct_int_ivec4_vertex");
}

#[test]
fn basic_vec4_vertex() {
    gives_mesas_words("basic_vec4_vertex");
}

#[test]
fn multiple_basic_vertex() {
    gives_mesas_words("multiple_basic_vertex");
}

#[test]
fn multiple_nested_structs_arrays_both() {
    gives_mesas_words("multiple_nested_structs_arrays_both");
}

#[test]
fn nested_structs_arrays_float_vec4_fragment() {
    gives_mesas_words("nested_structs_arrays_float_vec4_fragment");
}

#[test]
fn nested_structs_arrays_sampler2D_samplerCube_vertex() {
    gives_mesas_words("nested_structs_arrays_sampler2D_samplerCube_vertex");
}

#[test]
fn struct_in_array_bool_bvec4_both() {
    gives_mesas_words("struct_in_array_bool_bvec4_both");
}
