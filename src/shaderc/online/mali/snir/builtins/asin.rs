// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_asin, build_asin)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc. (nir_builtin_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `asin(x)`: GLSL's `ir_unop_asin` (builtin_functions.cpp:6508), which
//! glsl_to_nir makes with `nir_asin` (glsl_to_nir.cpp:2364-2366,
//! nir_builtin_builder.c:184-237).

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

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
    asin(s, x)
}

/// `nir_asin` (nir_builtin_builder.c:229-237) of `x`: of a 16-bit `x`,
/// `nir_f2f16(nir_asin(nir_f2f32(x)))`; else `build_asin(x, true)`
/// (:184-226), fast math. Its constants are the builder's `load_const`s
/// of `x`'s bit size (`nir_imm_floatN_t`, the double made a float);
/// Bifrost does not set `avoid_ternary_with_two_constants`, so
/// `nir_ffma_weak_imm12` is one `ffma_weak`. A C call's arguments are
/// made as GCC evaluates them, the last first.
fn asin<S: Site>(s: &mut S, x: Val) -> Result<Val, PassError> {
    if s.lowered() {
        let wide = op(s, NirOp::F2f32, 0, &[x])?;
        let r = build_asin(s, wide, true)?;
        return op(s, NirOp::F2f16, 0, &[r]);
    }
    build_asin(s, x, true)
}

/// `build_asin(x, piecewise)`: Abramowitz and Stegun's 4.45, with its
/// Taylor series for `|x| < 0.21502245` when `piecewise` (asin's; acos.rs
/// takes 4.45 alone).
pub(super) fn build_asin<S: Site>(s: &mut S, x: Val, piecewise: bool) -> Result<Val, PassError> {
    let abs_x = op(s, NirOp::Fabs, 0, &[x])?;
    /* nir_ffma_weak_imm12(abs_x, -0.0187293, 0.0742610) */
    let k2 = s.nir_imm(0.0742610, x)?;
    let k1 = s.nir_imm(-0.0187293, x)?;
    let p0_plus_xp1 = op(s, NirOp::FfmaWeak, 0, &[abs_x, k1, k2])?;
    let k = s.nir_imm(-0.2121144, x)?;
    let inner = op(s, NirOp::FfmaWeak, 0, &[abs_x, p0_plus_xp1, k])?;
    let k = s.nir_imm(1.5707288, x)?;
    let expr_tail = op(s, NirOp::FfmaWeak, 0, &[abs_x, inner, k])?;
    /* nir_fmul(fsign(x), nir_a_minus_bc(M_PI_2f, fsqrt(1.0 - abs_x),
     * expr_tail)): a_minus_bc's arguments, then the fsign */
    let one = s.nir_imm(1.0, x)?;
    let sub = op(s, NirOp::Fsub, 0, &[one, abs_x])?;
    let sqrt = op(s, NirOp::Fsqrt, 0, &[sub])?;
    let half_pi = s.nir_imm(f64::from(core::f32::consts::FRAC_PI_2), x)?;
    /* nir_a_minus_bc: `ffma_weak(-b, c, a)` */
    let neg = op(s, NirOp::Fneg, 0, &[sqrt])?;
    let amb = op(s, NirOp::FfmaWeak, 0, &[neg, expr_tail, half_pi])?;
    let sign = op(s, NirOp::Fsign, 0, &[x])?;
    let result0 = op(s, NirOp::Fmul, 0, &[sign, amb])?;
    if !piecewise {
        return Ok(result0);
    }
    /* the Taylor series: `x * ffma_weak(x * x, 1.0 / 6.0, 1.0)` */
    let x2 = op(s, NirOp::Fmul, 0, &[x, x])?;
    let k2 = s.nir_imm(1.0, x)?;
    let k1 = s.nir_imm(1.0 / 6.0, x)?;
    let f = op(s, NirOp::FfmaWeak, 0, &[x2, k1, k2])?;
    let result1 = op(s, NirOp::Fmul, 0, &[x, f])?;
    /* nir_flt_imm(abs_x, 0.21502245) */
    let k = s.nir_imm(0.21502245, x)?;
    let lt = op(s, NirOp::Flt, 0, &[abs_x, k])?;
    op(s, NirOp::Bcsel, 0, &[lt, result1, result0])
}
