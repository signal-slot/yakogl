// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! eight dEQP-GLES2 `shaders.texture_functions.fragment` programs:
//! `texture2D`, `texture2DProj` (vec3 and vec4 coordinate) and `textureCube`,
//! each plain and with a bias. They compile to Mesa's words; the vertex-stage
//! programs of the group are pinned by `mali_snir_vstex`.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_texfunc/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_texfunc/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_texfunc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_texfunc/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_texfunc");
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
fn texture2d_fragment() {
    gives_mesas_words("texture2d_fragment");
}

#[test]
fn texture2d_bias_fragment() {
    gives_mesas_words("texture2d_bias_fragment");
}

#[test]
fn texture2dproj_vec3_fragment() {
    gives_mesas_words("texture2dproj_vec3_fragment");
}

#[test]
fn texture2dproj_vec3_bias_fragment() {
    gives_mesas_words("texture2dproj_vec3_bias_fragment");
}

#[test]
fn texture2dproj_vec4_fragment() {
    gives_mesas_words("texture2dproj_vec4_fragment");
}

#[test]
fn texture2dproj_vec4_bias_fragment() {
    gives_mesas_words("texture2dproj_vec4_bias_fragment");
}

#[test]
fn texturecube_fragment() {
    gives_mesas_words("texturecube_fragment");
}

#[test]
fn texturecube_bias_fragment() {
    gives_mesas_words("texturecube_bias_fragment");
}
