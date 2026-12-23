// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) on local structure arrays read at a
//! run-time index that is an expression, or at several run-time indices
//! in one dereference chain: the dEQP-GLES2 `shaders.struct.local`
//! programs `loop_struct_array_*` and `dynamic_loop_struct_array_*`
//! (`rgb[i] = s[2-i].a`), `loop_nested_struct_array_*` and
//! `dynamic_loop_nested_struct_array_*` (`s[i].b[j].b[1].x`), and
//! `nested_struct_array_dynamic_index_*` (both:
//! `s[ui_one].b[ui_two].b[ui_zero+1].y`; translated, then stopped at the
//! structure Mesa keeps in scratch memory, see the last test).
//!
//! GLSL keeps each such read one `ir_dereference` whose array indices are
//! expressions, and glsl_to_nir evaluates each index where it
//! dereferences, the last index first (glsl_to_nir.cpp:2916-2929); the
//! front end makes the read a select among every element, a select over
//! the first index among selects over the next one, all comparing one
//! value of each index. The translation
//! (src/shaderc/online/nir/from_ir/aggregates.rs `index_reads`, `reads`,
//! `index_tree`, `Tx::index_read`) makes it the one dereference again: each
//! index's expression made whole at its place in the chain, then
//! `deref_var`, the chain and `load_deref`; the passes after it are
//! Mesa's (nir_lower_vars_to_ssa, or the array in scratch memory,
//! tests/mali_snir_tmpdyn.rs). A grafted local whose right-hand side holds
//! such a read moves it whole (from_ir/glsl_ir.rs `grafts`).
//!
//! Each program but the last two is Mesa 26.2.1's in words, FAU words and facts; the two
//! whose loop Mesa keeps (`dynamic_loop_nested_struct_array_*`) are so but
//! for the kept loop's pass counter (src/shaderc/online/mali/snir/
//! loop_cap.rs, the back end's one deliberate deviation,
//! docs/notes/mali-loop-board-failures.md; tests/mali_snir_tmploop.rs).
//!
//! The fixtures are `tests/fixtures/mali_snir_structidx/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_structidx/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_structidx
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

/// Fixture `name` of `tests/fixtures/mali_snir_structidx/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_structidx");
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
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// [`assert_taken_and_mesa`] of a program with a loop Mesa keeps: with
/// the kept loop's pass counter it differs from the reference, without it
/// (`mali_ref::route_without_loop_cap`) it is byte-equal.
fn assert_taken_and_mesa_but_cap(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    assert!(!mali_ref::differences(&r, &pair).is_empty(), "{name}: no kept loop's pass counter");
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
}

/// `dEQP-GLES2.functional.shaders.struct.local.loop_struct_array_vertex`:
/// `rgb[i] = s[2-i].a` in a loop of three passes, the index `2 - i`
/// made where `s` is dereferenced.
#[test]
fn an_expression_index_in_a_vertex_shader() {
    assert_taken_and_mesa("loop_struct_array_vs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.loop_struct_array_fragment`.
#[test]
fn an_expression_index_in_a_fragment_shader() {
    assert_taken_and_mesa("loop_struct_array_fs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// dynamic_loop_struct_array_vertex`: the same in a loop bounded by a
/// uniform.
#[test]
fn an_expression_index_in_a_uniform_bounded_loop_of_a_vertex_shader() {
    assert_taken_and_mesa("dynamic_loop_struct_array_vs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// dynamic_loop_struct_array_fragment`.
#[test]
fn an_expression_index_in_a_uniform_bounded_loop_of_a_fragment_shader() {
    assert_taken_and_mesa("dynamic_loop_struct_array_fs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// loop_nested_struct_array_vertex`: `s[i].b[j].b[1].x` and
/// `s[0].b[j].b[i].y` in two nested loops, two run-time indices in one
/// chain, each index read once.
#[test]
fn two_indices_in_one_chain_in_a_vertex_shader() {
    assert_taken_and_mesa("loop_nested_struct_array_vs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// loop_nested_struct_array_fragment`.
#[test]
fn two_indices_in_one_chain_in_a_fragment_shader() {
    assert_taken_and_mesa("loop_nested_struct_array_fs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// dynamic_loop_nested_struct_array_vertex`: the same in loops bounded by
/// uniforms, which Mesa keeps.
#[test]
fn two_indices_in_one_chain_in_kept_loops_of_a_vertex_shader() {
    assert_taken_and_mesa_but_cap("dynamic_loop_nested_struct_array_vs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// dynamic_loop_nested_struct_array_fragment`.
#[test]
fn two_indices_in_one_chain_in_kept_loops_of_a_fragment_shader() {
    assert_taken_and_mesa_but_cap("dynamic_loop_nested_struct_array_fs");
}

/// `dEQP-GLES2.functional.shaders.struct.local.
/// nested_struct_array_dynamic_index_{vertex,fragment}`: up to three
/// run-time indices in one chain, each a uniform's read or an expression
/// of them (`ui_one - 1`, `ui_one * ui_one`, `ui_two - ui_one`), the reads
/// in the right-hand sides of locals GLSL grafts into `vec4(r, g, b, a)`.
/// The translation takes them; no loop makes the indices constant, so
/// Mesa keeps `S s[2]` in scratch memory (bifrost_nir.c:975-1006), and
/// nir_lower_vars_to_explicit_types does not lay out a structure yet
/// (src/shaderc/online/nir/lower_explicit_io.rs). When it does, these
/// become [`assert_taken_and_mesa`] of their references, drawn beside the
/// others.
#[test]
fn expression_indices_in_one_chain_stop_at_the_structure_in_scratch_memory() {
    for name in ["nested_struct_array_dynamic_index_vs", "nested_struct_array_dynamic_index_fs"] {
        let _one = serial();
        let r = load(name);
        assert_eq!(
            path_verdict(&r.vs, &r.fs),
            "nir_lower_vars_to_explicit_types: a structure local in scratch memory",
            "{name}"
        );
    }
}
