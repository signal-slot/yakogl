// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Halfswap contract C1: a colour word of two lanes of one load that stand
//! in different pairs of the load, made as Mesa's bifrost compiler makes
//! it, `MKVEC.v2i16` of one half of each pair's conversion. Contracts C2
//! and C6 (plan #494 fix-halfswap-c236, tests/mali_deqp_c/mali_deqp_halfswap_c236.rs)
//! are the same re-pairing after an operation on the load's own pairs: a
//! negation or `abs` of the swizzled vector ([`operand_lanes`],
//! [`repaired`]) and its quotient by a float ([`mated_dividend`]).

use super::*;

/// Lanes `a` and `b`, lanes `i` and `j` of load `k` in two different
/// aligned pairs (`i / 2 != j / 2`), are a word of the colour, the load
/// interpolated, and their varyings laid out as Mesa's link lays them out
/// ([`own_lanes`]).
pub(super) fn colour_lanes(f: &Fs<'_>, a: Val, b: Val, (k, i, j): (u8, u8, u8)) -> bool {
    i / 2 != j / 2
        && colour_word(f, a, b)
        && !f.varyings[k as usize].flat
        && [a, b].iter().all(|&x| f.input_lane(x).is_some_and(|(v, _)| own_lanes(f, v)))
}

/// No two components of varying `v` are one lane of the load, and no
/// component the link took out of the load is the colour's -0.0. Where the
/// link merged two equal components into one lane (`vec4(res.x, res.y,
/// res.x, 1.0)`, halfswap group S1a-i, contract C5) or folded a component
/// to -0.0 (random.conditionals.vertex.55's `0 * k`, where Mesa stores 0.0
/// in the lane), Mesa's load is another than ours; so is a flat load,
/// whose equal varyings Mesa merges where ours does not
/// (fragment_ops.interaction.basic_shader.46). A component the link folds
/// to another constant is Mesa's layout too (random.basic_expression
/// .vertex.32's `e - float(d)`, 0.25 in the FAU).
fn own_lanes(f: &Fs<'_>, v: u8) -> bool {
    let (Some(l), Some(&n)) = (f.lane_of.get(v as usize), f.var_comps.get(v as usize)) else { return false };
    let l = &l[..(n as usize).min(4)];
    let neg_zero = f.colour.is_some_and(|c| c.contains(&Val::Const(0x8000_0000)));
    l.iter().enumerate().all(|(c, x)| if x.is_none() { !neg_zero } else { !l[..c].contains(x) })
}

/// Load `k`'s lanes are read by [`colour_lanes`]' words alone (root
/// [`Leaf::Lanes`] of the load's own lanes in two pairs): its lone colour
/// lanes pair as Mesa pairs them, odd lane low when that lane is stored
/// first ([`conversion_order`]).
pub(super) fn lanes_only(pr: &Pairs, roots: [PairId; 2], k: usize) -> bool {
    pr.nodes[..pr.n].iter().enumerate().all(|(n, x)| match *x {
        P::Leaf(Leaf::Lanes { k: j, c, e, d }) if j as usize == k || e as usize == k => {
            roots.contains(&PairId::new(n)) && j == e && c / 2 != d / 2
        }
        _ => leaf_lanes(x).into_iter().flatten().all(|(j, _)| j as usize != k),
    })
}

