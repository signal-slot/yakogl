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
pub(super) fn lanes_only(pr: &Pairs, roots: [NodeIx; 2], k: usize) -> bool {
    pr.nodes[..pr.n].iter().enumerate().all(|(n, x)| match *x {
        P::Leaf(Leaf::Lanes { k: j, c, e, d }) if j as usize == k || e as usize == k => {
            roots.contains(&(n as NodeIx)) && j == e && c / 2 != d / 2
        }
        _ => leaf_lanes(x).into_iter().flatten().all(|(j, _)| j as usize != k),
    })
}
