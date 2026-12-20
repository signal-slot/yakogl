// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lanes of a vector `exp2` of a varying read through a swizzle
//! (tipmeasure-c1's contract F-EXP2V: dEQP's operator harness, `in0 =
//! v_in0.yzwx`, `res = exp2(in0)`), paired as Mesa pairs them ([`word`],
//! [`vectorise`]'s second step). Each lane is `bi_fexp_32` of the load's
//! fp32 word (`FMA_RSCALE.f32`, `F32_TO_S32`, `FEXP.f32`); the narrowing
//! differs by precision:
//!
//! - mediump: the `exp2` is fp16 until `bi_lower_bit_size`, so
//!   `nir_opt_vectorize` has paired its lanes over the aligned pairs of the
//!   load and each pair's two results are narrowed by one `V2F32_TO_V2F16`
//!   (deqp_fsopform_x2_exp2_vec4: `V2F32_TO_V2F16 r0, r1^, r0^` of lanes x
//!   and w, `V2F32_TO_V2F16 r1, r2^, r3^` of y and z, then `MKVEC.v2i16`
//!   of their halves);
//! - highp: the `exp2` is fp32 and each lane's `f2f16` reads its own
//!   result, so each is narrowed alone (`FADD.f32 r0.h0, r0^, 0x0.neg`) and
//!   the word is `MKVEC.v2i16` of the two
//!   (deqp_arith_op_exponential_exp2_fs_highp).

use super::*;

/// A lane of the instruction: its node, the varying's load and the lane
/// read there.
type Lane = (u16, u8, u8);

/// Lane `v` is a lane of a vector `exp2` of a varying's lane as loaded:
/// its node and the varying's load and lane there.
fn exp2_lane(f: &Fs<'_>, v: Val) -> Option<Lane> {
    let Val::Lane(n, 0) = v else { return None };
    let Some((Alu::Fexp2, [x, ..])) = f.alu_of(v) else { return None };
    if !f.is_vector_node(n) || f.alu_of(x).is_some() || !f.varying_lane(x) {
        return None;
    }
    let (loc, c) = f.input_lane(x)?;
    let (k, c) = index(f, loc, c).ok()?;
    Some((n, k, c))
}

/// The lanes of `v`'s instruction, a vector `exp2` ([`exp2_lane`]) of one
/// varying read through a swizzle: each lane's node, load and lane there,
/// and their count. `None` when each of the instruction's own pairs, lanes
/// `2h` and `2h + 1`, reads lanes `2h'` and `2h' + 1` of one load in order
/// (`exp2(v_in0)`, gm2_fsmisc_5): [`vectorise`]'s own arm draws that.
fn swizzled_lanes(f: &Fs<'_>, v: Val) -> Option<([Lane; 4], usize)> {
    let (n, ..) = exp2_lane(f, v)?;
    let o = f.origin[n as usize] as usize;
    let (lanes, w) = (f.ir_vals.get(o)?, usize::from(*f.ir_comps.get(o)?).min(4));
    let mut nodes: [Lane; 4] = [(0, 0, 0); 4];
    for i in 0..w {
        match exp2_lane(f, lanes[i]) {
            Some(l) if !nodes[..i].iter().any(|x| x.0 == l.0) => nodes[i] = l,
            _ => return None,
        }
    }
    let own = |h: usize| {
        let (x, y) = (nodes[2 * h], nodes[2 * h + 1]);
        x.1 == y.1 && x.2 % 2 == 0 && y.2 == x.2 + 1
    };
    (w >= 2 && !(0..w / 2).all(own)).then_some((nodes, w))
}

/// Two lanes read the two lanes of one aligned pair of one load
/// (`alu_srcs_equal`'s `swizzle[0] & ~1`), in either order.
fn shares(x: Lane, y: Lane) -> bool {
    x.1 == y.1 && x.2 != y.2 && x.2 / 2 == y.2 / 2
}

