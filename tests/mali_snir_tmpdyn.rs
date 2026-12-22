// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! local arrays read at a run-time index that are too large for
//! `nir_lower_indirect_derefs_to_if_else_trees`: Panfrost lowers an
//! indirect access of a function-temp array of more than 8 elements no
//! further (bifrost_nir.c:975-982), so the array stays a variable after
//! `nir_lower_vars_to_ssa`, and `nir_lower_vars_to_explicit_types` with
//! `nir_lower_explicit_io` (bifrost_nir.c:998-1006) puts it in the
//! thread's scratch memory: `store_scratch` and `load_scratch` at byte
//! offsets, split by `nir_lower_mem_access_bit_sizes` so no access
//! straddles 16 bytes (`scratch_access_size_align_v9`), selected as
//! `STORE` and `LOAD` of the thread-local segment through
//! `thread_local_pointer` (`bi_handle_segment`, bifrost_compile.c).
//!
//! Each fixture is a dEQP-GLES2 `indexing.tmp_array.*_const_write_dynamic_read_*`
//! program (a 40-element array, a uniform index) the path refused before
//! at `nir_lower_vars_to_explicit_types` with "a local variable left after
//! nir_lower_vars_to_ssa": it is now the path's own in both stages and
//! Mesa 26.2.1's in words, FAU words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_tmpdyn/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_tmpdyn/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_tmpdyn
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_tmpdyn/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_tmpdyn");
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

/// Fixture `name` is the shader NIR path's (it refuses nothing of it), and
/// through the back end's entry points the program is byte-equal to Mesa's
/// words in every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let d = mali_ref::differences(&r, &pair);
            assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{name}: the pair is refused: {e}"),
    }
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// float_const_write_dynamic_read_fragment`: a `mediump float[40]`, each
/// element a 16-bit `STORE.i16` at its constant offset, four `LOAD.i16`
/// at `ui_* << 1`.
#[test]
fn a_float_array_in_a_fragment_shader() {
    assert_taken_and_mesa("float_dyn_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec2_const_write_dynamic_read_fragment`: a `mediump vec2[40]`, one
/// 32-bit word an element.
#[test]
fn a_vec2_array_in_a_fragment_shader() {
    assert_taken_and_mesa("vec2_dyn_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec3_const_write_dynamic_read_fragment`: a `mediump vec3[40]` of
/// 6-byte elements: a store that would straddle 16 bytes is split
/// (`STORE.i32` then `STORE.i16`), and each read is three `LOAD.i16` at
/// `ui_* * 6` and the next two halves.
#[test]
fn a_vec3_array_in_a_fragment_shader() {
    assert_taken_and_mesa("vec3_dyn_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec4_const_write_dynamic_read_vertex`: a `mediump vec4[40]` in a vertex
/// shader, `STORE.i64` and `LOAD.i64` an element, in both of its
/// variants (the position shader keeps the stores).
#[test]
fn a_vec4_array_in_a_vertex_shader() {
    assert_taken_and_mesa("vec4_dyn_vs");
}
