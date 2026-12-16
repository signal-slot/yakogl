// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `deqp_rest2_linkoff_basic49` (`tools/mali/testdata/`):
//! dEQP-GLES2 `shaders.random.basic_expression.fragment.49`, the one shape
//! of the host refusal family "a Mali link whose stages place a varying at
//! different offsets" (plan #435, item linkoff-lower). The pair is the one
//! of `link_varyread_bx49` (tests/mali_link_varyread.rs), drawn again.
//!
//! The link itself needed nothing: since plan #494's fix-ba65-regress the
//! fragment walk keeps `e` read (`Fs::zero_kept`), so both stages lay `g`,
//! `d`, `e`, `f` out as one vec4 at 0 and the program links. What differed
//! from Mesa was the fragment program, in three places (`nir_fs/`):
//!
//! * the colour's x lane, `(2.375 * e) * -0.0`. Mesa keeps the product: the
//!   -0.0 shares its `vec2` with `f`, so `fmul(a, -0.0)` does not match the
//!   pair (`MKVEC.v2i16 r2, u2.w1.h0, r2^.h1`, then `FMA.v2f16 r1, r1^,
//!   r2^, 0x0.neg`). The walk's constant-product rule folded the lane to
//!   the constant -0.0; in the pair walk it now keeps a product that folds
//!   to -0.0 as it keeps one that folds to +0.0 (fs_rules.rs);
//! * the operand forms of that product, which the gate admits where the
//!   kept product by -0.0 is in the colour (selection.rs
//!   `zero_kept_products`): the constant pair times the `vec2` of two
//!   lanes, `FMA.v2f16 r1, u2.w0, r1^, 0x0.neg` of `MKVEC.v2i16 r1, r2.h0,
//!   r0.h0`;
//! * the order of the two conversions. That `vec2(e, d)` reads a lane of
//!   each aligned pair of the load, `e` first, so the `f2fmp` of (e, f)
//!   stands before the one of (d, g): `V2F32_TO_V2F16 r2, r2^, r3^`, then
//!   `V2F32_TO_V2F16 r0, r1^, r0^` (selection.rs, the lazy conversions).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_rest2_linkoff
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// random.basic_expression.fragment.49 is Mesa's program to the byte, both
/// stages.
#[test]
fn basic49() {
    mali_ref::assert_matches("deqp_rest2_linkoff_basic49");
}
