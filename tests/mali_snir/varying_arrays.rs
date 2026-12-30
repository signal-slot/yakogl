// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on varyings that
//! are arrays of one element, and arrays of matrices, held to Mesa 26.2.1's
//! words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/varying_arrays/, beside
//! Mesa's words for the G31, which product_bifrost_tests.rs reads; the
//! G310's references are in tools/mali/testdata/g310/varying_arrays/, each
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name>
//! --instrument shim`.

/// `varying float v[1];` is placed and packed as an array, as `v[2]` is
/// (gl_nir_link_varyings.c:3071-3076), and `mat2 v[2]` is one variable
/// whose slots are its columns.
#[test]
#[cfg(not(feature = "report-es2"))] // some are GLSL ES 3.00
fn varying_arrays_of_one_element_and_of_matrices_are_mesa_s() {
    crate::compare_order::programs_are_mesa_s("varying_arrays");
}
