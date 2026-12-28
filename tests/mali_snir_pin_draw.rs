// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `functional.draw` and `functional.vertex_arrays` programs
//! (the vertex shader the draw tests build for their attributes, with the
//! fixed-colour fragment shader). `functional.clipping`, `polygon_offset`
//! and `rasterization` compile no program of their own (the harvest lists
//! them as no-program). Each compiles to Mesa's words; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_draw/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_draw/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_draw/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_draw");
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
fn va_attribute_count_4() {
    gives_mesas_words("va_attribute_count_4");
}

#[test]
fn va_attribute_count_5() {
    gives_mesas_words("va_attribute_count_5");
}

#[test]
fn va_normalize_byte2_vec4() {
    gives_mesas_words("va_normalize_byte2_vec4");
}

#[test]
fn draw_arrays_line_loop() {
    gives_mesas_words("draw_arrays_line_loop");
}

#[test]
fn draw_random_0() {
    gives_mesas_words("draw_random_0");
}

#[test]
fn va_first_byte_stride17() {
    gives_mesas_words("va_first_byte_stride17");
}

#[test]
fn draw_arrays_first_0() {
    gives_mesas_words("draw_arrays_first_0");
}

#[test]
fn va_attribute_count_2() {
    gives_mesas_words("va_attribute_count_2");
}

#[test]
fn draw_random_1() {
    gives_mesas_words("draw_random_1");
}

#[test]
fn va_attribute_count_7() {
    gives_mesas_words("va_attribute_count_7");
}

#[test]
fn va_attribute_count_6() {
    gives_mesas_words("va_attribute_count_6");
}

#[test]
fn draw_random_12() {
    gives_mesas_words("draw_random_12");
}

#[test]
fn va_output_vec3() {
    gives_mesas_words("va_output_vec3");
}

#[test]
fn va_attribute_count_3() {
    gives_mesas_words("va_attribute_count_3");
}

#[test]
fn va_attribute_count_8() {
    gives_mesas_words("va_attribute_count_8");
}
