// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! local arrays read at a run-time index inside a loop Mesa keeps: the
//! dEQP-GLES2 `indexing.tmp_array.*_const_write_dynamic_loop_read_*`
//! programs, a 40-element array written at constant indices and summed by
//! `for (int i = 0; i < ui_four; i++) res += arr[i];`. The bound is a
//! uniform, so `nir_opt_loop_unroll` does not unroll the loop; Mesa keeps
//! it, and the array stays in the thread's scratch memory
//! (`nir_lower_vars_to_explicit_types`, `nir_lower_explicit_io`,
//! bifrost_nir.c:998-1006, tests/mali_snir_tmpdyn.rs) with the
//! `load_scratch` of `arr[i]` in the loop body, an `IADD.u32` of the
//! scaled index to `thread_local_pointer` and a `LOAD` of the
//! thread-local segment every pass.
//!
//! Each program is Mesa 26.2.1's in words, FAU words and facts but for the
//! kept loop's pass counter (`src/shaderc/online/mali/snir/loop_cap.rs`,
//! the back end's one DELIBERATE deviation,
//! docs/notes/mali-loop-board-failures.md): without the counter
//! (`mali_ref::route_without_loop_cap`) it is byte-equal to the reference,
//! with it longer by the counter's words alone (`mali_ref::assert_capped`).
//!
//! The fixtures are `tests/fixtures/mali_snir_tmploop/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_tmploop/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_tmploop
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::mali::isa;

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Fixture `name` of `tests/fixtures/mali_snir_tmploop/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_tmploop");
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

/// The words of `p`'s two stages, padding left out.
fn texts(p: &mali_ref::Pair) -> Vec<String> {
    p.vs.code
        .iter()
        .chain(&p.fs.code)
        .filter(|&&w| w != 0)
        .map(|&w| {
            let mut s = String::new();
            isa::describe_word(w, &mut s).expect("a word");
            s
        })
        .collect()
}

/// Fixture `name` is the shader NIR path's (it refuses nothing of it);
/// without the kept loop's pass counter the program is byte-equal to
/// Mesa's words in every region; with it, it holds the counter of its one
/// kept loop (the cap, 4096 passes: `ui_four` is read at run time), its
/// three words (the start, the step, the compare with 0 the loop's integer
/// test takes as its third source, as tests/mali_snir_loop_cap.rs pins
/// them) and nothing else new. The counter takes a register, so the
/// allocation around it may differ by one `MOV`: in the vec4 programs the
/// address of the `LOAD.i64` lands in its pair's register and one `MOV` of
/// Mesa's is left out.
fn assert_taken_and_mesa_but_cap(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences(&r, &plain);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let (with, without) = (texts(&pair), texts(&plain));
    let has = |f: &dyn Fn(&str) -> bool| with.iter().filter(|t| f(t)).count();
    assert_eq!(has(&|t| t.starts_with("IADD_IMM.i32") && t.ends_with(", 0x0, #0x1000")), 1, "{name}: {with:#?}");
    assert_eq!(has(&|t| t.starts_with("IADD_IMM.i32 ") && t.ends_with(", #0xFFFFFFFF")), 1, "{name}: {with:#?}");
    assert_eq!(has(&|t| t.starts_with("ICMP_OR.s32.lt.m1 ") && t.ends_with(", 0x0, 0x0")), 1, "{name}: {with:#?}");
    /* the counter's three words, and at most one MOV more or fewer
     * where the allocation around the counter's register differs */
    assert!(
        (without.len() + 2..=without.len() + 4).contains(&with.len()),
        "{name}: {} words with the loop cap, {} without:\n{with:#?}\n{without:#?}",
        with.len(),
        without.len()
    );
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// float_const_write_dynamic_loop_read_fragment`: a `mediump float[40]`, one
/// `LOAD.i16` a pass.
#[test]
fn a_float_array_read_in_a_kept_loop_of_a_fragment_shader() {
    assert_taken_and_mesa_but_cap("float_loop_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec2_const_write_dynamic_loop_read_fragment`: a `mediump vec2[40]`, one
/// 32-bit word an element.
#[test]
fn a_vec2_array_read_in_a_kept_loop_of_a_fragment_shader() {
    assert_taken_and_mesa_but_cap("vec2_loop_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec3_const_write_dynamic_loop_read_fragment`: a `mediump vec3[40]` of 6-byte
/// elements, three `LOAD.i16` a pass.
#[test]
fn a_vec3_array_read_in_a_kept_loop_of_a_fragment_shader() {
    assert_taken_and_mesa_but_cap("vec3_loop_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec4_const_write_dynamic_loop_read_fragment`: a `mediump vec4[40]`, one
/// `LOAD.i64` a pass.
#[test]
fn a_vec4_array_read_in_a_kept_loop_of_a_fragment_shader() {
    assert_taken_and_mesa_but_cap("vec4_loop_fs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// float_const_write_dynamic_loop_read_vertex`: a `mediump float[40]` in a
/// vertex shader.
#[test]
fn a_float_array_read_in_a_kept_loop_of_a_vertex_shader() {
    assert_taken_and_mesa_but_cap("float_loop_vs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec2_const_write_dynamic_loop_read_vertex`: a `mediump vec2[40]` in a vertex
/// shader.
#[test]
fn a_vec2_array_read_in_a_kept_loop_of_a_vertex_shader() {
    assert_taken_and_mesa_but_cap("vec2_loop_vs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec3_const_write_dynamic_loop_read_vertex`: a `mediump vec3[40]` in a vertex
/// shader.
#[test]
fn a_vec3_array_read_in_a_kept_loop_of_a_vertex_shader() {
    assert_taken_and_mesa_but_cap("vec3_loop_vs");
}

/// `dEQP-GLES2.functional.shaders.indexing.tmp_array.
/// vec4_const_write_dynamic_loop_read_vertex`: a `mediump vec4[40]` in a vertex
/// shader.
#[test]
fn a_vec4_array_read_in_a_kept_loop_of_a_vertex_shader() {
    assert_taken_and_mesa_but_cap("vec4_loop_vs");
}
