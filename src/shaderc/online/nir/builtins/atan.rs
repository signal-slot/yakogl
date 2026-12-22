// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan, nir_atan2)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.h (nir_copysign)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `atan(y_over_x)` and `atan(y, x)`: GLSL's `ir_unop_atan`
//! (builtin_functions.cpp:1284, `BA1(atan)`) and `ir_binop_atan2`
//! (builtin_functions.cpp:6867-6871), which glsl_to_nir makes with
//! `nir_atan` (glsl_to_nir.cpp:2370-2372, nir_builtin_builder.c:250-298)
//! and `nir_atan2` (glsl_to_nir.cpp:2568-2569, nir_builtin_builder.c
//! :300-393) at the parameters' bit size.

use super::{fp, op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "atan";

/// Which of its two bodies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// `atan(y_over_x)`: `nir_atan` of the parameter ([`build_atan`]).
    One,
    /// `atan(y, x)`: `nir_atan2` of the parameters ([`build_atan2`]).
    Two,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width => Ok(Kind::One),
        [y, x] if y.width == width && x.width == width => Ok(Kind::Two),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, kind: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let y = s.param(0)?;
    match kind {
        Kind::One => build_atan(s, y, 0),
        Kind::Two => {
            let x = s.param(1)?;
            build_atan2(s, y, x)
        }
    }
}

/// `coeffs[]` of `nir_atan`: Mesa's float literals -0.0121323213173444f,
/// 0.0536813784310406f, -0.1173503194786851f, 0.1938924977115610f,
/// -0.3326756418091246f and 0.9999793128310355f, as the f32s they are.
const COEFFS: [f32; 6] = [-0.012_132_321_5, 0.053_681_377, -0.117_350_32, 0.193_892_5, -0.332_675_64, 0.999_979_3];

/// `nir_atan` (nir_builtin_builder.c:250-298) of `y`, in its order: the
/// operands of a call in C as GCC evaluates them, the last first; a
/// constant of a builder helper (`nir_fle_imm`, `nir_ffma_weak_imm2`) made
/// inside it, before its operation. Fast math, as glsl_to_nir's expression
/// (glsl_to_nir.cpp:1901), or the builder's `fp_math_ctrl` `ctrl` where
/// [`build_atan2`] calls it. The sign fix-up is `nir_copysign`'s integer
/// form (nir_builtin_builder.h:147-165: Bifrost has integers).
fn build_atan<S: Site>(s: &mut S, y: Val, ctrl: u8) -> Result<Val, PassError> {
    let abs = op(s, NirOp::Fabs, ctrl, &[y])?;
    /* nir_fle_imm(b, abs, 1.0): `1.0 >= |y|` */
    let one = s.nir_imm(1.0, abs)?;
    let le_1 = op(s, NirOp::Fge, ctrl, &[one, abs])?;
    let rcp = op(s, NirOp::Frcp, ctrl, &[y])?;
    let u = op(s, NirOp::Bcsel, ctrl, &[le_1, y, rcp])?;
    let x_2 = op(s, NirOp::Fmul, ctrl, &[u, u])?;
    let mut res = s.nir_imm(f64::from(COEFFS[0]), y)?;
    for &c in &COEFFS[1..] {
        let k = s.nir_imm(f64::from(c), y)?;
        res = op(s, NirOp::FfmaWeak, ctrl, &[res, x_2, k])?;
    }
    /* nir_bcsel(b, le_1, imm(0), imm(-M_PI_2)) */
    let half_pi = s.nir_imm(-core::f64::consts::FRAC_PI_2, y)?;
    let zero = s.nir_imm(0.0, y)?;
    let bias = op(s, NirOp::Bcsel, ctrl, &[le_1, zero, half_pi])?;
    let abs_u = op(s, NirOp::Fabs, ctrl, &[u])?;
    let tmp = op(s, NirOp::FfmaWeak, ctrl, &[abs_u, res, bias])?;
    /* nir_copysign(b, tmp, y): `(tmp & ~sign) | (y & sign)` */
    let sign = s.nir_imm_sign(tmp, false)?;
    let value = s.nir_imm_sign(tmp, true)?;
    let ys = op(s, NirOp::Iand, ctrl, &[y, sign])?;
    let xv = op(s, NirOp::Iand, ctrl, &[tmp, value])?;
    op(s, NirOp::Ior, ctrl, &[xv, ys])
}

