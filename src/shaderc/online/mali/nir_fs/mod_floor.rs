// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `floor` of a computed fp16 lane and `mod` by a constant, the forms of
//! glmark2's terrain noise pass (terrain fs 1637; docs/notes/
//! mali-fs-arith.md section 5.3, rules 1 and 2; references
//! gm2_terrarith_1, _2, _8).

use super::*;

/// `x`, a computed fp16 lane, is an operand `floor` takes: a product by a
/// constant (`mod`'s `x * (1/K)` with the front end's folded reciprocal,
/// gm2_terrarith_2's `fmul %7, 0.027023.xx`; the gradients' `floor(j *
/// 0.25)`, gm2_terrarith_8), a sum or a fused product and sum (the
/// corner's `floor(v + s)`, gm2_terrarith_1; `floor(j - 4.0 * a)`,
/// gm2_terrarith_8). Mesa draws each as `FROUND.v2f16.rtn` of the
/// operation's result. Another computed operand (a `floor` of a compare's
/// select, of a look-up's texel, of a quotient by a run-time divisor
/// aside, which the walk's `frcp` form takes) has no reference.
pub(super) fn floor_operand(f: &Fs<'_>, x: Val) -> bool {
    match f.alu_of(x) {
        Some((Alu::Fmul, [p, q, _])) => matches!(p, Val::Const(_)) != matches!(q, Val::Const(_)),
        Some((Alu::Fadd | Alu::Ffma, _)) => true,
        _ => false,
    }
}

/// `fl` is `mod`'s `floor(x * c)` of the value `x` and a constant `c`, the
/// front end's folded reciprocal of the divisor.
pub(super) fn quotient_floor(f: &Fs<'_>, fl: Val, x: Val) -> bool {
    let Some((Alu::Ffloor, [q, ..])) = f.alu_of(fl) else { return false };
    matches!(f.alu_of(q), Some((Alu::Fmul, [p, c, _]))
        if p == x && matches!(c, Val::Const(_)) || c == x && matches!(p, Val::Const(_)))
}

/// The productions of `mod`'s and the gradients' trees that no other
/// reference draws: the negated product of a constant and a `floor` third
/// in a fused product, `j - 4.0 * floor(..)` as `ffma(x, 3.0, fneg(fmul(4.0,
/// floor)))` (gm2_terrarith_8: `FMA.v2f16 r3, 0x44000000.h11, r1, 0x0.neg`,
/// then `FMA.v2f16 r2, r2^, u2.w1, r3^.neg`). Admitted only when every
/// negation third in a fused product is of that product.
pub(super) fn floor_products(pr: &Pairs) -> u128 {
    let konst = |x: u8| matches!(pr.nodes[x as usize], P::Leaf(Leaf::Const(_)));
    let floor = |x: u8| matches!(pr.nodes[x as usize], P::Op(Alu::Ffloor, _));
    let neg_floor_product = |z: u8| match pr.nodes[z as usize] {
        P::Op(Alu::Fneg, [m, ..]) => {
            matches!(pr.nodes[m as usize], P::Op(Alu::Fmul, [k, fl, _]) if konst(k) && floor(fl))
        }
        _ => false,
    };
    let mut thirds = pr.nodes[..pr.n].iter().filter_map(|n| match *n {
        P::Op(Alu::Ffma, [_, _, z]) if pr.form(z) == Form::Neg => Some(z),
        _ => None,
    });
    if thirds.clone().next().is_some() && thirds.all(neg_floor_product) {
        prod(Form::Neg, Place::FmaC)
    } else {
        0
    }
}

/// The `floor` of two lanes already made at `place` of an operand equal to
/// `x`, node for node. The pair graph makes a tree again for each reader;
/// a `floor` two operations read (the gradients' `a`, read by `a * 0.5 +
/// 0.25` and by `j - 4.0 * a`) is one `ffloor` in NIR, and the constants
/// under it are counted once by `va_count_constants` (gm2_terrarith_8:
/// 0.75 and 3.0 both pushed, each read by two instructions).
pub(super) fn made(pr: &Pairs, x: u8, place: (u32, u8)) -> Option<u8> {
    (0..pr.n).find_map(|i| match pr.nodes[i] {
        P::Op(Alu::Ffloor, [y, ..]) if !pr.scalar[i] && pr.place[i] == place && same_tree(pr, x, y) => Some(i as u8),
        _ => None,
    })
}

