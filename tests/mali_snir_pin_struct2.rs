// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.struct.local` and `shaders.struct.uniform`
//! programs that `mali_snir_pin_struct` does not pin (fixture names `local_*`
//! and `uniform_*`; `struct_nested_struct` programs are another item's). They
//! compile to Mesa's words in the stage named.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_struct2/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_struct2/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_struct2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_struct2/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_struct2");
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

/// The entry points one at a time (the compiler's scratch and record cache
/// are process-wide; tests run on threads).
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The shader NIR path takes the program; without a kept loop's pass
/// counter (`mali_ref::route_without_loop_cap`) it is Mesa's words, and the
/// product's program is Mesa's but for that counter (the back end's one
/// deliberate deviation, docs/notes/mali-loop-board-failures.md). A
/// structure uniform's members are set in every draw (`members_set`).
fn gives_mesas_words(name: &str) {
    let r = load(name);
    {
        let _one = serial();
        assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    }
    let plain = mali_ref::route_without_loop_cap(&r.vs, &r.fs)
        .expect("the shader NIR path")
        .program
        .unwrap_or_else(|e| panic!("{name}: the pair without the loop cap is refused: {e:?}"));
    let d = mali_ref::differences_members(&r, &plain, true);
    assert!(d.is_empty(), "{name}: without the loop cap, differs from its reference:\n{}", d.join("\n"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members_but_cap(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference but for the loop cap:\n{}", d.join("\n"));
}

#[test]
fn local_return_vertex() {
    gives_mesas_words("local_return_vertex");
}

#[test]
fn local_loop_assignment_fragment() {
    gives_mesas_words("local_loop_assignment_fragment");
}

#[test]
fn local_nested_equal_vertex() {
    gives_mesas_words("local_nested_equal_vertex");
}

#[test]
fn uniform_sampler_nested_fragment() {
    gives_mesas_words("uniform_sampler_nested_fragment");
}

#[test]
fn local_struct_array_vertex() {
    gives_mesas_words("local_struct_array_vertex");
}

#[test]
fn local_nested_not_equal_fragment() {
    gives_mesas_words("local_nested_not_equal_fragment");
}

#[test]
fn local_nested_loop_assignment_vertex() {
    gives_mesas_words("local_nested_loop_assignment_vertex");
}

#[test]
fn uniform_struct_array_vertex() {
    gives_mesas_words("uniform_struct_array_vertex");
}

#[test]
fn local_parameter_inout_mediump_vertex() {
    gives_mesas_words("local_parameter_inout_mediump_vertex");
}

#[test]
fn local_nested_fragment() {
    gives_mesas_words("local_nested_fragment");
}

#[test]
fn local_array_member_fragment() {
    gives_mesas_words("local_array_member_fragment");
}

#[test]
fn uniform_sampler_vertex() {
    gives_mesas_words("uniform_sampler_vertex");
}

#[test]
fn uniform_array_member_vertex() {
    gives_mesas_words("uniform_array_member_vertex");
}

#[test]
fn local_parameter_fragment() {
    gives_mesas_words("local_parameter_fragment");
}

#[test]
fn local_struct_array_dynamic_index_fragment() {
    gives_mesas_words("local_struct_array_dynamic_index_fragment");
}

#[test]
fn uniform_nested_vertex() {
    gives_mesas_words("uniform_nested_vertex");
}

#[test]
fn local_basic_not_equal_fragment() {
    gives_mesas_words("local_basic_not_equal_fragment");
}

#[test]
fn local_nested_conditional_assignment_fragment() {
    gives_mesas_words("local_nested_conditional_assignment_fragment");
}

#[test]
fn local_basic_equal_fragment() {
    gives_mesas_words("local_basic_equal_fragment");
}

#[test]
fn local_parameter_inout_lowp_vertex() {
    gives_mesas_words("local_parameter_inout_lowp_vertex");
}

#[test]
fn local_conditional_assignment_fragment() {
    gives_mesas_words("local_conditional_assignment_fragment");
}

#[test]
fn local_nested_loop_assignment_fragment() {
    gives_mesas_words("local_nested_loop_assignment_fragment");
}

#[test]
fn local_basic_not_equal_vertex() {
    gives_mesas_words("local_basic_not_equal_vertex");
}

#[test]
fn local_nested_vertex() {
    gives_mesas_words("local_nested_vertex");
}

#[test]
fn local_parameter_out_highp_vertex() {
    gives_mesas_words("local_parameter_out_highp_vertex");
}

#[test]
fn uniform_struct_array_dynamic_index_vertex() {
    gives_mesas_words("uniform_struct_array_dynamic_index_vertex");
}

#[test]
fn local_nested_conditional_assignment_vertex() {
    gives_mesas_words("local_nested_conditional_assignment_vertex");
}

#[test]
fn uniform_sampler_nested_vertex() {
    gives_mesas_words("uniform_sampler_nested_vertex");
}

#[test]
fn local_parameter_nested_vertex() {
    gives_mesas_words("local_parameter_nested_vertex");
}

#[test]
fn local_array_member_dynamic_index_vertex() {
    gives_mesas_words("local_array_member_dynamic_index_vertex");
}

#[test]
fn local_struct_array_fragment() {
    gives_mesas_words("local_struct_array_fragment");
}

#[test]
fn local_basic_fragment() {
    gives_mesas_words("local_basic_fragment");
}

#[test]
fn uniform_basic_fragment() {
    gives_mesas_words("uniform_basic_fragment");
}

#[test]
fn uniform_sampler_in_array_function_arg_vertex() {
    gives_mesas_words("uniform_sampler_in_array_function_arg_vertex");
}

#[test]
fn local_conditional_assignment_vertex() {
    gives_mesas_words("local_conditional_assignment_vertex");
}

#[test]
fn local_dynamic_loop_assignment_vertex() {
    gives_mesas_words("local_dynamic_loop_assignment_vertex");
}

#[test]
fn uniform_array_member_fragment() {
    gives_mesas_words("uniform_array_member_fragment");
}

#[test]
fn local_parameter_inout_lowp_fragment() {
    gives_mesas_words("local_parameter_inout_lowp_fragment");
}

#[test]
fn uniform_sampler_array_vertex() {
    gives_mesas_words("uniform_sampler_array_vertex");
}

#[test]
fn local_parameter_out_mediump_vertex() {
    gives_mesas_words("local_parameter_out_mediump_vertex");
}

#[test]
fn local_array_member_dynamic_index_fragment() {
    gives_mesas_words("local_array_member_dynamic_index_fragment");
}

#[test]
fn local_parameter_inout_highp_fragment() {
    gives_mesas_words("local_parameter_inout_highp_fragment");
}

#[test]
fn local_parameter_out_lowp_vertex() {
    gives_mesas_words("local_parameter_out_lowp_vertex");
}

#[test]
fn uniform_dynamic_loop_struct_array_fragment() {
    gives_mesas_words("uniform_dynamic_loop_struct_array_fragment");
}
