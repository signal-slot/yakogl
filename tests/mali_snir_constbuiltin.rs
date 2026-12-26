// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! constant calls of `step`, `smoothstep`, `mix`, `radians`, `degrees` and
//! `matrixCompMult`, which the path refused at the GLSL constant step
//! (`glsl_const: a constant call to <name> (Mesa evaluates it; its body is
//! not run here)`; dEQP-GLES2
//! `shaders.constant_expressions.builtin_functions.*`). Mesa's front end
//! runs the built-in's body on the constant arguments
//! (`ir_function_signature::constant_expression_value`), each operation of
//! it rounded to `float` in the body's order: `x * 0.0174532925f`,
//! `x * 57.29578f`, `b2f(x >= edge)`, `t = min(max((x - e0) / (e1 - e0),
//! 0), 1)` then `t * (t * (3 - 2 * t))`, `lrp`'s `x * (1 - a) + y * a`, and
//! each column's `x[i] * y[i]`. src/shaderc/online/nir/glsl_const_builtins.rs
//! evaluates them so; the folded constants reach the words as Mesa's do.
//!
//! The fixtures are `tests/fixtures/mali_snir_constbuiltin/<name>.{vert,
//! frag,expect.json}`: ten dEQP-GLES2 pairs verbatim from the
//! DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml; each case is named in its
//! `.license`), one per built-in and form (a float argument of a vector
//! call, a vertex and a fragment case), and `rounding`, a pair written here
//! whose constants round (the dEQP cases' values are mostly exact), each
//! read by a product with the attribute so the constant stays in the
//! words. Every `expect.json` was drawn with `tools/mali/deqp_ref.sh <vert>
//! <frag> <prefix> --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_constbuiltin
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_constbuiltin/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_constbuiltin");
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

/// The fixture `name`: the shader NIR path takes it, and through the back
/// end's entry points it is Mesa's words in every region.
fn mesa_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// `step(float, vec3)` in a vertex shader and `step(vec4, vec4)` in a
/// fragment shader: `b2f(gequal(x, edge))` lane by lane, the float edge
/// broadcast.
#[test]
fn step_is_evaluated_as_glsl_does() {
    mesa_words("step_vec3_float_vertex");
    mesa_words("step_vec4_fragment");
}

/// `smoothstep(vec3, vec3, vec3)` and `smoothstep(float, float, vec4)`.
#[test]
fn smoothstep_is_evaluated_as_glsl_does() {
    mesa_words("smoothstep_vec3_fragment");
    mesa_words("smoothstep_vec4_float_vertex");
}

/// `mix(vec4, vec4, vec4)` and `mix(vec2, vec2, float)`: `lrp`.
#[test]
fn mix_is_evaluated_as_glsl_does() {
    mesa_words("mix_vec4_fragment");
    mesa_words("mix_vec2_float_vertex");
}

/// `radians(vec3)` and `degrees(vec4)`: one product with the body's
/// literal, rounded to float.
#[test]
fn radians_and_degrees_are_evaluated_as_glsl_does() {
    mesa_words("radians_vec3_fragment");
    mesa_words("degrees_vec4_vertex");
}

/// `matrixCompMult(mat3, mat3)` and `matrixCompMult(mat4, mat4)`: each
/// column the product of the arguments' columns.
#[test]
fn matrix_comp_mult_is_evaluated_as_glsl_does() {
    mesa_words("compmult_mat3_fragment");
    mesa_words("compmult_mat4_vertex");
}

/// All six built-ins on values that round: the folded constants are Mesa's
/// bit for bit (a constant that differs in one bit differs in the words).
#[test]
fn rounded_values_are_mesas() {
    mesa_words("rounding");
}
