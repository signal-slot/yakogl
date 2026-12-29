// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.constant_expressions`, from the subgroups
//! `trivial`, `operators`, `complex_types` and `builtin_functions` (common,
//! vector_relational, trigonometry, geometric, exponential, matrix). They
//! compile to Mesa's words in the stage named. No other test pins these pairs.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_constexpr/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! <prefix> --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_constexpr
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_constexpr/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_constexpr");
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
fn trivial_int_vertex() {
    gives_mesas_words("trivial_int_vertex");
}

#[test]
fn trivial_float_fragment() {
    gives_mesas_words("trivial_float_fragment");
}

#[test]
fn complex_types_nested_builtin_funcs_fragment() {
    gives_mesas_words("complex_types_nested_builtin_funcs_fragment");
}

#[test]
fn operators_math_int_vertex() {
    gives_mesas_words("operators_math_int_vertex");
}

#[test]
fn operators_math_ivec_vertex() {
    gives_mesas_words("operators_math_ivec_vertex");
}

#[test]
fn operators_math_vec_vertex() {
    gives_mesas_words("operators_math_vec_vertex");
}

#[test]
fn complex_types_nested_builtin_funcs_vertex() {
    gives_mesas_words("complex_types_nested_builtin_funcs_vertex");
}

#[test]
fn trivial_cast_vertex() {
    gives_mesas_words("trivial_cast_vertex");
}

#[test]
fn operators_logical_fragment() {
    gives_mesas_words("operators_logical_fragment");
}

#[test]
fn operators_math_float_vertex() {
    gives_mesas_words("operators_math_float_vertex");
}

#[test]
fn complex_types_array_vertex() {
    gives_mesas_words("complex_types_array_vertex");
}

#[test]
fn operators_compare_fragment() {
    gives_mesas_words("operators_compare_fragment");
}

#[test]
fn operators_selection_vertex() {
    gives_mesas_words("operators_selection_vertex");
}

#[test]
fn trivial_bool_fragment() {
    gives_mesas_words("trivial_bool_fragment");
}

#[test]
fn builtin_functions_common_ceil_vec3_fragment() {
    gives_mesas_words("builtin_functions_common_ceil_vec3_fragment");
}

#[test]
fn builtin_functions_common_mix_vec3_fragment() {
    gives_mesas_words("builtin_functions_common_mix_vec3_fragment");
}

#[test]
fn builtin_functions_common_smoothstep_vec3_float_vertex() {
    gives_mesas_words("builtin_functions_common_smoothstep_vec3_float_vertex");
}

#[test]
fn builtin_functions_vector_relational_less_than_equal_ivec3_vertex() {
    gives_mesas_words("builtin_functions_vector_relational_lessThanEqual_ivec3_vertex");
}

#[test]
fn builtin_functions_vector_relational_equal_vec4_vertex() {
    gives_mesas_words("builtin_functions_vector_relational_equal_vec4_vertex");
}

#[test]
fn builtin_functions_vector_relational_less_than_vec2_fragment() {
    gives_mesas_words("builtin_functions_vector_relational_lessThan_vec2_fragment");
}

#[test]
fn builtin_functions_trigonometry_tan_float_vertex() {
    gives_mesas_words("builtin_functions_trigonometry_tan_float_vertex");
}

#[test]
fn builtin_functions_trigonometry_sin_vec2_fragment() {
    gives_mesas_words("builtin_functions_trigonometry_sin_vec2_fragment");
}

#[test]
fn builtin_functions_trigonometry_acos_vec3_fragment() {
    gives_mesas_words("builtin_functions_trigonometry_acos_vec3_fragment");
}

#[test]
fn builtin_functions_geometric_distance_vec4_vertex() {
    gives_mesas_words("builtin_functions_geometric_distance_vec4_vertex");
}

#[test]
fn builtin_functions_geometric_faceforward_vec4_fragment() {
    gives_mesas_words("builtin_functions_geometric_faceforward_vec4_fragment");
}

#[test]
fn builtin_functions_geometric_length_vec2_vertex() {
    gives_mesas_words("builtin_functions_geometric_length_vec2_vertex");
}

#[test]
fn builtin_functions_geometric_normalize_float_fragment() {
    gives_mesas_words("builtin_functions_geometric_normalize_float_fragment");
}

#[test]
fn builtin_functions_exponential_sqrt_float_vertex() {
    gives_mesas_words("builtin_functions_exponential_sqrt_float_vertex");
}

#[test]
fn builtin_functions_exponential_exp_vec4_vertex() {
    gives_mesas_words("builtin_functions_exponential_exp_vec4_vertex");
}

#[test]
fn builtin_functions_exponential_pow_vec4_fragment() {
    gives_mesas_words("builtin_functions_exponential_pow_vec4_fragment");
}

#[test]
fn builtin_functions_matrix_comp_mult_mat2_fragment() {
    gives_mesas_words("builtin_functions_matrix_compMult_mat2_fragment");
}
