// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex walk's mediump fused multiply-adds of a built-in (plan #543
//! item fma, class "a fused multiply-add other than a matrix product's"):
//! GLSL's lower_precision computes a mediump `reflect` of floats at 16
//! bits, so Mesa's NIR narrows each attribute lane alone and builds the
//! late fusion's `ffma(-(N + N), I * N, I)` as fp16 one-lane operations
//! (tools/mali/testdata/deqp_fmares_k7_reflect_mediump_float). Only forms
//! with a Mesa reference are built; any other keeps the walk's refusal.

use super::*;

/// `v` is an fp32 attribute lane, which a 16-bit reader narrows alone.
fn input32(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }))
}

/// The lanes `n` (N) and `i` (I) of a mediump `reflect` of floats are the
/// form [`vs_reflect16`] builds: two attribute lanes.
pub(super) fn vs_reflect16_ok(vs: &Nir<'_>, n: Val, i: Val) -> bool {
    input32(vs, n) && input32(vs, i)
}

/// `reflect(I, N)` of mediump floats as Mesa's NIR has it: I's lane
/// narrowed, then N's (`FADD.f32 r.h0` each, the load cut at the lane),
/// the sum `N + N`, the product `I * N`, then `ffma(-(N + N), I * N, I)`,
/// every one a one-lane fp16 operation
/// (deqp_fmares_k7_reflect_mediump_float: `FADD.v2f16 r2, r1.h00,
/// r1.h00`, `FMA.v2f16 r1, r0.h00, r1^.h00, 0x0.neg`, then `FMA.v2f16 r0,
/// r2^.neg.h00, r1^.h00, r0^.h00`). The result is fp16.
pub(super) fn vs_reflect16(vs: &mut Nir<'_>, n: Val, i: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let i16 = Val::Lane(vs_node16w(vs, Alu::F2f16, [i, u, SCALAR_F2F16], 1)?, 0);
    let n16 = Val::Lane(vs_node16w(vs, Alu::F2f16, [n, u, SCALAR_F2F16], 1)?, 0);
    let n2 = Val::Lane(vs_node16w(vs, Alu::Fadd, [n16, n16, u], 1)?, 0);
    let neg = Val::Lane(vs_node16w(vs, Alu::Fneg, [n2, u, u], 1)?, 0);
    let p = Val::Lane(vs_node16w(vs, Alu::Fmul, [i16, n16, u], 1)?, 0);
    Ok(Val::Lane(vs_node16w(vs, Alu::Ffma, [neg, p, i16], 1)?, 0))
}

/// The lanes I, N and eta of a mediump `refract` of floats, the front
/// end's `ffma(fneg(t), N, fmul(eta, I))` at lane `l` (sources `s`), when
/// they are the form [`vs_refract16`] builds: three attribute lanes.
pub(super) fn vs_refract16_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    l: usize,
) -> Option<[Val; 3]> {
    let Some(IrOp::Alu(AluOp::Fmul, [eta, i, _])) = m.def(s[2].val) else { return None };
    let at = |x: &ir::Src| ir::Src { val: x.val, swizzle: [x.swizzle[s[2].swizzle[l] as usize & 3]; 4] };
    let (i, n, eta) = (lane(w, at(i), 0), lane(w, s[1], l), lane(w, at(eta), 0));
    (input32(vs, i) && input32(vs, n) && input32(vs, eta)).then_some([i, n, eta])
}

/// `refract(I, N, eta)` of mediump floats as Mesa's NIR has it, every step
/// a one-lane fp16 operation (deqp_fmavs2_trig_refract_mediump_float_float):
/// I, N and eta narrowed alone in that order, `d = N * I`, `k = 1.0 - eta *
/// (eta * (1.0 - d * d))` (`FMA.v2f16 r4, r3.neg.h00, r3.h00,
/// 0x3C000000.h11`, then `eta * ..` and `FMA.v2f16 r4, r2.neg.h00, r4^.h00,
/// 0x3C000000.h11`), `sqrt(k)` as `FRSQ.f16` and `FRCP.f16`, `eta * d +
/// sqrt(k)`, its product with N, `ffma(eta, I, -(..))`, then
/// `bcsel(k < 0.0, 0.0, ..)` (`FCMP_OR.v2f16.lt`, `MUX.v2i16`). The
/// result is the select, fp16; the walk's select of `refract` reads it
/// whole ([`vs_is_refract16`]).
pub(super) fn vs_refract16(vs: &mut Nir<'_>, i: Val, n: Val, eta: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let one = Val::Const(half(F32_ONE)?);
    let op = |vs: &mut Nir<'_>, a: Alu, src: [Val; 3]| -> Result<Val, MaliError> {
        Ok(Val::Lane(vs_node16w(vs, a, src, 1)?, 0))
    };
    let i16 = op(vs, Alu::F2f16, [i, u, SCALAR_F2F16])?;
    let n16 = op(vs, Alu::F2f16, [n, u, SCALAR_F2F16])?;
    let e16 = op(vs, Alu::F2f16, [eta, u, SCALAR_F2F16])?;
    let d = op(vs, Alu::Fmul, [n16, i16, u])?;
    let nd = op(vs, Alu::Fneg, [d, u, u])?;
    let om = op(vs, Alu::Ffma, [nd, d, one])?;
    let t = op(vs, Alu::Fmul, [e16, om, u])?;
    let ne = op(vs, Alu::Fneg, [e16, u, u])?;
    let k = op(vs, Alu::Ffma, [ne, t, one])?;
    let rs = op(vs, Alu::Frsq, [k, u, u])?;
    let sq = op(vs, Alu::Frcp, [rs, u, u])?;
    let s = op(vs, Alu::Ffma, [e16, d, sq])?;
    let tn = op(vs, Alu::Fmul, [s, n16, u])?;
    let ntn = op(vs, Alu::Fneg, [tn, u, u])?;
    let val = op(vs, Alu::Ffma, [e16, i16, ntn])?;
    let c = op(vs, Alu::Fcmp(Cmpf::Lt), [k, Val::Const(0), u])?;
    op(vs, Alu::Bcsel, [c, Val::Const(0), val])
}

/// [`vs_refract16`]'s select of lane `v`, the select or its widening
/// (the walk widens the 16-bit operands of a select it does not class
/// mediump: the select's condition is a bool): the 16-bit select itself,
/// which the mediump local's store keeps.
pub(super) fn vs_refract16_select(vs: &Nir<'_>, v: Val) -> Val {
    match vs_alu_of(vs, v) {
        Some((Alu::F2f32, [h, ..])) => h,
        _ => v,
    }
}

/// Lane `v` is [`vs_refract16`]'s select, or its widening
/// ([`vs_refract16_select`]).
pub(super) fn vs_is_refract16(vs: &Nir<'_>, v: Val) -> bool {
    let v = vs_refract16_select(vs, v);
    let Val::Lane(id, 0) = v else { return false };
    let nd = vs.nodes[id as usize];
    nd.bits == 16
        && nd.kind == Kind::Alu(Alu::Bcsel)
        && nd.src[1] == Val::Const(0)
        && matches!(vs_alu_of(vs, nd.src[0]), Some((Alu::Fcmp(Cmpf::Lt), [_, Val::Const(0), _])))
        && matches!(vs_alu_of(vs, nd.src[2]), Some((Alu::Ffma, _)))
}
