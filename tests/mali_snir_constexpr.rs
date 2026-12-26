// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on dEQP-GLES2
//! programs whose constant expressions it refused (issue #31625), each now
//! the path's own and Mesa 26.2.1's in words, FAU words and facts:
//!
//! - a product of two constant matrix constructors as a `const` matrix's
//!   initializer (`const mat3 a = mat3(3.0) * mat3(4.0);`,
//!   `constant_expressions.operators.math_mat_*`): each column is the
//!   constant ast_to_hir evaluated (glsl_const.rs `fold`);
//! - an integer sum `reassociate_constant` reorders across a grafted local
//!   (`random.scalar_conversion.combined.64`): from_ir/reassoc.rs makes the
//!   swap where the tree's operand is the local's read;
//! - a literal beside a sum of constants (`int(false) + k + j.x` of an `int
//!   k` initialized with a constant, `random.all_features.vertex.61`): a
//!   grafted local's read of a constant is that constant, and
//!   `reassociate_constant` moves nothing of constants.
//!
//! The fixtures are `tests/fixtures/mali_snir_constexpr/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from dEQP-GLES2's log (the case is
//! named in its `.license`), each `expect.json` drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_constexpr/<name> --instrument shim`.
//! `tests/mali_ref` does the compare. The G31's bytes of the same programs
//! are `tools/mali/testdata/v7/consts/`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_constexpr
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

/// Fixture `name` of `tests/fixtures/mali_snir_constexpr/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_constexpr");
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
/// through the back end's entry points it is byte-equal to Mesa's words in
/// every region.
fn assert_taken_and_mesa(name: &str) {
    let _one = serial();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn constant_matrix_products_are_mesa_s() {
    assert_taken_and_mesa("math_mat_vertex");
    assert_taken_and_mesa("math_mat_fragment");
}

#[test]
fn an_integer_sum_across_a_grafted_local_is_mesa_s() {
    assert_taken_and_mesa("rnd_scalar_combined_64");
}

#[test]
fn a_literal_beside_a_constant_sum_is_mesa_s() {
    assert_taken_and_mesa("rnd_all_vertex_61");
}
