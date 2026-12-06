// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// SPDX-FileCopyrightText: 2015 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c
// (nir_atan, nir_atan2) and nir_builtin_builder.h (nir_copysign).
//! `atan(y_over_x)` and `atan(y, x)`: GLSL's `ir_unop_atan` and
//! `ir_binop_atan2` (builtin_functions.cpp:6656, :6867-6871), which
//! glsl_to_nir builds with `nir_atan` and `nir_atan2` (glsl_to_nir.cpp
//! :2370-2371, :2568-2569) from its operands' defs, each read as often as
//! the helper reads it (the operand is evaluated once).
//!
//! The helpers' constants are `nir_imm_floatN_t` and `nir_imm_intN_t`
//! (`load_const` where they are made, no `const_temp`), of the operand's
//! bit size. Mesa is built with GCC for x86-64, which evaluates a call's
//! arguments last to first: where a helper's call has two arguments that
//! build instructions (`nir_bcsel(b, c, nir_imm(..), nir_imm(..))`), the
//! last one's come first, as the drm-shim's prints show. The order below
//! is that one.

use super::{op, Site, Val};
use crate::shaderc::online::mali::snir::{fp, NirOp, PassError};

/// `nir_imm_floatN_t` of `x` at the body's bit size.
fn imm<S: Site>(s: &mut S, x: f64) -> Result<Val, PassError> {
    s.imm_nir(x)
}

/// `nir_atan(b, y_over_x)` (nir_builtin_builder.c:250-298), with the
/// builder's `fp_math_ctrl` `ctrl`.
pub(super) fn atan<S: Site>(s: &mut S, y_over_x: Val, ctrl: u8) -> Result<Val, PassError> {
    let abs_y_over_x = op(s, NirOp::Fabs, ctrl, &[y_over_x])?;
    /* nir_fle_imm(b, a, 1.0) is nir_fge(b, imm(1.0), a) (nir_builder.h
     * :1092-1095) */
    let one = imm(s, 1.0)?;
    let le_1 = op(s, NirOp::Fge, ctrl, &[one, abs_y_over_x])?;
    let rcp = op(s, NirOp::Frcp, ctrl, &[y_over_x])?;
    let u = op(s, NirOp::Bcsel, ctrl, &[le_1, y_over_x, rcp])?;
    const COEFFS: [f64; 6] = [
        -0.0121323213173444f32 as f64,
        0.0536813784310406f32 as f64,
        -0.1173503194786851f32 as f64,
        0.1938924977115610f32 as f64,
        -0.3326756418091246f32 as f64,
        0.9999793128310355f32 as f64,
    ];
    let x_2 = op(s, NirOp::Fmul, ctrl, &[u, u])?;
    let mut res = imm(s, COEFFS[0])?;
    for &c in &COEFFS[1..] {
        /* nir_ffma_weak_imm2 (nir_builder.h:1408-1412) */
        let k = imm(s, c)?;
        res = op(s, NirOp::FfmaWeak, ctrl, &[res, x_2, k])?;
    }
    /* nir_bcsel(b, le_1, imm(0), imm(-M_PI_2)): the last argument first */
    let minus_half_pi = imm(s, -core::f64::consts::FRAC_PI_2)?;
    let zero = imm(s, 0.0)?;
    let bias = op(s, NirOp::Bcsel, ctrl, &[le_1, zero, minus_half_pi])?;
    let abs_u = op(s, NirOp::Fabs, ctrl, &[u])?;
    let tmp = op(s, NirOp::FfmaWeak, ctrl, &[abs_u, res, bias])?;
    copysign(s, tmp, y_over_x, ctrl)
}

/// `nir_copysign(b, x, y)` of a shader with integers
/// (nir_builtin_builder.h:147-165): `ior(iand(x, ~sign), iand(y, sign))`,
/// the second `iand` first.
fn copysign<S: Site>(s: &mut S, x: Val, y: Val, ctrl: u8) -> Result<Val, PassError> {
    let bits = s.bits();
    let sign = 1u64 << (bits - 1);
    let mask = sign - 1;
    let sv = s.imm_int(sign)?;
    let v = s.imm_int(mask)?;
    let ys = op(s, NirOp::Iand, ctrl, &[y, sv])?;
    let xv = op(s, NirOp::Iand, ctrl, &[x, v])?;
    op(s, NirOp::Ior, ctrl, &[xv, ys])
}

