// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lowp/mediump `mat4` divided by a float whose swizzled column sums are
//! the colour (S3b C-S3B-CF9B of plan #494, `matrix.div.dynamic_*_mat4
//! _float_fragment`): which column sums Mesa factors.
//!
//! dEQP's matrix harness writes `vec4(res[0].xyz + res[1].yzw +
//! res[2].zwx + res[3].wxy, 1.0)` of `res = v_mat4 / u_in1`. The GL front
//! end keeps the divide an `fdiv` per lane (`nir_lower_alu_to_scalar`,
//! gl_nir_linker.c); Bifrost's optimisation loop vectorises the lanes
//! (`nir_lower_alu_width`, then `nir_opt_vectorize` by
//! `bi_vectorize_filter`) before `nir_opt_algebraic` lowers `fdiv(a, b)`
//! to `fmul(a, frcp(b))` (`lower_fdiv`), and the factoring `fadd(fmul(a,
//! b), fmul(a, c))` -> `fmul(a, fadd(b, c))` (nir_opt_algebraic.py:246)
//! then meets the vectorised shape:
//!
//! - the first column sum's x and y (`c0.x + c1.y`, `c0.y + c1.z`) read
//!   `c1.y` and `c1.z`, which are no one pair: they stay two lanes and each
//!   is factored, `FADD.v2f16 r2, r0.h00, r2^.h00` then `FMA.v2f16 r2,
//!   r8.h00, r2^.h00, 0x0.neg`;
//! - the second sum's x and y add `c2.z` and `c2.w`, the third column's
//!   second pair: `nir_opt_vectorize` makes the two lanes one `vec2` whose
//!   first source is the `vec2` of the first sum's lanes, which is no
//!   `fmul`, so the rule does not match and the late fusion makes it
//!   `FMA.v2f16 r0, r5^, r8.h00, r0^` after `MKVEC.v2i16 r0, r2^.h0,
//!   r0^.h0`;
//! - every later sum of x and y adds to that unfactored sum (no `fmul`
//!   either): `FMA.v2f16 r2, r7^.h00, r8.h00, r0.h00`;
//! - z, a lane alone, is factored at every sum: one `FMA.v2f16 r1,
//!   r8^.h00, r1^.h00, 0x0.neg` after its three sums.
//!
//! (deqp_s3b_cf9b_div_dyn_mat4_float_mp.expect.json, Mesa 26.2.1). A
//! `mat3` reads each column in order (`res[0] + res[1] + res[2]`): every
//! sum's pair is one, the first sum is a `vec2` `fmul` once factored, and
//! the second is factored too (deqp_fcr4_mat3_float_div_lp).

use super::*;

/// The `fadd` lanes `x` (lanes 0 and 1 of the pair walk's first operand)
/// and `y` (of its second) are the case above's second column sum on x
/// and y: each `x` a product of one splat reciprocal `r` by a sum of two
/// varying lanes whose two lanes' operands are not both aligned pairs
/// (the previous sum was never one `vec2`), and `y` the aligned pair
/// `(c, c + 1)` of one varying's lanes times the same `r`. Then the sum is
/// not factored: it stays `fadd(x, y)`, which the late fusion makes
/// Mesa's `ffma`.
pub(super) fn unfactored_pair(f: &Fs<'_>, x: [Val; 2], y: [Val; 2]) -> bool {
    /* `v` is a product of `r` by another value: Some((r, the other)) for
     * either order of its sources */
    let prod = |v: Val| match f.alu_of(v) {
        Some((Alu::Fmul, [p, q, _])) => Some([(p, q), (q, p)]),
        _ => None,
    };
    let rcp = |v: Val| rcp(f, v);
    let aligned = |a: Val, b: Val| match (f.input_lane(a), f.input_lane(b)) {
        (Some((l0, c0)), Some((l1, c1))) => l0 == l1 && c0 % 2 == 0 && c1 == c0 + 1,
        _ => false,
    };
    /* the second operand: the aligned pair times `r` */
    let (Some(py0), Some(py1)) = (prod(y[0]), prod(y[1])) else { return false };
    let Some(r) = py0.iter().find_map(|&(r, a)| {
        let b = py1.iter().find(|&&(r1, _)| r1 == r).map(|&(_, b)| b)?;
        (rcp(r) && aligned(a, b)).then_some(r)
    }) else {
        return false;
    };
    /* the first operand: each lane `r` times a sum of two varying lanes */
    let sum = |v: Val| {
        let p = prod(v)?;
        let s = p.iter().find(|&&(r1, _)| r1 == r).map(|&(_, s)| s)?;
        match f.alu_of(s) {
            Some((Alu::Fadd, [a, b, _])) if f.input_lane(a).is_some() && f.input_lane(b).is_some() => Some([a, b]),
            _ => None,
        }
    };
    let (Some(s0), Some(s1)) = (sum(x[0]), sum(x[1])) else { return false };
    x[0] != x[1] && !(aligned(s0[0], s1[0]) && aligned(s0[1], s1[1]))
}

