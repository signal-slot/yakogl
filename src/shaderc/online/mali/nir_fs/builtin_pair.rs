// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lanes of a vector built-in on a varying read through a swizzle
//! (tipmeasure-c1's contract F-BUILTINPAIR: dEQP's operator harness, `in0 =
//! v_in0.yzwx`, `res = ceil(in0)`), paired as `nir_opt_vectorize` pairs
//! them ([`word`], [`vectorise`]'s first step). `sign`'s compares are
//! paired the same way, its `b2f`, `fneg` and `fadd` by the result's lanes
//! ([`sign_word`], [`lane`]).

use super::*;

/// A lane of the instruction: its node, the varying's load and the lane
/// read there.
type Lane = (u16, u8, u8);

/// What a lane's paired operation is ([`unary_lane`]): the lane's own
/// `ceil` or `floor`, or one of the two compares of its `sign`
/// (`lower_fsign`, nir_opt_algebraic.py: `fsub(b2f(flt(0.0, a)),
/// b2f(flt(a, 0.0)))`): `0 < x` (`Above`) or `x < 0` (`Below`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Round,
    Above,
    Below,
}

/// 16-bit lane `v` is a lane of a vector `ceil` or `floor`, or a compare
/// with 0.0 of a vector `sign` ([`Side`]), of a mediump varying's lane as
/// loaded: its node, operation, side, and the varying's load and lane
/// there.
fn unary_lane(f: &Fs<'_>, v: Val) -> Option<(u16, Alu, Side, u8, u8)> {
    let Val::Lane(n, 0) = v else { return None };
    let (op, side, x) = match f.alu_of(v)? {
        (op @ (Alu::Fceil | Alu::Ffloor), [x, ..]) => (op, Side::Round, x),
        (op @ Alu::Fcmp(Cmpf::Lt), [Val::Const(0), x, _]) => (op, Side::Above, x),
        (op @ Alu::Fcmp(Cmpf::Lt), [x, Val::Const(0), _]) => (op, Side::Below, x),
        _ => return None,
    };
    if f.nir.nodes[n as usize].bits != 16 || !f.is_vector_node(n) || f.alu_of(x).is_some() || !f.varying_lane(x) {
        return None;
    }
    let (loc, c) = f.input_lane(x)?;
    let (k, c) = index(f, loc, c).ok()?;
    Some((n, op, side, k, c))
}

/// The compare of `side` in the 16-bit `sign` lane `r` (`fadd(b2f(p),
/// fneg(b2f(q)))`, the front end's mediump `sign`): `p` above, `q` below.
fn sign_cmp(f: &Fs<'_>, r: Val, side: Side) -> Option<Val> {
    let Val::Lane(n, 0) = r else { return None };
    if f.nir.nodes[n as usize].bits != 16 {
        return None;
    }
    let (Alu::Fadd, [p, q, _]) = f.alu_of(r)? else { return None };
    let (Alu::B2f, [above, ..]) = f.alu_of(p)? else { return None };
    let (Alu::Fneg, [q, ..]) = f.alu_of(q)? else { return None };
    let (Alu::B2f, [below, ..]) = f.alu_of(q)? else { return None };
    match side {
        Side::Round => None,
        Side::Above => Some(above),
        Side::Below => Some(below),
    }
}

/// The lane of `side` read in the instruction's lane `r`: `r` itself, or
/// its `sign`'s compare ([`sign_cmp`]).
fn lane_at(f: &Fs<'_>, r: Val, side: Side) -> Option<Val> {
    match side {
        Side::Round => Some(r),
        _ => sign_cmp(f, r, side),
    }
}

