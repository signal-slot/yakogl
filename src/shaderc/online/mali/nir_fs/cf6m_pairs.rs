// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Lane pairs of dEQP's lowp/mediump matrix colours that [`vectorise`]'s
//! arms refused as `ColourForm` (plan #494 fix-s3b-cf6m, tipmeasure-s3b's
//! C-S3B-CF6M): a vector times a matrix varying, a lane at a time; the
//! column sums of a matrix product as Mesa's late "DPH" reassociation; the
//! lone last lane of a constant matrix's product beside a constant; and
//! the column sums of a constant `mat4` plus a varying float, whose equal
//! terms Mesa keeps apart.

use super::*;

/// Lanes `a` and `b` are two lanes of a vector times a matrix varying,
/// each a dot product of the vector with its own column (`v * m`): the
/// factors of the two lanes are the same component of two different
/// loads, which `nir_opt_vectorize` pairs no way, so each lane is its own
/// chain of `FMA.v2f16` on single halves and the word their `vec2`
/// (deqp_s3b_cf6m_vec4_mat4_dyn_lp: `FMA.v2f16 r10, r9.h11, r1.h11,
/// 0x0.neg` .. per lane, then `MKVEC.v2i16 r0, r0^.h0, r1^.h0`). The
/// uniform matrix's form is [`vectorise`]'s product arm
/// ([`matrix_halves`]).
fn varying_columns(f: &Fs<'_>, a: Val, b: Val) -> bool {
    let (Some((oa, sa)), Some((ob, sb))) = (f.alu_of(a), f.alu_of(b)) else { return false };
    let column = |v: u8| f.mat_col.checked_shr(u32::from(v)).is_some_and(|m| m & 1 != 0);
    let columns = |x: Val, y: Val| match (f.input_lane(x), f.input_lane(y)) {
        (Some((v, i)), Some((w, j))) if (v as usize) < MAX_VARYINGS && (w as usize) < MAX_VARYINGS => {
            i == j
                && (column(v) || column(w))
                && matches!((index(f, v, i), index(f, w, j)), (Ok((k, _)), Ok((e, _))) if k != e)
        }
        _ => false,
    };
    a != b
        && oa == ob
        && matches!(oa, Alu::Ffma | Alu::Fmul)
        && (0..2).any(|k| columns(sa[k], sb[k]) && sa[1 - k] == sb[1 - k])
}

/// [`dph`]'s match: the terms (factor pairs) outermost first, their count
/// and the addend.
type Dph = ([(Val, Val); 4], usize, Val);

/// The late reassociation of a sum into a fused dot product
/// (nir_opt_algebraic.py:3998-4005, "Things that look like DPH", the
/// rules [`nir::dot_addend`] applies to fp32 lanes) on lane `v` of 16 bits:
/// `fadd(ffma(a, b, ffma(c, d, fmul(e, f))), g)` and the rules of one and
/// three `ffma`s, a commutative match (the sources in order, then
/// swapped). Some((the terms outermost first, their count, the addend)).
/// Each `ffma` the pattern marks `is_used_once` and the `fmul` are used
/// once, the product's factors are no constants (an `fsign` reaches no
/// pair tree: the walk lowers `sign` to compares) and the addend is none.
fn dph(f: &Fs<'_>, v: Val) -> Option<Dph> {
    const RULES: [&[bool]; 3] = [&[true, true, false], &[true, false], &[true]];
    let Some((Alu::Fadd, src)) = f.alu_of(v) else { return None };
    let Val::Lane(n, _) = v else { return None };
    if f.nir.nodes[n as usize].bits != 16 {
        return None;
    }
    let chain = |mut x: Val, once: &[bool]| -> Option<([(Val, Val); 4], usize)> {
        let mut terms = [(Val::Undef, Val::Undef); 4];
        for (k, &o) in once.iter().enumerate() {
            match f.alu_of(x)? {
                (Alu::Ffma, [p, q, r]) if !o || f.used_once(x) => {
                    terms[k] = (p, q);
                    x = r;
                }
                _ => return None,
            }
        }
        match f.alu_of(x)? {
            (Alu::Fmul, [p, q, _]) if f.used_once(x) && !matches!(p, Val::Const(_)) && !matches!(q, Val::Const(_)) => {
                terms[once.len()] = (p, q);
                Some((terms, once.len() + 1))
            }
            _ => None,
        }
    };
    RULES.iter().find_map(|once| {
        (0..2).find_map(|s| {
            let g = src[1 - s];
            let (terms, n) = chain(src[s], once)?;
            (!matches!(g, Val::Const(_) | Val::Undef)).then_some((terms, n, g))
        })
    })
}

