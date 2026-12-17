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
//! shader at once, in the order Mesa's program has them
//! (tools/mali/testdata/gm2_ideaslane_6: one chain; _7 and _5: three chains
//! of one `p`, scheduled side by side), all at one place, so that
//! [`select`] keeps the order they are made in. [`wide_row`] selects the
//! rows that are not two fp16 lanes ([`Pairs::wide32`]).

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

fn lone(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<u8, MaliError> {
    lone_node(pr, p, place)
}

/// A row that is not fp16 lanes ([`wide_row`]), one for equal sources.
fn wide(pr: &mut Pairs, op: Alu, s: [u8; 3], place: (u32, u8)) -> Result<u8, MaliError> {
    let p = P::Op(op, s);
    if let Some(i) = (0..pr.n).find(|&i| pr.wide32[i] && pr.nodes[i] == p) {
        return Ok(i as u8);
    }
    let x = pr.push(p, place)?;
    pr.scalar[x as usize] = true;
    pr.wide32[x as usize] = true;
    Ok(x)
}

/// A node of two lanes, one for equal sources.
fn two(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<u8, MaliError> {
    match (0..pr.n).find(|&i| !pr.scalar[i] && pr.nodes[i] == p) {
        Some(i) => Ok(i as u8),
        None => pr.push(p, place),
    }
}

fn part(pr: &mut Pairs, x: u8, h: u8, place: (u32, u8)) -> Result<u8, MaliError> {
    lone(pr, P::Leaf(Leaf::Part { x, h }), place)
}

/// Lane `v` of an early-return chain ([`chain_lane`]) as its outer select's
/// node of one lane. The first call builds every chain of the shader
/// ([`Pairs::ret`]): what the chains share once (`p.w == 0.0` and its
/// widened mask, `-p`, `p.xyz / p.w`), each chain's quotient, inner selects
/// and outer selects in Mesa's order. That order is drawn for one chain
/// (gm2_ideaslane_6) and for three of one `p` (gm2_ideaslane_7, _5: the
/// second in the IR's order first); two chains, a chain with a lane no
/// select reads, and chains of two `p`s have no reference and keep
/// [`MaliError::ColourForm`].
pub(super) fn chain_node(f: &Fs<'_>, pr: &mut Pairs, v: Val, ubo: &UboLayout) -> Result<u8, MaliError> {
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
    let mut key = u32::MAX;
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
        key = key.min(f.key(x));
    }
    let whole = chains[..n].iter().all(|c| c.1.iter().all(|&x| x != Val::Undef) && c.0.loc == chains[0].0.loc);
    let order: &[usize] = match n {
        1 => &[0],
        3 => &[1, 0, 2],
        _ => return Err(MaliError::ColourForm),
    };
    if !whole {
        return Err(MaliError::ColourForm);
    }
    let at = (key, 0u8);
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
    let pxy = two(pr, P::Leaf(Leaf::Half { k, h: 0, swz: Swz::H01 }), at)?;
    let pz = lone(pr, P::Leaf(Leaf::Half { k, h: 1, swz: Swz::H00 }), at)?;
    let pw = lone(pr, P::Leaf(Leaf::Half { k, h: 1, swz: Swz::H11 }), at)?;
    let zero = lone(pr, P::Leaf(Leaf::Const(0)), at)?;
    /* `p.xyz / p.w`: z a lane alone, x and y a pair, made where the first
     * quotient pair of a `q` reads it (three chains), or with z (one) */
    let rp = lone(pr, P::Op(Alu::Frcp, [pw, 0, 0]), at)?;
    let pzq = lone(pr, P::Op(Alu::Fmul, [pz, rp, 0]), at)?;
    let npzq = lone(pr, P::Op(Alu::Fneg, [pzq, 0, 0]), at)?;
    let mut npxyq = None;
    let mut quot_xy = |pr: &mut Pairs| -> Result<u8, MaliError> {
        if let Some(x) = npxyq {
            return Ok(x);
        }
        let pxyq = two(pr, P::Op(Alu::Fmul, [pxy, rp, 0]), at)?;
        let x = two(pr, P::Op(Alu::Fneg, [pxyq, 0, 0]), at)?;
        npxyq = Some(x);
        Ok(x)
    };
    if n == 1 {
        quot_xy(pr)?;
    }
    /* per chain: `q`'s leaves, its compare, its inner selects' lanes (x, y,
     * z) */
    let mut q = [[0u8; 5]; MAX_RET_CHAINS];
    let mut mq = [0u8; MAX_RET_CHAINS];
    let mut sel = [[0u8; 3]; MAX_RET_CHAINS];
    for (i, &c) in order.iter().enumerate() {
        let last = i + 1 == order.len();
        let (w, half, base) = ubo.half(chains[c].0.qd).ok_or(MaliError::FsUniform)?;
        let same = |d: u16, word: u16, h: u8| ubo.half(chains[c].0.qd + d) == Some((word, h, base));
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
        q[c] = [qx, qy, qz, qw, qxy];
        let rq = lone(pr, P::Op(Alu::Frcp, [qw, 0, 0]), at)?;
        let qzq = lone(pr, P::Op(Alu::Ffma, [qz, rq, npzq]), at)?;
        let mut qxyq = None;
        if last {
            let np = quot_xy(pr)?;
            qxyq = Some(two(pr, P::Op(Alu::Ffma, [qxy, rq, np]), at)?);
        }
        let wqzq = wide(pr, Alu::F2f32, [qzq, 0, 0], at)?;
        mq[c] = lone(pr, P::Op(Alu::Fcmp(Cmpf::Eq), [qw, zero, 0]), at)?;
        let wqz = wide(pr, Alu::F2f32, [qz, 0, 0], at)?;
        let m32 = wide(pr, Alu::I2i32, [mq[c], 0, 0], at)?;
        sel[c][2] = wide(pr, Alu::Bcsel, [m32, wqz, wqzq], at)?;
        let qxyq = match qxyq {
            Some(x) => x,
            None => {
                let np = quot_xy(pr)?;
                two(pr, P::Op(Alu::Ffma, [qxy, rq, np]), at)?
            }
        };
        let wqy = wide(pr, Alu::F2f32, [qy, 0, 0], at)?;
        let h = part(pr, qxyq, 1, at)?;
        let wqyq = wide(pr, Alu::F2f32, [h, 0, 0], at)?;
        sel[c][1] = wide(pr, Alu::Bcsel, [m32, wqy, wqyq], at)?;
        let h = part(pr, qxyq, 0, at)?;
        let wqxq = wide(pr, Alu::F2f32, [h, 0, 0], at)?;
        let wqx = wide(pr, Alu::F2f32, [qx, 0, 0], at)?;
        sel[c][0] = wide(pr, Alu::Bcsel, [m32, wqx, wqxq], at)?;
    }
    /* the selects on `p.w == 0.0`, lane by lane over the chains: z, y, x */
    let npz = lone(pr, P::Op(Alu::Fneg, [pz, 0, 0]), at)?;
    let wnpz = wide(pr, Alu::F2f32, [npz, 0, 0], at)?;
    let mp = lone(pr, P::Op(Alu::Fcmp(Cmpf::Eq), [pw, zero, 0]), at)?;
    let m32 = wide(pr, Alu::I2i32, [mp, 0, 0], at)?;
    for &c in order {
        sel[c][2] = wide(pr, Alu::Bcsel, [m32, wnpz, sel[c][2]], at)?;
    }
    let npxy = two(pr, P::Op(Alu::Fneg, [pxy, 0, 0]), at)?;
    for l in [1u8, 0] {
        let h = part(pr, npxy, l, at)?;
        let wnp = wide(pr, Alu::F2f32, [h, 0, 0], at)?;
        for &c in order {
            sel[c][l as usize] = wide(pr, Alu::Bcsel, [m32, wnp, sel[c][l as usize]], at)?;
        }
    }
    /* each chain's outer selects: the `&&`, then z, then y and x, the fp32
     * chain narrowed before `q - p` but in the last chain */
    for (i, &c) in order.iter().enumerate() {
        let last = i + 1 == order.len();
        let [_, _, qz, _, qxy] = q[c];
        let and = lone(pr, P::Op(Alu::Iand, [mp, mq[c], 0]), at)?;
        let mut narrow = [0u8; 3];
        let dz = if last { Some(lone(pr, P::Op(Alu::Fadd, [qz, npz, 0]), at)?) } else { None };
        narrow[2] = wide(pr, Alu::F2f16, [sel[c][2], 0, 0], at)?;
        let dz = match dz {
            Some(x) => x,
            None => lone(pr, P::Op(Alu::Fadd, [qz, npz, 0]), at)?,
        };
        let z = lone(pr, P::Op(Alu::Bcsel, [and, dz, narrow[2]]), at)?;
        let dxy = if last { Some(two(pr, P::Op(Alu::Fadd, [qxy, npxy, 0]), at)?) } else { None };
        narrow[1] = wide(pr, Alu::F2f16, [sel[c][1], 0, 0], at)?;
        narrow[0] = wide(pr, Alu::F2f16, [sel[c][0], 0, 0], at)?;
        let dxy = match dxy {
            Some(x) => x,
            None => two(pr, P::Op(Alu::Fadd, [qxy, npxy, 0]), at)?,
        };
        let h = part(pr, dxy, 1, at)?;
        let y = lone(pr, P::Op(Alu::Bcsel, [and, h, narrow[1]]), at)?;
        let h = part(pr, dxy, 0, at)?;
        let x = lone(pr, P::Op(Alu::Bcsel, [and, h, narrow[0]]), at)?;
        for (l, node) in [x, y, z].into_iter().enumerate() {
            pr.ret[pr.nret] = (chains[c].1[l], node);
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
    x: u8,
    lv: &Leaves,
    val: &mut [Option<Src>; MAX_PAIRS],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let P::Op(a, srcs) = pr.nodes[x as usize] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let n = a.arity().min(3);
    let mut s = [Src::NULL; 3];
    for (o, &y) in s.iter_mut().zip(&srcs[..n]) {
        *o = operand(pr, y, lv, val)?;
    }
    let low = matches!(pr.nodes[srcs[0] as usize], P::Op(..));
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
    val[x as usize] = Some(Src::ssa(row(p, rows, r, &s[..n])?));
    Ok(())
}