/// The dividend `other` of [`divided_pair`] (the reciprocal at place `k`
/// of both products) is a matrix column sum's that Mesa multiplies by the
/// reciprocal's lane:
///
/// - `k == 0`, a constant pair: a constant matrix's columns summed and
///   folded, then one product, the reciprocal first
///   (deqp_s3b_cf9b_div_const_mat3_float_lp: `FRCP.f16 r0, u2.w0.h00`,
///   `FMA.v2f16 r1, r0.h00, u2.w1, 0x0.neg` of the FAU word 0x399a3ccd,
///   1.2 and 0.7);
/// - `k == 0`, two lanes packed: the first column sum of [`unfactored_pair`]'s
///   x and y, each factored alone (`FMA.v2f16 r2, r8.h00, r2^.h00,
///   0x0.neg`), then `MKVEC.v2i16`;
/// - `k == 1`, a matrix varying column's aligned pair in order: the second
///   sum's product, which the late fusion makes the `ffma` of
///   [`unfactored_pair`] (`FMA.v2f16 r0, r5^, r8.h00, r0^`), or one
///   lane of it alone, each a later sum's lane of [`split_pair`]
///   (`FMA.v2f16 r2, r7^.h00, r8.h00, r0.h00`).
pub(super) fn divided_column(f: &Fs<'_>, pr: &Pairs, k: usize, other: PairId) -> bool {
    match (k, pr.nodes[other.ix()]) {
        (0, P::Leaf(Leaf::Const(_))) => true,
        (0, P::Leaf(Leaf::Pack { .. })) => f.mat_col != 0,
        (1, P::Leaf(Leaf::Half { swz: Swz::H01, .. } | Leaf::Splat { .. })) => f.mat_col != 0,
        _ => false,
    }
}

/// The `fadd` lanes `x` and `y` of a pair are a later column sum on
/// [`unfactored_pair`]'s x and y: each `x` that unfactored sum, and `y`
/// two varying lanes that are no aligned pair (`c3.w`, `c3.x`) times the
/// same reciprocal. `nir_opt_vectorize` cannot make the two lanes one
/// `vec2` (their products are no one instruction), so each is its own
/// lane, which the late fusion makes an `ffma` of the lane
/// (deqp_s3b_cf9b_div_dyn_mat4_float_mp: `FMA.v2f16 r2, r7^.h00, r8.h00,
/// r0.h00` and `FMA.v2f16 r0, r6.h00, r8.h00, r0^.h11`).
pub(super) fn split_pair(f: &Fs<'_>, x: [Val; 2], y: [Val; 2]) -> bool {
    let sum = |v: Val| match f.alu_of(v) {
        Some((Alu::Fadd, [p, q, _])) => Some((p, q)),
        _ => None,
    };
    let (Some((p0, q0)), Some((p1, q1))) = (sum(x[0]), sum(x[1])) else { return false };
    if !unfactored_pair(f, [p0, p1], [q0, q1]) {
        return false;
    }
    /* the reciprocal of the unfactored sum's second operand */
    let Some((Alu::Fmul, [a, b, _])) = f.alu_of(q0) else { return false };
    let r = if f.input_lane(a).is_some() { b } else { a };
    let lane_by_r = |v: Val| match f.alu_of(v) {
        Some((Alu::Fmul, [a, b, _])) if a == r => f.input_lane(b),
        Some((Alu::Fmul, [a, b, _])) if b == r => f.input_lane(a),
        _ => None,
    };
    match (lane_by_r(y[0]), lane_by_r(y[1])) {
        (Some((l0, c0)), Some((l1, c1))) => !(l0 == l1 && c0 % 2 == 0 && c1 == c0 + 1),
        _ => false,
    }
}

