// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Halfswap contract C1: a colour word of two lanes of one load that stand
//! in different pairs of the load, made as Mesa's bifrost compiler makes
//! it, `MKVEC.v2i16` of one half of each pair's conversion.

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
pub(super) fn lanes_only(pr: &Pairs, roots: [u8; 2], k: usize) -> bool {
    pr.nodes[..pr.n].iter().enumerate().all(|(n, x)| match *x {
        P::Leaf(Leaf::Lanes { k: j, c, e, d }) if j as usize == k || e as usize == k => {
            roots.contains(&(n as u8)) && j == e && c / 2 != d / 2
        }
        _ => leaf_lanes(x).into_iter().flatten().all(|(j, _)| j as usize != k),
    })
}

/// C2: the lanes of a vector operation on a swizzled varying that
/// [`Fs::pair_lane`] does not name.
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

/// C2: the productions of words re-paired after an operation
/// ([`Pairs::packed_apart`]) that the references draw.
pub(super) fn repaired(pr: &Pairs) -> u128 {
    let neg = pr.nodes[..pr.n]
        .iter()
        .any(|n| matches!(*n, P::Op(Alu::Fneg, [x, ..]) if pr.packed_apart[x as usize]));
    if neg {
        prod(Form::Mk, Place::NegSrc) | prod(Form::Neg, Place::AddA)
    } else {
        0
    }
}

/// C6: the dividend of [`divided_pair`] is a pair [`vector_mates`] made of a
/// swizzled varying's lanes.
pub(super) fn mated_dividend(f: &Fs<'_>, pr: &Pairs, sa: [Val; 3], sb: [Val; 3], n: u8) -> bool {
    let apart = |s: [Val; 3]| {
        (0..f.nir.n.min(MAX_NODES)).any(|m| {
            pr.apart[m] && pr.mate[m].is_some() && matches!(f.alu_of(Val::Lane(m as u16, 0)), Some((Alu::Fmul, t)) if t == s)
        })
    };
    matches!(pr.nodes[n as usize], P::Leaf(Leaf::Half { swz: Swz::H01 | Swz::H10, .. })) && apart(sa) && apart(sb)
}

// DEBUG-BEGIN
pub(super) fn dbg_tree(f: &Fs<'_>, v: Val, depth: usize) -> std::string::String {
    use std::fmt::Write;
    let mut s = std::string::String::new();
    match (f.alu_of(v), v) {
        (Some((op, src)), Val::Lane(n, _)) if depth < 8 => {
            let _ = write!(s, "{:?}#{}@{}(", op, n, f.origin[n as usize]);
            for x in &src[..op.arity()] {
                s.push_str(&dbg_tree(f, *x, depth + 1));
                s.push(',');
            }
            s.push(')');
        }
        _ => {
            let _ = write!(s, "{:?}", v);
            if let Some((l, i)) = f.input_lane(v) {
                let _ = write!(s, "[in {l}.{i}]");
            }
        }
    }
    s
}
pub(super) fn dbg(f: &Fs<'_>, what: &str, a: Val, b: Val) {
    if std::env::var("HS_DEBUG").is_ok() {
        std::eprintln!("HS {what}: a={} b={}", dbg_tree(f, a, 0), dbg_tree(f, b, 0));
        std::eprintln!("   colour={:?}", f.colour.map(|c| c.map(|x| dbg_tree(f, x, 0))));
        if std::env::var("HS_BT").is_ok() { std::eprintln!("{}", std::backtrace::Backtrace::force_capture()); }
    }
}
pub(super) fn dbg_prods(pr: &Pairs, bad: u128) {
    if std::env::var("HS_DEBUG").is_ok() {
        for b in 0..128 {
            if bad >> b & 1 != 0 {
                std::eprintln!("HS prod form={} place={}", b / PLACES, b % PLACES);
            }
        }
        for i in 0..pr.n {
            std::eprintln!("  {i}: {:?} scalar={} place={:?}", pr.nodes[i], pr.scalar[i], pr.place[i]);
        }
    }
}
// DEBUG-END
