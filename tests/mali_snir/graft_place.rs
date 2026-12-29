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
