// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu_width.c (lower_reduction)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The reduction chain of a vector `==` / `!=` whose lanes are 32-bit
//! values on both sides ([`vs_red_chain`]), the arm [`vs_reduce`] ends in.

use super::*;

/// `a == b` / `a != b` of two vecN or ivecN whose lanes are computed on
/// both sides (dEQP's `operator.binary_operator.{equal,not_equal}.*_{vec,
/// ivec}N_vertex`: `in0 == in1` of two attributes' swizzles, or of their
/// `ivecN()`): `ball_fequalN` / `ball_iequalN` / `bany_fnequalN` /
/// `bany_inequalN`, which `lower_reduction` (nir_lower_alu_width.c:228)
/// cuts into its lanes last lane first, `iand(iand(iand(w, z), y), x)` of
/// the lanes' `feq` / `ieq` and the `ior` chain of their `fneu` / `ine`.
/// Each lane is its own 32-bit compare, a mediump float's too (the
/// attributes' lanes are compared as loaded, no narrowing between), and
/// the back end fuses the chain: deqp_c1_vredchain_eq_highp_vec3's
/// `FCMP_OR.f32.eq.m1` of y, `FCMP_AND.f32.eq.m1` of z on it, x's compare
/// and its `LSHIFT_AND.i32`; deqp_c1_vredchain_ne_highp_vec4's four
/// `FCMP_OR.f32.ne.m1`, each on the one before.
///
/// A lane both of whose sides are constants is folded by the caller's
/// rule (`known`): one that does not decide the reduction leaves the chain
/// (`iand(a, true)`, `ior(a, false)`). Left refused, as shapes with rules
/// of their own: a bool lane or a 16-bit mask or value on either side
/// (item fix-c1-vredbool's, and the mixed-width chains of a struct's
/// members), a lane compared with itself (a struct local against its own
/// copy), and two or more lanes against a zero constant (the `umax` /
/// `fabs` sum rules of nir_opt_algebraic.py that [`vs_reduce`] follows for
/// its constant vectors).
pub(super) fn vs_red_chain(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    a: AluOp,
    op: AluOp,
    lanes: &[(Val, Val)],
    known: &[Option<bool>],
) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let (cmp, join) = match (a, op) {
        (AluOp::Ball, AluOp::Feq) => (Alu::Fcmp(Cmpf::Eq), Alu::Iand),
        (AluOp::Ball, AluOp::Ieq) => (Alu::Icmp(Cmpf::Eq), Alu::Iand),
        (AluOp::Bany, AluOp::Fne) => (Alu::Fcmp(Cmpf::Ne), Alu::Ior),
        (AluOp::Bany, AluOp::Ine) => (Alu::Icmp(Cmpf::Ne), Alu::Ior),
        _ => return Err(MaliError::Arithmetic),
    };
    let zero = |v: Val| matches!(v, Val::Const(0 | 0x8000_0000));
    let wide = |vs: &Nir<'_>, v: Val| match v {
        Val::Const(_) => true,
        Val::Lane(n, _) => vs.nodes[n as usize].bits == 32 && !vs_is_bool(vs, m, v) && !vs_is_mask16(vs, v),
        _ => false,
    };
    let mut zeros = 0;
    for (&(p, q), k) in lanes.iter().zip(known) {
        if k.is_some() {
            continue;
        }
        if !wide(vs, p) || !wide(vs, q) || p == q {
            return Err(MaliError::Arithmetic);
        }
        zeros += usize::from(zero(p) || zero(q));
    }
    if zeros >= 2 {
        return Err(MaliError::Arithmetic);
    }
    let mut acc = None;
    for (&(p, q), k) in lanes.iter().zip(known).rev() {
        if k.is_some() {
            continue;
        }
        let e = vs.alu(cmp, p, q, u)?;
        acc = Some(match acc {
            None => e,
            Some(x) => vs.alu(join, x, e, u)?,
        });
    }
    acc.ok_or(MaliError::Arithmetic)
}
