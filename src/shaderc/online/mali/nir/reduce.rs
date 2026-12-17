// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Reductions ([`vs_reduce`]) and compare conjunctions.

use super::*;

#[path = "red_chain.rs"]
mod red_chain;
#[path = "reduce_bvec.rs"]
mod reduce_bvec;
#[path = "reduce_mask16.rs"]
mod reduce_mask16;

/// The node a lane `v` is of.
pub(super) fn lane_node(v: Val) -> Option<u16> {
    match v {
        Val::Lane(n, _) => Some(n),
        _ => None,
    }
}

/// `fmul(b2f(a), b2f(b))` of two [`vs_cmp_side`]s of one constant `c`:
/// `b2f(iand(a, b))` (nir_opt_algebraic.py:1679), `iand(flt(x, c), flt(y,
/// c))` is `flt(fmax(x, y), c)` (:1159), all at 16 bits as lower_precision
/// leaves the mediump compares; the `b2f32` of the 16-bit mask is
/// `S16_TO_S32` then `CSEL.u32.eq` (deqp_unitype_vsapi_mat2: `FMAX.v2f16 r0,
/// u5.w1.abs.h00, u5.w1.abs.h11` per column, their `FMAX.v2f16`, then
/// `FCMP_OR.v2f16.lt.m1 r0, r0^.h00, u6.w1, 0x0` of the fp16 0.05 pair).
pub(super) fn vs_cmp_and(vs: &mut Nir<'_>, p: Val, q: Val) -> Result<Option<Val>, MaliError> {
    let (Some((x, xl, c)), Some((y, yl, d))) = (vs_cmp_side(vs, p), vs_cmp_side(vs, q)) else {
        return Ok(None);
    };
    if c != d {
        return Ok(None);
    }
    let h = c;
    let u = Val::Undef;
    let x = if xl { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
    let y = if yl { vs.alu_sized(Alu::Fabs, 16, y, u, u)? } else { y };
    let mx = vs.alu_sized(Alu::Fmax, 16, x, y, u)?;
    let k = vs.alu_sized(Alu::Fcmp(Cmpf::Lt), 16, mx, Val::Const(u32::from(h) * 0x1_0001), u)?;
    let m = vs.alu(Alu::I2i32, k, u, u)?;
    Ok(Some(vs.alu(Alu::B2f, m, u, u)?))
}

/// `inot(p)` where a reduction's chain reads it: the lane's own `ieq(b,
/// false)` the walk made in lane order is this node, unread until now, and
/// Mesa's stands where `lower_reduction` cuts the lane out (after the
/// lanes above it): an unread one moves to the end of the order.
pub(super) fn vs_inot_here(vs: &mut Nir<'_>, p: Val) -> Result<Val, MaliError> {
    let v = vs.alu(Alu::Inot, p, Val::Undef, Val::Undef)?;
    if let Val::Lane(id, 0) = v {
        if vs.is_alu(v, Alu::Inot) && vs.uses(id).next().is_none() {
            if let Some(k) = vs.order[..vs.len].iter().position(|&x| x == id) {
                vs.order.copy_within(k + 1..vs.len, k);
                vs.order[vs.len - 1] = id;
            }
        }
    }
    Ok(v)
}

/// A vertex `any` / `all` of a compare vector, as Mesa's passes leave the
/// reduction (docs/notes/mali-vs-compare-clamp.md section 2,
/// vsarith_86_anyall): `all(equal(v.xy, 0.0))` is `feq(fadd(fabs(y),
/// fabs(x)), 0.0)` (nir_opt_algebraic.py:1213) and `any(lessThan(c,
/// v.xyz))` of a constant `c` is `flt(c, fmax(fmax(z, x), y))` (:1178,
/// then :1150). The compare's sources are read here; its own nodes are
/// left to [`dce`]. Other widths, compares and lane orders are shapes no
/// vertex reference draws.
pub(super) fn vs_reduce(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: ir::Src,
) -> Result<Val, MaliError> {
    let u = Val::Undef;
    /* the front end repeats the last lane read into the spare ones */
    let n = (1..=4).find(|&n| s.swizzle[n - 1..].iter().all(|&c| c == s.swizzle[3])).unwrap_or(4);
    if let Some(v) = reduce_bvec::vs_reduce_bvec(vs, m, w, a, s, n)? {
        return Ok(v);
    }
    let (op, cs) = match m.def(s.val) {
        Some(&IrOp::Alu(op, cs)) => (op, cs),
        _ => return Err(MaliError::Arithmetic),
    };
    /* a compare of two constant vectors folds, lane by lane, then the
     * reduction (`nir_opt_constant_folding` of the `ball_fequal3` GLSL's
     * `==` of vectors makes; deqp_constop_struct_param_out_vs: `s.red ==
     * vec3(1.0, 0.0, 0.0)` of an `out` struct's constant members, no
     * instruction left) */
    let konst = |k: usize, i: usize| match lane(w, cs[k], s.swizzle[i] as usize) {
        Val::Const(c) => Some(c),
        _ => None,
    };
    /* the same of `ivecN == ivecN` / `bvecN != bvecN` (`ball_iequalN`,
     * `bany_inequalN`), each lane's `ieq` / `ine` of its two words as
     * [`fold_int`] folds the scalar one (a bool constant is ~0); and a
     * reduction one constant lane decides whatever its other lanes are:
     * `lower_reduction` cuts it into an `iand` / `ior` chain of the lanes,
     * the constant lane folds, and `iand(a, 0)` / `ior(a, ~0)` fold the
     * chain (nir_opt_algebraic.py), the other lanes' compares left dead.
     * A `const int` global's initialiser of the rsg programs
     * (random.all_features.vertex.18: `int(ivec4(2.0, 0.0, 3, true).yxwz
     * != ivec4(-0.25, 1, false, 0) - ivec4(-7.0, -4, -3, -6))`) */
    let t = |i: usize| {
        let (x, y) = (konst(0, i)?, konst(1, i)?);
        let (fx, fy) = (f32::from_bits(x), f32::from_bits(y));
        match op {
            AluOp::Feq => Some(fx == fy),
            AluOp::Fne => Some(fx != fy),
            AluOp::Flt => Some(fx < fy),
            AluOp::Fle => Some(fx <= fy),
            AluOp::Ieq => Some(x == y),
            AluOp::Ine => Some(x != y),
            _ => None,
        }
    };
    let decided = match a {
        AluOp::Ball if (0..n).any(|i| t(i) == Some(false)) => Some(false),
        AluOp::Ball if (0..n).all(|i| t(i) == Some(true)) => Some(true),
        AluOp::Bany if (0..n).any(|i| t(i) == Some(true)) => Some(true),
        AluOp::Bany if (0..n).all(|i| t(i) == Some(false)) => Some(false),
        _ => None,
    };
    if let Some(r) = decided {
        return Ok(Val::Const(if r { u32::MAX } else { 0 }));
    }
    /* `bvec != bvec` / `bvec == bvec` of 16-bit masks (mediump compares,
     * [`vs_cmp16`]): `bany_inequal` / `ball_iequal`, each lane's 16-bit
     * `ine` / `ieq` and the `ior` / `iand` chain of them at 16 bits
     * ([`vs_mask_op16`]), in the order Mesa's passes leave it
     * (deqp_intval_opvs_not_equal_bvec3: `ICMP_OR.v2u16.ne.m1` of lane 2,
     * of lane 1, `LSHIFT_OR.v2i16` of the two, then lane 0 and its
     * `LSHIFT_OR.v2i16`). Other widths have their own orders, which this
     * arm does not take yet */
    if let Some(v) = reduce_mask16::vs_reduce_mask16(vs, w, a, op, &cs, s.swizzle, n)? {
        return Ok(v);
    }
    let mask = |k: usize, i: usize| vs_is_mask16(vs, lane(w, cs[k], s.swizzle[i] as usize));
    if matches!((a, op), (AluOp::Bany, AluOp::Ine) | (AluOp::Ball, AluOp::Ieq))
        && n == 3
        && (0..n).all(|i| mask(0, i) && mask(1, i))
    {
        let l = |vs: &mut Nir<'_>, i: usize| {
            let j = s.swizzle[i] as usize;
            vs_mask_op16(vs, op, lane(w, cs[0], j), lane(w, cs[1], j))
        };
        let join = if a == AluOp::Bany { AluOp::Ior } else { AluOp::Iand };
        let l2 = l(vs, 2)?;
        let l1 = l(vs, 1)?;
        let acc = vs_mask_op16(vs, join, l2, l1)?;
        let l0 = l(vs, 0)?;
        return vs_mask_op16(vs, join, acc, l0);
    }
    /* lane i of the reduction: the compare's lane, of one vector's lane i
     * against a constant on the side `side` */
    let side = |k: usize| -> Option<[Val; 4]> {
        let mut v = [u; 4];
        let mut c = None;
        let mut node = None;
        for (i, o) in v.iter_mut().enumerate().take(n) {
            let j = s.swizzle[i] as usize;
            let (p, q) = (lane(w, cs[k], j), lane(w, cs[1 - k], j));
            match (p, q) {
                (Val::Lane(nd, l), Val::Const(_)) if l as usize == i && node.is_none_or(|x| x == nd) => {
                    if c.is_some_and(|c| c != q) {
                        return None;
                    }
                    (node, c, *o) = (Some(nd), Some(q), p);
                }
                _ => return None,
            }
        }
        c.map(|c| {
            v[3] = c;
            v
        })
    };
    /* `b == bvecN(c0, ..)` of booleans (a bool uniform's words, 0 / ~0)
     * against a constant of true and false lanes: `ball_iequalN` is cut
     * into its lanes last lane first (`lower_reduction`'s reverse order,
     * nir_lower_alu_width.c:228), `iand(iand(iand(w, z), y), x)`; a lane's
     * `ieq(b, true)` is `b` and `ieq(b, false)` `inot(b)`, and an `iand`
     * of two `inot`s is the `inot` of their `ior` (nir_opt_algebraic.py's
     * De Morgan rule), so a run of false lanes from the last one is one
     * `ior` chain negated once. deqp_unitype_vsbvec3's `bvec3(false)`:
     * `LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^`, then the third word, then
     * `CSEL.u32.eq r0, r0^, 0x0, 0x3F800000, 0x0` (the words' FAU slots are
     * `bi_opt_reorder_push`'s: the pair one instruction reads first);
     * deqp_unif2_vs_bool_uniform's `bvec2(false, true)`: `LSHIFT_OR.i32 r0,
     * 0x0, 0x0.b00, u5.w1.not`, `LSHIFT_AND.i32 r0, u6.w0, 0x0.b00, r0^`;
     * deqp_vsuniarr_bvec4's `bvec4(false, true, true, false)`: `.not` of
     * w, `LSHIFT_AND.i32` of z and of y, `.not` of x and its
     * `LSHIFT_AND.i32`. A true of 1 or ~0 is the same bytes */
    let bool_lane = |i: usize| -> Option<(Val, bool)> {
        let j = s.swizzle[i] as usize;
        match (lane(w, cs[0], j), lane(w, cs[1], j)) {
            (p, Val::Const(c @ (0 | u32::MAX))) | (Val::Const(c @ (0 | u32::MAX)), p)
                if vs_is_bool(vs, m, p) && !matches!(p, Val::Const(_)) && !vs_is_mask16(vs, p) =>
            {
                Some((p, c == u32::MAX))
            }
            _ => None,
        }
    };
    let mut bools = [None; 4];
    for (i, b) in bools.iter_mut().enumerate().take(n) {
        *b = bool_lane(i);
    }
    if a == AluOp::Ball && op == AluOp::Ieq && (2..=4).contains(&n) && bools[..n].iter().all(|b| b.is_some()) {
        /* `acc`: the chain so far; `neg`: it is the `inot`, still to make,
         * of this `ior` chain */
        let (mut acc, mut neg) = (u, None);
        for i in (0..n).rev() {
            let (p, tr) = bools[i].ok_or(MaliError::Defect(Defect::IrIndex))?;
            if i == n - 1 {
                if tr {
                    acc = p;
                } else {
                    neg = Some(p);
                }
                continue;
            }
            match (neg, tr) {
                (Some(x), false) => neg = Some(vs.alu(Alu::Ior, x, p, u)?),
                (Some(x), true) => {
                    let nx = vs_inot_here(vs, x)?;
                    acc = vs.alu(Alu::Iand, nx, p, u)?;
                    neg = None;
                }
                (None, true) => acc = vs.alu(Alu::Iand, acc, p, u)?,
                (None, false) => {
                    let np = vs_inot_here(vs, p)?;
                    acc = vs.alu(Alu::Iand, acc, np, u)?;
                }
            }
        }
        return match neg {
            Some(x) => vs_inot_here(vs, x),
            None => Ok(acc),
        };
    }
    /* `i == ivecN(c0, ..)` of 32-bit integers (an int uniform's words)
     * against a constant: the same lanes, last first. Against zeros each
     * `iand(ieq(a, 0), ieq(b, 0))` is `ieq(umax(a, b), 0)`
     * (nir_opt_algebraic.py:1381), one `umax` chain and one compare
     * (deqp_vsuarr_init_ivec4: `CSEL.u32.gt r0, u6.w0, r0^, u6.w0, r0^` of
     * w and z, then y, then x); against non-zero constants the `ieq`s'
     * `iand` chain (deqp_vsuniarr_ivec4: `ICMP_OR.u32.eq.m1` of z,
     * `ICMP_AND.u32.eq.m1` of w, then y's and x's compares and their
     * `LSHIFT_AND.i32`). One zero lane beside non-zero ones is in that
     * chain as any other lane, its `ieq(x, 0)` in its place: a lone zero
     * compare meets no second one in an `iand`, so no `umax` is made
     * (deqp_arithres_vsmixz_struct_ivec4's `ivec4(0, 3, 7, 8)`:
     * `ICMP_OR.u32.eq.m1 r2, u6.w0, 0x0, 0x0` after y's compare;
     * deqp_arithres_vsmixz_random77's `ivec3(2, -9, 0)`). The chain is
     * `iand(iand(ieq(w), ieq(z)), ieq(y))..`, so only the zero lanes that
     * open it, the last lanes, meet as the two sources of one `iand`: that
     * run (two lanes or more) is the `umax` chain and its one compare, and
     * every lane after it, a zero one too, is its own `ieq` in the chain
     * (deqp_vs_reduce_zeros2_3z's `ivec4(0, 5, 0, 0)`: `umax(w, z) == 0`,
     * then y's and x's compares; dEQP's `ivec4(0, 0, 2, -2)` of
     * uniform_api's multiple_nested_structs_arrays.both, in
     * deqp_vs_reduce_zeros2_nested, has no such run: its two zero
     * compares are `ICMP_OR.u32.eq.m1 .., 0x0, 0x0` and `LSHIFT_AND`) */
    let int_lane = |i: usize| -> Option<(Val, u32)> {
        let j = s.swizzle[i] as usize;
        match (lane(w, cs[0], j), lane(w, cs[1], j)) {
            (p @ Val::Lane(nd, _), Val::Const(c)) | (Val::Const(c), p @ Val::Lane(nd, _))
                if vs.nodes[nd as usize].bits == 32 && !vs_is_bool(vs, m, p) =>
            {
                Some((p, c))
            }
            _ => None,
        }
    };
    let mut ints = [None; 4];
    for (i, b) in ints.iter_mut().enumerate().take(n) {
        *b = int_lane(i);
    }
    if a == AluOp::Ball && op == AluOp::Ieq && (2..=4).contains(&n) && ints[..n].iter().all(|b| b.is_some()) {
        let l = |i: usize| ints[i].ok_or(MaliError::Defect(Defect::IrIndex));
        /* the zero lanes that open the chain: lanes n-1, n-2, .. */
        let run = ints[..n].iter().rev().take_while(|b| matches!(b, Some((_, 0)))).count();
        let mut acc = if run >= 2 {
            let mut mx = l(n - 1)?.0;
            for i in (n - run..n - 1).rev() {
                mx = vs.alu(Alu::Umax, mx, l(i)?.0, u)?;
            }
            vs.alu(Alu::Icmp(Cmpf::Eq), mx, Val::Const(0), u)?
        } else {
            let (p, c) = l(n - 1)?;
            vs.alu(Alu::Icmp(Cmpf::Eq), p, Val::Const(c), u)?
        };
        for i in (0..n - run.max(1)).rev() {
            let (p, c) = l(i)?;
            let e = vs.alu(Alu::Icmp(Cmpf::Eq), p, Val::Const(c), u)?;
            acc = vs.alu(Alu::Iand, acc, e, u)?;
        }
        return Ok(acc);
    }
    if let Some(v) = bs_reduce::vs_bs_reduce(vs, w, a, op, cs, s, n)? {
        return Ok(v);
    }
    match (a, op, n) {
        (AluOp::Ball, AluOp::Feq, 2) if side(0).or_else(|| side(1)).is_some() => {
            let v = side(0).or_else(|| side(1)).ok_or(MaliError::Arithmetic)?;
            if v[3] != Val::Const(F32_ZERO) {
                return Err(MaliError::Arithmetic);
            }
            let y = vs.alu(Alu::Fabs, v[1], u, u)?;
            let x = vs.alu(Alu::Fabs, v[0], u, u)?;
            let sum = vs.alu(Alu::Fadd, y, x, u)?;
            vs.alu(Alu::Fcmp(Cmpf::Eq), sum, Val::Const(F32_ZERO), u)
        }
        (AluOp::Bany, AluOp::Flt, 3) => {
            /* `c < v`: the vector on the right */
            let v = side(1).ok_or(MaliError::Arithmetic)?;
            let mx = vs.alu(Alu::Fmax, v[2], v[0], u)?;
            let mx = vs.alu(Alu::Fmax, mx, v[1], u)?;
            vs.alu(Alu::Fcmp(Cmpf::Lt), v[3], mx, u)
        }
        _ => {
            /* a vector `==` / `!=` of computed lanes on both sides: the
             * lanes' compares and their chain ([`red_chain`]) */
            let mut lanes = [(u, u); 4];
            let mut known = [None; 4];
            for i in 0..n {
                let j = s.swizzle[i] as usize;
                lanes[i] = (lane(w, cs[0], j), lane(w, cs[1], j));
                known[i] = t(i);
            }
            red_chain::vs_red_chain(vs, m, a, op, &lanes[..n], &known[..n])
        }
    }
}
