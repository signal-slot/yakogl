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
) -> Result<Option<PairId>, MaliError> {
    mate_lanes(f, pr, a);
    mate_lanes(f, pr, b);
    if let Some(x) = quotient_floor_word(f, pr, a, b, pair, ubo)? {
        return Ok(Some(x));
    }
    /* two lanes of a vector `mod` each computed alone ([`mod_tree`]): the
     * word their `vec2` (deqp_c1_fbuiltinpair_mod_mediump_vec4's
     * `MKVEC.v2i16 r0, r0^.h0, r6^.h0`) */
    if let (Some(_), Some(_)) = (mod_alone(f, pr, a)?, mod_alone(f, pr, b)?) {
        pr.hint = None;
        let x = lane_tree(f, pr, a, pair, ubo)?;
        let y = lane_tree(f, pr, b, pair, ubo)?;
        return Ok(Some(pr.push(P::Leaf(Leaf::Pack { x, y }), (f.key(a), pair))?));
    }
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
            return Ok(Some(pr.push(P::Op(op, [x, PairId::NONE, PairId::NONE]), place)?));
        }
        let y = vectorise(f, pr, s[1], t[1], pair, ubo)?;
        return Ok(Some(pr.push(P::Op(op, [x, y, PairId::NONE]), place)?));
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
fn cmp_lane(f: &Fs<'_>, pr: &mut Pairs, c: Val, side: Side, pair: u8, ubo: &UboLayout) -> Result<PairId, MaliError> {
    let Val::Lane(n, _) = c else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let place = (f.key(c), pair);
    let org = cmp_org(f, pr, c, side)?;
    if let Some((lo, hi)) = pr.mate[n as usize] {
        let x = pair_node(f, pr, Val::Lane(lo, 0), Val::Lane(hi, 0), pair, ubo)?;
        pr.org[x.ix()] = org;
        return lone_node(pr, P::Leaf(Leaf::Part { x, h: u8::from(n == hi) }), place);
    }
    let Some((op @ Alu::Fcmp(_), [s, t, _])) = f.alu_of(c) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let x = lane_tree(f, pr, s, pair, ubo)?;
    let y = lane_tree(f, pr, t, pair, ubo)?;
    let m = lone_node(pr, P::Op(op, [x, y, PairId::NONE]), place)?;
    pr.org[m.ix()] = org;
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
fn sign_word(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    let (Some(sa), Some(sb)) = (sign_lanes(f, a), sign_lanes(f, b)) else { return Ok(None) };
    let (Val::Lane(m, _), Val::Lane(n, _)) = (a, b) else { return Ok(None) };
    if m == n || f.origin[m as usize] != f.origin[n as usize] {
        return Ok(None);
    }
    let place = (f.key(a), pair);
    let mut half = [PairId::NONE; 2];
    for (k, (side, org)) in [(Side::Above, ORG_ABOVE_B2F), (Side::Below, ORG_BELOW_B2F)].into_iter().enumerate() {
        let (ca, cb) = (sa[k], sb[k]);
        mate_lanes(f, pr, ca);
        let (Val::Lane(cm, _), Val::Lane(cn, _)) = (ca, cb) else { return Err(MaliError::Defect(Defect::IrIndex)) };
        let mask = if pr.mate[cm as usize] == Some((cm, cn)) {
            let x = pair_node(f, pr, ca, cb, pair, ubo)?;
            pr.org[x.ix()] = cmp_org(f, pr, ca, side)?;
            x
        } else {
            let x = cmp_lane(f, pr, ca, side, pair, ubo)?;
            let y = cmp_lane(f, pr, cb, side, pair, ubo)?;
            pr.push(P::Leaf(Leaf::Pack { x, y }), place)?
        };
        half[k] = pr.push(P::Op(Alu::B2f, [mask, PairId::NONE, PairId::NONE]), place)?;
        pr.org[half[k].ix()] = org;
    }
    let neg = pr.push(P::Op(Alu::Fneg, [half[1], PairId::NONE, PairId::NONE]), place)?;
    pr.org[neg.ix()] = ORG_NEG;
    let sum = pr.push(P::Op(Alu::Fadd, [half[0], neg, PairId::NONE]), place)?;
    pr.org[sum.ix()] = ORG_SUM;
    Ok(Some(sum))
}

/// Lane `v` of a `sign` of swizzled lanes ([`sign_lanes`]) alone, else
/// `None` ([`lane_tree`]'s own arms): each compare's `b2f` of one lane,
/// the compare a half of its pair's (deqp_c1_fbuiltinpair_sign_mediump_vec3's
/// z: `MUX.v2i16 r2, 0x0, 0x3C000000.h11, r2^.h11`), the `fneg` and the
/// `fadd` of one lane (`FADD.v2f16 r0, r2^.h00, r0^.neg.h00`).
pub(super) fn lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout) -> Result<Option<PairId>, MaliError> {
    let Some(s) = sign_lanes(f, v) else { return Ok(None) };
    let place = (f.key(v), pair);
    let mut half = [PairId::NONE; 2];
    for (k, (side, org)) in [(Side::Above, ORG_ABOVE_B2F), (Side::Below, ORG_BELOW_B2F)].into_iter().enumerate() {
        mate_lanes(f, pr, s[k]);
        let m = cmp_lane(f, pr, s[k], side, pair, ubo)?;
        half[k] = lone_node(pr, P::Op(Alu::B2f, [m, PairId::NONE, PairId::NONE]), place)?;
        pr.org[half[k].ix()] = org;
    }
    let neg = lone_node(pr, P::Op(Alu::Fneg, [half[1], PairId::NONE, PairId::NONE]), place)?;
    pr.org[neg.ix()] = ORG_NEG;
    let sum = lone_node(pr, P::Op(Alu::Fadd, [half[0], neg, PairId::NONE]), place)?;
    pr.org[sum.ix()] = ORG_SUM;
    Ok(Some(sum))
}

