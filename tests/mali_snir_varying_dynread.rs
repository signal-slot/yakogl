// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! varying arrays read at a run-time index in a fragment shader. The
//! fragment stage is in Panfrost's `support_indirect_inputs`
//! (bifrost_compile.h:146-148), so `nir_lower_io_passes` does not run
//! `nir_lower_io_indirect_loads` on it (nir_lower_io.c:1476-1479) and the
//! `load_interpolated_input` keeps its run-time offset and its array's
//! slot count through the link:
//!
//! - `nir_opt_varyings` marks every slot of the array indirect, leaves
//!   its stores and loads where they are and compacts the other varyings
//!   around it (nir_opt_varyings.c:1432-1447, :1805-1843, :5508-5536);
//! - `nir_unlower_io_to_vars` makes one array variable of the slots and
//!   reads its element at `0 + offset` (nir_unlower_io_to_vars.c:333-349,
//!   :608-614);
//! - the driver's `nir_lower_indirect_derefs_to_if_else_trees` on the
//!   inputs (pan_shader.c:568-569) makes the read a binary search on the
//!   index with one direct load an element, which `nir_lower_io` makes a
//!   `load_interpolated_input` of that element's slot.
//!
//! Each fixture is a dEQP-GLES2 `indexing.varying_array.vec4_*_dynamic_read`
//! program (a `mediump vec4 var[4]`, four uniform indices) the path refused
//! before at `nir_lower_io_indirect_loads` with "an IO access at a run-time
//! offset": it is now the path's own in both stages and Mesa 26.2.1's in
//! words, FAU words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_varying_dynread/<name>.{vert,
//! frag,expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_varying_dynread/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_varying_dynread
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

/// Fixture `name` of `tests/fixtures/mali_snir_varying_dynread/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_varying_dynread");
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

/// `dEQP-GLES2.functional.shaders.indexing.varying_array.
/// vec4_static_write_dynamic_read`: the vertex shader writes each element
/// at a constant index.
#[test]
fn the_elements_written_at_constant_indices() {
    assert_taken_and_mesa("static_write");
}

/// `dEQP-GLES2.functional.shaders.indexing.varying_array.
/// vec4_static_loop_write_dynamic_read`: the vertex shader writes the
/// elements in a loop of a constant count.
#[test]
fn the_elements_written_in_a_constant_loop() {
    assert_taken_and_mesa("static_loop_write");
}

/// `dEQP-GLES2.functional.shaders.indexing.varying_array.
/// vec4_dynamic_write_dynamic_read`: the vertex shader writes the elements
/// at uniform indices.
#[test]
fn the_elements_written_at_uniform_indices() {
    assert_taken_and_mesa("dynamic_write");
}

/// `dEQP-GLES2.functional.shaders.indexing.varying_array.
/// vec4_dynamic_loop_write_dynamic_read`: the vertex shader writes the
/// elements in a loop to a uniform bound.
#[test]
fn the_elements_written_in_a_loop_to_a_uniform_bound() {
    assert_taken_and_mesa("dynamic_loop_write");
}
