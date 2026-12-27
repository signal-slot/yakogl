// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 `shaders.constant_expressions.operators.math_mat_vertex`
//! and `math_mat_fragment` programs: `const` matrix locals whose
//! initializers are matrix expressions of constants,
//!
//! ```glsl
//! const mat3 a = mat3(3.0) * mat3(4.0);
//! const mat4 b = mat4(a[1][1])*2.0;
//! const mat2 c = mat2(b[0][0]) / 3.0;
//! out0 = c[0][0]+c[1][0];
//! ```
//!
//! ast_to_hir folds each `const` initializer to its constant and assigns
//! that (`rhs = constant_value`, ast_to_hir.cpp:4867-4871); a read GLSL
//! evaluates (`a[1][1]` in `b`'s initializer) is the variable's constant
//! value, so `a` and `b` are never read and GLSL's dead code removes them.
//! glsl_const.rs `fold` folds such a local's columns (`const_matrix`) and
//! drops the stores of one nothing reads afterwards; the translation
//! builds the assignment of `c` as a local's constructor of constants
//! (from_ir/locals.rs `const_matrix`, `Tx::local_constant_store`), with the
//! declaration's constant initializer at the top of `main`.
//!
//! The fixtures are `tests/fixtures/mali_snir_matconst_local/<name>.{vert,
//! frag,expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_matconst_local/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_matconst_local");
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
    let _keep = yakogl::shaderc::online::store::test_keep();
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
    let _one = yakogl::shaderc::online::store::test_lock();
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "{name}: the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} differs from its reference:\n{}", d.join("\n"));
}

/// The three `const` matrix locals in the vertex shader, `out0` a varying.
#[test]
fn math_mat_vertex() {
    gives_mesas_words("math_mat_vertex");
}

/// The same in the fragment shader, `out0` a global read by `isOk`.
#[test]
fn math_mat_fragment() {
    gives_mesas_words("math_mat_fragment");
}