/// Lanes `a` and `b` (or `a` alone, `b` none) as [`dph`]'s chain: the
/// addend's own chain first, then each term's `ffma` onto it, innermost
/// first; each term's factors paired by [`vectorise`] (alone, by
/// [`lane_tree`]). `None` when the lanes are not two of one rule.
fn dph_chain(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    let alone = b == Val::Undef;
    let Some((ta, n, ga)) = dph(f, a) else { return Ok(None) };
    let (tb, gb) = if alone {
        (ta, ga)
    } else {
        match dph(f, b) {
            Some((tb, m, gb)) if m == n => (tb, gb),
            _ => return Ok(None),
        }
    };
    let place = (f.key(a), pair);
    let side = |pr: &mut Pairs, x: Val, y: Val| -> Result<PairId, MaliError> {
        if alone {
            lane_tree(f, pr, x, pair, ubo)
        } else {
            vectorise(f, pr, x, y, pair, ubo)
        }
    };
    let inner = if alone { Val::Undef } else { gb };
    let mut acc = match dph_chain(f, pr, ga, inner, pair, ubo)? {
        Some(x) => x,
        None if alone => lone_chain(f, pr, ga, pair, ubo, 8)?,
        None => side(pr, ga, gb)?,
    };
    for k in (0..n).rev() {
        let x = side(pr, ta[k].0, tb[k].0)?;
        let y = side(pr, ta[k].1, tb[k].1)?;
        let op = P::Op(Alu::Ffma, [x, y, acc]);
        acc = if alone { lone_node(pr, op, place)? } else { pr.push(op, place)? };
    }
    Ok(Some(acc))
}

/// Lane `v`, a chain of `ffma`s down to an `fmul` (a lane of a vector
/// operation's chain, the addend of a lone lane's [`dph_chain`]), as
/// operations of one lane each: the vector operation's last lane is its
/// own in Mesa, each standing where its instruction does, after the
/// instruction's other lanes (deqp_s3b_cf6m_mul_mat3_mat3_dyn_mp's z of
/// `res[1]`, `FMA.v2f16 r7, r2.h11, u3.w0.h11, 0x0.neg` after the pair's
/// `FMA.v2f16 r6, r5, u3.w0.h11, 0x0.neg`).
fn lone_chain(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout, depth: u8) -> Result<PairId, MaliError> {
    match f.alu_of(v) {
        Some((op @ (Alu::Ffma | Alu::Fmul), [p, q, r])) if depth > 0 => {
            let x = lane_tree(f, pr, p, pair, ubo)?;
            let y = lane_tree(f, pr, q, pair, ubo)?;
            let z = if op == Alu::Ffma { lone_chain(f, pr, r, pair, ubo, depth - 1)? } else { PairId::NONE };
            lone_node(pr, P::Op(op, [x, y, z]), (f.key(v), pair))
        }
        _ => lane_tree(f, pr, v, pair, ubo),
    }
}

