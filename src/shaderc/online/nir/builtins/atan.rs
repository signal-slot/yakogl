// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan, nir_atan2)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.h (nir_copysign)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `atan(y_over_x)`: GLSL's `ir_unop_atan` (builtin_functions.cpp:1284,
//! `BA1(atan)`), which glsl_to_nir makes with `nir_atan`
//! (glsl_to_nir.cpp:2370-2372, nir_builtin_builder.c:250-298) at the
//! parameter's bit size. The two-argument `atan(y, x)` is `ir_binop_atan2`
//! (builtin_functions.cpp:6866-6871, `binop`), which glsl_to_nir makes
//! with `nir_atan2` (glsl_to_nir.cpp:2568-2569, nir_builtin_builder.c
//! :300-389) of the two operands in order.

use super::{fp, nir_op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "atan";

/// The two bodies, by overload.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// `atan(y_over_x)`: `nir_atan`.
    One,
    /// `atan(y, x)`: `nir_atan2`.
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
/// (glsl_to_nir.cpp:1901). The sign fix-up is `nir_copysign`'s integer form
/// (nir_builtin_builder.h:147-165: Bifrost has integers). `ctrl` is the
/// builder's `fp_math_ctrl`: 0 for a call of atan(y_over_x), nir_atan2's
/// for its own call.
fn build_atan<S: Site>(s: &mut S, y: Val, ctrl: u8) -> Result<Val, PassError> {
    let abs = nir_op(s, NirOp::Fabs, ctrl, &[y])?;
    /* nir_fle_imm(b, abs, 1.0): `1.0 >= |y|` */
    let one = s.nir_imm(1.0, abs)?;
    let le_1 = nir_op(s, NirOp::Fge, ctrl, &[one, abs])?;
    let rcp = nir_op(s, NirOp::Frcp, ctrl, &[y])?;
    let u = nir_op(s, NirOp::Bcsel, ctrl, &[le_1, y, rcp])?;
    let x_2 = nir_op(s, NirOp::Fmul, ctrl, &[u, u])?;
    let mut res = s.nir_imm(f64::from(COEFFS[0]), y)?;
    for &c in &COEFFS[1..] {
        let k = s.nir_imm(f64::from(c), y)?;
        res = nir_op(s, NirOp::FfmaWeak, ctrl, &[res, x_2, k])?;
    }
    /* nir_bcsel(b, le_1, imm(0), imm(-M_PI_2)) */
    let half_pi = s.nir_imm(-core::f64::consts::FRAC_PI_2, y)?;
    let zero = s.nir_imm(0.0, y)?;
    let bias = nir_op(s, NirOp::Bcsel, ctrl, &[le_1, zero, half_pi])?;
    let abs_u = nir_op(s, NirOp::Fabs, ctrl, &[u])?;
    let tmp = nir_op(s, NirOp::FfmaWeak, ctrl, &[abs_u, res, bias])?;
    /* nir_copysign(b, tmp, y): `(tmp & ~sign) | (y & sign)` */
    let sign = s.nir_imm_sign(tmp, false)?;
    let value = s.nir_imm_sign(tmp, true)?;
    let ys = nir_op(s, NirOp::Iand, ctrl, &[y, sign])?;
    let xv = nir_op(s, NirOp::Iand, ctrl, &[tmp, value])?;
    nir_op(s, NirOp::Ior, ctrl, &[xv, ys])
}

/// `nir_atan2` (nir_builtin_builder.c:300-389) of `y` and `x`, in its
/// order as [`build_atan`]'s: a call's operands the last first, a
/// helper's constant made inside it. Every operation, nir_atan's too,
/// preserves signed zeros and infinities over glsl_to_nir's fast math
/// (`b->fp_math_ctrl |= nir_fp_preserve_signed_zero |
/// nir_fp_preserve_inf`, :312-313).
fn build_atan2<S: Site>(s: &mut S, y: Val, x: Val) -> Result<Val, PassError> {
    let ctrl = fp::PRESERVE_SIGNED_ZERO | fp::PRESERVE_INF;
    let bits16 = s.lowered();
    let zero = s.nir_imm(0.0, x)?;
    let one = s.nir_imm(1.0, x)?;
    let flip = nir_op(s, NirOp::Fge, ctrl, &[zero, x])?;
    /* s = bcsel(flip, |x|, y); t = bcsel(flip, y, |x|) */
    let ax = nir_op(s, NirOp::Fabs, ctrl, &[x])?;
    let s_ = nir_op(s, NirOp::Bcsel, ctrl, &[flip, ax, y])?;
    let ax = nir_op(s, NirOp::Fabs, ctrl, &[x])?;
    let t = nir_op(s, NirOp::Bcsel, ctrl, &[flip, y, ax])?;
    /* scale = bcsel(fge_imm(|t|, huge), imm(0.25), one) */
    let quarter = s.nir_imm(0.25, x)?;
    let at = nir_op(s, NirOp::Fabs, ctrl, &[t])?;
    let huge = s.nir_imm(if bits16 { 16384.0 } else { 1e18 }, at)?;
    let big = nir_op(s, NirOp::Fge, ctrl, &[at, huge])?;
    let scale = nir_op(s, NirOp::Bcsel, ctrl, &[big, quarter, one])?;
    let ts = nir_op(s, NirOp::Fmul, ctrl, &[t, scale])?;
    let rcp_scaled_t = nir_op(s, NirOp::Frcp, ctrl, &[ts])?;
    /* abs_s_over_t = |s * scale| * |rcp_scaled_t| */
    let ar = nir_op(s, NirOp::Fabs, ctrl, &[rcp_scaled_t])?;
    let ss = nir_op(s, NirOp::Fmul, ctrl, &[s_, scale])?;
    let ass = nir_op(s, NirOp::Fabs, ctrl, &[ss])?;
    let abs_s_over_t = nir_op(s, NirOp::Fmul, ctrl, &[ass, ar])?;
    /* tan = bcsel(feq(|x|, |y|), one, abs_s_over_t) */
    let ay = nir_op(s, NirOp::Fabs, ctrl, &[y])?;
    let ax = nir_op(s, NirOp::Fabs, ctrl, &[x])?;
    let eq = nir_op(s, NirOp::Feq, ctrl, &[ax, ay])?;
    let tan = nir_op(s, NirOp::Bcsel, ctrl, &[eq, one, abs_s_over_t])?;
    /* arc = ffma_weak_imm1(b2f(flip), M_PI_2, atan(tan)) */
    let at = build_atan(s, tan, ctrl)?;
    let b2f = if bits16 { NirOp::B2f16 } else { NirOp::B2f32 };
    let fl = nir_op(s, b2f, ctrl, &[flip])?;
    let half_pi = s.nir_imm(core::f64::consts::FRAC_PI_2, fl)?;
    let arc = nir_op(s, NirOp::FfmaWeak, ctrl, &[fl, half_pi, at])?;
    /* bcsel(flt(fmin(y, rcp_scaled_t), zero), -arc, arc) */
    let neg = nir_op(s, NirOp::Fneg, ctrl, &[arc])?;
    let m = nir_op(s, NirOp::Fmin, ctrl, &[y, rcp_scaled_t])?;
    let lt = nir_op(s, NirOp::Flt, ctrl, &[m, zero])?;
    nir_op(s, NirOp::Bcsel, ctrl, &[lt, neg, arc])
}