/// `nir_opt_vectorize` on the lanes of `v`'s instruction, a mediump
/// `exp2` ([`swizzled_lanes`]): each scalar lane joins the first earlier
/// one still alone whose source is the other lane of its aligned pair of
/// the load ([`shares`]). Of `exp2(v_in0.yzwx)` lanes 0 and 3 are one
/// operation on the varying's (y, x) and lanes 1 and 2 one on its (z, w);
/// of `exp2(v_in0.zxy)` lane 0 is alone and lanes 1 and 2 one operation
/// on (x, y). A highp `exp2` pairs none ([`word`]).
fn mate_lanes(f: &Fs<'_>, pr: &mut Pairs, v: Val) {
    let Some((nodes, w)) = swizzled_lanes(f, v) else { return };
    let mediump = f.nir.nodes[nodes[0].0 as usize].bits == 16;
    let live = |m: u16| f.live[m as usize / 64] >> (m as usize % 64) & 1 != 0;
    let mut made = [None::<(u16, u16)>; 4];
    for i in (1..w).filter(|&i| mediump && live(nodes[i].0)) {
        if let Some(j) = (0..i).find(|&j| live(nodes[j].0) && made[j].is_none() && shares(nodes[j], nodes[i])) {
            made[j] = Some((nodes[j].0, nodes[i].0));
            made[i] = made[j];
        }
    }
    for i in 0..w {
        pr.mate[nodes[i].0 as usize] = made[i];
    }
}

/// Lane `v` ([`exp2_lane`]) as a node of one lane: a half of its mate
/// pair's operation ([`Leaf::Part`]), or `bi_fexp_32` of the load's fp32
/// word narrowed alone ([`Leaf::RawLane`]).
fn lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout) -> Result<PairId, MaliError> {
    let (n, k, c) = exp2_lane(f, v).ok_or(MaliError::Defect(Defect::IrIndex))?;
    let place = (f.key(v), pair);
    if let Some((lo, hi)) = pr.mate[n as usize] {
        let x = pair_node(f, pr, Val::Lane(lo, 0), Val::Lane(hi, 0), pair, ubo)?;
        return lone_node(pr, P::Leaf(Leaf::Part { x, h: u8::from(n == hi) }), place);
    }
    let raw = lone_node(pr, P::Leaf(Leaf::RawLane { k, c }), place)?;
    lone_node(pr, P::Op(Alu::Fexp2, [raw, PairId::NONE, PairId::NONE]), place)
}

/// Lanes `a` and `b` of the colour as a word when either is a lane of a
/// vector `exp2` of a varying read through a swizzle ([`swizzled_lanes`]),
/// else `None` ([`vectorise`]'s own arms): two lanes Mesa paired
/// ([`mate_lanes`]) are the operation of two lanes on the load's two fp32
/// words ([`Leaf::RawPair`], narrowed together); two others the `vec2` of
/// their lanes ([`lane`]); a lane of a pair beside a constant the lane's
/// half and the constant's (deqp_arith_op_exponential_exp2_fs_mediump's
/// `MKVEC.v2i16 r2, r0^.h1, u2.w1.h0`). A lone lane beside a constant is
/// [`vectorise`]'s `exp2_lane` arm.
pub(super) fn word(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    mate_lanes(f, pr, a);
    mate_lanes(f, pr, b);
    let (sa, sb) = (swizzled_lanes(f, a).is_some(), swizzled_lanes(f, b).is_some());
    let place = (f.key(a), pair);
    match (exp2_lane(f, a), exp2_lane(f, b)) {
        (Some((m, k, c)), Some((n, e, d))) if (sa || sb) && m != n => {
            if pr.mate[m as usize] == Some((m, n)) {
                if k != e {
                    return Err(MaliError::Defect(Defect::IrIndex));
                }
                let raw = pr.push(P::Leaf(Leaf::RawPair { k, c, d }), place)?;
                return Ok(Some(pr.push(P::Op(Alu::Fexp2, [raw, PairId::NONE, PairId::NONE]), place)?));
            }
            pr.hint = None;
            let x = lane(f, pr, a, pair, ubo)?;
            let y = lane(f, pr, b, pair, ubo)?;
            Ok(Some(pr.push(P::Leaf(Leaf::Pack { x, y }), place)?))
        }
        (Some((m, ..)), None) if sa && pr.mate[m as usize].is_some() => {
            let Val::Const(c) = b else { return Ok(None) };
            let half = f16_rtne(c).ok_or(MaliError::Fp16Inexact)?;
            let x = lane(f, pr, a, pair, ubo)?;
            let p = if half == 0 { P::Leaf(Leaf::Zext(x)) } else { P::Leaf(Leaf::Lane { x, half, first: false }) };
            Ok(Some(pr.push(p, place)?))
        }
        _ => Ok(None),
    }
}