/// What lane `v` is once the inexact rules on its constant 0.0 and 1.0
/// factors have run (nir_opt_algebraic.py's `~ffma(0.0, a, b)` = `b`,
/// `~fmul(a, 0.0)` = `0.0`, `ffma(1.0, a, b)` = `fadd(a, b)`, `~fadd(a,
/// 0.0)` = `a`, `fmul(a, 1.0)` = `a`): `Some(None)` for 0.0, `Some(x)` for
/// another lane `x`, `None` when no rule makes it a lane it has.
fn folded(f: &Fs<'_>, v: Val, depth: u8) -> Option<Option<Val>> {
    let zero = |x: Val| matches!(x, Val::Const(c) if c & 0x7fff_ffff == 0);
    let one = |x: Val| x == Val::Const(F32_ONE);
    let lane = |x: Val| if depth == 0 { None } else { folded(f, x, depth - 1) };
    match f.alu_of(v) {
        Some((Alu::Ffma, [p, q, r])) if zero(p) || zero(q) => lane(r).or(Some(Some(r))),
        Some((Alu::Fmul, [p, q, _])) if zero(p) || zero(q) => Some(None),
        Some((Alu::Fmul, [p, q, _])) if one(p) || one(q) => Some(Some(if one(p) { q } else { p })),
        Some((Alu::Ffma, [p, q, r])) if one(p) || one(q) => {
            let x = if one(p) { q } else { p };
            match lane(r).or(Some(Some(r)))? {
                None => Some(Some(x)),
                Some(_) => None,
            }
        }
        Some((Alu::Fadd, [p, q, _])) => match (lane(p).or(Some(Some(p)))?, lane(q).or(Some(Some(q)))?) {
            (None, x) | (x, None) => Some(x),
            _ => None,
        },
        _ if zero(v) => Some(None),
        _ => Some(Some(v)),
    }
}

/// Each lane its own tree, the word their `vec2`.
fn pack(f: &Fs<'_>, pr: &mut Pairs, a: Val, b: Val, pair: u8, ubo: &UboLayout) -> Result<PairId, MaliError> {
    pr.hint = None;
    let x = lane_tree(f, pr, a, pair, ubo)?;
    let y = lane_tree(f, pr, b, pair, ubo)?;
    pr.push(P::Leaf(Leaf::Pack { x, y }), (f.key(a), pair))
}

/// [`vectorise`]'s first look: the [`varying_columns`] pair, the
/// [`const_mat_sums`] colour word and the [`dph`] chains of a matrix
/// product's column sums, `None` when the pair is none of them.
pub(super) fn columns(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    if varying_columns(f, a, b) {
        return pack(f, pr, a, b, pair, ubo).map(Some);
    }
    if let Some(x) = const_mat_sums(f, pr, a, b, pair, ubo)? {
        return Ok(Some(x));
    }
    /* the column sums `res[0] + res[1] + res[2]` of a mediump `mat3 *
     * mat3`: one chain of nine `FMA.v2f16` of the pairs, the third
     * column's terms outermost, then the first's, the second's innermost,
     * and the same of the lone z lane (deqp_s3b_cf6m_mul_mat3_mat3_dyn_mp:
     * `FMA.v2f16 r6, r5, u3.w0.h11, 0x0.neg` .. `FMA.v2f16 r0, r3^,
     * u4.w1.h00, r0^`; the z's `FMA.v2f16 r7, r2.h11, u3.w0.h11, 0x0.neg`
     * .. on `.h00`) */
    if a != b && f.same_op(a, b) && column_sum(f, a) {
        return dph_chain(f, pr, a, b, pair, ubo);
    }
    /* the lone last lane of such a sum, or of a product of a constant
     * matrix, beside a constant: the lane's own chain (or the lane the
     * constant column's 0.0 and 1.0 leave, deqp_s3b_cf6m_mul_const_mat3_vec3_mp's
     * `v.z`, `FADD.f32 r1.h0, r2^, 0x0.neg`), then `MKVEC.v2i16 x.h0,
     * <constant>.h0` (`MKVEC.v2i16 r1, r1^.h0, u5.w0.h0`) */
    let Val::Const(c) = b else { return Ok(None) };
    if !lone_lane(f, a) {
        return Ok(None);
    }
    if column_sum(f, a) {
        let half = f16_rtne(c).ok_or(MaliError::Fp16Inexact)?;
        pr.hint = None;
        let Some(x) = dph_chain(f, pr, a, Val::Undef, pair, ubo)? else { return Ok(None) };
        return pr.push(P::Leaf(Leaf::Lane { x, half, first: false }), (f.key(a), pair)).map(Some);
    }
    match folded(f, a, 4) {
        Some(Some(x)) if x != a && f.alu_of(x).is_none() && f.varying_lane(x) => {
            vectorise(f, pr, x, b, pair, ubo).map(Some)
        }
        _ => Ok(None),
    }
}

