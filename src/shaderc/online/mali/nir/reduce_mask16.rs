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
/// (deqp_c1_vredbool_eq_bvec2: an `ICMP_OR.v2u16.eq.m1` per lane, their
/// `LSHIFT_AND.v2i16`, `S16_TO_S32` and `CSEL.u32.eq`), the compares
/// regrouped as Mesa's ([`Side`]). None for other widths, operations or
/// lanes, so the caller goes on to its other arms.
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
    let mut acc = Val::Undef;
    for i in (0..n).rev() {
        let p = sides[0].at(vs, i)?;
        let q = sides[1].at(vs, i)?;
        let e = vs_mask_op16(vs, op, p, q)?;
        acc = if i == n - 1 { e } else { vs_mask_op16(vs, join, acc, e)? };
    }
    Ok(Some(acc))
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
/// `r0^` at lane 3's `ICMP_OR`, w and z as `r1^.h10` at lane 2's). Where
/// the compares and the lanes' `ieq` / `ine` then stand is
/// [`move_compares`]'s, which puts lane n-2's before lane n-1's where Mesa
/// keeps lane n-1 first: the words differ from Mesa's in that order only
/// (and, of `bvec2`, the second attribute's load: Mesa's `.v4` of an
/// `a_in1.yx`), tests/mali_c1_vredbool.rs.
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
