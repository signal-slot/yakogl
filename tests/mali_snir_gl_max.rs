// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the 14 dEQP-GLES2 `shaders.builtin_variable.max_*` programs that read a
//! gl_Max* constant (the two `max_vertex_attribs` ones are in
//! tests/mali_snir_pin_builtinvar.rs).
//!
//! Why these programs gave other words than Mesa's with the harvest as it
//! is: dEQP writes the limit it reads with `glGetIntegerv` into the source
//! (`gl_MaxDrawBuffers == (<limit> + int(floor(v * 4.0) + 0.05))`), so the
//! harvest's literal is the harvesting driver's (V3D's) and no front end
//! can give Mesa's words for it: Mesa folds the built-in to its own limit
//! (builtin_variables.cpp `add_const`, resolved by constant folding in
//! glsl_to_nir) and compares it with the literal, the translation here
//! folds ours (`reflect::builtin_constant`) the same way. With the literal
//! of the limit of the driver compiled for, both are Mesa's words; that is
//! the program dEQP writes for the driver, and what this test pins.
//!
//! The fixtures are `tests/fixtures/mali_snir_gl_max/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`). The
//! `expect.json` is Mesa 26.2.1's, drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> <prefix> --instrument shim` from the pair with the literal
//! set to Mesa's limit; the test sets the literal to Mesa's limit for the
//! check of the fixture and to this driver's for the compile.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_gl_max
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::reflect::builtin_constant;

/// The limit of Mesa 26.2.1's panfrost on the G610, per constant (the
/// literal of tests/fixtures/mali_snir_builtinconst's programs).
const MESA: &[(&str, i64)] = &[
    ("gl_MaxVertexAttribs", 16),
    ("gl_MaxVertexUniformVectors", 4088),
    ("gl_MaxFragmentUniformVectors", 4095),
    ("gl_MaxVaryingVectors", 32),
    ("gl_MaxTextureImageUnits", 32),
    ("gl_MaxVertexTextureImageUnits", 32),
    ("gl_MaxCombinedTextureImageUnits", 96),
    ("gl_MaxDrawBuffers", 8),
];

/// Fixture `name` of `tests/fixtures/mali_snir_gl_max/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_gl_max");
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

/// `src` with the literal `constant` is compared with set to `limit`.
fn with_limit(src: &str, constant: &str, limit: i64) -> String {
    let key = format!("{constant} == (");
    let Some(at) = src.find(&key) else { return src.to_string() };
    let from = at + key.len();
    let to = from + src[from..].find(' ').expect("the literal ends");
    format!("{}{limit}{}", &src[..from], &src[to..])
}

/// The program is the shader NIR path's and Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let _one = yakogl::shaderc::online::store::test_lock();
    let r = load(name);
    let (constant, mesa) = MESA
        .iter()
        .find(|(c, _)| r.vs.contains(c) || r.fs.contains(c))
        .map(|&(c, m)| (c, m))
        .unwrap_or_else(|| panic!("{name}: reads no gl_Max constant"));
    let ours = builtin_constant(constant, false).expect("an ES 1.00 built-in constant");
    // The fixture is the harvest's: its literal is not Mesa's, which the
    // reference was drawn with; it is the V3D's, so neither side's.
    let mesa_pair = (with_limit(&r.vs, constant, mesa), with_limit(&r.fs, constant, mesa));
    assert_ne!(mesa_pair, (r.vs.clone(), r.fs.clone()), "{name}: the harvest literal is not Mesa's limit");
    let (vs, fs) = (with_limit(&r.vs, constant, ours), with_limit(&r.fs, constant, ours));
    let pair = mali_ref::compile_pair(&vs, &fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn max_combined_texture_image_units_fragment() {
    gives_mesas_words("max_combined_texture_image_units_fragment");
}

#[test]
fn max_combined_texture_image_units_vertex() {
    gives_mesas_words("max_combined_texture_image_units_vertex");
}

#[test]
fn max_draw_buffers_fragment() {
    gives_mesas_words("max_draw_buffers_fragment");
}

#[test]
fn max_draw_buffers_vertex() {
    gives_mesas_words("max_draw_buffers_vertex");
}

#[test]
fn max_fragment_uniform_vectors_fragment() {
    gives_mesas_words("max_fragment_uniform_vectors_fragment");
}

#[test]
fn max_fragment_uniform_vectors_vertex() {
    gives_mesas_words("max_fragment_uniform_vectors_vertex");
}

#[test]
fn max_texture_image_units_fragment() {
    gives_mesas_words("max_texture_image_units_fragment");
}

#[test]
fn max_texture_image_units_vertex() {
    gives_mesas_words("max_texture_image_units_vertex");
}

#[test]
fn max_varying_vectors_fragment() {
    gives_mesas_words("max_varying_vectors_fragment");
}

#[test]
fn max_varying_vectors_vertex() {
    gives_mesas_words("max_varying_vectors_vertex");
}

#[test]
fn max_vertex_texture_image_units_fragment() {
    gives_mesas_words("max_vertex_texture_image_units_fragment");
}

#[test]
fn max_vertex_texture_image_units_vertex() {
    gives_mesas_words("max_vertex_texture_image_units_vertex");
}

#[test]
fn max_vertex_uniform_vectors_fragment() {
    gives_mesas_words("max_vertex_uniform_vectors_fragment");
}

#[test]
fn max_vertex_uniform_vectors_vertex() {
    gives_mesas_words("max_vertex_uniform_vectors_vertex");
}
