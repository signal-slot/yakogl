// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The flattened early returns of an inlined call ([`ret_chain`]): glmark2
//! ideas fs c565's `unitvec` (docs/notes/mali-ideas.md 5.4).

use super::*;

/// The lanes of one chain.
const LANES: usize = 4;

/// An inlined call's three early returns over a last one, flattened
/// ([`walk_if16`], [`Fs::retsel`]), lane by lane:
///
/// ```text
/// bcsel(iand(p, q), t0, bcsel(c[0], t1, bcsel(c[1], t2, e2)))
/// ```
///
/// `p` and `q` two fp16 compares Mesa keeps apart ([`and_cmp`]), `c` the
/// two of them in either order.
pub(super) struct RetChain {
    /// The outer selects, in their lanes' order, and their count.
    pub(super) lane: [Val; LANES],
    pub(super) n: usize,
    mask: Val,
    c: [Val; 2],
    t0: [Val; LANES],
    t1: [Val; LANES],
    t2: [Val; LANES],
    e2: [Val; LANES],
    /// The outer `if` fits the GL peephole's limit: its select is 32-bit
    /// too, on the widened `iand` ([`ret_chain`], gm2_ideasop_6).
    wide: bool,
}

/// Lane `v` is an outer select of such a chain: Some(the chain, every lane
/// of it). A function's return value is fp32 in Mesa (each `return` stores
/// `f2f32` of its fp16 value, and the caller narrows the result), so:
///
/// - the two inner `if`s, which the GL linker's `nir_opt_peephole_select`
///   takes (gl_nir_linker.c:94-99, limit 8), are 32-bit `bcsel`s of the
///   widened sides on the widened mask;
/// - the outer `if` is over that limit when its else side holds the last
///   return's divides. `nir_opt_phi_precision` (gl_nir_linker.c:101) then
///   narrows its phi, and bifrost's peephole (bifrost_nir.c:234-239) makes
///   it a 16-bit `bcsel` of one lane on the 16-bit `iand`, its else side
///   the chain narrowed (gm2_ideasop_4's `16 %46 = bcsel_pan %12, %15.x,
///   %43`, `%43 = f2f16 %38`).
///
/// The limit is not modelled: the chain is taken where a reference draws
/// it, the third return a uniform's lanes, which Mesa widens at the load,
/// and the last return either a difference of quotients (an `frcp` under
/// it: the outer `if` over the limit) or the first return's own value
/// (`n.xyz - m.xyz` beside `vec3(n - m)`, one `fadd` after CSE: the outer
/// `if` fits the limit and its select is 32-bit too, on the widened
/// `iand`, gm2_ideasop_6). That the two are one value is checked where the
/// nodes are made ([`ret_chain_lane`]).
pub(super) fn ret_chain(f: &Fs<'_>, v: Val) -> Option<RetChain> {
    let sel = |v: Val| match f.alu_of(v) {
        Some((Alu::Bcsel, s)) if f.is_retsel(v) => Some(s),
        _ => None,
    };
    let [mask, ..] = sel(v)?;
    let (p, q) = and_cmp(f, mask)?;
    let mut ch = RetChain {
        lane: [Val::Undef; LANES],
        n: 0,
        mask,
        c: [Val::Undef; 2],
        t0: [Val::Undef; LANES],
        t1: [Val::Undef; LANES],
        t2: [Val::Undef; LANES],
        e2: [Val::Undef; LANES],
        wide: false,
    };
    /* the lanes are the slot's selects on this mask, in the order the
     * walk made them: the slot's components' */
    for &n in &f.retsel[..f.nretsel] {
        let o = Val::Lane(n, 0);
        let Some([m, t0, e0]) = sel(o) else { continue };
        /* a second call's chain (ideas fs 1aca's three lamps): Mesa's
         * chains stand side by side, every inner select before any middle
         * one (gm2_ideaslane_5), an order this one chain's does not make */
        if m != mask && and_cmp(f, m).is_some() {
            return None;
        }
        if m != mask || f.key(o) != f.key(v) {
            continue;
        }
        let [c0, t1, e1] = sel(e0)?;
        let [c1, t2, e2] = sel(e1)?;
        if ch.n == LANES || (ch.n > 0 && [c0, c1] != ch.c) || ![(p, q), (q, p)].contains(&(c0, c1)) {
            return None;
        }
        /* the third return a uniform's lane, no select of the slot in the
         * last one; every lane of it a divide's or none */
        if f.alu_of(t2).is_some() || f.uniform_dword(t2).is_none() || sel(e2).is_some() {
            return None;
        }
        let wide = !divides(f, e2, 0);
        if ch.n > 0 && wide != ch.wide {
            return None;
        }
        ch.wide = wide;
        ch.c = [c0, c1];
        (ch.lane[ch.n], ch.t0[ch.n], ch.t1[ch.n], ch.t2[ch.n], ch.e2[ch.n]) = (o, t0, t1, t2, e2);
        ch.n += 1;
    }
    ch.lane[..ch.n].contains(&v).then_some(ch)
}

/// The tree of fp16 lane `v` holds a reciprocal (a vector divide's).
fn divides(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        Some((Alu::Frcp, _)) => true,
        Some((op, s)) if depth < 6 => s[..op.arity().min(3)].iter().any(|&x| divides(f, x, depth + 1)),
        _ => false,
    }
}

