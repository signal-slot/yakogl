// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (build_asin, nir_asin)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `asin(x)`: GLSL's `ir_unop_asin` (builtin_functions.cpp:6508, `UNOPA`),
//! which glsl_to_nir makes with `nir_asin` (glsl_to_nir.cpp:2364-2366,
//! nir_builtin_builder.c:228-237): [`build_asin`] with its Taylor piece,
//! at 32 bits; a lowered (16-bit) call's parameter is widened first and the
//! result narrowed ([`promoted`]).

use super::{nir_op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "asin";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let x = s.param(0)?;
    promoted(s, x, |s, x| build_asin(s, x, true))
}

/// `nir_asin` and `nir_acos` of a 16-bit `x` (nir_builtin_builder.c
/// :232-233, :243-244): `f2f16` of the body of `f2f32(x)`; a 32-bit `x`
/// is the body's alone.
pub(super) fn promoted<S: Site>(
    s: &mut S,
    x: Val,
    body: impl FnOnce(&mut S, Val) -> Result<Val, PassError>,
) -> Result<Val, PassError> {
    if !s.lowered() {
        return body(s, x);
    }
    let wide = nir_op(s, NirOp::F2f32, 0, &[x])?;
    let r = body(s, wide)?;
    nir_op(s, NirOp::F2f16, 0, &[r])
}

/// `build_asin` (nir_builtin_builder.c:184-226) of a 32-bit `x`, in its
/// order: the operands of a call in C as GCC evaluates them, the last
/// first; a constant of a builder helper (`nir_ffma_weak_imm12`,
/// `nir_fsub_imm`, `nir_flt_imm`, nir_builder.h) made inside it, before its
/// operation. Fast math, as glsl_to_nir's expression (glsl_to_nir.cpp
/// :1901); bifrost does not set `avoid_ternary_with_two_constants`, so the
/// `imm12` form is one `ffma_weak`.
pub(super) fn build_asin<S: Site>(s: &mut S, x: Val, piecewise: bool) -> Result<Val, PassError> {
    let abs_x = nir_op(s, NirOp::Fabs, 0, &[x])?;
    /* nir_ffma_weak_imm12(b, abs_x, -0.0187293, 0.0742610) */
    let p0_plus_xp1 = ffma_imm12(s, abs_x, -0.0187293, 0.0742610)?;
    /* nir_ffma_weak_imm2(b, abs_x, nir_ffma_weak_imm2(b, abs_x,
     * p0_plus_xp1, -0.2121144), 1.5707288): the inner one first */
    let k = s.nir_imm(-0.2121144, abs_x)?;
    let inner = nir_op(s, NirOp::FfmaWeak, 0, &[abs_x, p0_plus_xp1, k])?;
    let k = s.nir_imm(1.5707288, abs_x)?;
    let expr_tail = nir_op(s, NirOp::FfmaWeak, 0, &[abs_x, inner, k])?;
    /* nir_fmul(b, nir_fsign(b, x), nir_a_minus_bc(b, imm(M_PI_2f),
     * nir_fsqrt(b, nir_fsub_imm(b, 1.0, abs_x)), expr_tail)): the second
     * factor first, and in it the square root before the constant */
    let one = s.nir_imm(1.0, abs_x)?;
    let sub = nir_op(s, NirOp::Fsub, 0, &[one, abs_x])?;
    let sqrt = nir_op(s, NirOp::Fsqrt, 0, &[sub])?;
    let half_pi = s.nir_imm(f64::from(core::f32::consts::FRAC_PI_2), x)?;
    /* nir_a_minus_bc: ffma_weak(fneg(b), c, a) */
    let neg = nir_op(s, NirOp::Fneg, 0, &[sqrt])?;
    let amb = nir_op(s, NirOp::FfmaWeak, 0, &[neg, expr_tail, half_pi])?;
    let sign = nir_op(s, NirOp::Fsign, 0, &[x])?;
    let result0 = nir_op(s, NirOp::Fmul, 0, &[sign, amb])?;
    if !piecewise {
        return Ok(result0);
    }
    /* the Taylor piece for |x| < 0.21502245 */
    let x2 = nir_op(s, NirOp::Fmul, 0, &[x, x])?;
    let t = ffma_imm12(s, x2, 1.0 / 6.0, 1.0)?;
    let result1 = nir_op(s, NirOp::Fmul, 0, &[x, t])?;
    /* nir_bcsel(b, nir_flt_imm(b, abs_x, 0.21502245), result1, result0) */
    let k = s.nir_imm(0.21502245, abs_x)?;
    let lt = nir_op(s, NirOp::Flt, 0, &[abs_x, k])?;
    nir_op(s, NirOp::Bcsel, 0, &[lt, result1, result0])
}

/// `nir_ffma_weak_imm12(b, a, k1, k2)` (nir_builder.h:1392-1400): the
/// constants as GCC evaluates `nir_ffma_weak`'s operands (the last
/// first), then the `ffma_weak`.
fn ffma_imm12<S: Site>(s: &mut S, a: Val, k1: f64, k2: f64) -> Result<Val, PassError> {
    let c2 = s.nir_imm(k2, a)?;
    let c1 = s.nir_imm(k1, a)?;
    nir_op(s, NirOp::FfmaWeak, 0, &[a, c1, c2])
}