/// `nir_atan2` (nir_builtin_builder.c:300-393) of `y` and `x`, in its
/// order: the operands of a call in C as GCC evaluates them, the last
/// first, as in [`build_atan`]. Every operation preserves signed zeros and
/// infinities (:312-313), the nested `nir_atan` too.
fn build_atan2<S: Site>(s: &mut S, y: Val, x: Val) -> Result<Val, PassError> {
    const CTRL: u8 = fp::PRESERVE_SIGNED_ZERO | fp::PRESERVE_INF;
    let zero = s.nir_imm(0.0, x)?;
    let one = s.nir_imm(1.0, x)?;
    let flip = op(s, NirOp::Fge, CTRL, &[zero, x])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let sv = op(s, NirOp::Bcsel, CTRL, &[flip, abs_x, y])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let t = op(s, NirOp::Bcsel, CTRL, &[flip, y, abs_x])?;
    /* `nir_bcsel(b, nir_fge_imm(b, nir_fabs(b, t), huge_val),
     * nir_imm_floatN_t(b, 0.25, bit_size), one)`: the 0.25 first */
    let quarter = s.nir_imm(0.25, x)?;
    let abs_t = op(s, NirOp::Fabs, CTRL, &[t])?;
    let huge = s.nir_imm(if s.lowered() { 16384.0 } else { 1e18 }, x)?;
    let big = op(s, NirOp::Fge, CTRL, &[abs_t, huge])?;
    let scale = op(s, NirOp::Bcsel, CTRL, &[big, quarter, one])?;
    let scaled_t = op(s, NirOp::Fmul, CTRL, &[t, scale])?;
    let rcp_scaled_t = op(s, NirOp::Frcp, CTRL, &[scaled_t])?;
    /* `nir_fmul(b, nir_fabs(b, nir_fmul(b, s, scale)), nir_fabs(b,
     * rcp_scaled_t))`: the second factor first */
    let abs_rcp = op(s, NirOp::Fabs, CTRL, &[rcp_scaled_t])?;
    let scaled_s = op(s, NirOp::Fmul, CTRL, &[sv, scale])?;
    let abs_s = op(s, NirOp::Fabs, CTRL, &[scaled_s])?;
    let abs_s_over_t = op(s, NirOp::Fmul, CTRL, &[abs_s, abs_rcp])?;
    /* `nir_feq(b, nir_fabs(b, x), nir_fabs(b, y))`: |y| first */
    let abs_y = op(s, NirOp::Fabs, CTRL, &[y])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let same = op(s, NirOp::Feq, CTRL, &[abs_x, abs_y])?;
    let tan = op(s, NirOp::Bcsel, CTRL, &[same, one, abs_s_over_t])?;
    /* `nir_ffma_weak_imm1(b, nir_b2fN(b, flip, bit_size), M_PI_2,
     * nir_atan(b, tan))`: the arctangent first */
    let at = build_atan(s, tan, CTRL)?;
    let b2f = if s.lowered() { NirOp::B2f16 } else { NirOp::B2f32 };
    let flipf = op(s, b2f, CTRL, &[flip])?;
    let half_pi = s.nir_imm(core::f64::consts::FRAC_PI_2, x)?;
    let arc = op(s, NirOp::FfmaWeak, CTRL, &[flipf, half_pi, at])?;
    /* `nir_bcsel(b, nir_flt(b, nir_fmin(b, y, rcp_scaled_t), zero),
     * nir_fneg(b, arc), arc)`: the negation first */
    let neg = op(s, NirOp::Fneg, CTRL, &[arc])?;
    let min = op(s, NirOp::Fmin, CTRL, &[y, rcp_scaled_t])?;
    let lt = op(s, NirOp::Flt, CTRL, &[min, zero])?;
    op(s, NirOp::Bcsel, CTRL, &[lt, neg, arc])
}
