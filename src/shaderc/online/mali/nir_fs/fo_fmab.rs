// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A two-lane `ffma` whose second source is the `vec2` of two lanes (c1
//! F-FO-FMAB, the `Mk@FmaB` production of `docs/notes/mali-fsopform-lowering.md`
//! shape MF): the operation split into its lanes, as Mesa draws it
//! ([`lanes_apart`]). Called once by [`select`], after the colour's pair
//! graph is built and before its productions are noted for the gate.

use super::*;

/// Lane `h` of the pair node `x` as a node of one lane, where `x` is one
/// load's two lanes in two words ([`Leaf::Lanes`] of `k == e`) or the
/// `vec2` of two one-lane nodes ([`Leaf::Pack`]); `None` for any other
/// node.
fn lane_of(f: &Fs<'_>, pr: &mut Pairs, x: PairId, h: usize, place: (u32, u8)) -> Result<Option<PairId>, MaliError> {
    match pr.nodes[x.ix()] {
        P::Leaf(Leaf::Lanes { k, c, e, d }) if k == e => {
            let c = if h == 0 { c } else { d };
            /* the lane's half of its pair's conversion when the pair is
             * read, else its own conversion ([`lane_tree`]'s varying arm) */
            let p = if pair_read(f, k, c) {
                P::Leaf(Leaf::Half { k, h: c / 2, swz: if c % 2 == 0 { Swz::H00 } else { Swz::H11 } })
            } else {
                P::Leaf(Leaf::Splat { k, c })
            };
            Ok(Some(lone_node(pr, p, place)?))
        }
        P::Leaf(Leaf::Pack { x: a, y: b }) if pr.scalar[a.ix()] && pr.scalar[b.ix()] => {
            Ok(Some(if h == 0 { a } else { b }))
        }
        /* one varying lane in both halves (`mix(vec3, vec3, float)`'s
         * `in2`): that lane, read by both */
        P::Leaf(Leaf::Splat { k, c }) => Ok(Some(lone_node(pr, P::Leaf(Leaf::Splat { k, c }), place)?)),
        _ => Ok(None),
    }
}

/// The two-lane `ffma(a, b, c)` whose `b` is a `vec2` the pair graph built
/// of two lanes (`Mk@FmaB`), where no two lanes of a source are one word
/// (`nir_opt_vectorize` pairs none of them), split into its lanes, each
/// new node placed where the `ffma` stood and the `ffma` made the `vec2`
/// of their results:
///
/// - `b` the `vec2` of two one-lane nodes, `c` two lanes of one load in two
///   words, `a` such lanes or one lane in both halves: flrp's `ffma(in2,
///   in1 - in0, in0)` of `mix` per lane (deqp_fsopform_mbf_mix_vec3's
///   `mix(v_in0.zxy, v_in1.yzx, v_in2.wyz)`: `FMA.v2f16 r1, r5.h11, r6^.h00,
///   r1^.h00`, `FMA.v2f16 r3, r4^.h00, r3^.h00, r0.h00`, then `MKVEC.v2i16
///   r1, r1^.h0, r3^.h0` read by the colour's `FMA.v2f16`;
///   deqp_arith_op_common_mix_fs_mediump's float `in2` read as `r4.h00` by
///   both);
/// - `a` the negation of one lane, `b` and `c` two lanes of one load each:
///   the fused `I - d * N` of `reflect`, which Mesa does not fuse there (its
///   `fneg` of the products' `vec2` stands between the sum and the
///   products): the product per lane, their `vec2`, its negation, and the
///   difference per lane reading its halves, the negation a source modifier
///   (deqp_arith_op_geometric_reflect_fs_mediump: `FMA.v2f16 r5, r4.h00,
///   r2.h11, 0x0.neg`, `FMA.v2f16 r3, r4.h00, r3^.h00, 0x0.neg`,
///   `MKVEC.v2i16 r3, r5^.h0, r3^.h0`, `FADD.v2f16 r1, r1^.h00, r3.neg.h00`,
///   `FADD.v2f16 r3, r0.h00, r3^.neg.h11`, then the colour's `MKVEC.v2i16`).
pub(super) fn lanes_apart(f: &Fs<'_>, pr: &mut Pairs) -> Result<(), MaliError> {
    let lane = |f: &Fs<'_>, pr: &mut Pairs, x: PairId, h: usize, place: (u32, u8)| {
        lane_of(f, pr, x, h, place)?.ok_or(MaliError::Defect(Defect::IrIndex))
    };
    for i in 0..pr.n {
        let P::Op(Alu::Ffma, [a, b, c]) = pr.nodes[i] else { continue };
        if pr.scalar[i] {
            continue;
        }
        let lanes = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Lanes { k, e, .. }) if k == e);
        let pack = |x: PairId| {
            matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Pack { x: u, y: w })
                if pr.scalar[u.ix()] && pr.scalar[w.ix()])
        };
        let splat = |x: PairId| matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Splat { .. }));
        let neg_lane = match pr.nodes[a.ix()] {
            P::Op(Alu::Fneg, [d, ..]) if pr.scalar[a.ix()] && pr.scalar[d.ix()] => Some(d),
            _ => None,
        };
        let place = pr.place[i];
        let mut halves = [PairId::NONE; 2];
        if let (Some(d), true, true) = (neg_lane, lanes(b), lanes(c)) {
            let mut m = [PairId::NONE; 2];
            for (h, out) in m.iter_mut().enumerate() {
                let n = lane(f, pr, b, h, place)?;
                *out = lone_node(pr, P::Op(Alu::Fmul, [d, n, PairId::NONE]), place)?;
            }
            let products = pr.push(P::Leaf(Leaf::Pack { x: m[0], y: m[1] }), place)?;
            let negated = pr.push(P::Op(Alu::Fneg, [products, PairId::NONE, PairId::NONE]), place)?;
            for (h, out) in halves.iter_mut().enumerate() {
                let l = lane(f, pr, c, h, place)?;
                let part = lone_node(pr, P::Leaf(Leaf::Part { x: negated, h: h as u8 }), place)?;
                *out = lone_node(pr, P::Op(Alu::Fadd, [l, part, PairId::NONE]), place)?;
            }
        } else if pack(b) && (lanes(a) || splat(a)) && lanes(c) {
            for (h, out) in halves.iter_mut().enumerate() {
                let mut s = [PairId::NONE; 3];
                for (d, x) in s.iter_mut().zip([a, b, c]) {
                    *d = lane(f, pr, x, h, place)?;
                }
                *out = lone_node(pr, P::Op(Alu::Ffma, s), place)?;
            }
        } else {
            continue;
        }
        pr.nodes[i] = P::Leaf(Leaf::Pack { x: halves[0], y: halves[1] });
    }
    Ok(())
}
