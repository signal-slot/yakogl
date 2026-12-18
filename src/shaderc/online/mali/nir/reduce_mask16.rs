// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu_width.c (lower_reduction)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bvec2` / `bvec4` `==` / `!=` of 16-bit masks ([`vs_reduce_mask16`]),
//! the two- and four-lane forms of [`vs_reduce`]'s three-lane mask arm.

use super::*;

/// `a == b` / `a != b` of two bvec2 or bvec4 whose lanes are 16-bit masks
/// (mediump compares, [`vs_cmp16`]; dEQP's `operator.binary_operator.
/// {equal,not_equal}.bvec{2,4}_vertex`): `ball_iequalN` / `bany_inequalN`,
/// which `lower_reduction` (nir_lower_alu_width.c:228) cuts into its lanes
/// last lane first, each lane's 16-bit `ieq` / `ine` and the 16-bit `iand`
/// / `ior` of them ([`vs_mask_op16`]), the three-lane arm's chain
/// (deqp_c1_vredbool_eq_bvec4: an `ICMP_OR.v2u16.eq.m1` per lane, their
/// `LSHIFT_AND.v2i16`s, `S16_TO_S32` and `CSEL.u32.eq`), the compares
/// regrouped as Mesa's ([`Side`]) and laid out where Mesa's two
/// `nir_opt_move` runs leave them ([`lay_out`]). None for other widths,
/// operations or lanes, and for a whole chunk of an attribute's pair whose
/// load Mesa keeps whole ([`whole_load_lost`]: deqp_c1_vredbool_eq_bvec2),
/// so the caller goes on to its other arms.
pub(super) fn vs_reduce_mask16(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    a: AluOp,
    op: AluOp,
    cs: &[ir::Src],
    swz: [u8; 4],
    n: usize,
) -> Result<Option<Val>, MaliError> {
    let join = match (a, op) {
        (AluOp::Bany, AluOp::Ine) => AluOp::Ior,
        (AluOp::Ball, AluOp::Ieq) => AluOp::Iand,
        _ => return Ok(None),
    };
    if !matches!(n, 2 | 4) || cs.len() < 2 {
        return Ok(None);
    }
    let side = |k: usize, i: usize| lane(w, cs[k], swz[i] as usize);
    if !(0..n).all(|i| vs_is_mask16(vs, side(0, i)) && vs_is_mask16(vs, side(1, i))) {
        return Ok(None);
    }
    let blank = Side {
        lanes: [Val::Undef; 4],
        group: [0; 4],
        half: [0; 4],
        members: [(0, None); 4],
        groups: 0,
        made: [None; 4],
    };
    let mut sides = [blank, blank];
    for (k, sd) in sides.iter_mut().enumerate() {
        for i in 0..n {
            sd.lanes[i] = side(k, i);
        }
        if !sd.plan(vs, n) {
            return Ok(None);
        }
    }
    /* each lane's `ieq` / `ine`, then the chain of them, last lane first */
    let mut e = [0u16; 4];
    for (i, ei) in e.iter_mut().enumerate().take(n) {
        let p = sides[0].at(vs, i)?;
        let q = sides[1].at(vs, i)?;
        *ei = node_of(vs_mask_op16(vs, op, p, q)?)?;
    }
    let mut joins = [0u16; 3];
    let mut acc = Val::Lane(e[n - 1], 0);
    for (k, i) in (0..n - 1).rev().enumerate() {
        acc = vs_mask_op16(vs, join, acc, Val::Lane(e[i], 0))?;
        joins[k] = node_of(acc)?;
    }
    /* the lanes' compares, each once, in the order Mesa reads them: lane
     * n-1 first, side 0 before side 1 */
    let mut cmps = [0u16; 8];
    let mut nc = 0;
    for i in (0..n).rev() {
        for sd in &sides {
            let id = node_of(sd.read(i))?;
            if !cmps[..nc].contains(&id) {
                cmps[nc] = id;
                nc += 1;
            }
        }
    }
    /* Mesa runs `nir_opt_move` twice on a vertex shader (the link's,
     * bifrost_nir.c:890, and the compile's, :381), the model once
     * ([`move_compares`]); each run swaps two compares that share their
     * first user. Laid out as below, the one run leaves the chain where
     * Mesa's two do, each compare right before the first `ieq` / `ine`
     * that reads it (measured on Mesa 26.2.1's per-pass NIR of
     * deqp_c1_vredbool_eq_bvec2 and _eq_bvec4): the compares last read
     * first, lane n-2's `ieq` before lane n-1's, then the other lanes'
     * from n-3 down, then the joins */
    let mut chain = [0u16; 16];
    let mut nch = 0;
    for &c in cmps[..nc].iter().rev() {
        chain[nch] = c;
        nch += 1;
    }
    let mut lanes = [0usize; 4];
    lanes[0] = n - 2;
    lanes[1] = n - 1;
    for (k, i) in (0..n - 2).rev().enumerate() {
        lanes[2 + k] = i;
    }
    for &i in &lanes[..n] {
        if !chain[..nch].contains(&e[i]) {
            chain[nch] = e[i];
            nch += 1;
        }
    }
    for &j in &joins[..n - 1] {
        if !chain[..nch].contains(&j) {
            chain[nch] = j;
            nch += 1;
        }
    }
    if !lay_out(vs, &chain[..nch]) {
        return Ok(None);
    }
    Ok(Some(acc))
}

