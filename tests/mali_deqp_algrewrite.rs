// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_res_algebraic_rewrite*` (plan #377,
//! misc shape `algebraic_rewrite`, `docs/notes/mali-deqp-misc.md` section
//! "algebraic_rewrite: the factored column sums"): a matrix times or over a
//! float whose columns are summed into the colour, `fadd(fmul(a, b),
//! fmul(a, c))`, which Mesa factors into `fmul(a, fadd(b, c))`
//! (`nir_opt_algebraic.py:246`) and `Fs::shared_factor` now factors the
//! same way.
//!
//! All three compile byte-equal and run: `const_highp_mat2` (a pan_shc reference,
//! its FAU words the driver fills `null`, which `mali_ref` compares as any value),
//! `mul_uniform_lowp_mat3` (shim) and `div_dynamic_lowp_mat2`, the shape's
//! example pair (`tools/mali/testdata/deqp_shapes/misc_algebraic_rewrite.
//! {vert,frag}`), whose colour lanes of the factored product are lowered
//! since plan #387 mali-train-5d, step FC-R4a (`nir_fs.rs` `column_lanes`);
//! `shape_pair_compiles` checks the shape pair itself.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_algrewrite
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::AlgebraicForm`, which no case of the shape may meet again.
const ALGEBRAIC: &str = "a shape Mesa's algebraic rules rewrite without a reference";

/// `matrix.mul.const_highp_mat2_float_fragment` (the pair ref-residue drew
/// from the stale shape example with pan_shc; the same pair as
/// `deqp_misc_constmat_mat2_highp`, drawn on the shim): the constant column
/// sum folded, no factoring left to do.
#[test]
fn const_highp_mat2() {
    mali_ref::assert_matches("deqp_res_algebraic_rewrite");
}

/// `matrix.mul.uniform_lowp_mat3_float_fragment`: the three uniform
/// columns' products by `v_coords` summed, factored twice as Mesa's
/// `fadd(c, fadd(a, b))` (`FADD.v2f16 r1, u2.w0, u2.w1`, `FADD.v2f16 r1,
/// u4.w0, r1^`), then one product. The mediump case is
/// `deqp_irindex_mat3_uniform_conv` (`tests/mali_deqp_irindex.rs`).
#[test]
fn mul_uniform_lowp_mat3() {
    mali_ref::assert_matches("deqp_res_algebraic_rewrite_mul_uniform_lowp_mat3");
}

/// `matrix.div.dynamic_lowp_mat2_float_fragment`, the shape's example
/// (`deqp_shapes/misc_algebraic_rewrite.{vert,frag}`): past
/// `AlgebraicForm` (`res[0][1] + res[1][1]` factored), its colour a lane
/// of each column's product (`FMA.v2f16` of one lane each) and the factored
/// sum.
#[test]
fn div_dynamic_lowp_mat2() {
    mali_ref::assert_matches("deqp_res_algebraic_rewrite_div_dynamic_lowp_mat2");
}

/// The shape pair, the same program as `div_dynamic_lowp_mat2`'s
/// reference, compiles: no case of the shape meets the factoring's
/// refusal again.
#[test]
fn shape_pair_compiles() {
    let shape = mali_ref::compile_pair(
        include_str!("../tools/mali/testdata/deqp_shapes/misc_algebraic_rewrite.vert"),
        include_str!("../tools/mali/testdata/deqp_shapes/misc_algebraic_rewrite.frag"),
    );
    if let Err(e) = shape {
        assert!(!e.contains(ALGEBRAIC), "misc_algebraic_rewrite: refused by the factoring again: {e}");
        panic!("misc_algebraic_rewrite: refused: {e}");
    }
}
