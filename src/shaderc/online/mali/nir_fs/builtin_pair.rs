// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lanes of a vector built-in on a varying read through a swizzle
//! (tipmeasure-c1's contract F-BUILTINPAIR: dEQP's operator harness, `in0 =
//! v_in0.yzwx`, `res = ceil(in0)`), paired as `nir_opt_vectorize` pairs
//! them ([`word`], [`vectorise`]'s first step).

use super::*;

/// A lane of the instruction: its node, the varying's load and the lane
/// read there.
type Lane = (u16, u8, u8);

/// 16-bit lane `v` is a lane of a vector `ceil` or `floor` of a mediump
/// varying's lane as loaded: its node, operation, and the varying's load
/// and lane there.
fn round_lane(f: &Fs<'_>, v: Val) -> Option<(u16, Alu, u8, u8)> {
    let Val::Lane(n, 0) = v else { return None };
    let Some((op @ (Alu::Fceil | Alu::Ffloor), [x, ..])) = f.alu_of(v) else { return None };
    if f.nir.nodes[n as usize].bits != 16 || !f.is_vector_node(n) || f.alu_of(x).is_some() || !f.varying_lane(x) {
        return None;
    }
    let (loc, c) = f.input_lane(x)?;
    let (k, c) = index(f, loc, c).ok()?;
    Some((n, op, k, c))
}

/// The lanes of `v`'s instruction, a vector `ceil` or `floor`
/// ([`round_lane`]) of one varying read through a swizzle: each lane's
/// node, load and lane there, and their count. `None` when the
/// instruction's own pairs, lanes `2h` and `2h + 1`, each read one aligned
/// pair of the load (`floor(x)` of the varying itself, gm2_terrarith_5):
/// that instruction keeps the arms and the refusals it had.
fn swizzled_lanes(f: &Fs<'_>, v: Val) -> Option<([Lane; 4], usize)> {
    let (n, op, ..) = round_lane(f, v)?;
    let o = f.origin[n as usize] as usize;
    let (lanes, w) = (f.ir_vals.get(o)?, usize::from(*f.ir_comps.get(o)?).min(4));
    let mut nodes: [Lane; 4] = [(0, 0, 0); 4];
    for i in 0..w {
        match round_lane(f, lanes[i]) {
            Some((m, o2, k, c)) if o2 == op && !nodes[..i].iter().any(|x| x.0 == m) => nodes[i] = (m, k, c),
            _ => return None,
        }
    }
    let own = |h: usize| shares(nodes[2 * h], nodes[2 * h + 1]);
    (w >= 2 && !(0..w / 2).all(own)).then_some((nodes, w))
}

/// Two lanes read the two lanes of one aligned pair of one load
/// (`alu_srcs_equal`'s `swizzle[0] & ~1`), in either order.
fn shares(x: Lane, y: Lane) -> bool {
    x.1 == y.1 && x.2 != y.2 && x.2 / 2 == y.2 / 2
}

/// `nir_opt_vectorize` on the lanes of `v`'s instruction
/// ([`swizzled_lanes`]): `nir_lower_alu_width` leaves one scalar operation
/// per lane, and each joins the first earlier one still alone whose
/// source is the other lane of its aligned pair of the load ([`shares`]).
/// Of `ceil(v_in0.yzwx)` the first and the last lanes are one operation
/// on the varying's (y, x) and the middle two one on its (z, w)
/// (deqp_fclres_ceil_vec4_mp: `FROUND.v2f16.rtp r0, r0^.h10` and
/// `FROUND.v2f16.rtp r1, r1^`); of `floor(v_in0.zxy)` the first is alone
/// and the other two one operation (deqp_c1_fbuiltinpair_floor_mediump_vec3:
/// `FROUND.v2f16.rtn r1, r1^.h00`, then `FROUND.v2f16.rtn r0, r0^`). The
/// pairs are [`Pairs::mate`]'s, which [`lane_tree`] reads a lane's half of.
fn mate_lanes(f: &Fs<'_>, pr: &mut Pairs, v: Val) {
    let Some((nodes, w)) = swizzled_lanes(f, v) else { return };
    let live = |m: u16| f.live[m as usize / 64] >> (m as usize % 64) & 1 != 0;
    let mut made = [None::<(u16, u16)>; 4];
    for i in (1..w).filter(|&i| live(nodes[i].0)) {
        if let Some(j) = (0..i).find(|&j| live(nodes[j].0) && made[j].is_none() && shares(nodes[j], nodes[i])) {
            made[j] = Some((nodes[j].0, nodes[i].0));
            made[i] = made[j];
        }
    }
    for i in 0..w {
        pr.mate[nodes[i].0 as usize] = made[i];
    }
}

/// Lanes `a` and `b` of one vector `ceil` or `floor` of a varying's lanes
/// read through a swizzle ([`swizzled_lanes`]) as a word, else `None`
/// ([`vectorise`]'s own arms):
/// two lanes `nir_opt_vectorize` paired ([`mate_lanes`]) are the one
/// operation of two lanes on the converted pair, and any two others the
/// `vec2` of their lanes, each a half of its pair's operation or an
/// operation of one lane (deqp_fclres_ceil_vec4_mp's colour words
/// `MKVEC.v2i16 r2, r0.h0, r1.h0` and `MKVEC.v2i16 r0, r1^.h1, r0^.h1`).
pub(super) fn word(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<NodeIx>, MaliError> {
    mate_lanes(f, pr, a);
    mate_lanes(f, pr, b);
    let (Some((m, op, ..)), Some((n, ..))) = (round_lane(f, a), round_lane(f, b)) else { return Ok(None) };
    if m == n || f.origin[m as usize] != f.origin[n as usize] || swizzled_lanes(f, a).is_none() {
        return Ok(None);
    }
    let place = (f.key(a), pair);
    if pr.mate[m as usize] == Some((m, n)) {
        let (Some((_, [x, ..])), Some((_, [y, ..]))) = (f.alu_of(a), f.alu_of(b)) else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        let x = vectorise(f, pr, x, y, pair, ubo)?;
        return Ok(Some(pr.push(P::Op(op, [x, 0, 0]), place)?));
    }
    pr.hint = None;
    let x = lane_tree(f, pr, a, pair, ubo)?;
    let y = lane_tree(f, pr, b, pair, ubo)?;
    Ok(Some(pr.push(P::Leaf(Leaf::Pack { x, y }), place)?))
}
