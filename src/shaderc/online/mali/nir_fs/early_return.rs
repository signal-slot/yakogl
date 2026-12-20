// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lone lane of a function's flattened early-return chain
//! (docs/notes/mali-fragcolor-lane.md section 5; glmark2 ideas fs 1aca):
//!
//! ```text
//! vec3 f(vec4 p, vec4 q) {
//!     if (p.w == 0.0 && q.w == 0.0) return vec3(q - p);
//!     if (p.w == 0.0) return vec3(-p);
//!     if (q.w == 0.0) return vec3(q);
//!     return q.xyz / q.w - p.xyz / p.w;
//! }
//! ```
//!
//! of a varying `p` and an fp16 uniform `q`, each lane of the result read
//! alone. The walk makes every level a 16-bit select. Mesa's levels differ
//! in width: the two inner `if`s are flattened by the GL linker's first
//! `nir_opt_peephole_select` while the returned value is still fp32
//! (`CSEL.u32.eq` of `F16_TO_F32` sides on the `S16_TO_S32` of the fp16
//! compare), and the outer `if`, which that round leaves, is narrowed by
//! `nir_opt_phi_precision` and flattened by bifrost's peephole into one
//! `MUX.v2i16` per lane on the 16-bit `iand`, its else side the fp32 chain
//! narrowed alone (`FADD.f32 r.h0`).
//!
//! [`chain_lane`] names the shape; [`chain_node`] builds every chain of the
//! shader, each where its selects stand and in the order of Mesa's NIR
//! (tools/mali/testdata/gm2_ideaslane_6: one chain; _7: three chains of one
//! `p`, one a pass of an unrolled loop). The order Mesa's program has them
//! in is the scheduler's (sched.rs), as Mesa's is `bi_pressure_schedule`'s.
//! [`wide_row`] selects the rows that are not two fp16 lanes
//! ([`Pairs::wide32`]).

use super::*;

/// The chains one shader may hold ([`Pairs::ret`] holds three lanes of
/// each): the references draw one and three.
pub(super) const MAX_RET_CHAINS: usize = 3;

/// Lane `lane` of an early-return chain: the lanes of `p` and `q` it reads
/// and the divisors' (`p.w`, `q.w`), the two compares and their `iand`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ChainLane {
    pub(super) loc: u8,
    /// The front-end dword of `q.x`.
    pub(super) qd: u16,
    pub(super) lane: u8,
    pub(super) pw: Val,
    pub(super) qw: Val,
}

/// `v` is one lane of the chain's outer select: a 16-bit `bcsel` on the
/// 16-bit `iand` of `p.w == 0.0` and `q.w == 0.0`, its then side `q - p`,
/// its else side the select on `p.w == 0.0` of `-p` and the select on
/// `q.w == 0.0` of `q` and `q / q.w - p / p.w`; `p` lane 0, 1 or 2 of a
/// varying whose lane 3 is `p.w`, `q` the same component of an fp16 uniform
/// whose fourth is `q.w`. None for any other select.
pub(super) fn chain_lane(f: &Fs<'_>, v: Val) -> Option<ChainLane> {
    let b16 = |x: Val| matches!(x, Val::Lane(n, _) if f.nir.nodes[n as usize].bits == 16);
    let eq0 = |c: Val| match f.alu_of(c) {
        Some((Alu::Fcmp(Cmpf::Eq), [w, Val::Const(0), _])) if b16(c) => Some(w),
        _ => None,
    };
    let quotient = |x: Val, n: Val, d: Val| match f.alu_of(x) {
        Some((Alu::Fmul, [a, r, _])) => a == n && matches!(f.alu_of(r), Some((Alu::Frcp, [w, ..])) if w == d),
        _ => false,
    };
    let (Alu::Bcsel, [and, t0, e0]) = f.alu_of(v)? else { return None };
    if !b16(v) || !f.mask16(and) {
        return None;
    }
    let (Alu::Iand, [cp, cq, _]) = f.alu_of(and)? else { return None };
    let (pw, qw) = (eq0(cp)?, eq0(cq)?);
    let (Alu::Fadd, [q, np, _]) = f.alu_of(t0)? else { return None };
    let (Alu::Fneg, [p, ..]) = f.alu_of(np)? else { return None };
    let (Alu::Bcsel, [c1, t1, e1]) = f.alu_of(e0)? else { return None };
    let (Alu::Bcsel, [c2, t2, e2]) = f.alu_of(e1)? else { return None };
    if c1 != cp || t1 != np || c2 != cq || t2 != q || !b16(e0) || !b16(e1) {
        return None;
    }
    let (Alu::Fadd, [a, b, _]) = f.alu_of(e2)? else { return None };
    let (Alu::Fneg, [b, ..]) = f.alu_of(b)? else { return None };
    if !quotient(a, q, qw) || !quotient(b, p, pw) {
        return None;
    }
    let leaf = |x: Val| f.alu_of(x).is_none();
    if ![p, q, pw, qw].into_iter().all(leaf) {
        return None;
    }
    let (loc, lane) = f.input_lane(p).filter(|&(loc, c)| (loc as usize) < MAX_VARYINGS && c < 3)?;
    if f.input_lane(pw) != Some((loc, 3)) {
        return None;
    }
    let qd = f.uniform_dword(q)?.checked_sub(u16::from(lane))?;
    (f.uniform_dword(qw) == Some(qd + 3)).then_some(ChainLane { loc, qd, lane, pw, qw })
}