/// The production of [`sign_word`]'s `b2f` of two lanes that no other
/// reference draws: the `vec2` of two masks under it, each a compare of
/// one lane or a half of a compare of two (deqp_fclres_sign_vec4_mp:
/// `MKVEC.v2i16 r4, r3.h0, r2.h0`, then `MUX.v2i16 r4, 0x0,
/// 0x3C000000.h11, r4^`). Admitted only when every `vec2` read by an
/// operation of that place is such masks.
pub(super) fn sign_masks(pr: &Pairs) -> u128 {
    let cmp = |x: PairId| matches!(pr.nodes[x.ix()], P::Op(Alu::Fcmp(_), _));
    let mask = |x: PairId| match pr.nodes[x.ix()] {
        P::Op(Alu::Fcmp(_), _) => pr.scalar[x.ix()],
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
    let sign = |(op, x): (Alu, PairId)| {
        op == Alu::B2f && matches!(pr.nodes[x.ix()], P::Leaf(Leaf::Pack { x: a, y: b }) if mask(a) && mask(b))
    };
    if packs.clone().next().is_some() && packs.all(sign) {
        prod(Form::Mk, Place::AbsSrc)
    } else {
        0
    }
}

/// 16-bit lane `v` is a lane of a vector `floor` of a quotient `x *
/// frcp(y)` whose lanes [`vector_mates`] took apart (`mod`'s quotient of a
/// varying read through a swizzle, `in0 = v_in0.wy`; the lanes of a vector
/// `frcp` are each an operation of one lane, `bi_vectorize_filter`): that
/// quotient's lane. Mesa's `floor` of two lanes reads their `vec2`
/// (deqp_c1_fbuiltinpair_mod_mediump_vec2: `MKVEC.v2i16 r3, r3^.h0,
/// r4^.h0`, then `FROUND.v2f16.rtn r3, r3^`).
pub(super) fn apart_floor(f: &Fs<'_>, pr: &Pairs, v: Val) -> Option<Val> {
    let Val::Lane(n, 0) = v else { return None };
    let (Alu::Ffloor, [x, ..]) = f.alu_of(v)? else { return None };
    let apart = matches!(x, Val::Lane(m, 0) if pr.apart.get(m as usize).copied().unwrap_or(false));
    let rcp = |q: Val| matches!(f.alu_of(q), Some((Alu::Frcp, _)));
    let quotient = matches!(f.alu_of(x), Some((Alu::Fmul, [p, q, _])) if rcp(p) || rcp(q));
    (f.nir.nodes[n as usize].bits == 16 && f.is_vector_node(n) && apart && quotient).then_some(x)
}

/// Lanes `a` and `b` of one vector `floor` over lanes [`vector_mates`]
/// took apart ([`apart_floor`]) as one `floor` of two lanes on the `vec2`
/// of its operand's lanes, else `None`.
fn quotient_floor_word(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    let (Some(s), Some(t)) = (apart_floor(f, pr, a), apart_floor(f, pr, b)) else { return Ok(None) };
    let (Val::Lane(m, _), Val::Lane(n, _)) = (a, b) else { return Ok(None) };
    if m == n || f.origin[m as usize] != f.origin[n as usize] {
        return Ok(None);
    }
    let x = vectorise(f, pr, s, t, pair, ubo)?;
    Ok(Some(pr.push(P::Op(Alu::Ffloor, [x, PairId::NONE, PairId::NONE]), (f.key(a), pair))?))
}

/// Lane `v` of a vector `floor` over lanes [`vector_mates`] took apart
/// ([`apart_floor`]) as nodes of one lane, else `None` ([`lane_tree`]'s
/// own arms): a half of the `floor` of its instruction's pair
/// ([`quotient_floor_word`]), the last lane of an odd width a `floor` of
/// one lane (deqp_c1_fbuiltinpair_mod_mediump_vec3_float's `FROUND.v2f16.rtn
/// r3, r3^` of the first two quotients, then `FROUND.v2f16.rtn r4,
/// r4^.h11` of the third).
pub(super) fn floor_lane(
    f: &Fs<'_>,
    pr: &mut Pairs,
    v: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    let (Val::Lane(n, _), Some(s)) = (v, apart_floor(f, pr, v)) else { return Ok(None) };
    let o = f.origin[n as usize] as usize;
    let (Some(lanes), Some(&w)) = (f.ir_vals.get(o), f.ir_comps.get(o)) else { return Ok(None) };
    let w = usize::from(w).min(4);
    let Some(i) = lanes[..w].iter().position(|&l| l == v) else { return Ok(None) };
    let place = (f.key(v), pair);
    if (i | 1) < w {
        let x = pair_node(f, pr, lanes[i & !1], lanes[i | 1], (i / 2) as u8, ubo)?;
        return Ok(Some(lone_node(pr, P::Leaf(Leaf::Part { x, h: (i % 2) as u8 }), place)?));
    }
    let x = lane_tree(f, pr, s, pair, ubo)?;
    Ok(Some(lone_node(pr, P::Op(Alu::Ffloor, [x, PairId::NONE, PairId::NONE]), place)?))
}

/// 16-bit lane `v` is a lane of the front end's vector `mod(x, y)`,
/// `ffma(fneg(y), floor(x * frcp(y)), x)`, of a varying's lanes read
/// through a swizzle, its `floor` over quotients [`vector_mates`] took
/// apart ([`apart_floor`]): its instruction's lanes, their count, the
/// lane's place there, and its `y`, `floor` and `x`.
fn mod_lane(f: &Fs<'_>, pr: &Pairs, v: Val) -> Option<([Val; 4], usize, usize, [Val; 3])> {
    let Val::Lane(n, 0) = v else { return None };
    let (Alu::Ffma, [ny, fl, x]) = f.alu_of(v)? else { return None };
    let (Alu::Fneg, [y, ..]) = f.alu_of(ny)? else { return None };
    let bare = |l: Val| f.alu_of(l).is_none() && f.varying_lane(l);
    if f.nir.nodes[n as usize].bits != 16 || !f.is_vector_node(n) || !bare(x) || !bare(y) {
        return None;
    }
    apart_floor(f, pr, fl)?;
    let o = f.origin[n as usize] as usize;
    let (lanes, w) = (*f.ir_vals.get(o)?, usize::from(*f.ir_comps.get(o)?).min(4));
    let i = lanes[..w].iter().position(|&l| l == v)?;
    Some((lanes, w, i, [y, fl, x]))
}

/// Two varying lanes are lanes of one aligned pair of one load, or one
/// lane: a source `nir_lower_alu_width` keeps in bounds
/// (`alu_is_swizzled_in_bounds`).
fn in_bounds(f: &Fs<'_>, a: Val, b: Val) -> bool {
    let at = |l: Val| f.input_lane(l).and_then(|(loc, c)| index(f, loc, c).ok());
    a == b || matches!((at(a), at(b)), (Some((k, c)), Some((e, d))) if k == e && c / 2 == d / 2)
}

/// Lane `v` of a vector `mod` ([`mod_lane`]) that Mesa computes alone, and
/// how: `Some(true)` fused, `Some(false)` its product a half of the pair's
/// products. `nir_lower_alu_width` keeps an instruction's two lanes
/// (`2h`, `2h + 1`) one operation of two only where each source reads one
/// aligned pair: the sum `x - y * floor(..)` is split where the two `x`
/// lanes are not one pair (or the lane is the last of an odd width), and
/// the product `y * floor(..)` where the two `y` lanes are not. The late
/// fusion (`is_only_used_by_fadd`) then fuses each lane's sum with a
/// product of two lanes (deqp_c1_fbuiltinpair_mod_mediump_vec4's
/// `FMA.v2f16 r6, r0.neg.h00, r3.h11, r1.h00` a lane), but not with the
/// `vec2` of two products of one lane: each sum reads its half
/// (deqp_fclres_mod_vec3_mp's `FMA.v2f16 r6, r2.h11, r4.h00, 0x0.neg` and
/// `r3, r3^.h00, r4^.h11, 0x0.neg`, `MKVEC.v2i16 r3, r6^.h0, r3^.h0`, then
/// `FADD.v2f16 r1, r1^.h00, r3.neg.h00`). `None` for a lane of a pair Mesa
/// keeps, `x`'s two lanes one pair (no reference): refused as before.
fn mod_alone(f: &Fs<'_>, pr: &Pairs, v: Val) -> Result<Option<bool>, MaliError> {
    let Some((lanes, w, i, [y, _, x])) = mod_lane(f, pr, v) else { return Ok(None) };
    let j = i ^ 1;
    if j >= w {
        return Ok(Some(true));
    }
    let Some((.., [y2, _, x2])) = mod_lane(f, pr, lanes[j]) else { return Err(MaliError::ColourForm) };
    if in_bounds(f, x, x2) {
        return Err(MaliError::ColourForm);
    }
    Ok(Some(in_bounds(f, y, y2)))
}

/// Lane `v` of a vector `mod` that Mesa computes alone ([`mod_alone`]) as
/// nodes of one lane, else `None` ([`lane_tree`]'s own arms).
pub(super) fn mod_tree(
    f: &Fs<'_>,
    pr: &mut Pairs,
    v: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    let Some(fused) = mod_alone(f, pr, v)? else { return Ok(None) };
    let Some((lanes, _, i, [y, fl, x])) = mod_lane(f, pr, v) else { return Ok(None) };
    let place = (f.key(v), pair);
    if fused {
        let ly = lane_tree(f, pr, y, pair, ubo)?;
        let ny = lone_node(pr, P::Op(Alu::Fneg, [ly, PairId::NONE, PairId::NONE]), place)?;
        let lf = lane_tree(f, pr, fl, pair, ubo)?;
        let lx = lane_tree(f, pr, x, pair, ubo)?;
        return Ok(Some(lone_node(pr, P::Op(Alu::Ffma, [ny, lf, lx]), place)?));
    }
    /* the `vec2` of the pair's two products, each of one lane */
    let mut prod = [PairId::NONE; 2];
    for (k, p) in prod.iter_mut().enumerate() {
        let Some((.., [y, fl, _])) = mod_lane(f, pr, lanes[(i & !1) + k]) else { return Ok(None) };
        let ly = lane_tree(f, pr, y, pair, ubo)?;
        let lf = lane_tree(f, pr, fl, pair, ubo)?;
        *p = lone_node(pr, P::Op(Alu::Fmul, [ly, lf, PairId::NONE]), place)?;
    }
    let pack = P::Leaf(Leaf::Pack { x: prod[0], y: prod[1] });
    let pk = match (0..pr.n).find(|&k| !pr.scalar[k] && pr.nodes[k] == pack) {
        Some(k) => PairId::new(k),
        None => pr.push(pack, place)?,
    };
    let half = lone_node(pr, P::Leaf(Leaf::Part { x: pk, h: (i % 2) as u8 }), place)?;
    let neg = lone_node(pr, P::Op(Alu::Fneg, [half, PairId::NONE, PairId::NONE]), place)?;
    let lx = lane_tree(f, pr, x, pair, ubo)?;
    Ok(Some(lone_node(pr, P::Op(Alu::Fadd, [lx, neg, PairId::NONE]), place)?))
}
