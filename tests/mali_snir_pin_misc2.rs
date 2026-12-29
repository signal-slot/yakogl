// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the further dEQP-GLES2 programs `mali_snir_pin_misc` did not pin:
//! shader_api program_state and shader_source programs (reattach, replace,
//! detach, recompile, delete, split source) and default_vertex_attrib
//! vec2, vec4 and mat3. Each compiles to Mesa's words.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_misc2/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_misc2/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_misc2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_misc2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_misc2");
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
    gives_mesas_words_members(name, false);
}

/// [`gives_mesas_words`] for a program with a structure uniform: the
/// reference is drawn with gl_ref.py's member values (`members_set`).
fn gives_mesas_words_members(name: &str, members_set: bool) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, members_set);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn shader_api_reattach_shader_fragment() {
    gives_mesas_words("shader_api_reattach_shader_fragment");
}

#[test]
fn shader_api_replace_source_fragment_a() {
    gives_mesas_words("shader_api_replace_source_fragment_a");
}

#[test]
fn shader_api_replace_source_fragment_b() {
    gives_mesas_words("shader_api_replace_source_fragment_b");
}

#[test]
fn shader_api_replace_shader_fragment() {
    gives_mesas_words("shader_api_replace_shader_fragment");
}

#[test]
fn shader_api_replace_shader_vertex() {
    gives_mesas_words("shader_api_replace_shader_vertex");
}

#[test]
fn shader_api_split_source_vertex() {
    gives_mesas_words("shader_api_split_source_vertex");
}

#[test]
fn shader_api_detach_shader_vertex() {
    gives_mesas_words("shader_api_detach_shader_vertex");
}

#[test]
fn shader_api_detach_shader_fragment() {
    gives_mesas_words("shader_api_detach_shader_fragment");
}

#[test]
fn shader_api_recompile_shader_vertex() {
    gives_mesas_words("shader_api_recompile_shader_vertex");
}

#[test]
fn shader_api_recompile_shader_fragment() {
    gives_mesas_words("shader_api_recompile_shader_fragment");
}

#[test]
fn shader_api_reattach_shader_vertex() {
    gives_mesas_words("shader_api_reattach_shader_vertex");
}

#[test]
fn shader_api_delete_shader_vertex() {
    gives_mesas_words("shader_api_delete_shader_vertex");
}

#[test]
fn shader_api_replace_source_vertex_b() {
    gives_mesas_words("shader_api_replace_source_vertex_b");
}

#[test]
fn default_vertex_attrib_vec2() {
    gives_mesas_words("default_vertex_attrib_vec2");
}

#[test]
fn default_vertex_attrib_vec4() {
    gives_mesas_words("default_vertex_attrib_vec4");
}

#[test]
fn default_vertex_attrib_mat3() {
    gives_mesas_words("default_vertex_attrib_mat3");
}
