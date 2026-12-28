// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.operator` (fixture names `<function>_<precision>_<type>_<stage>`).
//! They compile to Mesa's words in the stage named; no test pinned them (the
//! 13 of `tests/mali_snir_pin_operators.rs` are other programs).
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_operator/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_operator/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_operator
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_operator/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_operator");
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
/// deliberate deviation, docs/notes/mali-loop-board-failures.md). A
/// structure uniform's members are set in every draw (`members_set`).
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
fn acos_highp_vec4_vertex() {
    gives_mesas_words("acos_highp_vec4_vertex");
}

#[test]
fn add_highp_vec2_fragment() {
    gives_mesas_words("add_highp_vec2_fragment");
}

#[test]
fn all_bvec4_vertex() {
    gives_mesas_words("all_bvec4_vertex");
}

#[test]
fn abs_highp_vec3_fragment() {
    gives_mesas_words("abs_highp_vec3_fragment");
}

#[test]
fn exp_highp_vec2_vertex() {
    gives_mesas_words("exp_highp_vec2_vertex");
}

#[test]
fn equal_lowp_vec4_fragment() {
    gives_mesas_words("equal_lowp_vec4_fragment");
}

#[test]
fn cross_mediump_vec3_vertex() {
    gives_mesas_words("cross_mediump_vec3_vertex");
}

#[test]
fn equal_highp_ivec2_fragment() {
    gives_mesas_words("equal_highp_ivec2_fragment");
}

#[test]
fn bool_fragment_() {
    gives_mesas_words("bool_fragment_");
}

#[test]
fn no_side_effects_mediump_bool_vec2_vertex() {
    gives_mesas_words("no_side_effects_mediump_bool_vec2_vertex");
}

#[test]
fn minus_lowp_vec3_vertex() {
    gives_mesas_words("minus_lowp_vec3_vertex");
}

#[test]
fn asin_mediump_float_fragment() {
    gives_mesas_words("asin_mediump_float_fragment");
}

#[test]
fn add_assign_effect_mediump_ivec3_vertex() {
    gives_mesas_words("add_assign_effect_mediump_ivec3_vertex");
}

#[test]
fn any_bvec2_fragment() {
    gives_mesas_words("any_bvec2_fragment");
}

#[test]
fn ceil_highp_float_vertex() {
    gives_mesas_words("ceil_highp_float_vertex");
}

#[test]
fn exp2_highp_vec4_fragment() {
    gives_mesas_words("exp2_highp_vec4_fragment");
}

#[test]
fn greaterThan_highp_vec2_vertex() {
    gives_mesas_words("greaterThan_highp_vec2_vertex");
}

#[test]
fn distance_highp_vec2_fragment() {
    gives_mesas_words("distance_highp_vec2_fragment");
}

#[test]
fn greaterThan_mediump_ivec3_vertex() {
    gives_mesas_words("greaterThan_mediump_ivec3_vertex");
}

#[test]
fn bool_vertex_() {
    gives_mesas_words("bool_vertex_");
}

#[test]
fn side_effects_highp_bool_vec2_fragment() {
    gives_mesas_words("side_effects_highp_bool_vec2_fragment");
}

#[test]
fn not_bool_fragment() {
    gives_mesas_words("not_bool_fragment");
}

#[test]
fn atan_highp_vec3_vertex() {
    gives_mesas_words("atan_highp_vec3_vertex");
}

#[test]
fn add_assign_result_highp_ivec2_fragment() {
    gives_mesas_words("add_assign_result_highp_ivec2_fragment");
}

#[test]
fn equal_bvec2_vertex() {
    gives_mesas_words("equal_bvec2_vertex");
}

#[test]
fn clamp_highp_vec4_fragment() {
    gives_mesas_words("clamp_highp_vec4_fragment");
}

#[test]
fn inversesqrt_mediump_vec3_vertex() {
    gives_mesas_words("inversesqrt_mediump_vec3_vertex");
}

#[test]
fn greaterThanEqual_highp_vec2_fragment() {
    gives_mesas_words("greaterThanEqual_highp_vec2_fragment");
}

#[test]
fn dot_highp_vec4_vertex() {
    gives_mesas_words("dot_highp_vec4_vertex");
}