/// The node a lane value is of.
fn node_of(v: Val) -> Result<u16, MaliError> {
    match v {
        Val::Lane(id, _) | Val::Pair(id, _) => Ok(id),
        _ => Err(MaliError::Defect(Defect::IrIndex)),
    }
}

/// `chain`'s nodes taken out of the order and put last in `chain`'s
/// order, the nodes after the first of them that read one of them
/// (directly or through another) after those, in their order, so every
/// value still stands before its readers. False, with nothing moved, when
/// a node is of another block than the one being built or more nodes read
/// the chain than are kept here.
fn lay_out(vs: &mut Nir<'_>, chain: &[u16]) -> bool {
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let Some(start) = chain.iter().filter_map(|&c| at(vs, c)).min() else {
        return false;
    };
    let mut deps = [0u16; 32];
    let mut nd = 0;
    for k in start..vs.len {
        let id = vs.order[k];
        if chain.contains(&id) {
            continue;
        }
        let nn = vs.nodes[id as usize];
        let reads = nn.src[..nn.arity()].iter().any(|v| match *v {
            Val::Lane(x, _) | Val::Pair(x, _) => chain.contains(&x) || deps[..nd].contains(&x),
            _ => false,
        });
        if reads {
            if nd == deps.len() {
                return false;
            }
            deps[nd] = id;
            nd += 1;
        }
    }
    if chain.iter().chain(&deps[..nd]).any(|&c| vs.block[c as usize] != vs.cur || at(vs, c).is_none()) {
        return false;
    }
    for &id in chain.iter().chain(&deps[..nd]) {
        if let Some(k) = at(vs, id) {
            vs.order.copy_within(k + 1..vs.len, k);
            vs.order[vs.len - 1] = id;
        }
    }
    true
}

/// One side of the compare: the bvec's lanes, each a 16-bit compare of an
/// attribute's narrowed lane against one constant, and the two-lane
/// compares Mesa holds them in. `lower_alu_width` keeps a two-lane chunk
/// (lanes 0 and 1, 2 and 3) of the compare whole when both read one
/// narrowed pair (`bi_vectorize_filter`), its halves in lane order
/// (deqp_c1_vredbool_eq_bvec2's `a_in1.yx`: `FCMP_OR.v2f16.lt.m1 r2, 0x0,
/// r2^.h10, 0x0`); it cuts the others into one-lane compares, which
/// `nir_opt_move` takes to their first use, the chain's, and
/// `nir_opt_vectorize` joins two of one narrowed pair, the one used first
/// in the low half (deqp_c1_vredbool_eq_bvec4's `a_in0.yzwx`: x and y as
/// `r0^` at lane 3's `ICMP_OR`, w and z as `r1^.h10` at lane 2's).
#[derive(Clone, Copy)]
struct Side {
    lanes: [Val; 4],
    /// lane i is half `half[i]` of the compare of group `group[i]`
    group: [usize; 4],
    half: [u8; 4],
    /// each group's lanes: (the bvec lane in the low half, in the high one)
    members: [(usize, Option<usize>); 4],
    groups: usize,
    /// each group's compare, once made
    made: [Option<u16>; 4],
}

impl Side {
    /// The narrowed lane `v` compares, the compare, the constant and the
    /// constant's place.
    fn source(vs: &Nir<'_>, v: Val) -> Option<(Val, Cmpf, Val, usize)> {
        let (c, [p, q]) = vs_cmp16_of(vs, v)?;
        match (p, q) {
            (k @ Val::Const(_), x @ Val::Lane(..)) => Some((x, c, k, 0)),
            (x @ Val::Lane(..), k @ Val::Const(_)) => Some((x, c, k, 1)),
            _ => None,
        }
    }

