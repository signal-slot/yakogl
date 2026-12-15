// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A folded highp colour constant is rounded to fp16 as Mesa rounds it
//! (`_mesa_float_to_half`: round to nearest even, an underflow to a signed
//! zero or an fp16 subnormal), plan #494 item fix-colour-rtne (contract C17
//! of design-matrix, MixedPrecision U17).
//!
//! - `deqp_colour_rtne_mat4_mul`: `matrix.mul.const_highp_mat4_mat4_fragment`,
//!   a constant colour of the lanes 1.82, 0.79, 0.01 and 1.0, which fp16
//!   does not hold exactly. Mesa writes the words `0x3a523f48` and
//!   `0x3c00211f`; the colour word used to need an exact half
//!   (`nir_fs/words.rs` `word_of`), and the program was refused as
//!   MixedPrecision.
//! - `deqp_newtext_fp16_sub_highp_mat3`: `matrix.sub.const_highp_mat3_mat3_vertex`,
//!   whose folded varying has a tiny negative lane below fp16's normal
//!   range; Mesa writes `0x8000` for it, where `select::f16_rtne` gave None
//!   (`nir_fs/vectorise.rs`).
//!
//! Both sites now round with `select::f16_round` (`f16_rtne`, and an
//! underflow to an fp16 subnormal or a signed zero). `f16_rtne` itself
//! keeps refusing an underflow: its other callers' folds have no reference
//! of one (`tests/mali_const_rcp16.rs` pins `1.0 / 30000.0` as refused).
//!
//! The mat4 reference was drawn with `tools/mali/deqp_ref.sh --instrument
//! shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`) from the program
//! that `tools/cts/deqp-es2-programs.sh` extracted (VK-GL-CTS 93bca01).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_colour_rtne
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn mat4_mul_colour_rounds() {
    mali_ref::assert_matches("deqp_colour_rtne_mat4_mul");
}

#[test]
fn mat3_sub_underflow_is_signed_zero() {
    mali_ref::assert_matches("deqp_newtext_fp16_sub_highp_mat3");
}
