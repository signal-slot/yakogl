// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2's `shaders.fragdata.valid_uniform_index` and
//! `valid_dynamic_index`: `gl_FragData[i] = v_color` with `i` a uniform or
//! a value computed from a varying.
//!
//! GLSL declares `gl_FragData` as an array of `gl_MaxDrawBuffers` (8 on
//! Panfrost) vec4s. Mesa keeps the store at the run-time index through the
//! link: `nir_lower_io_vars_to_temporaries` makes the array a temporary
//! stored at the index and copied out whole at the end, so the fragment
//! shader still reads the index when `nir_opt_varyings` runs (the vertex
//! shader keeps `v_index`). Bifrost's
//! `nir_lower_indirect_derefs_to_if_else_trees` on the temporaries then
//! leaves each element written on one path and undefined on the others,
//! so every copy-out stores the one value, and
//! `panfrost_nir_remove_fragcolor_stores` does not touch them (it is for a
//! lowered gl_FragColor only): the words blend the value into each of the
//! 8 render targets and read no index. The front end folds the store onto
//! element 0 (lower.rs, one draw buffer) and keeps the index's value; the
//! translation (from_ir vars.rs `frag_data_index`, `Tx::frag_data_store`)
//! makes glsl_to_nir's store through `deref_array` of the 8-element
//! output, and `pan_nir_lower_fs_outputs` (io_fs.rs) blends every render
//! target with a colour.
//!
//! The fixtures are `tests/fixtures/mali_snir_fragdata_index/<name>.{vert,
//! frag,expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml; the case and program are named in each
//! `.license`), the `expect.json` drawn with `tools/mali/deqp_ref.sh <vert>
//! <frag> <prefix> --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fragdata_index
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_fragdata_index/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_fragdata_index");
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

/// `gl_FragData[u_index]`: a uniform index.
#[test]
fn fragdata_valid_uniform_index() {
    gives_mesas_words("fragdata_valid_uniform_index");
}

/// `gl_FragData[int(v_index)]`: an index computed from a varying, which
/// the link keeps live in the vertex shader.
#[test]
fn fragdata_valid_dynamic_index() {
    gives_mesas_words("fragdata_valid_dynamic_index");
}

/// A store to element 0 beside one at a uniform's index: one variable, the
/// array.
#[test]
fn fragdata_static_and_uniform() {
    gives_mesas_words("fragdata_static_and_uniform");
}

/// An index expression, stored under an `if`.
#[test]
fn fragdata_index_expr() {
    gives_mesas_words("fragdata_index_expr");
}

/// The index is a constant call of a built-in: a constant element, no
/// array.
#[test]
fn fragdata_const_call() {
    gives_mesas_words("fragdata_const_call");
}