/// C2: the lanes of the vector operation on a swizzled varying that 16-bit
/// lane `v` is one of, where [`Fs::pair_lane`] names none: the `abs` of the
/// vector, or the product with a constant that its negation is the source
/// of (dEQP's operator harness reads `in0 = v_in0.yzwx`, then `-in0` or
/// `abs(in0)`, then `color * 0.5 + 0.5`). [`vector_mates`] then pairs the
/// lanes as `nir_opt_vectorize` does, each with the one that shares its
/// aligned pair of the load, and the colour's words are re-paired halves
/// of the two operations
/// (deqp_halfswap_c236_c2_abs_mediump_vec4: `FADD.v2f16 r0, r0^.abs.h10,
/// 0x0.neg`, `FADD.v2f16 r1, r1^.abs, 0x0.neg`, `MKVEC.v2i16 r2, r0.h0,
/// r1.h0`, `MKVEC.v2i16 r0, r1^.h1, r0^.h1`; deqp_cfdead_rl_minus_vec4:
/// `FMA.v2f16 r0, r0^.h10, 0x38000000.h11, 0x0.neg` and `FMA.v2f16 r1, r1^,
/// 0x38000000.h11, 0x0.neg`, the two `MKVEC.v2i16`, then `FADD.v2f16 r1,
/// r2^.neg, 0x38000000.h11`). Four lanes of a mediump shader only: the
/// forms the references draw.
pub(super) fn operand_lanes(f: &Fs<'_>, v: Val) -> Option<([Val; 4], usize)> {
    let Val::Lane(n, 0) = v else { return None };
    if f.nir.nodes[n as usize].bits != 16 || f.prec.highp {
        return None;
    }
    let o = f.origin[n as usize] as usize;
    let w = usize::from(*f.ir_comps.get(o)?).min(4);
    let top = *f.ir_vals.get(o)?;
    let bare = |x: Val| f.alu_of(x).is_none() && f.input_lane(x).is_some_and(|(l, _)| (l as usize) < MAX_VARYINGS);
    let lanes = match f.alu_of(v)? {
        (Alu::Fabs, [x, ..]) if bare(x) => top,
        (Alu::Fmul, [x, Val::Const(_), _]) if bare(x) => {
            let mut l = [Val::Undef; 4];
            for i in 0..w {
                l[i] = match f.alu_of(top[i]) {
                    Some((Alu::Fneg, [y, ..])) => y,
                    _ => return None,
                };
            }
            l
        }
        _ => return None,
    };
    (w == 4 && lanes[..w].contains(&v)).then_some((lanes, w))
}

/// C2: the productions of a negation whose source is a word re-paired
/// after an operation ([`Pairs::packed_apart`]): the `MKVEC.v2i16` word is
/// the negated source of the colour's sum (`FADD.v2f16 r1, r2^.neg,
/// 0x38000000.h11` above).
pub(super) fn repaired(pr: &Pairs) -> u128 {
    let neg = pr.nodes[..pr.n].iter().any(|n| matches!(*n, P::Op(Alu::Fneg, [x, ..]) if pr.packed_apart[x.ix()]));
    if neg {
        prod(Form::Mk, Place::NegSrc) | prod(Form::Neg, Place::AddA)
    } else {
        0
    }
}

/// C6: the dividend `n` of [`divided_pair`] is an aligned pair of a
/// varying's load, and both quotients `sa` and `sb` (each a product with
/// the splat reciprocal) are lanes [`vector_mates`] paired apart from
/// their own vector's pairs: Mesa divides the load's pairs in their own
/// order and re-pairs the halves (`v_in0.yzwx / v_in1.x`,
/// deqp_halfswap_c236_c6_div_mediump_vec4_float: `FRCP.f16 r0, r0^.h00`,
/// `FMA.v2f16 r1, r1^.h10, r0.h00, 0x0.neg`, `FMA.v2f16 r0, r2^, r0^.h00,
/// 0x0.neg`, then `MKVEC.v2i16 r2, r0.h1, r1.h1` and `MKVEC.v2i16 r0, r1.h0,
/// r0^.h0`).
pub(super) fn mated_dividend(f: &Fs<'_>, pr: &Pairs, sa: [Val; 3], sb: [Val; 3], n: PairId) -> bool {
    let apart = |s: [Val; 3]| {
        (0..f.nir.n.min(MAX_NODES)).any(|m| {
            pr.apart[m]
                && pr.mate[m].is_some()
                && matches!(f.alu_of(Val::Lane(m as u16, 0)), Some((Alu::Fmul, t)) if t == s)
        })
    };
    matches!(pr.nodes[n.ix()], P::Leaf(Leaf::Half { swz: Swz::H01 | Swz::H10, .. })) && apart(sa) && apart(sb)
}