/// Trees `x` and `y` are equal: the same leaves under the same operations.
fn same_tree(pr: &Pairs, x: u8, y: u8) -> bool {
    if x == y {
        return true;
    }
    if pr.scalar[x as usize] != pr.scalar[y as usize] {
        return false;
    }
    match (pr.nodes[x as usize], pr.nodes[y as usize]) {
        (P::Op(a, s), P::Op(b, t)) => a == b && (0..a.arity().min(3)).all(|k| same_tree(pr, s[k], t[k])),
        /* a leaf over other nodes (`Pack`, `Lane`) names them by index: equal
         * only as the same node */
        (P::Leaf(l @ (Leaf::Half { .. } | Leaf::Splat { .. } | Leaf::Const(_) | Leaf::Uniform { .. })), P::Leaf(m)) => {
            l == m
        }
        _ => false,
    }
}

/// The front end's `mod(x, K)` of a constant `K`: `ffma(K, fneg(ffloor(x *
/// c)), x)` with `c` the folded `1 / K` (a run-time divisor keeps its
/// `frcp`, nir.rs `is_fmod`).
fn const_mod(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    let def = |v: ir::ValueId| m.def(v);
    let konst = |v: ir::ValueId| matches!(def(v), Some(ir::Op::ConstF32(_)));
    let Some(ir::Op::Alu(AluOp::Fneg, n)) = def(s[1].val) else { return false };
    let Some(ir::Op::Alu(AluOp::Ffloor, fl)) = def(n[0].val) else { return false };
    let Some(ir::Op::Alu(AluOp::Fmul, q)) = def(fl[0].val) else { return false };
    let folded = |v: ir::ValueId| konst(v) || matches!(def(v), Some(ir::Op::Alu(AluOp::Frcp, r)) if konst(r[0].val));
    konst(s[0].val) && (q[0].val == s[2].val && folded(q[1].val) || q[1].val == s[2].val && folded(q[0].val))
}

/// The shader holds a highp `mod` by a constant ([`const_mod`]): the
/// helper the references draw. A highp operation on a mediump varying's
/// lane in any other shader keeps the walk's own arms and refusals.
fn helper_module(m: &Module<'_>) -> bool {
    m.instrs.iter().enumerate().any(|(i, op)| {
        matches!(op, ir::Op::Alu(AluOp::Ffma, s) if const_mod(m, s))
            && super::super::nir::class_of(m, ir::ValueId(i as u32)) == Ok(ir::Prec::High)
    })
}

/// The constant `K` of the front end's `frcp(K)`, value `v`.
fn const_rcp(m: &Module<'_>, v: ir::ValueId) -> Option<[u32; 4]> {
    let Some(ir::Op::Alu(AluOp::Frcp, r)) = m.def(v) else { return None };
    match m.def(r[0].val) {
        Some(ir::Op::ConstF32(c)) => Some(*c),
        _ => None,
    }
}

