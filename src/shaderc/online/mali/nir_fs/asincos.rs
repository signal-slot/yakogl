// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment shader's `asin` and `acos` ([`asincos`]): Mesa's
//! `build_asin` (nir_builtin_builder.c:185) at fp32, whatever the
//! argument's precision, its result narrowed where the colour takes it.

use super::*;

/* the colour of these lanes, narrowed (contracts F-ASINPAIR, F-ASIN) */
#[path = "asin_colour.rs"]
pub(super) mod asin_colour;

/// The front end's `asin` expansion (builtin_call.rs `asin`), found from its
/// last instruction: the argument `x`, the IR values of the steps (`acos`
/// without the Taylor series), and whether the result is `acos`'s `pi/2 -
/// asin`.
struct Expansion {
    x: ir::Src,
    steps: [u32; 24],
    n: usize,
    acos: bool,
}

const C0: u32 = 0xbc99_6e30; // -0.0187293
const C1: u32 = 0x3d98_1627; // 0.074261
const C2: u32 = 0xbe59_3484; // -0.2121144
const C3: u32 = 0x3fc9_0da4; // 1.5707288
const ONE: u32 = 0x3f80_0000;
const HALF_PI: u32 = 0x3fc9_0fdb;
const SIXTH: u32 = 0x3e2a_aaab;
const CUT: u32 = 0x3e5c_2ed8; // 0.21502245

impl Expansion {
    fn push(&mut self, v: ir::ValueId) -> Option<()> {
        *self.steps.get_mut(self.n)? = v.0;
        self.n += 1;
        Some(())
    }
}

/// The ALU operation of IR source `s` read straight through (every lane its
/// own), and its sources.
fn alu(m: &Module<'_>, s: ir::Src) -> Option<(AluOp, [ir::Src; 3])> {
    if s.swizzle != [0, 1, 2, 3] {
        return None;
    }
    match m.def(s.val) {
        Some(ir::Op::Alu(a, ss)) => Some((*a, *ss)),
        _ => None,
    }
}

/// IR source `s` is the constant `bits` in every lane.
fn konst(m: &Module<'_>, s: ir::Src, bits: u32) -> bool {
    matches!(m.def(s.val), Some(ir::Op::ConstF32(c)) if s.swizzle.iter().all(|&k| c[k as usize & 3] == bits))
}

/// `pi/2 - sqrt(1 - |x|) * tail` times `sign(x)` (`result0` of
/// builtin_call.rs `asin`): `x`, its `fabs` and the steps.
fn result0(m: &Module<'_>, s: ir::Src, e: &mut Expansion) -> Option<ir::Src> {
    let (AluOp::Fmul, [body, sign, _]) = alu(m, s)? else { return None };
    let (AluOp::Fsign, [x, ..]) = alu(m, sign)? else { return None };
    let (AluOp::Fadd, [hp, nprod, _]) = alu(m, body)? else { return None };
    let (AluOp::Fneg, [prod, ..]) = alu(m, nprod)? else { return None };
    let (AluOp::Fmul, [root, tail, _]) = alu(m, prod)? else { return None };
    let (AluOp::Fsqrt, [om, ..]) = alu(m, root)? else { return None };
    let (AluOp::Fadd, [one, nax, _]) = alu(m, om)? else { return None };
    let (AluOp::Fneg, [ax, ..]) = alu(m, nax)? else { return None };
    let (AluOp::Fabs, [x2, ..]) = alu(m, ax)? else { return None };
    let (AluOp::Ffma, [a3, i3, c3]) = alu(m, tail)? else { return None };
    let (AluOp::Ffma, [a2, i2, c2]) = alu(m, i3)? else { return None };
    let (AluOp::Ffma, [a1, c0, c1]) = alu(m, i2)? else { return None };
    let same = |a: ir::Src| a.val == ax.val && a.swizzle == ax.swizzle;
    let consts = konst(m, hp, HALF_PI)
        && konst(m, one, ONE)
        && konst(m, c0, C0)
        && konst(m, c1, C1)
        && konst(m, c2, C2)
        && konst(m, c3, C3);
    if !consts || !same(a1) || !same(a2) || !same(a3) || x != x2 {
        return None;
    }
    for v in [s, sign, body, nprod, prod, root, om, nax, ax, tail, i3, i2] {
        e.push(v.val)?;
    }
    e.x = x;
    Some(ax)
}

