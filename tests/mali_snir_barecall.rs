// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! a function of the shader's own that returns a built-in's call bare,
//! dEQP-GLES2's `bool isOk (...) { return all(lessThanEqual(...)); }`
//! (src/shaderc/online/nir/from_ir/user_calls.rs `bare_retval`). Mesa's
//! ast_to_hir inlines the built-in at once, its value assigned to a
//! temporary `all_retval`; GLSL grafts nothing into a return value, so
//! glsl_to_nir stores the value in that variable and `return_tmp` from
//! its read, and `nir_inline_functions` puts the callee's body in the
//! caller's place. The path makes the same variable. A constant argument
//! of a one-lane parameter read as a scalar operand (`eps * abs(b)`) is
//! the parameter variable's read broadcast, as nir_build_alu makes it.
//!
//! Each fixture is a dEQP-GLES2 program the path refused before with "a
//! built-in's call a function returns bare": it is now the path's own and
//! Mesa 26.2.1's in words, FAU words and facts.
//!
//! The fixtures are `tests/fixtures/mali_snir_barecall/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_barecall/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_barecall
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

/// Fixture `name` of `tests/fixtures/mali_snir_barecall/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_barecall");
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

/// `dEQP-GLES2.functional.shaders.swizzles.vector_swizzles.
/// mediump_vec4_ar_fragment`: `isOk (vec2 a, vec2 b, float eps)` of a
/// swizzled varying against a uniform, its constant `eps` read as a
/// scalar operand twice.
#[test]
fn a_swizzle_checked_by_a_bare_all() {
    assert_taken_and_mesa("swizzle_vec4_ar_fs");
}

/// `dEQP-GLES2.functional.shaders.conversions.vector_combine.
/// bvec2_bvec2_to_vec4_fragment`: a vector combined from two bool
/// vectors, checked by `isOk (vec4 a, vec4 b, float eps)`.
#[test]
fn a_combined_vector_checked_by_a_bare_all() {
    assert_taken_and_mesa("combine_bvec2_bvec2_fs");
}

/// `dEQP-GLES2.functional.shaders.conversions.scalar_to_vector.
/// bool_to_vec4_fragment`: `vec4(bool)` checked by the bare `all`.
#[test]
fn a_scalar_to_vector_conversion_checked_by_a_bare_all() {
    assert_taken_and_mesa("scalar_bool_to_vec4_fs");
}

/// `dEQP-GLES2.functional.shaders.linkage.varying_type_vec3`: a vec3
/// varying checked by `isOk (vec3 a, vec3 b, float eps)`.
#[test]
fn a_varying_checked_by_a_bare_all() {
    assert_taken_and_mesa("varying_vec3");
}

/// `dEQP-GLES2.functional.shaders.preprocessor.builtin.
/// line_and_file_fragment`: `__LINE__` and `__FILE__` values checked by
/// the bare `all`.
#[test]
fn preprocessor_values_checked_by_a_bare_all() {
    assert_taken_and_mesa("line_and_file_fs");
}

/// A mediump float built-in returned bare, whose `<name>_retval` is a
/// 16-bit temporary lower_precision returns through a `lowerp`, is the
/// path's now (user_calls.rs `bare_half`; tests/mali_snir_func_agg.rs
/// holds Mesa's words of `return max(..)` in dEQP's array_arguments
/// programs).
#[test]
fn a_16_bit_built_in_returned_bare_is_taken() {
    let _one = serial();
    const VS: &str = "attribute highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    const FS: &str = "precision mediump float;\nuniform vec4 u;\n\
        float f (float x) { return sin(x); }\n\
        void main() { gl_FragColor = vec4(f(u.x), 0.0, 0.0, 1.0); }\n";
    let v = path_verdict(VS, FS);
    assert_eq!(v, "ok");
}
