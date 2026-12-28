// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.functions` (datatypes, qualifiers,
//! declarations, overloading, array_arguments, control_flow). They compile to
//! Mesa's words in the stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_functions/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_functions/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_functions
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_functions/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_functions");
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
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn array_arguments_copy_global_in_on_call_vertex() {
    gives_mesas_words("array_arguments_copy_global_in_on_call_vertex");
}

#[test]
fn array_arguments_copy_global_inout_on_call_fragment() {
    gives_mesas_words("array_arguments_copy_global_inout_on_call_fragment");
}

#[test]
fn array_arguments_copy_global_inout_on_call_vertex() {
    gives_mesas_words("array_arguments_copy_global_inout_on_call_vertex");
}

#[test]
fn array_arguments_copy_local_in_on_call_vertex() {
    gives_mesas_words("array_arguments_copy_local_in_on_call_vertex");
}

#[test]
fn array_arguments_copy_local_inout_on_call_fragment() {
    gives_mesas_words("array_arguments_copy_local_inout_on_call_fragment");
}

#[test]
fn array_arguments_copy_local_inout_on_call_vertex() {
    gives_mesas_words("array_arguments_copy_local_inout_on_call_vertex");
}

#[test]
fn control_flow_return_after_break_fragment() {
    gives_mesas_words("control_flow_return_after_break_fragment");
}

#[test]
fn control_flow_return_after_break_vertex() {
    gives_mesas_words("control_flow_return_after_break_vertex");
}

#[test]
fn control_flow_return_after_continue_fragment() {
    gives_mesas_words("control_flow_return_after_continue_fragment");
}

#[test]
fn control_flow_return_after_continue_vertex() {
    gives_mesas_words("control_flow_return_after_continue_vertex");
}

#[test]
fn control_flow_return_after_loop_fragment() {
    gives_mesas_words("control_flow_return_after_loop_fragment");
}

#[test]
fn control_flow_return_in_else_fragment() {
    gives_mesas_words("control_flow_return_in_else_fragment");
}

#[test]
fn datatypes_bool_bool_vertex() {
    gives_mesas_words("datatypes_bool_bool_vertex");
}

#[test]
fn datatypes_bool_bvec2_fragment() {
    gives_mesas_words("datatypes_bool_bvec2_fragment");
}

#[test]
fn datatypes_bool_bvec3_vertex() {
    gives_mesas_words("datatypes_bool_bvec3_vertex");
}

#[test]
fn datatypes_float_float_vertex() {
    gives_mesas_words("datatypes_float_float_vertex");
}

#[test]
fn datatypes_float_mat2_vertex() {
    gives_mesas_words("datatypes_float_mat2_vertex");
}

#[test]
fn datatypes_float_vec2_vertex() {
    gives_mesas_words("datatypes_float_vec2_vertex");
}

#[test]
fn declarations_default_vs_explicit_precision_fragment() {
    gives_mesas_words("declarations_default_vs_explicit_precision_fragment");
}

#[test]
fn declarations_default_vs_explicit_precision_vertex() {
    gives_mesas_words("declarations_default_vs_explicit_precision_vertex");
}

#[test]
fn declarations_in_vs_no_in_fragment() {
    gives_mesas_words("declarations_in_vs_no_in_fragment");
}

#[test]
fn declarations_in_vs_no_in_vertex() {
    gives_mesas_words("declarations_in_vs_no_in_vertex");
}

#[test]
fn declarations_void_vs_no_void_fragment() {
    gives_mesas_words("declarations_void_vs_no_void_fragment");
}

#[test]
fn declarations_void_vs_no_void_vertex() {
    gives_mesas_words("declarations_void_vs_no_void_vertex");
}

#[test]
fn overloading_builtin_sin_vertex() {
    gives_mesas_words("overloading_builtin_sin_vertex");
}

#[test]
fn overloading_builtin_step_fragment() {
    gives_mesas_words("overloading_builtin_step_fragment");
}

#[test]
fn overloading_user_func_arg_basic_types_fragment() {
    gives_mesas_words("overloading_user_func_arg_basic_types_fragment");
}

#[test]
fn overloading_user_func_arg_bool_types_fragment() {
    gives_mesas_words("overloading_user_func_arg_bool_types_fragment");
}

#[test]
fn overloading_user_func_arg_bool_types_vertex() {
    gives_mesas_words("overloading_user_func_arg_bool_types_vertex");
}

#[test]
fn overloading_user_func_arg_complex_types_vertex() {
    gives_mesas_words("overloading_user_func_arg_complex_types_vertex");
}

#[test]
fn qualifiers_const_float_fragment() {
    gives_mesas_words("qualifiers_const_float_fragment");
}

#[test]
fn qualifiers_const_in_float_vertex() {
    gives_mesas_words("qualifiers_const_in_float_vertex");
}

#[test]
fn qualifiers_const_in_int_fragment() {
    gives_mesas_words("qualifiers_const_in_int_fragment");
}

#[test]
fn qualifiers_in_lowp_float_vertex() {
    gives_mesas_words("qualifiers_in_lowp_float_vertex");
}

#[test]
fn qualifiers_in_lowp_int_fragment() {
    gives_mesas_words("qualifiers_in_lowp_int_fragment");
}

#[test]
fn qualifiers_inout_bool_vertex() {
    gives_mesas_words("qualifiers_inout_bool_vertex");
}
