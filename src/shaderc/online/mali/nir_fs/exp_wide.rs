// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `exp2` of a fragment lane that is not fp16 (U5o): an int's float, a
//! product of a widened or converted lane by a constant (the front end's
//! `exp(x)`, `exp2(x * log2(e))`), or another fp32 computed lane. Called
//! from the `exp2` arm of [`super::instr_builtin`].
//!
//! References (Mesa 26.2.1 on the G610 drm-shim,
//! `tools/mali/testdata/deqp_exp_wide_*`): `random.exponential.fragment.
//! {43,55,65,68}` and three shapes of their lanes alone (`_int`, `_lanes`,
//! `_ldexp`); `.76` is `deqp_intval3_rsg_exp76_fs`.

use super::*;

/// fp32 1.0, `ldexp`'s mantissa.
const F32_ONE: u32 = 0x3f80_0000;

/// `exp2` of lane `x` when it is a 32-bit operation's lane, as Mesa's NIR
/// has it; None when `x` is no such lane (an fp16 lane, a load, a
/// constant: the arm's own forms).
///
/// * `exp2(i2f32(a))` is `ldexp(1.0, a)` (nir_opt_algebraic.py:3300,
///   `has_ldexp`), fp32, narrowed alone: `LDEXP.f32 r0, 0x3F800000,
///   u2.w0`, then `FADD.f32 r0.h0, r0^, 0x0.neg`
///   (deqp_exp_wide_ldexp, deqp_intval3_rsg_exp76_fs's `exp2(float(c))`).
/// * `exp2(fmul(w, #k))` of `w` an int's float, a widened fp16 lane or a
///   mediump varying's lane: the walk made the product fp32 because `w`
///   was, but `w` was stored to a mediump variable (`f2fmp` at the store,
///   lower_precision), so Mesa's product and `exp2` are fp16, the int's
///   float narrowed right after its conversion:
///   `S32_TO_F32`, `FADD.f32 r0.h0`, `FMA.v2f16 .., u2.w1` by log2(e),
///   then `F16_TO_F32` and the fp32 kernel per lane and one
///   `V2F32_TO_V2F16` (deqp_exp_wide_int, deqp_exp_wide_lanes,
///   random.exponential.fragment.43 and .68). A highp varying's lane is
///   the fp32 form below.
/// * Any other 32-bit lane (a sum of widened uniform halves and an int's
///   float, `exp(vec4(1.25, c, b, 4.5) - a)`): `exp2` at fp32 on it,
///   narrowed alone: `FMA.f32 r1, r1^, u4.w1` by log2(e), `FMA_RSCALE.f32`,
///   `F32_TO_S32`, `FEXP.f32`, then `FADD.f32 r1.h0, r1^, 0x0.neg` per
///   lane and `MKVEC.v2i16` (random.exponential.fragment.55).
pub(super) fn exp_wide(f: &mut Fs<'_>, x: Val, at: usize) -> Result<Option<Val>, MaliError> {
    let (Val::Lane(n, _), Some((op, s))) = (x, f.alu_of(x)) else { return Ok(None) };
    if f.nir.nodes[n as usize].bits != 32 {
        return Ok(None);
    }
    let u = Val::Undef;
    if let (Alu::I2f, [a, ..]) = (op, s) {
        let first = f.nir.n;
        let l = f.nir.alu(Alu::Ldexp, Val::Const(F32_ONE), a, u)?;
        for id in first..f.nir.n {
            f.origin[id] = at as u16;
        }
        return f.node16(Alu::F2f16, [l, u, u], 1, at).map(Some);
    }
    let product = match (op, s) {
        (Alu::Fmul, [w, Val::Const(k), _]) | (Alu::Fmul, [Val::Const(k), w, _]) => Some((w, k)),
        _ => None,
    };
    if let Some((w, k)) = product {
        if let Some(w16) = stored16(f, w)? {
            let m = f.node(Alu::Fmul, [w16, Val::Const(k), u], at)?;
            return f.node(Alu::Fexp2, [m, u, u], at).map(Some);
        }
    }
    let first = f.nir.n;
    let e = f.nir.alu(Alu::Fexp2, x, u, u)?;
    for id in first..f.nir.n {
        f.origin[id] = at as u16;
    }
    f.node16(Alu::F2f16, [e, u, u], 1, at).map(Some)
}

/// The fp16 lane a mediump variable's store made of `w` (lower_precision's
/// `f2fmp`), as the walk's fp16 operations read it: an int's float itself
/// (the pairs narrow it after its conversion, [`Leaf::IntLane`]), the fp16
/// lane a widening read, or a mediump varying's lane itself; None for any
/// other lane.
fn stored16(f: &mut Fs<'_>, w: Val) -> Result<Option<Val>, MaliError> {
    match f.alu_of(w) {
        Some((Alu::I2f, _)) => Ok(Some(w)),
        Some((Alu::F2f32, [v, ..])) if f.is_f16(v) => Ok(Some(v)),
        Some(_) => Ok(None),
        None => {
            let mediump = |loc: u8| (loc as usize) < MAX_VARYINGS && f.prec.other >> (loc & 31) & 1 == 0;
            Ok(f.input_lane(w).filter(|&(loc, _)| !f.prec.highp && mediump(loc)).map(|_| w))
        }
    }
}