fn lone(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<PairId, MaliError> {
    lone_node(pr, p, place)
}

/// A row that is not fp16 lanes ([`wide_row`]), one for equal sources.
fn wide(pr: &mut Pairs, op: Alu, s: [PairId; 3], place: (u32, u8)) -> Result<PairId, MaliError> {
    let p = P::Op(op, s);
    if let Some(i) = (0..pr.n).find(|&i| pr.wide32[i] && pr.nodes[i] == p) {
        return Ok(PairId::new(i));
    }
    let x = pr.push(p, place)?;
    pr.scalar[x.ix()] = true;
    pr.wide32[x.ix()] = true;
    Ok(x)
}

/// A node of two lanes, one for equal sources.
fn two(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<PairId, MaliError> {
    match (0..pr.n).find(|&i| !pr.scalar[i] && pr.nodes[i] == p) {
        Some(i) => Ok(PairId::new(i)),
        None => pr.push(p, place),
    }
}

fn part(pr: &mut Pairs, x: PairId, h: u8, place: (u32, u8)) -> Result<PairId, MaliError> {
    lone(pr, P::Leaf(Leaf::Part { x, h }), place)
}

/// Lane `v` of an early-return chain ([`chain_lane`]) as its outer select's
/// node of one lane. The first call builds every chain of the shader
/// ([`Pairs::ret`]), each at the place of its own selects, its rows in the
/// order of Mesa's NIR (gm2_ideaslane_6's `NIR_DEBUG=print_fs`): `vec3(q)`
/// widened, the two compares and their `iand`, `-p` and `q - p`, the
/// quotients, the two fp32 selects lane by lane, their narrowings, the
/// outer selects. What the chains share (`p`'s leaves, `p.w == 0.0` and its
/// widened mask, `-p`, `p.xyz / p.w`) is the first chain's, as
/// `nir_opt_cse` leaves it. Drawn for one chain (gm2_ideaslane_6) and for
/// three of one `p` (gm2_ideaslane_7); two chains, a chain with a lane no
/// select reads, and chains of two `p`s have no reference and keep
/// [`MaliError::ColourForm`].
pub(super) fn chain_node(f: &Fs<'_>, pr: &mut Pairs, v: Val, ubo: &UboLayout) -> Result<PairId, MaliError> {
    let found = |pr: &Pairs| pr.ret[..pr.nret].iter().find(|r| r.0 == v).map(|r| r.1);
    if let Some(x) = found(pr) {
        return Ok(x);
    }
    if pr.nret != 0 {
        return Err(MaliError::ColourForm);
    }
    /* the chains, in the IR's order of their first select */
    let mut chains =
        [(ChainLane { loc: 0, qd: 0, lane: 0, pw: Val::Undef, qw: Val::Undef }, [Val::Undef; 3]); MAX_RET_CHAINS];
    let mut n = 0;
    for id in 0..f.nir.n {
        let x = Val::Lane(id as u16, 0);
        let Some(l) = chain_lane(f, x) else { continue };
        let k = match chains[..n].iter().position(|c| c.0.qd == l.qd) {
            Some(k) => k,
            None if n < MAX_RET_CHAINS => {
                chains[n] = (l, [Val::Undef; 3]);
                n += 1;
                n - 1
            }
            None => return Err(MaliError::ColourForm),
        };
        let c = &mut chains[k];
        if c.0.loc != l.loc || c.0.pw != l.pw || c.0.qw != l.qw || c.1[l.lane as usize] != Val::Undef {
            return Err(MaliError::ColourForm);
        }
        c.1[l.lane as usize] = x;
    }
    let whole = chains[..n].iter().all(|c| c.1.iter().all(|&x| x != Val::Undef) && c.0.loc == chains[0].0.loc);
    if !matches!(n, 1 | 3) || !whole {
        return Err(MaliError::ColourForm);
    }
    /* `p`: the load's two converted pairs */
    let loc = chains[0].0.loc;
    let mut k = 0;
    for c in 0..4 {
        let (j, l) = index(f, loc, c)?;
        if l != c || (c > 0 && j != k) || !pair_read(f, j, c) {
            return Err(MaliError::ColourForm);
        }
        k = j;
    }
    /* each chain where its selects stand; a node the first chain made is
     * found again by the later ones ([`lone`], [`two`], [`wide`]) */
    for (l, sel) in &chains[..n] {
        let at = (sel.iter().map(|&x| f.key(x)).min().unwrap_or(u32::MAX), 0u8);
        let (w, half, base) = ubo.half(l.qd).ok_or(MaliError::FsUniform)?;
        let same = |d: u16, word: u16, h: u8| ubo.half(l.qd + d) == Some((word, h, base));
        if half != 0 || !same(1, w, 1) || !same(2, w + 1, 0) || !same(3, w + 1, 1) {
            return Err(MaliError::ColourForm);
        }
        let comp = (w - base) as u8;
        let uni = |comp: u8, swz: Swz| P::Leaf(Leaf::Uniform { base, comp, swz });
        let qxy = two(pr, uni(comp, Swz::H01), at)?;
        let qx = lone(pr, uni(comp, Swz::H00), at)?;
        let qy = lone(pr, uni(comp, Swz::H11), at)?;
        let qz = lone(pr, uni(comp + 1, Swz::H00), at)?;
        let qw = lone(pr, uni(comp + 1, Swz::H11), at)?;
        /* `vec3(q)`, the third return's value, widened */
        let mut wq = [PairId::NONE; 3];
        for (o, x) in wq.iter_mut().zip([qx, qy, qz]) {
            *o = wide(pr, Alu::F2f32, [x, PairId::NONE, PairId::NONE], at)?;
        }
        let pxy = two(pr, P::Leaf(Leaf::Half { k, h: 0, swz: Swz::H01 }), at)?;
        let pz = lone(pr, P::Leaf(Leaf::Half { k, h: 1, swz: Swz::H00 }), at)?;
        let pw = lone(pr, P::Leaf(Leaf::Half { k, h: 1, swz: Swz::H11 }), at)?;
        let zero = lone(pr, P::Leaf(Leaf::Const(0)), at)?;
        let mp = lone(pr, P::Op(Alu::Fcmp(Cmpf::Eq), [pw, zero, PairId::NONE]), at)?;
        let mq = lone(pr, P::Op(Alu::Fcmp(Cmpf::Eq), [qw, zero, PairId::NONE]), at)?;
        let and = lone(pr, P::Op(Alu::Iand, [mp, mq, PairId::NONE]), at)?;
        /* `-p`, then `q - p` */
        let npxy = two(pr, P::Op(Alu::Fneg, [pxy, PairId::NONE, PairId::NONE]), at)?;
        let npz = lone(pr, P::Op(Alu::Fneg, [pz, PairId::NONE, PairId::NONE]), at)?;
        let dxy = two(pr, P::Op(Alu::Fadd, [qxy, npxy, PairId::NONE]), at)?;
        let dz = lone(pr, P::Op(Alu::Fadd, [qz, npz, PairId::NONE]), at)?;
        let mut wnp = [PairId::NONE; 3];
        for (l, o) in wnp.iter_mut().enumerate() {
            let h = if l == 2 { npz } else { part(pr, npxy, l as u8, at)? };
            *o = wide(pr, Alu::F2f32, [h, PairId::NONE, PairId::NONE], at)?;
        }
        /* the quotients: z a lane alone, x and y a pair */
        let rq = lone(pr, P::Op(Alu::Frcp, [qw, PairId::NONE, PairId::NONE]), at)?;
        let rp = lone(pr, P::Op(Alu::Frcp, [pw, PairId::NONE, PairId::NONE]), at)?;
        let pxyq = two(pr, P::Op(Alu::Fmul, [pxy, rp, PairId::NONE]), at)?;
        let pzq = lone(pr, P::Op(Alu::Fmul, [pz, rp, PairId::NONE]), at)?;
        let npxyq = two(pr, P::Op(Alu::Fneg, [pxyq, PairId::NONE, PairId::NONE]), at)?;
        let npzq = lone(pr, P::Op(Alu::Fneg, [pzq, PairId::NONE, PairId::NONE]), at)?;
        let qxyq = two(pr, P::Op(Alu::Ffma, [qxy, rq, npxyq]), at)?;
        let qzq = lone(pr, P::Op(Alu::Ffma, [qz, rq, npzq]), at)?;
        let mut wquot = [PairId::NONE; 3];
        for (l, o) in wquot.iter_mut().enumerate() {
            let h = if l == 2 { qzq } else { part(pr, qxyq, l as u8, at)? };
            *o = wide(pr, Alu::F2f32, [h, PairId::NONE, PairId::NONE], at)?;
        }
        /* the two inner selects, fp32, each level x, y, z */
        let m32 = wide(pr, Alu::I2i32, [mq, PairId::NONE, PairId::NONE], at)?;
        let mut inner = [PairId::NONE; 3];
        for l in 0..3 {
            inner[l] = wide(pr, Alu::Bcsel, [m32, wq[l], wquot[l]], at)?;
        }
        let m32 = wide(pr, Alu::I2i32, [mp, PairId::NONE, PairId::NONE], at)?;
        for l in 0..3 {
            inner[l] = wide(pr, Alu::Bcsel, [m32, wnp[l], inner[l]], at)?;
        }
        /* the fp32 chain narrowed, then the outer select, a lane each */
        let mut narrow = [PairId::NONE; 3];
        for l in 0..3 {
            narrow[l] = wide(pr, Alu::F2f16, [inner[l], PairId::NONE, PairId::NONE], at)?;
        }
        for l in 0..3 {
            let then = if l == 2 { dz } else { part(pr, dxy, l as u8, at)? };
            let node = lone(pr, P::Op(Alu::Bcsel, [and, then, narrow[l]]), at)?;
            pr.ret[pr.nret] = (sel[l], node);
            pr.nret += 1;
        }
    }
    found(pr).ok_or(MaliError::Defect(Defect::IrIndex))
}

/// Node `x` of [`Pairs::wide32`] as its row: the widening of an fp16 half
/// (`F16_TO_F32`), of a 16-bit mask's low half (`S16_TO_S32`), the fp32
/// select (`MUX.i32`, which `va_lower_isel` makes `CSEL.u32.eq mask, 0,
/// else, then`), or the fp32 chain narrowed alone (`FADD.f32 r.h0`).
pub(super) fn wide_row(
    p: &mut Prog<'_>,
    pr: &Pairs,
    x: PairId,
    lv: &Leaves,
    val: &mut [Option<Src>],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let P::Op(a, srcs) = pr.nodes[x.ix()] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let n = a.arity().min(3);
    let mut s = [Src::NULL; 3];
    for (o, &y) in s.iter_mut().zip(&srcs[..n]) {
        *o = operand(pr, y, lv, val)?;
    }
    let low = matches!(pr.nodes[srcs[0].ix()], P::Op(..));
    let r = match a {
        Alu::F2f32 | Alu::I2i32 => {
            if low {
                s[0] = s[0].swz(Swz::H00);
            }
            Row { op: a, bits: 32, width: 1 }
        }
        Alu::Bcsel => Row { op: a, bits: 32, width: 1 },
        Alu::F2f16 => Row { op: a, bits: 16, width: 1 },
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    };
    val[x.ix()] = Some(Src::ssa(row(p, rows, r, &s[..n])?));
    Ok(())
}
