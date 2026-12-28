// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.conditionals.if` and
//! `shaders.swizzles.vector_swizzles`. They compile to Mesa's words in the
//! stage named; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_linkage/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_linkage/<name> --instrument shim`
//! (with `--zero-uniforms` for the programs of `ZERO_UNIFORMS`).
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_linkage
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The programs whose reference is drawn with `--zero-uniforms`: they hold a
/// structure uniform whose members the harness cannot set, so every uniform
/// word is 0 on both sides.
const ZERO_UNIFORMS: &[&str] = &[
    "linkage_uniform_struct",
    "linkage_uniform_struct_fragment_only",
    "linkage_uniform_struct_partial",
    "linkage_uniform_struct_partial_bvec2_vec2",
    "linkage_uniform_struct_partial_vec4_struct",
    "linkage_uniform_struct_use_case_rip",
    "linkage_uniform_struct_use_case_rip_sans_highp",
    "linkage_uniform_struct_vertex_only",
];

/// Fixture `name` of `tests/fixtures/mali_snir_pin_linkage/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_linkage");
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
fn linkage_uniform_struct() {
    gives_mesas_words("linkage_uniform_struct");
}

#[test]
fn linkage_uniform_struct_fragment_only() {
    gives_mesas_words("linkage_uniform_struct_fragment_only");
}

#[test]
fn linkage_uniform_struct_partial() {
    gives_mesas_words("linkage_uniform_struct_partial");
}

#[test]
fn linkage_uniform_struct_partial_bvec2_vec2() {
    gives_mesas_words("linkage_uniform_struct_partial_bvec2_vec2");
}

#[test]
fn linkage_uniform_struct_partial_vec4_struct() {
    gives_mesas_words("linkage_uniform_struct_partial_vec4_struct");
}

#[test]
fn linkage_uniform_struct_use_case_rip() {
    gives_mesas_words("linkage_uniform_struct_use_case_rip");
}

#[test]
fn linkage_uniform_struct_use_case_rip_sans_highp() {
    gives_mesas_words("linkage_uniform_struct_use_case_rip_sans_highp");
}

#[test]
fn linkage_uniform_struct_vertex_only() {
    gives_mesas_words("linkage_uniform_struct_vertex_only");
}

#[test]
fn linkage_varying_1() {
    gives_mesas_words("linkage_varying_1");
}

#[test]
fn linkage_varying_2() {
    gives_mesas_words("linkage_varying_2");
}

#[test]
fn linkage_varying_3() {
    gives_mesas_words("linkage_varying_3");
}

#[test]
fn linkage_varying_4() {
    gives_mesas_words("linkage_varying_4");
}

#[test]
fn linkage_varying_5() {
    gives_mesas_words("linkage_varying_5");
}

#[test]
fn linkage_varying_6() {
    gives_mesas_words("linkage_varying_6");
}

#[test]
fn linkage_varying_7() {
    gives_mesas_words("linkage_varying_7");
}

#[test]
fn linkage_varying_differing_precision_1() {
    gives_mesas_words("linkage_varying_differing_precision_1");
}

#[test]
fn linkage_varying_differing_precision_2() {
    gives_mesas_words("linkage_varying_differing_precision_2");
}

#[test]
fn linkage_varying_differing_precision_3() {
    gives_mesas_words("linkage_varying_differing_precision_3");
}

#[test]
fn linkage_varying_readback_1() {
    gives_mesas_words("linkage_varying_readback_1");
}

#[test]
fn linkage_varying_type_float() {
    gives_mesas_words("linkage_varying_type_float");
}

#[test]
fn linkage_varying_type_mat2() {
    gives_mesas_words("linkage_varying_type_mat2");
}

#[test]
fn linkage_varying_type_mat3() {
    gives_mesas_words("linkage_varying_type_mat3");
}

#[test]
fn linkage_varying_type_mat4() {
    gives_mesas_words("linkage_varying_type_mat4");
}

#[test]
fn linkage_varying_type_vec2() {
    gives_mesas_words("linkage_varying_type_vec2");
}

#[test]
fn linkage_varying_type_vec3() {
    gives_mesas_words("linkage_varying_type_vec3");
}

#[test]
fn linkage_varying_type_vec4() {
    gives_mesas_words("linkage_varying_type_vec4");
}

#[test]
fn qualification_order_parameters_valid_parameter_precision_fragment() {
    gives_mesas_words("qualification_order_parameters_valid_parameter_precision_fragment");
}

#[test]
fn qualification_order_parameters_valid_parameter_precision_vertex() {
    gives_mesas_words("qualification_order_parameters_valid_parameter_precision_vertex");
}

#[test]
fn qualification_order_parameters_valid_storage_parameter_fragment() {
    gives_mesas_words("qualification_order_parameters_valid_storage_parameter_fragment");
}

#[test]
fn qualification_order_parameters_valid_storage_parameter_precision_vertex() {
    gives_mesas_words("qualification_order_parameters_valid_storage_parameter_precision_vertex");
}

#[test]
fn qualification_order_parameters_valid_storage_precision_vertex() {
    gives_mesas_words("qualification_order_parameters_valid_storage_precision_vertex");
}
