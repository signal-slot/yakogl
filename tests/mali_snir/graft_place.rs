// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on the place of a
//! local or a built-in's value in an expression with a later call, held to
//! Mesa 26.2.1's words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/graft_place/, beside Mesa's
//! words for the G31, which product_bifrost_tests.rs reads; the G310's
//! references are in tools/mali/testdata/g310/graft_place/, each drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument shim`.

/// `b * f(x)`: `b` is not grafted past the call; `a * b + step(e, x)`: the
/// compare is made in the sum.
#[test]
fn locals_and_built_ins_stay_ahead_of_a_later_call() {
    crate::compare_order::programs_are_mesa_s("graft_place");
}

/// The programs of testdata/g310/converted_matrix: a mediump
/// matrix times a highp expression: the matrix is converted into its
/// `flattening_tmp` ahead of the vector's `mat_op_to_vec`
/// (from_ir/matrix.rs `Tx::mat_vec`).
#[test]
fn a_converted_matrix_goes_ahead_of_the_vector() {
    crate::compare_order::programs_are_mesa_s("converted_matrix");
}

/// The programs of testdata/g310/block_end: what stands on
/// which side of the block that refract or faceforward ends. `lane_*`: the
/// lanes of the constructor it is in come after it, its own arguments and the
/// built-ins before it stay ahead. `vector_*`: a built-in that is a product's
/// vector, or in one, stays ahead. `constant_choice*`: a `?:` of a constant
/// condition ends no block (from_ir/cf.rs `steps`, glsl_ir.rs `defer_rhs`).
/// `product_*`: a matrix product that an argument of the built-in reads goes
/// ahead of that argument's statement, wherever the built-in itself is made.
/// `look_up_*`: the same of a look-up at the built-in's value.
#[test]
fn what_a_built_in_with_an_if_leaves_on_each_side() {
    crate::compare_order::programs_are_mesa_s("block_end");
}

/// The programs of testdata/g310/argument_product: a matrix product is
/// flattened ahead of the argument's statement that reads it. `built_in_*`:
/// the product is an argument itself, or in an operation made with one
/// (`clamp(m * v, 0.0, 1.0)`).
#[test]
fn a_product_in_an_argument_goes_ahead_of_that_argument() {
    crate::compare_order::programs_are_mesa_s("argument_product");
}

/// The programs of testdata/g310/product_vector: the vector of a matrix
/// product is a look-up, a local's right-hand side, lanes of a variable or
/// another product, on either side of the matrix.
#[test]
fn a_product_s_vector_is_any_expression() {
    crate::compare_order::programs_are_mesa_s("product_vector");
}

/// The programs of testdata/g310/product_order: the products `m * v` and
/// `v * m` of one statement are made in one order, that in which GLSL
/// flattens them.
#[test]
fn a_statement_s_products_are_made_in_one_order() {
    crate::compare_order::programs_are_mesa_s("product_order");
}

/// `texture2DProj(s, normalize(m * v))`: the coordinate is read twice, so
/// `normalize` is a statement of its own, the product ahead of it.
#[test]
fn a_product_in_a_coordinate_read_twice_goes_ahead_of_its_built_in() {
    crate::compare_order::programs_are_mesa_s("look_up_retval");
}

/// The same with the projective look-ups of GLSL ES 3.00.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_product_in_a_coordinate_of_es3_goes_ahead_of_its_built_in() {
    crate::compare_order::programs_are_mesa_s("look_up_retval_es3");
}

/// The programs of testdata/g310/half_argument: a mediump variable, or
/// a mediump call's value, passed to a built-in that computes at 32 bits and
/// reads it more than once or inside its `if`: converted once, ahead of the
/// call (from_ir/lowerp_args.rs).
#[test]
fn a_half_argument_is_converted_once() {
    crate::compare_order::programs_are_mesa_s("half_argument");
}

/// `min(k, 5)`, `clamp(k, ivec3(-2), ivec3(5))`: an integer constant is read
/// as it is.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_integer_constant_argument_is_read_as_it_is() {
    crate::compare_order::programs_are_mesa_s("const_int");
}

/// `t = u[i] - v; .. reflect(t, w)`: the index is made with the element,
/// where the local's right-hand side is.
#[test]
fn an_index_goes_with_the_right_hand_side_it_is_in() {
    crate::compare_order::programs_are_mesa_s("graft_index");
}

/// tools/mali/testdata/v7/graft_crossed: a grafted local that holds a matrix
/// product (`m * v`, `m * (u[i] + v)`, `v * m`), or a look-up with one in its
/// coordinate, in a built-in, in an `if`'s condition too, alone and beside a
/// call whose body has an `if`; and `v * m` in a constructor with a statement
/// between, or with a store to `v` between, which keeps it where it is.
///
/// Revert checks:
/// - `own` of `defer_rhs` (nir/from_ir/glsl_ir.rs) without `LoadUniformIdx`:
///   `element_call_h` is refused.
/// - `graft_held_products` (glsl_ir.rs) without `look_up_products`:
///   the `look_up_times_` pairs are refused; `grafted_place` without its
///   look-up's arm: `look_up_condition_m` is; without both `look_up_step_m`.
/// - `arguments_of_a_later_block` (nir/from_ir/call.rs) that finds nothing:
///   `look_up_call_h` has other words than Mesa's.
/// - `Tx::instr` (nir/from_ir/alu.rs) without `ahead`: `opcode_call_h` is
///   refused.
/// - `Tx::instr` that places that statement after the previous one, as
///   `retval_statement` does, and not where the built-in stands: the
///   `index_choice_` pairs are refused.
/// - without `vec_mat::grafted` (nir/from_ir/vec_mat.rs)
///   `vec_times_mat_call_h` is refused, and without `vec_mat::reads_local`
///   `vec_times_mat_stored_h` has other words than Mesa's.
#[test]
fn a_grafted_local_with_a_product_goes_to_its_built_in_whole() {
    crate::compare_order::programs_are_mesa_s("graft_crossed");
}

/// `r = dot(v.x, u[n].x) * (q ? a : b)`: a built-in or a look-up that stays
/// ahead of the `?:` keeps its element's index.
#[test]
fn an_index_stays_with_a_built_in_ahead_of_a_choice() {
    crate::compare_order::programs_are_mesa_s("graft_kept");
}

/// `t = m * v; .. (0.5 > 0.25 ? t : v) * k`: a product's local is not
/// grafted into the branch of a constant condition.
#[test]
fn a_product_s_local_stays_outside_a_constant_choice() {
    crate::compare_order::programs_are_mesa_s("constant_choice");
}

/// `if (u[n].x > dot(vec2(a, b), v.xy))`: a condition's element at a
/// run-time index is made at the `if`, after the statements of the
/// constructor, the `?:` or the call on the other side (from_ir/cf.rs
/// `defer_conds`); a look-up ahead of a call stays ahead of it.
/// `index_look_up`: a look-up's statement goes ahead of the condition with
/// its index (`with_operands`; without it the pairs are refused).
#[test]
fn a_condition_s_element_is_made_at_the_if() {
    crate::compare_order::programs_are_mesa_s("cond_index");
}

/// `if (q && h.x > dot(vec2(a, b), v.xy))`, and `||`, `?:`: the right side
/// is made in the order of the source in its branch: the constructor, the
/// built-in or the call, then what the branch's assignment reads
/// (nir/from_ir/cf.rs `Step::Pick`). Without the step in glsl_ir.rs
/// `defer_rhs` the first pair is refused.
#[test]
fn a_branch_s_value_is_made_in_the_order_of_the_source() {
    crate::compare_order::programs_are_mesa_s("branch_order");
}