/// `nir_atan2(b, y, x)` (nir_builtin_builder.c:300-392), with the
/// builder's `fp_math_ctrl` `ctrl`, to which it adds signed zeros and
/// infinities.
pub(super) fn atan2<S: Site>(s: &mut S, y: Val, x: Val, ctrl: u8) -> Result<Val, PassError> {
    let ctrl = ctrl | fp::PRESERVE_SIGNED_ZERO | fp::PRESERVE_INF;
    let zero = imm(s, 0.0)?;
    let one = imm(s, 1.0)?;
    let flip = op(s, NirOp::Fge, ctrl, &[zero, x])?;
    let ax = op(s, NirOp::Fabs, ctrl, &[x])?;
    let sv = op(s, NirOp::Bcsel, ctrl, &[flip, ax, y])?;
    let ax = op(s, NirOp::Fabs, ctrl, &[x])?;
    let t = op(s, NirOp::Bcsel, ctrl, &[flip, y, ax])?;
    /* scale: nir_bcsel(b, nir_fge_imm(b, nir_fabs(b, t), huge), imm(0.25),
     * one), the last arguments first */
    let huge = if s.bits() >= 32 { 1e18 } else { 16384.0 };
    let quarter = imm(s, 0.25)?;
    let at = op(s, NirOp::Fabs, ctrl, &[t])?;
    let h = imm(s, huge)?;
    let big = op(s, NirOp::Fge, ctrl, &[at, h])?;
    let scale = op(s, NirOp::Bcsel, ctrl, &[big, quarter, one])?;
    let ts = op(s, NirOp::Fmul, ctrl, &[t, scale])?;
    let rcp_scaled_t = op(s, NirOp::Frcp, ctrl, &[ts])?;
    /* nir_fmul(b, nir_fabs(b, nir_fmul(b, s, scale)), nir_fabs(b,
     * rcp_scaled_t)): the second operand first */
    let ar = op(s, NirOp::Fabs, ctrl, &[rcp_scaled_t])?;
    let ss = op(s, NirOp::Fmul, ctrl, &[sv, scale])?;
    let ass = op(s, NirOp::Fabs, ctrl, &[ss])?;
    let abs_s_over_t = op(s, NirOp::Fmul, ctrl, &[ass, ar])?;
    /* nir_feq(b, nir_fabs(b, x), nir_fabs(b, y)): fabs(y) first */
    let ay = op(s, NirOp::Fabs, ctrl, &[y])?;
    let ax = op(s, NirOp::Fabs, ctrl, &[x])?;
    let same = op(s, NirOp::Feq, ctrl, &[ax, ay])?;
    let tan = op(s, NirOp::Bcsel, ctrl, &[same, one, abs_s_over_t])?;
    /* nir_ffma_weak_imm1(b, nir_b2fN(b, flip), M_PI_2, nir_atan(b, tan)):
     * the atan first, then the conversion, then the constant */
    let a = atan(s, tan, ctrl)?;
    let b2f = if s.bits() == 16 { NirOp::B2f16 } else { NirOp::B2f32 };
    let f = op(s, b2f, ctrl, &[flip])?;
    let half_pi = imm(s, core::f64::consts::FRAC_PI_2)?;
    let arc = op(s, NirOp::FfmaWeak, ctrl, &[f, half_pi, a])?;
    /* nir_bcsel(b, nir_flt(b, nir_fmin(b, y, rcp_scaled_t), zero),
     * nir_fneg(b, arc), arc): the negation first */
    let neg = op(s, NirOp::Fneg, ctrl, &[arc])?;
    let m = op(s, NirOp::Fmin, ctrl, &[y, rcp_scaled_t])?;
    let lt = op(s, NirOp::Flt, ctrl, &[m, zero])?;
    op(s, NirOp::Bcsel, ctrl, &[lt, neg, arc])
}