/// The expansion IR value `v` is the last instruction of, if it is one.
fn expansion(m: &Module<'_>, v: ir::ValueId) -> Option<Expansion> {
    let mut e = Expansion { x: ir::Src::id(v), steps: [0; 24], n: 0, acos: false };
    let me = ir::Src::id(v);
    match alu(m, me)? {
        /* acos: `pi/2 - asin(x)`, its asin without the series */
        (AluOp::Fadd, [hp, na, _]) => {
            let (AluOp::Fneg, [a, ..]) = alu(m, na)? else { return None };
            if !konst(m, hp, HALF_PI) {
                return None;
            }
            result0(m, a, &mut e)?;
            e.push(v)?;
            e.push(na.val)?;
            e.acos = true;
        }
        /* asin: the series `x * (1 + x * x / 6)` below |x| = 0.21502245 */
        (AluOp::Bcsel, [c, r1, r0]) => {
            let ax = result0(m, r0, &mut e)?;
            let (AluOp::Flt, [ax2, cut, _]) = alu(m, c)? else { return None };
            let (AluOp::Fmul, [x1, t, _]) = alu(m, r1)? else { return None };
            let (AluOp::Ffma, [sq, sixth, one]) = alu(m, t)? else { return None };
            let (AluOp::Fmul, [xa, xb, _]) = alu(m, sq)? else { return None };
            let ok = ax2 == ax
                && konst(m, cut, CUT)
                && konst(m, sixth, SIXTH)
                && konst(m, one, ONE)
                && [x1, xa, xb].iter().all(|&s| s == e.x);
            if !ok {
                return None;
            }
            for s in [me, c, r1, t, sq] {
                e.push(s.val)?;
            }
        }
        _ => return None,
    }
    /* every step read by the expansion alone (an `abs(x)` of the user's
     * own the front end shared would be read past it) */
    let steps = &e.steps[..e.n];
    let inside = |k: usize| steps.contains(&(k as u32));
    for &s in steps.iter().filter(|&&s| s != v.0) {
        let mut outside = false;
        for (k, op) in m.instrs.iter().enumerate() {
            op.for_each_src(|src| outside |= src.val.0 == s && !inside(k));
        }
        if outside {
            return None;
        }
    }
    Some(e)
}

/// IR value `v` is only stored, to locals only stored in turn, and to the
/// colour: the shapes of dEQP's `res = asin(in0); color.xyz = res`.
fn stored_only(m: &Module<'_>, v: ir::ValueId, depth: u8) -> bool {
    if depth > 4 {
        return false;
    }
    let mut ok = true;
    for op in m.instrs.iter() {
        let mut reads = false;
        op.for_each_src(|s| reads |= s.val == v);
        if !reads {
            continue;
        }
        ok &= match *op {
            ir::Op::StoreOutput { .. } => true,
            ir::Op::StoreLocal { local, index: None, .. } => m.instrs.iter().enumerate().all(|(k, o)| match *o {
                ir::Op::LoadLocal { local: l, .. } if l == local => stored_only(m, ir::ValueId(k as u32), depth + 1),
                ir::Op::LoadLocal { .. } => true,
                _ => true,
            }),
            _ => false,
        };
    }
    ok
}

/// The lanes of the argument of expansion `e` ending at IR instruction `k`
/// when [`asincos`] builds it: each a varying's fp32 word (not the highp
/// gl_FragCoord's island, [`Fs::fc32`], nor a constant or an fp16 value),
/// and the result only stored ([`stored_only`]).
fn taken(f: &Fs<'_>, m: &Module<'_>, k: usize, e: &Expansion, vals: &[[Val; 4]]) -> Option<[Val; 4]> {
    if !stored_only(m, ir::ValueId(k as u32), 0) {
        return None;
    }
    let w = width_of(m, ir::ValueId(k as u32)).min(4);
    let mut x = [Val::Undef; 4];
    for (i, o) in x.iter_mut().enumerate().take(w) {
        *o = lane(vals, e.x, i);
        let varying = f.input_lane(*o).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
        if !varying || f.is_f16(*o) || f.fc32(*o) {
            return None;
        }
    }
    Some(x)
}

