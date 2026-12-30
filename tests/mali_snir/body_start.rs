// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on a function
//! whose first statement holds a built-in with an `if`, held to Mesa 26.2.1's
//! words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/body_start/, beside Mesa's
//! words for the G31, which product_bifrost_tests.rs reads; the G310's
//! references are in tools/mali/testdata/g310/body_start/, each drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument shim`.

/// `texture2D(s, refract(..)) * c`: the body's constants are stored at its
/// start, ahead of what the statement made before the `if`.
#[test]
fn a_body_that_starts_with_an_if_keeps_its_constants() {
    crate::compare_order::programs_are_mesa_s("body_start");
}