/// The lanes of `v`'s instruction, a vector `ceil`, `floor` or `sign`
/// compare ([`unary_lane`]) of one varying read through a swizzle: each
/// lane's node, load and lane there, and their count. `None` when the
/// instruction's own pairs, lanes `2h` and `2h + 1`, each read one aligned
/// pair of the load (`floor(x)` of the varying itself, gm2_terrarith_5):
/// that instruction keeps the arms and the refusals it had.
fn swizzled_lanes(f: &Fs<'_>, v: Val) -> Option<([Lane; 4], usize)> {
    let (n, op, side, ..) = unary_lane(f, v)?;
    let o = f.origin[n as usize] as usize;
    let (lanes, w) = (f.ir_vals.get(o)?, usize::from(*f.ir_comps.get(o)?).min(4));
    let mut nodes: [Lane; 4] = [(0, 0, 0); 4];
    for i in 0..w {
        match lane_at(f, lanes[i], side).and_then(|l| unary_lane(f, l)) {
            Some((m, o2, s2, k, c)) if o2 == op && s2 == side && !nodes[..i].iter().any(|x| x.0 == m) => {
                nodes[i] = (m, k, c)
            }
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
/// Two compares of a `sign` that it paired are one compare of two lanes;
/// two lanes of a `sign` are [`sign_word`]'s.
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
    if let Some(x) = sign_word(f, pr, a, b, pair, ubo)? {
        return Ok(Some(x));
    }
    let (Some((m, op, side, ..)), Some((n, ..))) = (unary_lane(f, a), unary_lane(f, b)) else { return Ok(None) };
    if m == n || f.origin[m as usize] != f.origin[n as usize] || swizzled_lanes(f, a).is_none() {
        return Ok(None);
    }
    let place = (f.key(a), pair);
    if pr.mate[m as usize] == Some((m, n)) {
        let (Some((_, s)), Some((_, t))) = (f.alu_of(a), f.alu_of(b)) else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        let x = vectorise(f, pr, s[0], t[0], pair, ubo)?;
        if side == Side::Round {
            return Ok(Some(pr.push(P::Op(op, [x, 0, 0]), place)?));
        }
        let y = vectorise(f, pr, s[1], t[1], pair, ubo)?;
        return Ok(Some(pr.push(P::Op(op, [x, y, 0]), place)?));
    }
    /* two compares not paired are read through [`cmp_lane`] alone */
    if side != Side::Round {
        return Ok(None);
    }
    pr.hint = None;
    let x = lane_tree(f, pr, a, pair, ubo)?;
    let y = lane_tree(f, pr, b, pair, ubo)?;
    Ok(Some(pr.push(P::Leaf(Leaf::Pack { x, y }), place)?))
}

/// Where the nodes of a `sign` of swizzled lanes stand among themselves
/// ([`Pairs::org`], before their pair): the `0 < x` compares in the
/// reverse order of their first lanes, both `b2f`s of them, the `x < 0`
/// compares in the order of their first lanes, their `b2f`s, then the
/// `fneg`s and the `fadd`s (deqp_fclres_sign_vec4_mp, `v_in0.yzwx`:
/// `FCMP_OR.v2f16.lt.m1 r2, 0x0, r1` of (z, w), `r3, 0x0, r0.h10` of (y,
/// x), the two `MKVEC.v2i16` and `MUX.v2i16`, then `FCMP_OR.v2f16.lt.m1
/// r0, r0^.h10, 0x0` of (y, x) first; deqp_c1_fbuiltinpair_sign_mediump_vec3
/// of `v_in0.zxy`: (x, y) then z, and z then (x, y)).
const ORG_ABOVE: u16 = 1;
const ORG_ABOVE_B2F: u16 = 5;
const ORG_BELOW: u16 = 6;
const ORG_BELOW_B2F: u16 = 10;
const ORG_NEG: u16 = 11;
const ORG_SUM: u16 = 12;

/// [`ORG_ABOVE`] or [`ORG_BELOW`] of the compare `c` of `side`: its
/// operation's place among the instruction's ([`swizzled_lanes`]), by
/// the first lane it or its mate is.
fn cmp_org(f: &Fs<'_>, pr: &Pairs, c: Val, side: Side) -> Result<u16, MaliError> {
    let (Val::Lane(n, _), Some((nodes, w))) = (c, swizzled_lanes(f, c)) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let mate = pr.mate[n as usize];
    let ours = |m: u16| m == n || mate.is_some_and(|(lo, hi)| m == lo || m == hi);
    let g = nodes[..w].iter().position(|x| ours(x.0)).ok_or(MaliError::Defect(Defect::IrIndex))? as u16;
    Ok(match side {
        Side::Above => ORG_ABOVE + 3 - g.min(3),
        _ => ORG_BELOW + g.min(3),
    })
}

/// The `sign` compare `c` of `side` as a node of one lane: a half of the
/// compare of two lanes [`mate_lanes`] paired it into, or its own compare
/// of one lane (deqp_c1_fbuiltinpair_sign_mediump_vec2's `FCMP_OR.v2f16.lt.m1
/// r2, 0x0, r0.h00, 0x0` of a lane converted alone).
fn cmp_lane(f: &Fs<'_>, pr: &mut Pairs, c: Val, side: Side, pair: u8, ubo: &UboLayout) -> Result<u8, MaliError> {
    let Val::Lane(n, _) = c else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let place = (f.key(c), pair);
    let org = cmp_org(f, pr, c, side)?;
    if let Some((lo, hi)) = pr.mate[n as usize] {
        let x = pair_node(f, pr, Val::Lane(lo, 0), Val::Lane(hi, 0), pair, ubo)?;
        pr.org[x as usize] = org;
        return lone_node(pr, P::Leaf(Leaf::Part { x, h: u8::from(n == hi) }), place);
    }
    let Some((op @ Alu::Fcmp(_), [s, t, _])) = f.alu_of(c) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let x = lane_tree(f, pr, s, pair, ubo)?;
    let y = lane_tree(f, pr, t, pair, ubo)?;
    let m = lone_node(pr, P::Op(op, [x, y, 0]), place)?;
    pr.org[m as usize] = org;
    Ok(m)
}

/// `v` is a lane of a mediump `sign` of a varying read through a swizzle
/// whose compares pair as [`swizzled_lanes`]: its two compares.
fn sign_lanes(f: &Fs<'_>, v: Val) -> Option<[Val; 2]> {
    let above = sign_cmp(f, v, Side::Above)?;
    let below = sign_cmp(f, v, Side::Below)?;
    swizzled_lanes(f, above)?;
    swizzled_lanes(f, below)?;
    Some([above, below])
}

/// Lanes `a` and `b` of one `sign` of a varying's lanes read through a
/// swizzle ([`sign_lanes`]) as one `fadd` of two lanes, else `None`: each
/// side's compares paired by their sources ([`mate_lanes`]), each side's
/// `b2f` one operation of two lanes on the `vec2` of the two lanes' masks
/// (or on the one compare of both), the `fneg` and the `fadd` by the
/// result's lanes (deqp_fclres_sign_vec4_mp: `MKVEC.v2i16 r4, r3.h0,
/// r2.h0`, `MUX.v2i16 r4, 0x0, 0x3C000000.h11, r4^`, .., `FADD.v2f16 r1,
/// r4^, r3^.neg`), standing as [`ORG_ABOVE`] orders them.
fn sign_word(f: &Fs<'_>, pr: &mut Pairs, a: Val, b: Val, pair: u8, ubo: &UboLayout) -> Result<Option<u8>, MaliError> {
    let (Some(sa), Some(sb)) = (sign_lanes(f, a), sign_lanes(f, b)) else { return Ok(None) };
    let (Val::Lane(m, _), Val::Lane(n, _)) = (a, b) else { return Ok(None) };
    if m == n || f.origin[m as usize] != f.origin[n as usize] {
        return Ok(None);
    }
    let place = (f.key(a), pair);
    let mut half = [0u8; 2];
    for (k, (side, org)) in [(Side::Above, ORG_ABOVE_B2F), (Side::Below, ORG_BELOW_B2F)].into_iter().enumerate() {
        let (ca, cb) = (sa[k], sb[k]);
        mate_lanes(f, pr, ca);
        let (Val::Lane(cm, _), Val::Lane(cn, _)) = (ca, cb) else { return Err(MaliError::Defect(Defect::IrIndex)) };
        let mask = if pr.mate[cm as usize] == Some((cm, cn)) {
            let x = pair_node(f, pr, ca, cb, pair, ubo)?;
            pr.org[x as usize] = cmp_org(f, pr, ca, side)?;
            x
        } else {
            let x = cmp_lane(f, pr, ca, side, pair, ubo)?;
            let y = cmp_lane(f, pr, cb, side, pair, ubo)?;
            pr.push(P::Leaf(Leaf::Pack { x, y }), place)?
        };
        half[k] = pr.push(P::Op(Alu::B2f, [mask, 0, 0]), place)?;
        pr.org[half[k] as usize] = org;
    }
    let neg = pr.push(P::Op(Alu::Fneg, [half[1], 0, 0]), place)?;
    pr.org[neg as usize] = ORG_NEG;
    let sum = pr.push(P::Op(Alu::Fadd, [half[0], neg, 0]), place)?;
    pr.org[sum as usize] = ORG_SUM;
    Ok(Some(sum))
}

/// Lane `v` of a `sign` of swizzled lanes ([`sign_lanes`]) alone, else
/// `None` ([`lane_tree`]'s own arms): each compare's `b2f` of one lane,
/// the compare a half of its pair's (deqp_c1_fbuiltinpair_sign_mediump_vec3's
/// z: `MUX.v2i16 r2, 0x0, 0x3C000000.h11, r2^.h11`), the `fneg` and the
/// `fadd` of one lane (`FADD.v2f16 r0, r2^.h00, r0^.neg.h00`).
pub(super) fn lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout) -> Result<Option<u8>, MaliError> {
    let Some(s) = sign_lanes(f, v) else { return Ok(None) };
    let place = (f.key(v), pair);
    let mut half = [0u8; 2];
    for (k, (side, org)) in [(Side::Above, ORG_ABOVE_B2F), (Side::Below, ORG_BELOW_B2F)].into_iter().enumerate() {
        mate_lanes(f, pr, s[k]);
        let m = cmp_lane(f, pr, s[k], side, pair, ubo)?;
        half[k] = lone_node(pr, P::Op(Alu::B2f, [m, 0, 0]), place)?;
        pr.org[half[k] as usize] = org;
    }
    let neg = lone_node(pr, P::Op(Alu::Fneg, [half[1], 0, 0]), place)?;
    pr.org[neg as usize] = ORG_NEG;
    let sum = lone_node(pr, P::Op(Alu::Fadd, [half[0], neg, 0]), place)?;
    pr.org[sum as usize] = ORG_SUM;
    Ok(Some(sum))
}

/// The production of [`sign_word`]'s `b2f` of two lanes that no other
/// reference draws: the `vec2` of two masks under it, each a compare of
/// one lane or a half of a compare of two (deqp_fclres_sign_vec4_mp:
/// `MKVEC.v2i16 r4, r3.h0, r2.h0`, then `MUX.v2i16 r4, 0x0,
/// 0x3C000000.h11, r4^`). Admitted only when every `vec2` read by an
/// operation of that place is such masks.
pub(super) fn sign_masks(pr: &Pairs) -> u128 {
    let cmp = |x: u8| matches!(pr.nodes[x as usize], P::Op(Alu::Fcmp(_), _));
    let mask = |x: u8| match pr.nodes[x as usize] {
        P::Op(Alu::Fcmp(_), _) => pr.scalar[x as usize],
        P::Leaf(Leaf::Part { x: y, .. }) => cmp(y),
        _ => false,
    };
    let abs_place = |op: Alu| {
        !matches!(
            op,
            Alu::Fadd
                | Alu::Fmul
                | Alu::Ffma
                | Alu::Fneg
                | Alu::Bcsel
                | Alu::Fcmp(_)
                | Alu::Fsin
                | Alu::Fcos
                | Alu::Flog2
                | Alu::Fexp2
                | Alu::Fpow
                | Alu::Fddx
                | Alu::Fddy
                | Alu::F2f16
        )
    };
    let mut packs = pr.nodes[..pr.n].iter().filter_map(|n| match *n {
        P::Op(op, [x, ..]) if abs_place(op) && pr.form(x) == Form::Mk => Some((op, x)),
        _ => None,
    });
    let sign = |(op, x): (Alu, u8)| {
        op == Alu::B2f && matches!(pr.nodes[x as usize], P::Leaf(Leaf::Pack { x: a, y: b }) if mask(a) && mask(b))
    };
    if packs.clone().next().is_some() && packs.all(sign) {
        prod(Form::Mk, Place::AbsSrc)
    } else {
        0
    }
}
