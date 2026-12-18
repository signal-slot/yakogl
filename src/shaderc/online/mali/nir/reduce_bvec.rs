// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu_width.c (lower_reduction)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fmin / fmax rules of two compares)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `all` / `any` of a bvec local whose lanes are 16-bit masks
//! ([`vs_reduce_bvec`]), the arm [`vs_reduce`] takes before it asks for a
//! compare.

use super::*;

/// `all(b)` / `any(b)` of a bvecN local `b` of mediump compares (dEQP's
/// `operator.bool_compare.{all,any}.bvecN_vertex`: `bvecN in0 =
/// greaterThan(a_in0.<swz>, vecN(0.0)); res = all(in0);`): the source is
/// the local's load, not a compare, and each lane is the 16-bit mask
/// [`vs_cmp16`] made of its compare. `lower_reduction`
/// (nir_lower_alu_width.c:228) cuts `ball` / `bany` into the `iand` /
/// `ior` chain of the lanes, last lane first, and [`vs_mask_op16`] joins
/// them as nir_opt_algebraic.py does: two compares against the same
/// constant become one compare of their `fmin` / `fmax`
/// (deqp_c1_vredbool_all_bvec2's `FMIN.v2f16 r0, r0^.h00, r1^.h00` of y
/// and w, `FCMP_OR.v2f16.lt.m1 r0, 0x0, r0^.h00, 0x0`, `S16_TO_S32` and
/// `CSEL.u32.eq`). None for a source that is not such a local, so the
/// caller goes on to its compare arms.
pub(super) fn vs_reduce_bvec(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: ir::Src,
    n: usize,
) -> Result<Option<Val>, MaliError> {
    if matches!(m.def(s.val), Some(IrOp::Alu(..))) || !(2..=4).contains(&n) {
        return Ok(None);
    }
    let join = match a {
        AluOp::Ball => AluOp::Iand,
        AluOp::Bany => AluOp::Ior,
        _ => return Ok(None),
    };
    let mut l = [Val::Undef; 4];
    for (i, v) in l.iter_mut().enumerate().take(n) {
        *v = lane(w, s, i);
        if !vs_is_mask16(vs, *v) {
            return Ok(None);
        }
    }
    /* a two-lane chunk of the compare that reads one narrowed pair stays
     * one two-lane compare (`bi_vectorize_filter`), read twice, so the
     * `is_used_once` rules leave its lanes' `iand` / `ior` as it is
     * (deqp_vs16ref_ball_bvec4's `a_in0.wzyx`: `FCMP_OR.v2f16.lt.m1 r0,
     * 0x0, r0^.h10, 0x0`, then `LSHIFT_AND.v2i16 r0, r0^.h11, 0x0.b00,
     * r0^`): a form this arm does not build */
    let two = |v: Val| matches!(v, Val::Lane(c, _) if vs.nodes[c as usize].width == 2);
    for c in (0..n).step_by(2).filter(|&c| c + 1 < n) {
        if let (Val::Lane(p, _), Val::Lane(q, _)) = (l[c], l[c + 1]) {
            if p == q && two(l[c]) {
                return Ok(None);
            }
        }
    }
    if a == AluOp::Ball {
        let mut acc = l[n - 1];
        for &x in l[..n - 1].iter().rev() {
            acc = vs_mask_op16(vs, join, acc, x)?;
        }
        return Ok(Some(acc));
    }
    /* `any`: nir_opt_algebraic.py visits the chain's outer `ior` first,
     * and its three-term rule (`ior(ior(flt(a, b), d), flt(a, c))` ->
     * `ior(flt(a, fmax(b, c)), d)`, :1178) takes the inner `ior`'s first
     * compare with the outer one's: `fmax(fmax(L2, L0), L1)` of three lanes
     * (deqp_c1_vredbool_any_bvec3's `FMAX.v2f16 r1, r0.h11, r1^.h00` of y
     * and z, then x), and of four `fmax(fmax(L1, L0), fmax(L3, L2))`, the
     * inner pair made first (deqp_c1_vredbool_any_bvec4's `FMAX.v2f16 r2,
     * r0.h00, r1.h11` of x and w, then z and y, then the two) */
    Ok(Some(match n {
        2 => vs_mask_op16(vs, join, l[1], l[0])?,
        3 => {
            let p = vs_mask_op16(vs, join, l[2], l[0])?;
            vs_mask_op16(vs, join, p, l[1])?
        }
        _ => {
            let hi = vs_mask_op16(vs, join, l[3], l[2])?;
            let lo = vs_mask_op16(vs, join, l[1], l[0])?;
            vs_mask_op16(vs, join, lo, hi)?
        }
    }))
}
