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
//!
//! The colour's pair graph draws two of these lanes so far, each in all four
//! lanes of the colour: `ldexp` of an int uniform ([`ldexp_splat`],
//! deqp_exp_wide_ldexp) and the fp16 `exp2` of a product of a stored int's
//! float ([`exp_splat`], deqp_exp_wide_int). Any other lane of these forms
//! keeps the pair graph's refusal.

use super::*;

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

/// The front-end dword of the int uniform word whose `exp2` lane `v` is:
/// the narrowing of `ldexp(1.0, a)` ([`exp_wide`]) of a mediump shader's
/// `uniform int a`.
pub(super) fn ldexp_uniform(f: &Fs<'_>, v: Val) -> Option<u16> {
    let (Alu::F2f16, [l, ..]) = f.alu_of(v)? else { return None };
    let (Alu::Ldexp, [Val::Const(F32_ONE), Val::Lane(n, _), _]) = f.alu_of(l)? else { return None };
    match f.nir.nodes[n as usize] {
        NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 32, .. } if !f.prec.highp => Some(dword),
        _ => None,
    }
}

/// [`ldexp_uniform`]'s lane in both lanes of a colour word: the int's
/// [`Leaf::IntSplat`] with `ldexp` in the conversion's place.
pub(super) fn ldexp_splat(
    f: &Fs<'_>,
    pr: &mut Pairs,
    v: Val,
    place: (u32, u8),
    ubo: &UboLayout,
) -> Result<u8, MaliError> {
    let d = ldexp_uniform(f, v).ok_or(MaliError::Defect(Defect::IrIndex))?;
    if !f.colour.is_some_and(|c| (v, v) == (c[0], c[1]) || (v, v) == (c[2], c[3])) {
        return Err(MaliError::ColourForm);
    }
    let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
    let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
    pr.push(P::Leaf(Leaf::IntSplat { base, comp: (w - base) as u8, exp2: true }), place)
}

/// [`Leaf::IntSplat`]'s `exp2` lane: `LDEXP.f32 r0, 0x3F800000, u.w`, then
/// its narrowing `FADD.f32 r0.h0, r0^, 0x0.neg`, read through its low half.
pub(super) fn ldexp_rows(p: &mut Prog<'_>, base: u16, comp: u8, rows: &mut u128) -> Result<Src, MaliError> {
    let s = [Src::of(Idx::Const(F32_ONE)), Src::of(Idx::Ubo { base, comp })];
    let l = Src::ssa(row(p, rows, Row { op: Alu::Ldexp, bits: 32, width: 1 }, &s)?);
    Ok(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[l])?).swz(Swz::H00))
}

/// Colour words `x` and `y` are one [`ldexp_splat`] each of the same int:
/// the second word is the first's copy (deqp_exp_wide_ldexp's `IADD.v2u16
/// r0, r0^.h00, 0x0`, then `MOV.i32 r1, r0`).
pub(super) fn same_ldexp_splat(pr: &Pairs, x: u8, y: u8) -> bool {
    matches!(pr.nodes[x as usize], P::Leaf(Leaf::IntSplat { exp2: true, .. }))
        && pr.nodes[x as usize] == pr.nodes[y as usize]
}

/// Lane `v` is the fp16 `exp2` of a computed lane in a vector operation
/// whose lanes are all one value (`exp(vec4(c))` of a stored int's float,
/// deqp_exp_wide_int).
pub(super) fn is_exp_splat(f: &Fs<'_>, v: Val) -> bool {
    let (Val::Lane(n, _), Some((Alu::Fexp2, [x, ..]))) = (v, f.alu_of(v)) else { return false };
    f.nir.nodes[n as usize].bits == 16 && f.wide(v) && f.alu_of(x).is_some()
}

/// [`is_exp_splat`]'s lane in both lanes of a word: its operand's tree
/// alone, widened once, one expansion, then `V2F32_TO_V2F16 r0, r0^, r0^`
/// of the result in both halves (`bi_vectorize_filter` keeps the `f2f16`
/// two lanes wide; deqp_exp_wide_int's `F16_TO_F32 r0, r0^.h0`, the
/// kernel, `V2F32_TO_V2F16 r0, r0^, r0^`) ([`splat_rows`]).
pub(super) fn exp_splat(
    f: &Fs<'_>,
    pr: &mut Pairs,
    v: Val,
    pair: u8,
    place: (u32, u8),
    ubo: &UboLayout,
) -> Result<u8, MaliError> {
    let Some((Alu::Fexp2, [x, ..])) = f.alu_of(v) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let m = lane_tree(f, pr, x, pair, ubo)?;
    pr.exp_operand[m as usize] = true;
    let e = pr.push(P::Op(Alu::Fexp2, [m, m, 0]), place)?;
    pr.transc_pair[e as usize] = true;
    Ok(e)
}

/// [`exp_splat`]'s rows.
pub(super) fn splat_rows(
    p: &mut Prog<'_>,
    pr: &Pairs,
    x: u8,
    lv: &Leaves,
    val: &mut [Option<Src>; MAX_PAIRS],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let P::Op(a, [s, ..]) = pr.nodes[x as usize] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let s = operand(pr, s, lv, val)?.swz(Swz::H00);
    let w = Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &[s])?);
    let e = transc32(p, a, w, Src::NULL, true)?;
    val[x as usize] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &[e, e])?));
    Ok(())
}

/// The int's floats ([`Leaf::IntLane`]) one-lane `fmul` `x` reads, made
/// right before it: [`exp_wide`]'s fp16 product of a stored int's float,
/// whose `f2fmp` stands right after the conversion (deqp_exp_wide_int's
/// `S32_TO_F32 r0, u2.w0`, `FADD.f32 r0.h0, r0^, 0x0.neg`, then `FMA.v2f16
/// r0, r0^.h00, u2.w1, 0x0.neg`). Any other reader keeps the operand's
/// refusal ([`operand`]).
pub(super) fn int_sources(
    p: &mut Prog<'_>,
    pr: &Pairs,
    x: u8,
    val: &mut [Option<Src>; MAX_PAIRS],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let P::Op(Alu::Fmul, s) = pr.nodes[x as usize] else { return Ok(()) };
    if !pr.scalar[x as usize] || !pr.exp_operand[x as usize] {
        return Ok(());
    }
    for &y in &s[..2] {
        if let (P::Leaf(Leaf::IntLane { base, comp }), None) = (pr.nodes[y as usize], val[y as usize]) {
            let i =
                Src::ssa(row(p, rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &[Src::of(Idx::Ubo { base, comp })])?);
            val[y as usize] =
                Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[i])?).swz(Swz::H00));
        }
    }
    Ok(())
}
