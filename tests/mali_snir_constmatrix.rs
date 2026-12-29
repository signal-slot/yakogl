// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! the dEQP-GLES2 programs of four classes it refused, each now the
//! path's own and Mesa 26.2.1's in words, FAU words and facts:
//!
//! - a constant matrix product (`mediump mat2 res = in0 * in1;` of `const`
//!   matrices, `matrix.mul.const_*`): glsl_const.rs `mat_term` evaluates
//!   the front end's `fmul`/`ffma` terms as GLSL's mul template does (a sum
//!   from 0.0 of the products in column order, nothing fused), and `++` and
//!   `--` of a constant as the sum they are;
//! - a `?:` of a constant condition (`false ? 0.0 : (true ? 5.3 : 1.0)`,
//!   `constant_expressions.operators.selection_*`): the operand the
//!   condition chooses (ast_to_hir.cpp:1973-1978);
//! - an integer reduction of three or more sums or products (`v.x + v.y +
//!   v.z + v.w`, `functions.datatypes.int_ivec4_*`,
//!   `functions.misc.multi_arg_int_*`): glsl.rs rebalances it as
//!   `do_rebalance_tree` does a float one (opt_rebalance_tree.cpp:166-257);
//! - GLSL's `reassociate_constant` beside a constant expression that is no
//!   literal (`random.*`): a tree nothing reads is skipped, two literals'
//!   negations are made literals, a `const` variable's read beside the
//!   constant the walk meets, a constructor is a constant only where
//!   ast_to_hir folded it (not after a graft), and a grafted local's read
//!   in a tree of constants is its right-hand side.
//!
//! The fixtures are `tests/fixtures/mali_snir_constmatrix/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in its `.license`), each
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_constmatrix/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_constmatrix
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

/// Fixture `name` of `tests/fixtures/mali_snir_constmatrix/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_constmatrix");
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

/// `matrix.mul.const_mediump_mat2_mat2_fragment`: a product of two `const`
/// mediump matrices as a local's initializer.
#[test]
fn constant_matrix_product_mediump_mat2() {
    assert_taken_and_mesa("mul_const_mediump_mat2_mat2_fragment");
}

/// `matrix.mul.const_highp_mat4_mat4_vertex`: four terms a column.
#[test]
fn constant_matrix_product_highp_mat4() {
    assert_taken_and_mesa("mul_const_highp_mat4_mat4_vertex");
}

/// `constant_expressions.operators.selection_fragment`: `?:` of constant
/// conditions in a `const` initializer.
#[test]
fn constant_selection() {
    assert_taken_and_mesa("selection_fragment");
}

/// `functions.misc.multi_arg_int_fragment`: `v.x + v.y + v.z + v.w` of an
/// `ivec4` parameter, rebalanced.
#[test]
fn integer_reduction_rebalanced_fragment() {
    assert_taken_and_mesa("multi_arg_int_fragment");
}

/// `functions.datatypes.int_ivec4_vertex`.
#[test]
fn integer_reduction_rebalanced_vertex() {
    assert_taken_and_mesa("int_ivec4_vertex");
}

/// `random.trigonometric.vertex.73`: `(K + v) + vec4(n, ..)` of a local
/// `n` initialized with a constant: the constructor is no constant
/// expression in GLSL (its argument is no constant before the grafts).
#[test]
fn constructor_constant_only_before_the_grafts() {
    assert_taken_and_mesa("trigonometric_vertex_73");
}

/// `random.scalar_conversion.combined.93`: `f * -0.25 * -1.25` (two
/// negations of literals) and an expression statement of a product with a
/// `const` operand.
#[test]
fn negated_literals_and_an_unread_tree() {
    assert_taken_and_mesa("scalar_conversion_combined_93");
}

/// `random.basic_expression.combined.45`: `u + -3.0 + -3.0`,
/// `b * -1.0 * u`.
#[test]
fn negated_literals_in_sums_and_products() {
    assert_taken_and_mesa("basic_expression_combined_45");
}

/// `random.all_features.fragment.41`: `g * K * x * d.stpq` of `const vec4
/// g, d` in a mediump fragment shader.
#[test]
fn const_read_beside_the_constant_the_walk_meets() {
    assert_taken_and_mesa("all_features_fragment_41");
}

/// `random.conditionals.combined.35`: `K1 * r * K3` of a local `r`
/// initialized with a sum of constants (grafted).
#[test]
fn grafted_constant_in_a_product_of_constants() {
    assert_taken_and_mesa("conditionals_combined_35");
}