/// Operation `id` of a mediump shader is one of a highp helper's: its
/// class is highp (a highp parameter of an inlined call is among its
/// operands, lower_precision's `CANT_LOWER`), it is a product, a sum, a
/// `floor`, a negation or `mod` by a constant, and each operand is a
/// constant, a mediump varying's lane as loaded, an fp16 value (widened,
/// [`Fs::op32`]) or the helper's own fp32 value. Mesa keeps these scalar
/// 32-bit operations (gm2_terrarith_3: `FMA.f32 r4, r1, u2.w0, 0x3F800000`,
/// `FROUND.f32.rtn`, `FMA.f32 r1, u3.w0, r4^, r1^`; gm2_terrarith_9:
/// `F16_TO_F32 r3, r2.h1` of a computed operand; docs/notes/
/// mali-fs-arith.md 5.3 rule 3).
pub(super) fn highp_helper(
    f: &Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    a: AluOp,
    s: &[ir::Src; 3],
    vals: &[[Val; 4]],
) -> Result<bool, MaliError> {
    if f.prec.highp || f.hp_root != 0 {
        return Ok(false);
    }
    let form = match a {
        AluOp::Fmul | AluOp::Fadd | AluOp::Ffloor | AluOp::Fneg => true,
        AluOp::Ffma => const_mod(m, s),
        _ => false,
    };
    if !form || super::super::nir::class_of(m, ir::ValueId(id.0))? != ir::Prec::High || !helper_module(m) {
        return Ok(false);
    }
    let w = width_of(m, ir::ValueId(id.0));
    /* the product by the folded `1 / K` ([`Fs::helper32`] folds it) */
    let rcp = a == AluOp::Fmul && s[..2].iter().any(|x| const_rcp(m, x.val).is_some());
    let mut helper = false;
    for k in 0..ir_arity(a) {
        for i in 0..w.min(4) {
            let v = lane(vals, s[k], i);
            let own = f.hp32(v, 0);
            let varying = f.alu_of(v).is_none()
                && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
                && !f.hp_lane(v);
            let computed = f.is_f16(v) && f.alu_of(v).is_some();
            if !(matches!(v, Val::Const(_) | Val::Undef) || own || varying || computed) {
                return Ok(false);
            }
            helper |= varying || computed || own && (a == AluOp::Ffma || rcp);
        }
    }
    Ok(helper)
}

/// A mediump operation `id` reads a highp helper's result (its `mod`, an
/// fp32 `ffma` [`Fs::helper32`] made). Mesa narrows the result where the
/// call returns, each lane alone, pairs the lanes and computes at fp16
/// (gm2_terrarith_9's `wrap(c) + x.x`: `FADD.f32 r3.h0, r3^, 0x0.neg` a
/// lane, `MKVEC.v2i16 r2, r2^.h0, r3^.h0`, then `FADD.v2f16 r2, r2^,
/// r0.h00`): [`Fs::narrow_result`] narrows the operands, so that the
/// highp island's arms do not take the operation at fp32.
pub(super) fn reads_result(
    f: &Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    a: AluOp,
    s: &[ir::Src; 3],
    vals: &[[Val; 4]],
) -> Result<bool, MaliError> {
    if f.prec.highp || f.int_hi.iter().all(|&w| w == 0) {
        return Ok(false);
    }
    let reads = s[..ir_arity(a)].iter().any(|x| (0..4).any(|i| helper_result(f, lane(vals, *x, i))));
    Ok(reads && super::super::nir::class_of(m, ir::ValueId(id.0))? != ir::Prec::High)
}

/// `v` is a highp helper's result: its `mod`, an fp32 `ffma` of the
/// helper's island ([`Fs::helper32`]).
pub(super) fn helper_result(f: &Fs<'_>, v: Val) -> bool {
    match v {
        Val::Lane(n, _) => {
            f.int_hi[n as usize / 64] >> (n % 64) & 1 != 0
                && matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::Ffma), bits: 32, .. })
        }
        _ => false,
    }
}

/// `v` is a highp helper's result narrowed at the return
/// ([`Fs::narrow_result`]).
pub(super) fn narrowed_result(f: &Fs<'_>, v: Val) -> bool {
    matches!(f.alu_of(v), Some((Alu::F2f16, [r, ..])) if helper_result(f, r))
}

/// Node `k` is a computed fp16 lane widened (`f2f32`) for a highp
/// helper's call: an operation of the helper's island ([`Fs::helper32`])
/// reads it (gm2_terrarith_9's `F16_TO_F32 r3, r2.h1` of `c`, the
/// mediump sum `wrap(c) + x.x` widened for the outer call).
pub(super) fn helper_argument(f: &Fs<'_>, k: usize) -> bool {
    let NirNode { kind: Kind::Alu(Alu::F2f32), bits: 32, src: [Val::Lane(s, _), ..], .. } = f.nir.nodes[k] else {
        return false;
    };
    let island = |n: usize| f.int_hi[n / 64] >> (n % 64) & 1 != 0;
    f.nir.nodes[s as usize].bits == 16
        && f.alu_of(Val::Lane(s, 0)).is_some()
        && (0..f.nir.n).any(|n| {
            let nd = f.nir.nodes[n];
            island(n)
                && matches!(nd.kind, Kind::Alu(op)
                    if float32_op(op) && nd.src[..op.arity().min(3)].contains(&Val::Lane(k as u16, 0)))
        })
}