/// A mediump shader's `asin` or `acos` of IR instruction `id`, Mesa's
/// `build_asin` (nir_builtin_builder.c:185) at fp32: GLSL's builtin
/// takes the mediump argument to a highp computation (:232-233, :243-244),
/// so its lanes are the varying's fp32 words (the `f2fmp` gone at the link)
/// and every step a 32-bit node. Measured
/// (deqp_arith_op_angle_asin_fs_mediump): the polynomial on `|x|`
/// (`FMA.f32 r1, r0.abs, u2.w0, u2.w1` twice more), `sqrt(1 - |x|)` as
/// `FRSQ.f32`, `FRCP.f32`, `pi/2 - root * tail` one `FMA`, the sign as
/// `lower_fsign`'s compare pair, the product; then the series, `x / 6`
/// first (`fmul(fmul(a, b), #c)` reassociated, nir_opt_algebraic.py), and
/// `CSEL.u32.eq` on the `|x| < 0.21502245` mask. acos is `pi/2 - asin`
/// without the series, `FMA.f32 r0, r0^.neg, r1^, u4.w0`. The result is
/// narrowed (`FADD.f32 r0.h0, r0^, 0x0.neg`) where it is stored.
///
/// `Some(None)` for a step of an expansion: the last instruction builds
/// it. `None` when `id` is no part of an expansion this form takes.
pub(super) fn asincos(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    vals: &[[Val; 4]],
    prec: FsPrecision,
) -> Result<Option<Option<[Val; 4]>>, MaliError> {
    let steps = matches!(
        m.instr(id),
        Some(ir::Op::Alu(
            AluOp::Bcsel
                | AluOp::Fadd
                | AluOp::Fmul
                | AluOp::Ffma
                | AluOp::Fabs
                | AluOp::Fneg
                | AluOp::Fsqrt
                | AluOp::Fsign
                | AluOp::Flt,
            _
        ))
    );
    if prec.highp || !steps {
        return Ok(None);
    }
    /* the expansion that ends at the instruction or within the next ones
     * (the front end's 30 or so, constants included) */
    let end = m.instrs.len().min(id.0 as usize + 40);
    let last = (id.0 as usize..end).find_map(|k| expansion(m, ir::ValueId(k as u32)).map(|e| (k, e)));
    let Some((k, e)) = last else { return Ok(None) };
    if k != id.0 as usize && !e.steps[..e.n].contains(&id.0) {
        return Ok(None);
    }
    let Some(x) = taken(f, m, k, &e, vals) else { return Ok(None) };
    /* a step: the last instruction builds the expansion */
    if k != id.0 as usize {
        return Ok(Some(None));
    }
    let at = id.0 as usize;
    let w = width_of(m, ir::ValueId(id.0)).min(4);
    let u = Val::Undef;
    let k = Val::Const;
    /* `nir_lower_alu_width` makes each vector step one lane after another */
    let mut ax = [u; 4];
    let mut tail = [u; 4];
    let mut root = [u; 4];
    let mut body = [u; 4];
    let mut sign = [u; 4];
    let mut out = [u; 4];
    for i in 0..w {
        ax[i] = f.op32(Alu::Fabs, [x[i], u, u], at)?;
    }
    for i in 0..w {
        tail[i] = f.op32(Alu::Ffma, [ax[i], k(C0), k(C1)], at)?;
    }
    for i in 0..w {
        tail[i] = f.op32(Alu::Ffma, [ax[i], tail[i], k(C2)], at)?;
    }
    for i in 0..w {
        tail[i] = f.op32(Alu::Ffma, [ax[i], tail[i], k(C3)], at)?;
    }
    for i in 0..w {
        let n = f.op32(Alu::Fneg, [ax[i], u, u], at)?;
        root[i] = f.op32(Alu::Fadd, [k(ONE), n, u], at)?;
    }
    for r in root.iter_mut().take(w) {
        *r = f.op32(Alu::Frsq, [*r, u, u], at)?;
    }
    for r in root.iter_mut().take(w) {
        *r = f.op32(Alu::Frcp, [*r, u, u], at)?;
    }
    for i in 0..w {
        let n = f.op32(Alu::Fneg, [root[i], u, u], at)?;
        body[i] = f.op32(Alu::Ffma, [n, tail[i], k(HALF_PI)], at)?;
    }
    /* `lower_fsign`: `fsub(b2f(flt(0.0, a)), b2f(flt(a, 0.0)))` */
    for i in 0..w {
        let p = f.op32(Alu::Fcmp(Cmpf::Lt), [k(0), x[i], u], at)?;
        let p = f.op32(Alu::B2f, [p, u, u], at)?;
        let q = f.op32(Alu::Fcmp(Cmpf::Lt), [x[i], k(0), u], at)?;
        let q = f.op32(Alu::B2f, [q, u, u], at)?;
        let n = f.op32(Alu::Fneg, [q, u, u], at)?;
        sign[i] = f.op32(Alu::Fadd, [p, n, u], at)?;
    }
    if e.acos {
        for i in 0..w {
            let n = f.op32(Alu::Fneg, [sign[i], u, u], at)?;
            out[i] = f.op32(Alu::Ffma, [n, body[i], k(HALF_PI)], at)?;
        }
    } else {
        let mut r0 = [u; 4];
        let mut r1 = [u; 4];
        for i in 0..w {
            r0[i] = f.op32(Alu::Fmul, [sign[i], body[i], u], at)?;
        }
        for i in 0..w {
            let s = f.op32(Alu::Fmul, [x[i], k(SIXTH), u], at)?;
            let t = f.op32(Alu::Ffma, [s, x[i], k(ONE)], at)?;
            r1[i] = f.op32(Alu::Fmul, [x[i], t, u], at)?;
        }
        for i in 0..w {
            let c = f.op32(Alu::Fcmp(Cmpf::Lt), [ax[i], k(CUT), u], at)?;
            out[i] = f.op32(Alu::Bcsel, [c, r1[i], r0[i]], at)?;
        }
    }
    for o in out.iter_mut().take(w) {
        *o = f.narrow_stored(*o, at)?;
    }
    Ok(Some(Some(out)))
}