/// Lane `v` is the last lane of a vector operation of an odd width, its
/// mate none ([`Fs::pair_lane`]): one lane in Mesa, which the scalar
/// rules see alone.
fn lone_lane(f: &Fs<'_>, v: Val) -> bool {
    f.pair_lane(v, None).is_some_and(|(lanes, i, w)| i % 2 == 0 && (i + 1 >= w || lanes[i + 1] == Val::Undef))
}

/// Lane `v` is a sum whose addend is itself a [`dph`] sum or chain: the
/// column sums of a matrix product, `res[0] + res[1] + res[2]`.
fn column_sum(f: &Fs<'_>, v: Val) -> bool {
    dph(f, v).is_some_and(|(_, _, g)| dph(f, g).is_some() || matches!(f.alu_of(g), Some((Alu::Ffma, _))))
}

/// The sum `fadd(p, q)` of lane `v`, its sources in either order: `[(p,
/// q), (q, p)]`.
fn sum(f: &Fs<'_>, v: Val) -> Option<[(Val, Val); 2]> {
    match f.alu_of(v) {
        Some((Alu::Fadd, [p, q, _])) => Some([(p, q), (q, p)]),
        _ => None,
    }
}

/// Lane `v` is `fadd(#k, l)` of the varying's lane `l`: Some(k).
fn plus_lane(f: &Fs<'_>, v: Val, l: Val) -> Option<u32> {
    sum(f, v)?.iter().find_map(|&(p, q)| match p {
        Val::Const(k) if q == l => Some(k),
        _ => None,
    })
}

