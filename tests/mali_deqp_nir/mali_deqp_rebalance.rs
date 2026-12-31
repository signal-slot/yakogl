// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_rebalance_*` (plan #494, item
//! sf-rebalance-many): a value of several uses in a tree GLSL's
//! `do_rebalance_tree` looks at (src/shaderc/online/mali/glsl.rs). Such a
//! value is the argument of a function's `in` parameter, which the front
//! end forwards to each read of the parameter; in Mesa's tree each read
//! is a dereference of the parameter, a variable leaf, and the argument
//! is an rvalue of the call.
//!
//! - `param_sum_fs` (our text): `sum(v0 + v0.wzyx)` in a highp fragment
//!   shader, `sum` the dEQP `v.x + v.y + v.z + v.w`. The parameter is 32
//!   bits and so is the tree: a reduction of four parameter leaves, which
//!   Mesa balances, `(v.x + v.y) + (v.z + v.w)`.
//! - `param_arg_fs` (our text): `two(v0.x + v0.y + v0.z + v0.w)`, `two`
//!   squaring its parameter: the chain itself has several uses and is
//!   balanced as the call's argument.
//! - `deqp_misc2_rebalance_funcsum_fs`
//!   (`shaders.functions.misc.multi_arg_float_fragment`, the reference of
//!   `tests/mali_deqp_d/mali_deqp_misc2.rs`): the same `sum` in a mediump fragment
//!   shader. `lower_precision` lowers no parameter, so each read is
//!   converted (`f2fmp`), no tree is a reduction and the sums keep the
//!   source's order.
//! - `random_vs84` (`shaders.random.all_features.vertex.84`, verbatim).
//! - `random_vs54` (`shaders.random.all_features.vertex.54`, verbatim): no
//!   longer refused for its chain. The shader NIR path is byte-equal
//!   ([`SNIR_MATCHED`]); the old walks compile it to other words.
//! - `graft_cse_highp` (the first program of
//!   `shaders.invariance.highp.common_subexpression_1`, its highp
//!   arguments; item sf-rebalance-graft): `v_unrelated = a + b + c + d + e`
//!   with `a` and `d` assigned once and read once, which GLSL's
//!   `do_tree_grafting` moves into the sum before `do_rebalance_tree`. The
//!   grafted difference and product are expressions of other operations,
//!   so the sum is no reduction and keeps the source's order.
//! - `random_vs35` (`shaders.random.all_features.vertex.35`, verbatim): a
//!   product of vector constructors whose lane stores (`vec_ctor.x = ..`)
//!   the IR has between the product's instructions; GLSL emits them before
//!   the statement, and so does the rebuilt tree.
//!
//! The vertex twin of `funcsum_fs`
//! (`shaders.functions.misc.multi_arg_float_vertex`,
//! `deqp_arith_other_x_vs_mediump` of `tests/mali_deqp_a/mali_deqp_arith.rs`) is
//! byte-equal too (`funcsum_vs`): its sums keep Mesa's order, and the
//! vertex walk makes a mediump sum of attribute lanes at 16 bits, as Mesa
//! does (item fix-vs-sum16, `tests/mali_vs_sum16.rs`).
//!
//! Each dEQP pair is the program the host dEQP run compiled
//! (`tools/cts/deqp-es2-programs.sh`; `.license` sidecars); the references
//! are `tools/mali/deqp_ref.sh --instrument shim` draws.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_nir mali_deqp_rebalance::
//! ```
//!
//! With the shader NIR path in the product (the default build, and feature
//! `mali-shader-nir`) every reference of [`MATCHED`] and [`SNIR_MATCHED`] is
//! byte-equal.
//! `param_arg_fs` is so because GLSL's passes on that path
//! (glsl.rs `passes_nir`) take the argument's store to the expanded call's
//! `param` (snir/from_ir/user_calls.rs) as the `ir_call` rvalue it is in
//! GLSL, and balance it.
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The `deqp_rebalance_*` references that are byte-equal.
const MATCHED: [&str; 5] = ["param_sum_fs", "param_arg_fs", "random_vs84", "graft_cse_highp", "random_vs35"];

/// Those the shader NIR path alone makes byte-equal.
const SNIR_MATCHED: &[&str] = &["random_vs54"];

#[test]
fn rebalance_param_sum_fs() {
    mali_ref::assert_matches("deqp_rebalance_param_sum_fs");
}

#[test]
fn rebalance_param_arg_fs() {
    mali_ref::assert_matches("deqp_rebalance_param_arg_fs");
}

#[test]
fn rebalance_random_vs84() {
    mali_ref::assert_matches("deqp_rebalance_random_vs84");
}

/// A mediump tree reads the 32-bit parameter through a conversion: no
/// reduction, the source's order.
#[test]
fn rebalance_funcsum_fs() {
    mali_ref::assert_matches("deqp_misc2_rebalance_funcsum_fs");
}

/// The vertex twin (it was `MaliError::Rebalance`): its sums in Mesa's
/// order, at 16 bits.
#[test]
fn funcsum_vs() {
    mali_ref::assert_matches("deqp_arith_other_x_vs_mediump");
}

/// Two locals grafted into a sum (sf-rebalance-graft): their products and
/// differences end the reduction, nothing is reassociated.
#[test]
fn rebalance_graft_cse_highp() {
    mali_ref::assert_matches("deqp_rebalance_graft_cse_highp");
}

/// A product chain whose constructor stores sit between its instructions
/// (sf-rebalance-graft).
#[test]
fn rebalance_random_vs35() {
    mali_ref::assert_matches("deqp_rebalance_random_vs35");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles with other words than Mesa's")]
fn rebalance_random_vs54() {
    mali_ref::assert_matches("deqp_rebalance_random_vs54");
}

/// `random_vs54` is not refused for its chain: it compiles, or is refused
/// by name for another gap.
#[test]
fn random_vs54_is_not_refused_as_a_chain() {
    if let Err(e) = mali_ref::outcome("deqp_rebalance_random_vs54") {
        assert!(!e.contains("do_rebalance_tree"), "{e}");
    }
}

#[test]
fn contract() {
    let snir = if cfg!(mali_snir) { SNIR_MATCHED } else { &[] };
    let matched: Vec<&str> = MATCHED.iter().chain(snir).copied().collect();
    mali_ref::assert_contract("deqp_rebalance_", &matched, &[]);
}