    fn plan(&mut self, vs: &Nir<'_>, n: usize) -> bool {
        let mut src = [None; 4];
        for i in 0..n {
            src[i] = Side::source(vs, self.lanes[i]);
            if src[i].is_none() {
                return false;
            }
        }
        /* the narrowed pair of a lane, when it is half of a two-lane one */
        let pair = |i: usize| match src[i] {
            Some((Val::Lane(f, h), ..)) if vs.nodes[f as usize].width == 2 => Some((f, h)),
            _ => None,
        };
        let mut placed = [false; 4];
        /* whole chunks */
        for c in (0..n).step_by(2).filter(|&c| c + 1 < n) {
            if let (Some((f, h0)), Some((g, h1))) = (pair(c), pair(c + 1)) {
                if f == g && h0 != h1 {
                    /* Mesa narrows the whole attribute (`f2fmp` of each
                     * lane, then their `vec4`), and the `vec4` a whole
                     * chunk's compare reads outlives `nir_opt_shrink_
                     * vectors`, so the attribute's load stays `.v4`
                     * (deqp_c1_vredbool_eq_bvec2's `a_in1.yx`), where
                     * [`shrink`] keeps the lanes read: left refused while
                     * no lane past the pair is read */
                    if whole_load_lost(vs, f) {
                        return false;
                    }
                    self.add(c, Some(c + 1), [h0, h1]);
                    placed[c] = true;
                    placed[c + 1] = true;
                }
            }
        }
        /* the rest, by first use: the chain reads lane n-1 first */
        for i in (0..n).rev() {
            if placed[i] {
                continue;
            }
            placed[i] = true;
            let mate = pair(i).and_then(|(f, h)| {
                (0..i).rev().find(|&j| !placed[j] && pair(j).is_some_and(|(g, hj)| g == f && hj != h))
            });
            match mate {
                Some(j) => {
                    placed[j] = true;
                    let (hi, hj) = (pair(i).map_or(0, |p| p.1), pair(j).map_or(0, |p| p.1));
                    self.add(i, Some(j), [hi, hj]);
                }
                None => self.add(i, None, [0, 0]),
            }
        }
        true
    }

    fn add(&mut self, lo: usize, hi: Option<usize>, halves: [u8; 2]) {
        let g = self.groups;
        self.members[g] = (lo, hi);
        self.group[lo] = g;
        self.half[lo] = halves[0];
        if let Some(h) = hi {
            self.group[h] = g;
            self.half[h] = halves[1];
        }
        self.groups += 1;
    }

    /// Lane i once [`Side::at`] made it.
    fn read(&self, i: usize) -> Val {
        match self.made[self.group[i]] {
            Some(id) if self.members[self.group[i]].1.is_some() => Val::Lane(id, 0),
            _ => self.lanes[i],
        }
    }

    /// Lane i: a lone lane is the walk's compare, a one-lane one or a half
    /// of a two-lane one read as one lane; a pair's compare is made on its
    /// first read.
    fn at(&mut self, vs: &mut Nir<'_>, i: usize) -> Result<Val, MaliError> {
        let g = self.group[i];
        let (lo, hi) = self.members[g];
        let Some(hi) = hi else {
            /* a lone lane: the walk's compare, a one-lane one or a half of
             * a two-lane one read as one lane */
            return Ok(self.lanes[i]);
        };
        let id = match self.made[g] {
            Some(id) => id,
            None => {
                let Some((Val::Lane(f, _), c, k, kc)) = Side::source(vs, self.lanes[lo]) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let x = match (self.half[lo], self.half[hi]) {
                    (0, 1) => Val::Lane(f, 0),
                    (1, 0) => Val::Pair(f, Swz::H10),
                    _ => return Err(MaliError::Defect(Defect::IrIndex)),
                };
                let src = if kc == 0 { [k, x, Val::Undef] } else { [x, k, Val::Undef] };
                let id = vs_node16w(vs, Alu::Fcmp(c), src, 2)?;
                self.made[g] = Some(id);
                id
            }
        };
        Ok(Val::Lane(id, u8::from(i != lo)))
    }
}

/// `f`, the narrowing of two lanes of an attribute, is the only read of
/// that attribute's lanes past those two: [`shrink`] then loads fewer
/// lanes than Mesa does.
fn whole_load_lost(vs: &Nir<'_>, f: u16) -> bool {
    let NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(a, _), Val::Lane(b, _), _], width: 2, .. } =
        vs.nodes[f as usize]
    else {
        return false;
    };
    if a != b || !matches!(vs.nodes[a as usize].kind, Kind::Input { comps: 3..=4, .. }) {
        return false;
    }
    !vs.uses(a).any(|(u, s)| matches!(vs.nodes[u as usize].src[s], Val::Lane(_, c) if c >= 2))
}