/// The colour's x and y of a lowp/mediump constant `mat4` plus a varying
/// float whose swizzled column sums are the colour
/// (`matrix.add.const_{lowp,mediump}_mat4_float_fragment`: `res = in0 +
/// v_coords`, `vec4(res[0].xyz + res[1].yzw + res[2].zwx + res[3].wxy,
/// 1.0)`). The walk's lanes, once scalar and CSE'd: x = `fadd(fadd(fmul(c,
/// 2.0), c), c)` of `c = fadd(1.0, v)` (`res[0].x`, `res[1].y`,
/// `res[2].z` and `res[3].w` are one node, and `fadd(c, c)` is `fmul(c,
/// 2.0)`, nir_opt_algebraic.py:274), y = `fadd(fadd(fadd(z, v), z), e)` of
/// `z = fadd(0.0, v)` (`res[0].y`, `res[2].w`; `res[1].z` folded to `v`)
/// and `e = fadd(0.2, v)` (`res[3].x`).
///
/// Mesa adds the columns as vectors, so its four x terms are three
/// values: `nir_lower_alu_width` keeps the 16-bit columns in pairs, `res[0]
/// .xy` and `res[2].zw` are one `vec2` `fadd((1.0, 0.0), v.xx)` (`A`,
/// `nir_opt_cse`), while `res[1].y` and `res[3].w` are each a lane alone
/// once the pairs read nothing else (`C`, `D`, `nir_opt_shrink_vectors`),
/// never the lane of `A`. No `fadd(a, a)` meets equal sources, and x is
/// `((A.x + C) + A.x) + D`, which `bi_opt_cse` leaves `((A.x + C) + A.x) + C`
/// (both `FADD.v2f16 r, 0x3C000000.h11, r0.h00`). The pairs:
///
/// - `A`, the pair of `c` and `z` ([`vectorise`]): `FADD.v2f16 r1, u2.w0,
///   r0.h00`; `C`, one lane: `FADD.v2f16 r2, 0x3C000000.h11, r0.h00`;
/// - the first sum, a lane each (`A.x + C`, `A.y + v`: no two sources of
///   one definition), then their `vec2` (`MKVEC.v2i16 r3, r4^.h0, r3^.h0`);
/// - the second, that `vec2` plus `A` (`FADD.v2f16 r1, r3^, r1^`);
/// - the third, a lane each again (`+ C`, `+ e`, `e` a lane of `res[3].xy`'s
///   pair, whose other lane z reads): `FADD.v2f16 r2, r1.h00, r2^.h00`,
///   `FADD.v2f16 r1, r1^.h11, r3.h00`, then `MKVEC.v2i16 r1, r2^.h0, r1^.h0`
///
/// (deqp_s3b_cf6m_add_const_mat4_float_lp.expect.json, Mesa 26.2.1).
fn const_mat_sums(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    if f.colour.is_none_or(|w| (a, b) != (w[0], w[1])) {
        return Ok(None);
    }
    /* x: `fadd(fadd(fmul(c, 2.0), c), c)`: Some((c, the product, the
     * second sum)) */
    let twice = |v: Val| match f.alu_of(v) {
        Some((Alu::Fmul, [p, Val::Const(F32_TWO), _] | [Val::Const(F32_TWO), p, _])) => Some(p),
        _ => None,
    };
    let x = sum(f, a).and_then(|s| {
        s.iter().find_map(|&(x2, c)| {
            let m = sum(f, x2)?.iter().find_map(|&(m, c1)| (c1 == c && twice(m) == Some(c)).then_some(m))?;
            Some((c, m, x2))
        })
    });
    let Some((c, x1, x2)) = x else { return Ok(None) };
    /* `c` is `fadd(#k, v)` of a varying's lane `v` */
    let lane = sum(f, c).and_then(|s| {
        s.iter().find_map(|&(p, q)| match p {
            Val::Const(k) if f.varying_lane(q) => Some((k, q)),
            _ => None,
        })
    });
    let Some((k, v)) = lane else { return Ok(None) };
    /* y: `fadd(fadd(fadd(z, v), z), e)`, `z` and `e` constants plus `v`:
     * Some((z, e, the first sum, the second)) */
    let y = sum(f, b).and_then(|s| {
        s.iter().find_map(|&(y2, e)| {
            plus_lane(f, e, v)?;
            let (z, y1) = sum(f, y2)?.iter().find_map(|&(y1, z)| {
                plus_lane(f, z, v)?;
                sum(f, y1)?.iter().any(|&(p, q)| p == z && q == v).then_some((z, y1))
            })?;
            Some((z, e, y1, y2))
        })
    });
    let Some((z, e, y1, y2)) = y else { return Ok(None) };
    let place = |v: Val| (f.key(v), pair);
    /* `A`, then `C` beside it, the constant in both halves */
    let av = vectorise(f, pr, c, z, pair, ubo)?;
    let P::Op(Alu::Fadd, [_, vs, _]) = pr.nodes[av.ix()] else { return Ok(None) };
    let half = u32::from(f16_rtne(k).ok_or(MaliError::Fp16Inexact)?);
    let one = pr.push(P::Leaf(Leaf::Const(half | half << 16)), place(c))?;
    let cc = lone_node(pr, P::Op(Alu::Fadd, [one, vs, PairId::NONE]), place(c))?;
    /* the first sum, a lane each, then their `vec2` and the second sum */
    let ax = lone_node(pr, P::Leaf(Leaf::Part { x: av, h: 0 }), place(c))?;
    let ay = lone_node(pr, P::Leaf(Leaf::Part { x: av, h: 1 }), place(c))?;
    let l1 = lone_node(pr, P::Op(Alu::Fadd, [ax, cc, PairId::NONE]), place(x1))?;
    let h1 = lone_node(pr, P::Op(Alu::Fadd, [ay, vs, PairId::NONE]), place(y1))?;
    let w1 = pr.push(P::Leaf(Leaf::Pack { x: l1, y: h1 }), place(x2))?;
    let w2 = pr.push(P::Op(Alu::Fadd, [w1, av, PairId::NONE]), place(y2))?;
    /* the third sum, a lane each, `e` a half of its own pair */
    let ev = lane_tree(f, pr, e, pair, ubo)?;
    let tx = lone_node(pr, P::Leaf(Leaf::Part { x: w2, h: 0 }), place(a))?;
    let ty = lone_node(pr, P::Leaf(Leaf::Part { x: w2, h: 1 }), place(a))?;
    let x3 = lone_node(pr, P::Op(Alu::Fadd, [tx, cc, PairId::NONE]), place(a))?;
    let y3 = lone_node(pr, P::Op(Alu::Fadd, [ty, ev, PairId::NONE]), place(b))?;
    pr.push(P::Leaf(Leaf::Pack { x: x3, y: y3 }), place(a)).map(Some)
}