#[test]
fn greaterThanEqual_mediump_ivec4_fragment() {
    gives_mesas_words("greaterThanEqual_mediump_ivec4_fragment");
}

#[test]
fn bvec2_fragment_() {
    gives_mesas_words("bvec2_fragment_");
}

#[test]
fn no_side_effects_lowp_float_int_vertex() {
    gives_mesas_words("no_side_effects_lowp_float_int_vertex");
}

#[test]
fn plus_highp_ivec4_vertex() {
    gives_mesas_words("plus_highp_ivec4_vertex");
}

#[test]
fn cos_lowp_vec4_fragment() {
    gives_mesas_words("cos_lowp_vec4_fragment");
}

#[test]
fn div_highp_ivec2_vertex() {
    gives_mesas_words("div_highp_ivec2_vertex");
}

#[test]
fn not_bvec2_fragment() {
    gives_mesas_words("not_bvec2_fragment");
}

#[test]
fn floor_mediump_vec2_vertex() {
    gives_mesas_words("floor_mediump_vec2_vertex");
}

#[test]
fn log_highp_float_fragment() {
    gives_mesas_words("log_highp_float_fragment");
}

#[test]
fn lessThan_highp_vec3_vertex() {
    gives_mesas_words("lessThan_highp_vec3_vertex");
}

#[test]
fn faceforward_mediump_vec2_fragment() {
    gives_mesas_words("faceforward_mediump_vec2_fragment");
}

#[test]
fn lessThan_mediump_ivec3_vertex() {
    gives_mesas_words("lessThan_mediump_ivec3_vertex");
}

#[test]
fn bvec2_vertex_() {
    gives_mesas_words("bvec2_vertex_");
}

#[test]
fn side_effects_lowp_bool_vec2_fragment() {
    gives_mesas_words("side_effects_lowp_bool_vec2_fragment");
}

#[test]
fn post_decrement_effect_mediump_float_fragment() {
    gives_mesas_words("post_decrement_effect_mediump_float_fragment");
}

#[test]
fn sin_lowp_float_vertex() {
    gives_mesas_words("sin_lowp_float_vertex");
}

#[test]
fn div_assign_effect_mediump_ivec3_fragment() {
    gives_mesas_words("div_assign_effect_mediump_ivec3_fragment");
}

#[test]
fn notEqual_bvec2_vertex() {
    gives_mesas_words("notEqual_bvec2_vertex");
}

#[test]
fn fract_highp_float_fragment() {
    gives_mesas_words("fract_highp_float_fragment");
}

#[test]
fn log2_highp_float_vertex() {
    gives_mesas_words("log2_highp_float_vertex");
}

#[test]
fn lessThanEqual_highp_vec3_fragment() {
    gives_mesas_words("lessThanEqual_highp_vec3_fragment");
}

#[test]
fn length_mediump_vec3_vertex() {
    gives_mesas_words("length_mediump_vec3_vertex");
}

#[test]
fn lessThanEqual_lowp_ivec3_fragment() {
    gives_mesas_words("lessThanEqual_lowp_ivec3_fragment");
}

#[test]
fn highp_float_fragment_() {
    gives_mesas_words("highp_float_fragment_");
}

#[test]
fn no_side_effects_lowp_vec4_vertex() {
    gives_mesas_words("no_side_effects_lowp_vec4_vertex");
}

#[test]
fn post_decrement_result_mediump_ivec3_vertex() {
    gives_mesas_words("post_decrement_result_mediump_ivec3_vertex");
}

#[test]
fn tan_mediump_vec2_fragment() {
    gives_mesas_words("tan_mediump_vec2_fragment");
}

#[test]
fn div_assign_result_highp_ivec2_int_vertex() {
    gives_mesas_words("div_assign_result_highp_ivec2_int_vertex");
}

#[test]
fn all_bvec3_fragment() {
    gives_mesas_words("all_bvec3_fragment");
}

#[test]
fn max_mediump_vec3_vertex() {
    gives_mesas_words("max_mediump_vec3_vertex");
}

#[test]
fn pow_highp_vec2_fragment() {
    gives_mesas_words("pow_highp_vec2_fragment");
}
