// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A highp constant folded into a mediump colour is rounded to fp16 as
//! Mesa's `_mesa_float_to_half` rounds it (util/half_float.c: to nearest,
//! a tie to the even mantissa), which is what NIR's fold of the colour's
//! `f2f16` leaves (plan #494, item fix-colour-rtne; select.rs `f16_mesa`,
//! read by `nir_fs/words.rs` `word_of` and `const_word`). The word builder
//! took only a constant fp16 holds exactly, so a folded `const highp`
//! matrix product refused (MixedPrecision), and the mediump pair leaf
//! (`nir_fs/vectorise.rs`) refused a constant that rounds under fp16's
//! normals (Fp16Inexact), as the link's constant of a vertex shader's
//! `const highp` difference does; the same difference folded in the
//! fragment shader compiled, with other halves than Mesa's.
//!
//! The unit cases are `_mesa_float_to_half_slow`'s branches, value by
//! value: ties, the subnormals, the underflow to a zero of the value's
//! sign and the overflow to an infinity.
//!
//! The `deqp_colour_rtne_*` references are the dEQP programs of the host
//! run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`) and, `_lit_subnormal`
//! and `_mul_subnormal`, two sources of this file's own that took the
//! refusal's place in the code generator's gap list; all drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_colour_rtne
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::select::{f16_mesa, PAST_END_NAN};

/// `f16_mesa` of the float `x`.
fn half(x: f32) -> Option<u16> {
    f16_mesa(x.to_bits())
}

/// 2 to the power `e`, exact.
fn pow2(e: i32) -> f32 {
    2f32.powi(e)
}

/// A value fp16 holds is itself, either sign.
#[test]
fn exact_values_stay() {
    assert_eq!(half(0.0), Some(0x0000));
    assert_eq!(half(-0.0), Some(0x8000));
    assert_eq!(half(1.0), Some(0x3c00));
    assert_eq!(half(-2.0), Some(0xc000));
    assert_eq!(half(0.5), Some(0x3800));
    assert_eq!(half(65504.0), Some(0x7bff));
    assert_eq!(half(pow2(-14)), Some(0x0400));
    assert_eq!(half(-pow2(-24)), Some(0x8001));
}

/// A value between two halves goes to the nearer one.
#[test]
fn nearest() {
    assert_eq!(half(0.1), Some(0x2e66));
    assert_eq!(half(0.2), Some(0x3266));
    assert_eq!(half(0.3), Some(0x34cd));
    assert_eq!(half(-0.3), Some(0xb4cd));
    assert_eq!(half(1.0 / 3.0), Some(0x3555));
    assert_eq!(half(core::f32::consts::PI), Some(0x4248));
}

/// A tie goes to the even mantissa: down from an even one, up from an odd
/// one, and one bit past the tie is no tie.
#[test]
fn ties_go_to_even() {
    let ulp = pow2(-10);
    assert_eq!(half(1.0 + ulp / 2.0), Some(0x3c00));
    assert_eq!(half(1.0 + ulp * 1.5), Some(0x3c02));
    assert_eq!(half(1.0 + ulp * 2.5), Some(0x3c02));
    assert_eq!(half(-(1.0 + ulp * 1.5)), Some(0xbc02));
    assert_eq!(half(1.0 + ulp / 2.0 + pow2(-23)), Some(0x3c01));
    assert_eq!(half(1.0 + ulp * 1.5 - pow2(-23)), Some(0x3c01));
    /* the carry of a tie runs into the exponent */
    assert_eq!(half(2.0 - ulp / 2.0), Some(0x4000));
}

/// Under fp16's normals the unit is 2^-24: a subnormal, a tie to the even
/// one, and the carry into the least normal.
#[test]
fn subnormals() {
    assert_eq!(half(pow2(-15)), Some(0x0200));
    assert_eq!(half(3.0 * pow2(-24)), Some(0x0003));
    assert_eq!(half(1.0e-6), Some(0x0011));
    assert_eq!(half(-1.0e-6), Some(0x8011));
    assert_eq!(half(2.5 * pow2(-24)), Some(0x0002));
    assert_eq!(half(3.5 * pow2(-24)), Some(0x0004));
    assert_eq!(half(1.5 * pow2(-24)), Some(0x0002));
    assert_eq!(half(1023.5 * pow2(-24)), Some(0x0400));
    assert_eq!(half(1022.5 * pow2(-24)), Some(0x03fe));
    assert_eq!(half(pow2(-14) - pow2(-39)), Some(0x0400));
}

