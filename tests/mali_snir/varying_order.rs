// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path on fragment shaders that read their varyings
//! or write their outputs in another order than they declare them, held to
//! Mesa 26.2.1's words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/varying_order/ and
//! output_order/, beside Mesa's words for the G31, which
//! product_bifrost_tests.rs reads; the G310's references are in the
//! directories of the same names in tools/mali/testdata/g310/, each drawn
//! with `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument
//! shim`.

/// The packed varyings are loaded in the order of the declarations
/// (`lower_packed_inputs`, gl_nir_lower_packed_varyings.c:957-992), not in
/// the order the body reads them.
#[test]
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00
fn varyings_are_loaded_in_the_order_of_their_declarations() {
    crate::compare_order::programs_are_mesa_s("varying_order");
}

/// The outputs are written at the end of `main` in the order of the
/// declarations (`emit_output_copies_impl`,
/// nir_lower_io_vars_to_temporaries.c:113-147), not in the order the body
/// writes them.
#[test]
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00
fn outputs_are_converted_in_the_order_of_their_declarations() {
    crate::compare_order::programs_are_mesa_s("output_order");
}
