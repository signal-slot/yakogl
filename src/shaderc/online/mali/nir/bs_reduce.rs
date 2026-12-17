// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu_width.c (lower_reduction)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The plain `vecN == vecN` of 32-bit floats ([`vs_bs_reduce`]).

use super::*;

/// `all(equal(p, q))` of two 32-bit float vectors whose lanes no rule
/// joins: `ball_fequalN` is cut into its lanes last lane first
/// (`lower_reduction`'s reverse order, nir_lower_alu_width.c:228),
/// `iand(iand(iand(feq(w), feq(z)), feq(y)), feq(x))`, as the integer
/// chain of [`vs_reduce`] is. The lane before the last is compared first
/// and the last lane's compare takes it as its `and` source
/// (deqp_bs_contract_a_54_live, `p == o` of two attributes:
/// `FCMP_OR.f32.eq.m1` of z, `FCMP_AND.f32.eq.m1` of w, then y's and x's
/// `FCMP_OR.f32.eq.m1` and their `LSHIFT_AND.i32`;
/// deqp_bs_contract_a_33_live, `s == vec2(-3.0, -0.5)`: `FCMP_OR.f32.eq.m1`
/// of x against its FAU word, `FCMP_AND.f32.eq.m1` of y).
///
/// `None` is a shape this does not take, left to the caller: a lane of two
/// constants, a 16-bit lane (lower_precision's mediump compares), and two
/// or more lanes against 0.0, which `iand(feq(a, 0.0), feq(b, 0.0))` joins
/// into one compare of `fadd(fabs(a), fabs(b))` (nir_opt_algebraic.py:1213).
pub(super) fn vs_bs_reduce(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    a: AluOp,
    op: AluOp,
    cs: [ir::Src; 3],
    s: ir::Src,
    n: usize,
) -> Result<Option<Val>, MaliError> {
    if a != AluOp::Ball || op != AluOp::Feq || !(2..=4).contains(&n) {
        return Ok(None);
    }
    let wide = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(nd, _) => vs.nodes[nd as usize].bits == 32,
        Val::Const(_) => true,
        _ => false,
    };
    let zero = |v: Val| matches!(v, Val::Const(c) if c << 1 == 0);
    let mut lanes = [(Val::Undef, Val::Undef); 4];
    let mut zeros = 0;
    for (i, l) in lanes.iter_mut().enumerate().take(n) {
        let j = s.swizzle[i] as usize;
        let (p, q) = (lane(w, cs[0], j), lane(w, cs[1], j));
        if !wide(vs, p) || !wide(vs, q) || matches!((p, q), (Val::Const(_), Val::Const(_))) {
            return Ok(None);
        }
        zeros += usize::from(zero(p) || zero(q));
        *l = (p, q);
    }
    if zeros >= 2 {
        return Ok(None);
    }
    let u = Val::Undef;
    let (p, q) = lanes[n - 1];
    let mut acc = vs.alu(Alu::Fcmp(Cmpf::Eq), p, q, u)?;
    for &(p, q) in lanes[..n - 1].iter().rev() {
        let e = vs.alu(Alu::Fcmp(Cmpf::Eq), p, q, u)?;
        acc = vs.alu(Alu::Iand, acc, e, u)?;
    }
    Ok(Some(acc))
}