/// A value at or under half the least subnormal is a zero of its sign;
/// just over it, the least subnormal. An fp32 subnormal is a zero too.
#[test]
fn underflow_keeps_the_sign() {
    assert_eq!(half(pow2(-25)), Some(0x0000));
    assert_eq!(half(-pow2(-25)), Some(0x8000));
    assert_eq!(half(pow2(-25) + pow2(-48)), Some(0x0001));
    assert_eq!(half(-(pow2(-25) + pow2(-48))), Some(0x8001));
    assert_eq!(half(1.0e-9), Some(0x0000));
    assert_eq!(half(-1.0e-9), Some(0x8000));
    assert_eq!(half(1.0e-30), Some(0x0000));
    assert_eq!(half(-f32::MIN_POSITIVE), Some(0x8000));
    assert_eq!(f16_mesa(0x0000_0001), Some(0x0000));
    assert_eq!(f16_mesa(0x807f_ffff), Some(0x8000));
}

/// Past the greatest half is an infinity of the value's sign: from half a
/// unit over 65504 on (a tie to the even 0x7c00).
#[test]
fn overflow_is_an_infinity() {
    assert_eq!(half(65519.0), Some(0x7bff));
    assert_eq!(half(65520.0), Some(0x7c00));
    assert_eq!(half(-65520.0), Some(0xfc00));
    assert_eq!(half(65536.0), Some(0x7c00));
    assert_eq!(half(1.0e6), Some(0x7c00));
    assert_eq!(half(-1.0e6), Some(0xfc00));
    assert_eq!(half(f32::MAX), Some(0x7c00));
    assert_eq!(half(f32::INFINITY), Some(0x7c00));
    assert_eq!(half(f32::NEG_INFINITY), Some(0xfc00));
}

/// A NaN has no half here but the past-the-end lane's.
#[test]
fn nan_is_refused() {
    assert_eq!(half(f32::NAN), None);
    assert_eq!(f16_mesa(0xffc0_0000), None);
    assert_eq!(f16_mesa(0x7f80_0001), None);
    assert_eq!(f16_mesa(PAST_END_NAN), Some(0x7e00));
}

/// Every fp16 value's fp32 bits round to that value, and the two fp32
/// neighbours of each do too (a neighbour is nearer to it than to any
/// other half).
#[test]
fn every_half_round_trips() {
    for h in (0u16..0x7c00).chain(0x8000..0xfc00) {
        let (e, m) = (i32::from(h >> 10 & 0x1f), f32::from(h & 0x3ff));
        let mag = if e == 0 { m * pow2(-24) } else { (1.0 + m / 1024.0) * pow2(e - 15) };
        let x = if h & 0x8000 != 0 { -mag } else { mag };
        assert_eq!(half(x), Some(h), "{h:#06x}");
        if mag != 0.0 {
            assert_eq!(f16_mesa(x.to_bits() + 1), Some(h), "{h:#06x} + 1");
            assert_eq!(f16_mesa(x.to_bits() - 1), Some(h), "{h:#06x} - 1");
        }
    }
}

/// `matrix.mul.const_highp_mat4_mat4_fragment`: the product of two `const
/// highp mat4` folds at fp32 and the colour's lanes round to the FAU
/// words `3a523f48 3c00211f`, none of the three an fp16 value.
#[test]
fn mul_const_highp_mat4_mat4_fragment() {
    mali_ref::assert_matches("deqp_colour_rtne_mul_mat4_fs");
}

/// `matrix.sub.const_highp_mat3_mat3_fragment`: the difference's column
/// sum is -2^-25 in red, the half 0x8000 (the FAU words `b8008000
/// 3c003266`); it compiled as `b8000c00 3c003267` before.
#[test]
fn sub_const_highp_mat3_mat3_fragment() {
    mali_ref::assert_matches("deqp_colour_rtne_sub_mat3_fs");
}

/// `matrix.sub.const_highp_mat3_mat3_vertex`: the same constant, computed
/// by the vertex shader and moved into the fragment shader by the link.
#[test]
fn sub_const_highp_mat3_mat3_vertex() {
    mali_ref::assert_matches("deqp_colour_rtne_sub_mat3_vs");
}

/// A mediump shader's own colour constant, `vec4(1.0e-6, 0.0, 0.0, 1.0)`
/// (no dEQP case; lower_precision's constant is the same conversion): the
/// subnormal half 0x0011, the FAU word `00000011`.
#[test]
fn mediump_literal_subnormal() {
    mali_ref::assert_matches("deqp_colour_rtne_lit_subnormal");
}

/// The same constant as a mediump product's operand, `v * 1.0e-6` (no
/// dEQP case): the pair of two constants is the word `00110011`.
#[test]
fn mediump_product_subnormal() {
    mali_ref::assert_matches("deqp_colour_rtne_mul_subnormal");
}
