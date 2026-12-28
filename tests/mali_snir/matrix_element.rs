// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on elements of a
//! uniform array of matrices in matrix expressions, held to Mesa 26.2.1's
//! words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/matrix_element/, beside Mesa's
//! words for the G31, which product_bifrost_tests.rs reads; the G310's
//! references are in tools/mali/testdata/g310/matrix_element/, each drawn
//! with `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument
//! shim`.
/// `v.x * b[0] + v.y * b[i]`: the element is read in place for each column,
/// with its index.
#[test]
fn matrix_elements_in_expressions_are_mesa_s() {
    crate::compare_order::programs_are_mesa_s("matrix_element");
}