/// A node of one 32-bit lane ([`Pairs::fp32`]), one for one value.
fn wide_node(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<PairId, MaliError> {
    if let Some(i) = (0..pr.n).find(|&i| pr.fp32[i] && pr.nodes[i] == p) {
        return Ok(PairId::new(i));
    }
    let x = pr.push(p, place)?;
    pr.scalar[x.ix()] = true;
    pr.fp32[x.ix()] = true;
    Ok(x)
}

/// Lane `v` of a chain ([`ret_chain`]) as its node, the whole chain made at
/// its first lane asked for, in the order of Mesa's NIR at selection
/// (gm2_ideasop_4's `fs.select`), which the pre-RA scheduler starts from:
///
/// 1. the third return's uniform lanes widened where the uniform is loaded,
///    before everything (`32 %3 = f2f32 %2.x` after `load_ubo`);
/// 2. the two compares and their `iand`, where they stand;
/// 3. the first return's lanes (`fadd %2.xy, %13`), then the second
///    return's widened (`32 %17 = f2f32 %13.x`), after both;
/// 4. the last return's lanes, then those widened;
/// 5. at the call's join: the inner mask widened and its select of each
///    lane, the middle one's, each lane's narrowing, then each lane's
///    16-bit select on the `iand`; when the outer `if` fits the limit
///    ([`RetChain`]'s `wide`), the `iand` widened and each lane's 32-bit
///    select on it before the narrowing instead (gm2_ideasop_6).
///
/// None for a lane of no chain.
pub(super) fn ret_chain_lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, ubo: &UboLayout) -> Result<Option<PairId>, MaliError> {
    if let Some(k) = (0..pr.nchain).find(|&k| pr.chain[k].0 == v) {
        return Ok(Some(pr.chain[k].1));
    }
    let Some(ch) = ret_chain(f, v) else { return Ok(None) };
    if pr.nchain + ch.n > pr.chain.len() {
        return Err(MaliError::ColourForm);
    }
    let n = ch.n;
    let widen = |pr: &mut Pairs, x: PairId, at: (u32, u8)| {
        wide_node(pr, P::Op(Alu::F2f32, [x, PairId::NONE, PairId::NONE]), at)
    };
    let lanes = |pr: &mut Pairs, vals: &[Val; LANES]| -> Result<([PairId; LANES], u32), MaliError> {
        let (mut x, mut key) = ([PairId::NONE; LANES], 0);
        /* x and y of a vector negation are one `fneg` of the pair, each
         * lane its half (gm2_ideasop_4's `16x2 %13 = fneg %7`, `32 %17 =
         * f2f32 %13.x`); z is its own */
        let neg = |v: Val| matches!(f.alu_of(v), Some((Alu::Fneg, _))) && f.wide(v);
        let mut l = 0;
        while l < n {
            let h = (l / 2) as u8;
            key = key.max(f.key(vals[l]));
            if l % 2 == 0 && l + 1 < n && neg(vals[l]) && neg(vals[l + 1]) && f.key(vals[l]) == f.key(vals[l + 1]) {
                let pair = pair_node(f, pr, vals[l], vals[l + 1], h, ubo)?;
                for k in 0..2 {
                    x[l + k] = lone_node(pr, P::Leaf(Leaf::Part { x: pair, h: k as u8 }), (f.key(vals[l + k]), h))?;
                }
                l += 2;
            } else {
                x[l] = lane_tree(f, pr, vals[l], h, ubo)?;
                l += 1;
            }
        }
        Ok((x, if key == u32::MAX { 0 } else { key }))
    };
    let mut w2 = [PairId::NONE; LANES];
    let (t2, _) = lanes(pr, &ch.t2)?;
    for l in 0..n {
        w2[l] = widen(pr, t2[l], (0, l as u8))?;
    }
    let mask = cmp_node(f, pr, ch.mask, ubo, None)?;
    let (t0, k0) = lanes(pr, &ch.t0)?;
    let (t1, k1) = lanes(pr, &ch.t1)?;
    let mut w1 = [PairId::NONE; LANES];
    for l in 0..n {
        w1[l] = widen(pr, t1[l], (k0.max(k1), 2 + l as u8))?;
    }
    let (e2, k2) = lanes(pr, &ch.e2)?;
    let mut we = [PairId::NONE; LANES];
    for l in 0..n {
        we[l] = widen(pr, e2[l], (k2, 2 + l as u8))?;
    }
    let at = (f.key(v), 0);
    let mut cur = we;
    for (c, t) in [(ch.c[1], w2), (ch.c[0], w1)] {
        let m = cmp_node(f, pr, c, ubo, None)?;
        let m = wide_node(pr, P::Op(Alu::I2i32, [m, PairId::NONE, PairId::NONE]), at)?;
        for l in 0..n {
            cur[l] = wide_node(pr, P::Op(Alu::Bcsel, [m, t[l], cur[l]]), at)?;
        }
    }
    if ch.wide {
        /* the outer select 32-bit: its then side is the last return's
         * value (the same node), else no reference draws it */
        if t0[..n] != e2[..n] {
            return Err(MaliError::ColourForm);
        }
        let m = wide_node(pr, P::Op(Alu::I2i32, [mask, PairId::NONE, PairId::NONE]), at)?;
        for l in 0..n {
            cur[l] = wide_node(pr, P::Op(Alu::Bcsel, [m, we[l], cur[l]]), at)?;
        }
    }
    for x in cur.iter_mut().take(n) {
        *x = lone_node(pr, P::Op(Alu::F2f16, [*x, PairId::NONE, PairId::NONE]), at)?;
    }
    let mut node = None;
    for l in 0..n {
        let x = match ch.wide {
            true => cur[l],
            false => lone_node(pr, P::Op(Alu::Bcsel, [mask, t0[l], cur[l]]), at)?,
        };
        pr.chain[pr.nchain] = (ch.lane[l], x);
        pr.nchain += 1;
        if ch.lane[l] == v {
            node = Some(x);
        }
    }
    Ok(node)
}