/// The `fadd` lanes `x` and `y` of a pair are the first column sum of
/// [`unfactored_pair`]'s case on x and y, before the walk factors it: each
/// lane a sum of two varying lanes times one splat reciprocal `r`, one
/// operand's two lanes an aligned pair (`c0.x`, `c0.y`) and the other's not
/// (`c1.y`, `c1.z`). `nir_opt_vectorize` makes no `vec2` of them, so each
/// lane is factored alone (`FADD.v2f16 r2, r0.h00, r2^.h00`, `FMA.v2f16
/// r2, r8.h00, r2^.h00, 0x0.neg`) and the pair is their `MKVEC.v2i16`.
pub(super) fn split_first(f: &Fs<'_>, x: [Val; 2], y: [Val; 2]) -> bool {
    let by_r = |v: Val| match f.alu_of(v) {
        Some((Alu::Fmul, [a, b, _])) if f.input_lane(a).is_some() && rcp(f, b) => Some((b, a)),
        Some((Alu::Fmul, [a, b, _])) if f.input_lane(b).is_some() && rcp(f, a) => Some((a, b)),
        _ => None,
    };
    let aligned = |a: Val, b: Val| match (f.input_lane(a), f.input_lane(b)) {
        (Some((l0, c0)), Some((l1, c1))) => l0 == l1 && c0 % 2 == 0 && c1 == c0 + 1,
        _ => false,
    };
    let (Some((r, x0)), Some((r1, x1)), Some((r2, y0)), Some((r3, y1))) =
        (by_r(x[0]), by_r(x[1]), by_r(y[0]), by_r(y[1]))
    else {
        return false;
    };
    r == r1 && r == r2 && r == r3 && aligned(x0, x1) != aligned(y0, y1)
}

/// `v` is the reciprocal of the divisor: a splat reciprocal ([`splat_rcp`])
/// or the `frcp` of one lane.
fn rcp(f: &Fs<'_>, v: Val) -> bool {
    splat_rcp(f, v) || matches!(f.alu_of(v), Some((Alu::Frcp, _)))
}

/// Lane `v` is a product of a varying lane by the reciprocal that only
/// [`split_pair`]'s lanes read (each such sum a lane the walk split,
/// [`Fs::split`]): no half of its vector operation's pair. Its other lane
/// is read by none (`res[3].wxy`'s `c3.y` is summed by z before the
/// product), so `nir_opt_shrink_vectors` leaves the lane alone and the late
/// fusion makes it the sum's `ffma` (`FMA.v2f16 r0, r6.h00, r8.h00,
/// r0^.h11` of `c3.x`).
pub(super) fn lone_product(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let Some((Alu::Fmul, [a, b, _])) = f.alu_of(v) else { return false };
    let by_r = (f.input_lane(a).is_some() && rcp(f, b)) || (f.input_lane(b).is_some() && rcp(f, a));
    let mut uses = f.nir.uses(n).peekable();
    by_r && uses.peek().is_some()
        && uses
            .all(|(u, _)| matches!(f.nir.nodes[u as usize].kind, Kind::Alu(Alu::Fadd)) && f.is_split(Val::Lane(u, 0)))
}

/// Lane `v` is the product the factoring made of a [`split_first`] lane
/// (a node from `made` on): it stands right after its own sum, not after
/// every lane's sum of the instruction as the factoring of a pair places
/// it. The two lanes are two scalar instructions, each replaced in its
/// place by the rule's two (`FADD.v2f16 r2, r0.h00, r2^.h00`, `FMA.v2f16
/// r2, r8.h00, r2^.h00, 0x0.neg`, then y's two).
pub(super) fn product_after_sum(f: &mut Fs<'_>, v: Val, made: usize) {
    if let Val::Lane(id, _) = v {
        if id as usize >= made && f.loops == 0 && matches!(f.alu_of(v), Some((Alu::Fmul, _))) {
            f.pass[id as usize] = f.pass[id as usize].saturating_sub(1);
        }
    }
}

/// Lane `v` is one of [`split_pair`]'s sums, a [`lone_product`] added to
/// the unfactored sum: a scalar instruction of its own, not a lane of the
/// `vec3` instruction that [`column_origin`] orders pair then lane. It
/// stands with the instruction's other new scalars by word: x and y's
/// `FMA.v2f16`, then z's sum (`FADD.v2f16 r1, r6^.h11, r1^.h00`) that the
/// factoring made.
pub(super) fn summed_lane(f: &Fs<'_>, v: Val) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fadd, [p, q, _])) => f.is_split(v) && (lone_product(f, p) || lone_product(f, q)),
        _ => false,
    }
}