impl Fs<'_> {
    /// The narrowing of each highp helper's result ([`helper_result`]) a
    /// mediump operation `a` of sources `s` reads, in place in `vals`:
    /// Mesa narrows the call's result at the return, each lane alone
    /// (`FADD.f32 rN.h0, x, 0x0.neg`), high lane of each pair first, and
    /// the mediump walk then pairs the narrowed lanes (gm2_terrarith_9:
    /// `FADD.f32 r3.h0` of lane 1, `FADD.f32 r2.h0` of lane 0,
    /// `MKVEC.v2i16 r2, r2^.h0, r3^.h0`, then `FADD.v2f16 r2, r2^, r0.h00`).
    /// The result is mediump (the helper's return type), so every reader
    /// takes the narrowed lane.
    pub(super) fn narrow_result(
        &mut self,
        a: AluOp,
        s: &[ir::Src; 3],
        vals: &mut [[Val; 4]],
        at: usize,
    ) -> Result<(), MaliError> {
        for x in &s[..ir_arity(a)] {
            let Some(mut l) = vals.get(x.val.0 as usize).copied() else { continue };
            for i in [1, 0, 3, 2] {
                if helper_result(self, l[i]) {
                    l[i] = self.narrow_stored(l[i], at)?;
                }
            }
            vals[x.val.0 as usize] = l;
        }
        Ok(())
    }

    /// The lanes of a highp helper's operation ([`highp_helper`]), fp32,
    /// each a root of a highp island ([`Fs::hp32`]): what reads them is a
    /// highp shader's operation, and a mediump variable narrows them.
    pub(super) fn helper32(
        &mut self,
        m: &Module<'_>,
        a: AluOp,
        s: &[ir::Src; 3],
        vals: &mut [[Val; 4]],
        at: usize,
        w: usize,
    ) -> Result<[Val; 4], MaliError> {
        let mut out = [Val::Undef; 4];
        /* the helper's `1 / K` is an fp32 constant (gm2_terrarith_3's
         * pushed 0x3c28e83f of `1.0 / 97.0`), where the mediump walk folds
         * a reciprocal at fp16 */
        if a == AluOp::Fmul {
            for x in &s[..2] {
                let Some(c) = const_rcp(m, x.val) else { continue };
                let mut l = [Val::Undef; 4];
                for (o, &b) in l.iter_mut().zip(c.iter()) {
                    let r = crate::shaderc::online::fold::fold_float(AluOp::Frcp, b, 0, 0);
                    *o = r.filter(|r| nir::plain(*r)).map(Val::Const).ok_or(MaliError::ConstantFold)?;
                }
                if let Some(v) = vals.get_mut(x.val.0 as usize) {
                    *v = l;
                }
            }
        }
        if a == AluOp::Ffma {
            for (i, o) in out.iter_mut().enumerate().take(w.min(4)) {
                let (k, nf, x) = (lane(vals, s[0], i), lane(vals, s[1], i), lane(vals, s[2], i));
                let (Val::Const(k), Some((Alu::Fneg, [fl, ..]))) = (k, self.alu_of(nf)) else {
                    return Err({ std::eprintln!("CFTRACE Arithmetic {}:{}", file!(), line!()); MaliError::Arithmetic });
                };
                *o = self.op32(Alu::Ffma, [Val::Const(k ^ 0x8000_0000), fl, x], at)?;
            }
        } else {
            out = self.alu32(m, a, s, vals, at)?;
        }
        for o in out.iter().take(w.min(4)) {
            if let Val::Lane(n, _) = *o {
                if matches!(self.nir.nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 32, .. } if float32_op(op))
                {
                    self.int_hi[n as usize / 64] |= 1 << (n % 64);
                }
            }
        }
        Ok(out)
    }
}
