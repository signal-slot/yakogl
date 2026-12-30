//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 fragment programs whose calls to `asin`, `acos`, `atan`
//! (one argument), `tan`, `sin` or `cos` of constant arguments the old
//! path now gives Mesa's value (plan #494, item glsl-const-builtins).
//! Mesa's GLSL front end evaluates such a call whole
//! (ast_function.cpp:656-665, GLSL ES 1.00 included; the C library's
//! `asinf`, `acosf`, `atan`, `sinf`, `cosf` and `tan`'s `sin(x) / cos(x)`,
//! ir_expression_operation.py:568-572, builtin_functions.cpp:6512-6519).
//! The front end expands each call (builtin_call.rs) and the fragment walk
//! folded the expansion op by op, a polynomial's value (`asin(0.375)`), or
//! refused it (`sin(vec2(3.0)).y`, `tan(float(1.0))`: arithmetic other than
//! +, -, *). glsl.rs `Tree::const_builtins` now finds the call from its
//! expansion and makes it the constant GLSL makes, glibc 2.44's bits
//! (`mali::snir`'s fold_libm, in a `host-test` build as this test's).
//!
//! The references `tools/mali/testdata/deqp_gcfold_*` are the cases'
//! programs verbatim (VK-GL-CTS 93bca01; the `rnd_*` ones generated with the
//! boards' multiply-add contraction, tools/cts/host-fma-flags.sh), made with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1):
//!
//! - `constant_expressions.builtin_functions.trigonometry.{sin,cos,tan}_
//!   {float,vec2,vec3,vec4}_fragment` and
//!   `constant_expressions.complex_types.nested_builtin_funcs_fragment`
//!   (`atan(sin(1.5) / cos(1.5))`): refused before, byte-equal now;
//! - `random.all_features.{fragment.83,combined.8,combined.83}` and
//!   `random.trigonometric.{fragment.6,combined.6}`: compiled with a
//!   constant of the polynomial's value before, byte-equal now;
//! - `random.all_features.fragment.8`: its fragment shader is Mesa's now;
//!   its vertex shader differs for a cause outside this fold (a varying
//!   program where Mesa has none).
//!
//! The fold is the fragment walk's only: in a vertex shader the same fold
//! lets `deqp_vsfold_all_features_vertex_76` compile, past its
//! guard's refusal, to the vertex walk's own wrong `log` lane
//! (tests/mali_deqp_e/mali_deqp_vsfold.rs), so it waits for that.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glsl_constfold
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const PREFIX: &str = "deqp_gcfold_";

/// The programs the fold makes byte-equal to Mesa's.
const EQUAL: &[&str] = &[
    "nested_builtin_funcs_fragment",
    "rnd_all_features_combined_8",
    "rnd_all_features_combined_83",
    "rnd_all_features_fragment_83",
    "rnd_trigonometric_combined_6",
    "rnd_trigonometric_fragment_6",
    "trig_cos_float_fragment",
    "trig_cos_vec2_fragment",
    "trig_cos_vec3_fragment",
    "trig_cos_vec4_fragment",
    "trig_sin_float_fragment",
    "trig_sin_vec2_fragment",
    "trig_sin_vec3_fragment",
    "trig_sin_vec4_fragment",
    "trig_tan_float_fragment",
    "trig_tan_vec2_fragment",
    "trig_tan_vec3_fragment",
    "trig_tan_vec4_fragment",
];

/// The programs that compile, not yet to Mesa's words, for a cause outside
/// the fold.
const DIFFERS: &[&str] = &["rnd_all_features_fragment_8"];

#[test]
fn contract() {
    mali_ref::assert_contract(PREFIX, EQUAL, DIFFERS);
}

/// `random.all_features.fragment.8`: the fragment shader (its `acos` and
/// `tan` of constants) is Mesa's; what differs is the vertex shader's.
#[test]
fn all_features_fragment_8_fragment_is_mesas() {
    let name = format!("{PREFIX}rnd_all_features_fragment_8");
    let d = mali_ref::outcome(&name).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let fs: Vec<&String> = d.iter().filter(|x| !x.starts_with("vs.")).collect();
    assert!(
        fs.is_empty(),
        "{name}: the fragment shader differs:\n{}",
        fs.iter().map(|x| x.as_str()).collect::<Vec<_>>().join("\n")
    );
}
