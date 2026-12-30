// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on a structure
//! whose initializer reads an outer one of its name, held to Mesa 26.2.1's
//! words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/scope/, beside Mesa's words
//! for the G31, which product_bifrost_tests.rs reads; the G310's references
//! are in tools/mali/testdata/g310/scope/, each drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument shim`.

/// `{ S q = q; }`: the inner `q` is the outer one's copy.
#[test]
fn an_initializer_reads_the_outer_structure_of_its_name() {
    crate::compare_order::programs_are_mesa_s("scope");
}
