// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 16-bit passes over texture coordinates and multi-look-up forms.

use super::*;

/// A header phi of [`walk_kept_loop`] that is a 16-bit pair of lanes `c`
/// and `c + 1` (the lane's flag bit).
pub(super) const PAIR: u8 = 0x80;

/// The mediump shader `f` keeps a loop ([`walk_kept_loop`]).
pub fn loop16(f: &Fs<'_>) -> bool {
    !f.prec.highp && (f.nir.nloops > 0 || f.sel16)
}

/// The mediump shader `f` keeps an `if` as blocks with a branch: a look-up
/// under it, which `nir_opt_peephole_select` may not speculate
/// (`block_check_for_allowed_instrs`, nir_opt_peephole_select.c:319), so
/// the `if` is a region of the graph ([`walk_if`]) that [`select_highp`]
/// lays out as a highp shader's (cflow_148_texbranch: the two `if`s with
/// a look-up in an arm, and the 24 guards of the unrolled loop with two
/// look-ups a pass). Its fp16 lanes pair as a ladder's ([`vectorize16`]).
pub fn kept16(f: &Fs<'_>) -> bool {
    /* a `textureSize`'s null test ([`Fs::tex_size`]) is Mesa's own `if`,
     * which the peephole flattens unless the side loads (case 42: a `CSEL`
     * pair; a mediump one kept is refused after the peephole) */
    !f.prec.highp && f.nir.live_ifs().any(|r| !r.single && !r.inot)
}

/// TEX_MULTI (plan #367 lower-fma, docs/notes/mali-tex-multi.md): the
/// mediump shader `f` makes several 2D look-ups, at least one at a computed
/// coordinate, in straight-line code. Its program is [`select_highp`]'s:
/// the varying lanes converted ([`convert_inputs16`]), each computed
/// coordinate the look-up's own operation of two lanes ([`pair_coords`]),
/// the look-ups among the nodes in program order, the colour's fp16 lanes
/// paired ([`vectorize16`]) and each look-up's texels read as its words.
/// Only the forms measured against Mesa compile ([`multi_forms`]).
pub fn multi16(f: &Fs<'_>) -> bool {
    let plain = |t: &TexLookup| {
        t.cube.is_none() && !t.array && !t.d3 && !t.fetch && !t.shadow && !t.zero && t.bias == Val::Undef
    };
    !f.prec.highp
        && f.live_look_ups().count() > 1
        && f.live_look_ups().any(|(_, t)| t.coord == TexCoord::Computed)
        && f.live_look_ups().all(|(_, t)| plain(t))
        && f.nir.nifs == 0
        && f.nir.nloops == 0
        && f.discards == 0
}

/// The pair of fp16 lanes `(a, b)` as one source of a two-lane node: two
/// constants one word of halves, the two lanes of an aligned pair of one
/// value that value's word, two one-lane operations alike a new operation
/// of two lanes over their sources' pairs, inserted into the order before
/// position `at` (returned moved past the insertions). Any other pair:
/// None.
pub(super) fn coord_pair(
    f: &mut Fs<'_>,
    a: Val,
    b: Val,
    at: &mut usize,
    origin: u16,
    depth: u8,
) -> Result<Option<Val>, MaliError> {
    let half = |v: u32| f16_rtne(v).map(u32::from).ok_or(MaliError::Fp16Inexact);
    if depth == 0 {
        if let Some(v) = tilt_pair(f, a, b, at, origin)? {
            return Ok(Some(v));
        }
    }
    match (a, b) {
        (Val::Const(p), Val::Const(q)) => return Ok(Some(Val::Const(half(p)? | half(q)? << 16))),
        /* TEX_DEPENDENT (docs/notes/mali-tex-dependent.md): an fp16
         * look-up's texel word read by a later coordinate, the word's
         * halves (`FMA.v2f16 r0, r1^, r2^.h00, r0^` of gm2_nbshrf_8's
         * `vn * d`) or the aligned pair (gm2_nbshrf_9's `n.xy * 0.75`) */
        (Val::Lane(n, c), Val::Lane(m, d))
            if n == m
                && c / 2 == d / 2
                && (c == d || (c % 2 == 0 && d == c + 1))
                && matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Tex, bits: 16, .. }) =>
        {
            let swz = match (c == d, c % 2) {
                (false, _) => Swz::H01,
                (true, 0) => Swz::H00,
                _ => Swz::H11,
            };
            return Ok(Some(Val::Pair(texel_word(f, n, c / 2, at)?, swz)));
        }
        /* terrain fs 4d26's `uRepeatOverlay * vUv + uOffset` (gm2_terrtex_3;
         * docs/notes/mali-tilt-shift.md section 4.3 rule 2): the two fp16
         * lanes of one uniform word, that word (`FMA.v2f16 r2, u2.w0, r2^,
         * u2.w1`) */
        (Val::Lane(n, _), Val::Lane(..)) if uniform_word(f, a, b) => return Ok(Some(Val::Pair(n, Swz::H01))),
        (Val::Lane(n, c), Val::Lane(m, d)) if n == m && c % 2 == 0 && d == c + 1 => {
            let nd = f.nir.nodes[n as usize];
            return Ok(match (nd.kind, nd.bits, nd.width) {
                (Kind::Alu(_), 16, 2) if c == 0 => Some(Val::Pair(n, Swz::H01)),
                _ => None,
            });
        }
        _ => {}
    }
    let (Val::Lane(n, 0), Val::Lane(m, 0)) = (a, b) else { return Ok(None) };
    let (x, y) = (f.nir.nodes[n as usize], f.nir.nodes[m as usize]);
    let (Kind::Alu(op), 16, 1) = (x.kind, x.bits, x.width) else { return Ok(None) };
    if y.kind != x.kind || y.bits != 16 || y.width != 1 || depth > 8 {
        return Ok(None);
    }
    if !matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg | Alu::Fabs) {
        return Ok(None);
    }
    let mut src = [Val::Undef; 3];
    for k in 0..op.arity() {
        match coord_pair(f, x.src[k], y.src[k], at, origin, depth + 1)? {
            Some(v) => src[k] = v,
            None => return Ok(None),
        }
    }
    let nd = NirNode { kind: x.kind, src, bits: 16, width: 2 };
    /* one node for the look-ups that read the same lanes (`nir_opt_cse`:
     * gm2_terrtex_3's two look-ups at `st` read one `FMA.v2f16`) */
    if let Some(&id) = f.nir.order[..*at].iter().find(|&&o| f.nir.nodes[o as usize] == nd) {
        return Ok(Some(Val::Pair(id, Swz::H01)));
    }
    let id = f.nir.insert_before(*at, nd)?;
    f.origin[id as usize] = origin;
    *at += 1;
    Ok(Some(Val::Pair(id, Swz::H01)))
}

/// Lanes `a` and `b` are the low and the high half of one fp16 uniform word
/// ([`coord_pair`]).
fn uniform_word(f: &Fs<'_>, a: Val, b: Val) -> bool {
    let word = |v: Val| match v {
        Val::Lane(n, c) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 16, .. } => f.ubo.half(dword + u16::from(c)),
            _ => None,
        },
        _ => None,
    };
    matches!((word(a), word(b)), (Some((w, 0, _)), Some((v, 1, _))) if w == v)
}

/// An fp16 one-lane operation of `f` at `v`: its node.
pub(super) fn alu16(f: &Fs<'_>, v: Val) -> Option<(u16, NirNode)> {
    match v {
        Val::Lane(n, 0) => match f.nir.nodes[n as usize] {
            nd @ NirNode { kind: Kind::Alu(_), bits: 16, width: 1, .. } => Some((n, nd)),
            _ => None,
        },
        _ => None,
    }
}

/// Every reader of node `from`'s lane 0 reads `to` instead.
pub(super) fn redirect(f: &mut Fs<'_>, from: u16, to: Val) {
    for k in 0..f.nir.len {
        let u = f.nir.order[k] as usize;
        let arity = f.nir.nodes[u].arity();
        for s in 0..arity {
            if f.nir.nodes[u].src[s] == Val::Lane(from, 0) {
                f.nir.nodes[u].src[s] = to;
            }
        }
    }
}

/// TEX_MULTI's tilt-shift step (terrain fs 8c86, bbba, bdfd, e043;
/// tools/mali/testdata/gm2_texmulti_5, _6; docs/notes/mali-tilt-shift.md):
/// the step `s = Step * abs(Tilt - v.y) / abs(1.0 - Tilt)` and its
/// multiples `k * s` the coordinates read, as Mesa has them before the
/// vectorizer. NIR's "Reassociate constants" (nir_opt_algebraic.py:2406)
/// folds a product of a product with a constant and another constant on
/// the fp16 constants lower_precision made, the halves' product rounded
/// once (`(0.004 * a) * 2.0` is `0.008 * a`; a product within one
/// statement the front end already folded, glsl.rs), and
/// `fmul(a, 1.0)` is `a` (nir_opt_algebraic.py); equal products are one
/// (`nir_opt_cse`). Only the one-lane fp16 nodes the computed coordinates
/// read are rewritten: the colour's products keep the walk's form (a
/// constant-product gap left there stays [`MaliError::ArithConstant`];
/// gm2_constfold_4's pairs are reassociated by the walk, [`walk_nodes`]).
pub(super) fn tilt_steps(f: &mut Fs<'_>) -> Result<(), MaliError> {
    /* the one-lane fp16 nodes under the computed coordinates */
    let mut under = [false; MAX_NODES];
    let mut stack = [0u16; 64];
    let mut sp = 0;
    for j in 0..f.nlook {
        let t = f.look_ups[j];
        if !t.live() || t.coord != TexCoord::Computed {
            continue;
        }
        for v in &f.nir.nodes[t.node as usize].src[..2] {
            if let Some((n, _)) = alu16(f, *v) {
                if sp == stack.len() {
                    return Err(MaliError::TooManyValues);
                }
                stack[sp] = n;
                sp += 1;
            }
        }
    }
    while sp > 0 {
        sp -= 1;
        let n = stack[sp];
        if core::mem::replace(&mut under[n as usize], true) {
            continue;
        }
        let nd = f.nir.nodes[n as usize];
        let Kind::Alu(op) = nd.kind else { continue };
        for v in &nd.src[..op.arity()] {
            if let Some((m, _)) = alu16(f, *v) {
                if sp == stack.len() {
                    return Err(MaliError::TooManyValues);
                }
                stack[sp] = m;
                sp += 1;
            }
        }
    }
    /* a product read by the colour too keeps its form */
    let coord_only =
        |f: &Fs<'_>, n: u16| f.nir.uses(n).all(|(u, _)| under[u as usize] || f.nir.nodes[u as usize].kind == Kind::Tex);
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        if !under[id as usize] {
            continue;
        }
        let nd = f.nir.nodes[id as usize];
        if nd.kind != Kind::Alu(Alu::Fmul) || nd.bits != 16 || nd.width != 1 || !coord_only(f, id) {
            continue;
        }
        let Some(c) = nd.src[..2].iter().position(|v| matches!(v, Val::Const(_))) else { continue };
        let Val::Const(kc) = nd.src[c] else { continue };
        let x = nd.src[1 - c];
        if kc == F32_ONE {
            redirect(f, id, x);
            continue;
        }
        /* (a * #b) * #c: a * #(b * c), the inner product's operand order */
        let Some((m, inner)) = alu16(f, x) else { continue };
        if inner.kind != Kind::Alu(Alu::Fmul) || !under[m as usize] {
            continue;
        }
        let Some(b) = inner.src[..2].iter().position(|v| matches!(v, Val::Const(_))) else { continue };
        let Val::Const(kb) = inner.src[b] else { continue };
        /* the products of two statements meet in NIR, after
         * lower_precision: `b` and `c` are halves, their product in
         * `float` rounded once (`nir_opt_constant_folding`; b = 0.1, c =
         * 3.0 is 0x34cc, the fp32 0.3 rounded once 0x34cd; fold-audit-fs
         * item 6, tools/mali/testdata/foldfs_rsq_tilt) */
        let half = |k: u32| f16_rtne(k).map(|h| f32::from_bits(super::super::select::f16_bits(h)));
        let (Some(hb), Some(hc)) = (half(kb), half(kc)) else { continue };
        let Ok(folded) = round16((hb * hc).to_bits()) else { continue };
        let mut src = inner.src;
        src[b] = Val::Const(folded);
        f.nir.nodes[id as usize].src = src;
    }
    /* `nir_opt_cse` of the products made equal */
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        if !under[id as usize] {
            continue;
        }
        let nd = f.nir.nodes[id as usize];
        if let Some(&e) = f.nir.order[..k].iter().find(|&&e| under[e as usize] && f.nir.nodes[e as usize] == nd) {
            redirect(f, id, Val::Lane(e, 0));
        }
    }
    nir::dce(&mut f.nir, None);
    Ok(())
}

/// A tilt-shift coordinate ([`tilt_steps`]): `v + vec2(0.0, g)` or `v +
/// vec2(g, 0.0)` over the converted varying pair, the lanes
/// `(v.x + 0.0, v.y + g)`, as Mesa draws it (gm2_texmulti_5, _6): the vector `vec2(0.0, t)`
/// of the step `t` (`MKVEC.v2i16 r4, 0x0.h0, r3.h1`; `vec2(t, 0.0)` is
/// `U16_TO_U32`, opt.rs), shared by the taps that read it, then `fadd(v,
/// vec)` for `g = t` (`FADD.v2f16 r3, r2, r3^`) and `ffma(vec, (1, -1),
/// v)` for `g = -t` (`FMA.v2f16 r5, r4, u2.w0, r2`, the negated lane's
/// factor -1.0). Any other pair: None.
pub(super) fn tilt_pair(f: &mut Fs<'_>, a: Val, b: Val, at: &mut usize, origin: u16) -> Result<Option<Val>, MaliError> {
    /* each lane `fadd(<conversion lane>, g)`, the conversion's own lanes */
    let lane = |f: &Fs<'_>, v: Val, c: u8| -> Option<(u16, Val)> {
        let (_, nd) = alu16(f, v)?;
        if nd.kind != Kind::Alu(Alu::Fadd) {
            return None;
        }
        let Val::Lane(p, pc) = nd.src[0] else { return None };
        let pn = f.nir.nodes[p as usize];
        (pc == c && pn.kind == Kind::Alu(Alu::F2f16) && pn.bits == 16 && pn.width == 2).then_some((p, nd.src[1]))
    };
    let (Some((p, ga)), Some((q, gb))) = (lane(f, a, 0), lane(f, b, 1)) else { return Ok(None) };
    if p != q {
        return Ok(None);
    }
    let zero = |v: Val| v == Val::Const(0);
    let (g, hi) = match (zero(ga), zero(gb)) {
        (true, false) => (gb, true),
        (false, true) => (ga, false),
        _ => return Ok(None),
    };
    /* the step `t` and whether the lane reads it negated */
    let (t, neg) = match alu16(f, g) {
        Some((_, NirNode { kind: Kind::Alu(Alu::Fneg), src, .. })) if alu16(f, src[0]).is_some() => (src[0], true),
        Some(_) => (g, false),
        None => return Ok(None),
    };
    let src = if hi { [Val::Const(0), t, Val::Undef] } else { [t, Val::Const(0), Val::Undef] };
    let vec = NirNode { kind: Kind::Alu(Alu::Vec2), src, bits: 16, width: 2 };
    /* one vector per step: the first tap's, before it */
    let seen = f.nir.order[..f.nir.len].iter().copied().find(|&n| f.nir.nodes[n as usize] == vec);
    let vid = match seen {
        Some(n) => n,
        None => {
            let id = f.nir.insert_before(*at, vec)?;
            f.origin[id as usize] = origin;
            *at += 1;
            id
        }
    };
    let v = Val::Pair(p, Swz::H01);
    let w = Val::Pair(vid, Swz::H01);
    let nd = if neg {
        /* (1.0, -1.0) of the negated lane, fp16 halves */
        let k = if hi { 0xbc00_3c00 } else { 0x3c00_bc00 };
        NirNode { kind: Kind::Alu(Alu::Ffma), src: [w, Val::Const(k), v], bits: 16, width: 2 }
    } else {
        NirNode { kind: Kind::Alu(Alu::Fadd), src: [v, w, Val::Undef], bits: 16, width: 2 }
    };
    let id = f.nir.insert_before(*at, nd)?;
    f.origin[id as usize] = origin;
    *at += 1;
    Ok(Some(Val::Pair(id, Swz::H01)))
}

/// Word `w` of the fp16 look-up `n` as one value: the `vec2` of its two
/// texels ([`Fs::vec16`]'s form, no instruction), made once right after
/// the look-up, `at` moved past it when it stands before.
pub(super) fn texel_word(f: &mut Fs<'_>, n: u16, w: u8, at: &mut usize) -> Result<u16, MaliError> {
    let v = NirNode {
        kind: Kind::Alu(Alu::Vec2),
        src: [Val::Lane(n, 2 * w), Val::Lane(n, 2 * w + 1), Val::Undef],
        bits: 16,
        width: 2,
    };
    if let Some(i) = (0..f.nir.n).find(|&i| f.nir.nodes[i] == v) {
        return Ok(i as u16);
    }
    let pos = f.nir.order[..f.nir.len].iter().position(|&o| o == n).ok_or(MaliError::Defect(Defect::IrIndex))?;
    let id = f.nir.insert_before(pos + 1, v)?;
    f.origin[id as usize] = f.origin[n as usize];
    if pos < *at {
        *at += 1;
    }
    Ok(id)
}

/// TEX_DEPENDENT (docs/notes/mali-tex-dependent.md): a live look-up's
/// coordinate reads, through fp16 arithmetic, a texel of another
/// (gm2_nbshrf_8's `texture2D(m1, (vp.xyz + vn * d).st * 0.5 + 0.5)`).
pub fn tex_dependent(f: &Fs<'_>) -> bool {
    fn reads_texel(f: &Fs<'_>, v: Val, depth: u8) -> bool {
        let Val::Lane(n, _) = v else { return false };
        match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Tex, .. } => true,
            NirNode { kind: Kind::Alu(op), bits: 16, src, .. } if depth < 16 => {
                src[..op.arity()].iter().any(|&s| reads_texel(f, s, depth + 1))
            }
            _ => false,
        }
    }
    f.live_look_ups().any(|(_, t)| {
        let nd = f.nir.nodes[t.node as usize];
        t.coord == TexCoord::Computed && nd.src[..2].iter().any(|&v| reads_texel(f, v, 0))
    })
}

/// The program order of a TEX_DEPENDENT shader ([`tex_dependent`]):
/// GLSL's tree grafting moves each look-up read once into its reader
/// (`opt_tree_grafting`, [`grafted_locals`]), and glsl_to_nir visits the
/// tree's children first, left to right, so a varying read before the
/// grafted look-up in the expression is loaded and converted before the
/// look-up's coordinate (gm2_nbshrf_8: `vp`, `vn`, then the first
/// coordinate's `FMA.v2f16`; gm2_nbshrf_9's `vp.xyz + vn * 1.5`: `vp`
/// first). Each node stands at its first visit of a walk from the stores,
/// sources in order; returns the position past the inputs and their
/// conversions, which the TEX_MULTI rule ([`pair_coords`]) leaves there.
pub(super) fn tree_order(f: &mut Fs<'_>) -> Result<usize, MaliError> {
    fn visit(f: &Fs<'_>, n: u16, rank: &mut [u16; MAX_NODES], next: &mut u16, depth: u8) -> Result<(), MaliError> {
        if rank[n as usize] != u16::MAX {
            return Ok(());
        }
        if depth > 64 {
            return Err(MaliError::TexCount);
        }
        let nd = f.nir.nodes[n as usize];
        let arity = match nd.kind {
            Kind::Alu(op) => op.arity(),
            Kind::Tex => 2,
            Kind::Store { .. } => 1,
            _ => 0,
        };
        for &v in &nd.src[..arity] {
            if let Val::Lane(m, _) | Val::Pair(m, _) = v {
                visit(f, m, rank, next, depth + 1)?;
            }
        }
        rank[n as usize] = *next;
        *next += 1;
        Ok(())
    }
    let mut rank = [u16::MAX; MAX_NODES];
    let mut next = 0u16;
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        if matches!(f.nir.nodes[id as usize].kind, Kind::Store { .. }) {
            visit(f, id, &mut rank, &mut next, 0)?;
        }
    }
    let len = f.nir.len;
    let mut key = [0u32; MAX_NODES];
    for (k, &id) in f.nir.order[..len].iter().enumerate() {
        let r = rank[id as usize];
        key[id as usize] = if r == u16::MAX { 0xffff_0000 | k as u32 } else { u32::from(r) };
    }
    f.nir.order[..len].sort_unstable_by_key(|&id| key[id as usize]);
    Ok(f.nir.order[..len]
        .iter()
        .position(|&id| {
            let nd = f.nir.nodes[id as usize];
            let conv = nd.kind == Kind::Alu(Alu::F2f16);
            !matches!(nd.kind, Kind::Input { .. }) && !conv
        })
        .unwrap_or(len))
}

/// TEX_MULTI's coordinates ([`multi16`]): each computed coordinate of two
/// fp16 lanes is the look-up's own operation of two lanes, as NIR keeps the
/// GLSL vector operation (`nir_lower_alu_width` leaves a 16-bit vec2,
/// `bi_vectorize_filter`), not lanes the walk's CSE shares between look-ups
/// (gm2_texmulti_2's `v_uv + vec2(-0.25, 0.0)` and `v_uv + vec2(0.25,
/// 0.0)`: two `FADD_IMM.v2f16` of the converted pair, each `y + 0.0` its
/// own). A coordinate whose lanes do not pair has no reference and is
/// refused as before ([`MaliError::TexCount`]).
pub(super) fn pair_coords(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    /* a varying's conversion ([`convert_inputs16`]) stands at its first
     * reader: GLSL's lower_precision puts the `f2fmp` in the expression
     * that reads the lane, so a look-up at the varying itself before it
     * reads the load as it is first (gm2_texmulti_1: `TEX_SINGLE ...
     * @r0:r1`, then `V2F32_TO_V2F16 r0, r0, r1`) */
    /* TEX_DEPENDENT: glsl_to_nir's walk of the grafted tree instead */
    let mut k = if tex_dependent(f) { tree_order(f)? } else { 0 };
    while k < f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        let input = matches!(nd.src[0], Val::Lane(n, _) if matches!(f.nir.nodes[n as usize].kind, Kind::Input { .. }));
        if nd.kind != Kind::Alu(Alu::F2f16) || nd.bits != 16 || !input {
            k += 1;
            continue;
        }
        let first = f.nir.uses(id).filter_map(|(u, _)| f.nir.order[..f.nir.len].iter().position(|&o| o == u)).min();
        match first {
            Some(to) if to > k + 1 => {
                f.nir.order.copy_within(k + 1..to, k);
                f.nir.order[to - 1] = id;
                f.origin[id as usize] = f.origin[f.nir.order[to] as usize];
            }
            _ => k += 1,
        }
    }
    for j in 0..f.nlook {
        let t = f.look_ups[j];
        if !t.live() || t.coord != TexCoord::Computed {
            continue;
        }
        let nd = f.nir.nodes[t.node as usize];
        /* a coordinate of a highp varying's island ([`Fs::hp32`]): fp32
         * lanes, each its own operation, read by the look-up as they are
         * (gm2_hpmulti_1: `FADD_IMM.f32 r0, r0, #0x3E800000`, the `y + 0.0`
         * folded to the load's lane, then `TEX_SINGLE ... @r0:r1`) */
        if nd.src[..2].iter().all(|&v| f.hp32(v, 0)) {
            /* a lane's sum with a zero is the lane: NIR's 32-bit vectors
             * are scalars by then (`bi_vectorize_filter`), and the scalar
             * `fadd(a, 0.0)` folds (nir_opt_algebraic.py, no signed zero
             * to keep in GLSL ES) */
            for k in 0..2 {
                if let Some((Alu::Fadd, [x, y, _])) = f.alu_of(nd.src[k]) {
                    if f.hp_lane(x) && f.is_const(y, &[0, F32_NEG_ZERO]) {
                        f.nir.nodes[t.node as usize].src[k] = x;
                    }
                }
            }
            continue;
        }
        let mut at = f.nir.order[..f.nir.len].iter().position(|&x| x == t.node).ok_or(defect)?;
        let origin = [nd.src[0], nd.src[1]]
            .iter()
            .filter_map(|v| match *v {
                Val::Lane(n, _) => Some(f.origin[n as usize]),
                _ => None,
            })
            .max()
            .unwrap_or(f.origin[t.node as usize]);
        let Some(Val::Pair(id, _)) = coord_pair(f, nd.src[0], nd.src[1], &mut at, origin, 0)? else {
            return Err(MaliError::TexCount);
        };
        f.nir.nodes[t.node as usize].src[..2].copy_from_slice(&[Val::Lane(id, 0), Val::Lane(id, 1)]);
    }
    Ok(())
}

/// TEX_MULTI's colour (terrain fs c549, gm2_terrtex_2; docs/notes/
/// mali-tilt-shift.md section 4.3 rule 3): "Propagate constants up
/// multiplication chains" (nir_opt_algebraic.py:2394), `fmul(fmul(a, b),
/// #c)` with the inner product read once and neither `a` nor `b` a constant
/// is `fmul(fmul(a, #c), b)`. `normalize(n) * 0.5 + 0.5` is then `ffma(n *
/// 0.5, rsq, 0.5)` once fused, as Mesa draws it (`FMA.v2f16 r0, r0^,
/// 0x38000000.h11, 0x0.neg`, then `FMA.v2f16 r0, r0^, r2.h00,
/// 0x38000000.h11`). The inner node is rewritten in place (it has no other
/// reader), so the order stands.
pub(super) fn colour_const_up(f: &mut Fs<'_>) {
    let konst = |v: Val| matches!(v, Val::Const(_));
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        if !matches!(nd, NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, .. }) {
            continue;
        }
        let Some(c) = nd.src[..2].iter().position(|&v| konst(v)) else { continue };
        let Some((m, inner)) = alu16(f, nd.src[1 - c]) else { continue };
        if inner.kind != Kind::Alu(Alu::Fmul) || inner.src[..2].iter().any(|&v| konst(v)) || f.nir.uses(m).count() != 1
        {
            continue;
        }
        let (a, b) = (inner.src[0], inner.src[1]);
        f.nir.nodes[m as usize].src = [a, nd.src[c], Val::Undef];
        f.nir.nodes[id as usize].src = [Val::Lane(m, 0), b, Val::Undef];
    }
}

/// TEX_MULTI's colour lanes `2k` and `2k + 1` made by one IR vector
/// operation, one fp16 operation of two lanes, as `nir_lower_alu_width`
/// leaves a 16-bit vector operation in pairs (`bi_vectorize_filter`):
/// terrain fs c549's `0.5 * normalize(n) + 0.5` (gm2_terrtex_2: `MKVEC.v2i16
/// r0, r1^.h0, r0^.h0` of `(dx, dy)`, then `FMA.v2f16 r0, r0^,
/// 0x38000000.h11, 0x0.neg` and `FMA.v2f16 r0, r0^, r2.h00,
/// 0x38000000.h11`; docs/notes/mali-tilt-shift.md section 4.3 rule 3).
/// From each pair of stores back, two one-lane nodes of one IR operation
/// (their [`Fs::origin`] and pass), alike and read only by the pair above,
/// become one node of two lanes where the first stood. Each pair of their
/// sources is a constant pair, one value read in both lanes (its half), two
/// such nodes in turn, or else two lanes of different values, whose
/// `vec2` (`MKVEC.v2i16`) stands right before. Run after [`multi_forms`]
/// and before the late fusion.
pub(super) fn colour_pairs(f: &mut Fs<'_>, store0: usize) -> Result<(), MaliError> {
    for w in [0, 2] {
        let (Some(sa), Some(sb)) = (f.nir.nodes.get(store0 + w), f.nir.nodes.get(store0 + w + 1)) else { continue };
        if !matches!(sa.kind, Kind::Store { .. }) || !matches!(sb.kind, Kind::Store { .. }) {
            continue;
        }
        let (Val::Lane(a, 0), Val::Lane(b, 0)) = (sa.src[0], sb.src[0]) else { continue };
        if alike_lanes(f, a, b, 0) == Some(true) && pair_lanes(f, a, b, 0)? {
            f.nir.nodes[store0 + w + 1].src[0] = Val::Lane(a, 1);
        }
    }
    Ok(())
}

/// Nodes `a` and `b` pair as [`pair_lanes`] pairs them: Some(whether a
/// `vec2` of two different values is under the pair), None when they do
/// not. A chain without one is over words and constants alone, which the
/// colour's own pairing later takes as Mesa's vectorizer does
/// (gm2_constfold_4, gm2_tilt_*); only one with one is paired here.
fn alike_lanes(f: &Fs<'_>, a: u16, b: u16, depth: u8) -> Option<bool> {
    /* deeper than this, the whole chain is left to the colour's pairing */
    const MAX_DEPTH: u8 = 32;
    let (x, y) = (f.nir.nodes[a as usize], f.nir.nodes[b as usize]);
    let (Kind::Alu(op), 16, 1) = (x.kind, x.bits, x.width) else { return None };
    let alike = a != b
        && depth < MAX_DEPTH
        && y.kind == x.kind
        && y.bits == 16
        && y.width == 1
        && f.origin[a as usize] == f.origin[b as usize]
        && f.pass[a as usize] == f.pass[b as usize]
        && matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg)
        && f.nir.uses(a).count() == 1
        && f.nir.uses(b).count() == 1;
    if !alike {
        return None;
    }
    let mut vec = false;
    for s in 0..op.arity() {
        vec |= match (x.src[s], y.src[s]) {
            (Val::Const(_), Val::Const(_)) => false,
            (p @ Val::Lane(..), q) if p == q && lane_half(f, p).is_some() => false,
            (Val::Lane(n, c), Val::Lane(m, d))
                if n == m
                    && c % 2 == 0
                    && d == c + 1
                    && matches!(
                        f.nir.nodes[n as usize],
                        NirNode { kind: Kind::Tex, bits: 16, .. } | NirNode { bits: 16, width: 2, .. }
                    ) =>
            {
                false
            }
            (p @ Val::Lane(n, _), q @ Val::Lane(m, _)) => match alike_lanes(f, n, m, depth + 1) {
                Some(v) => v,
                None if depth + 1 >= MAX_DEPTH => return None,
                None if f16_lane(f, p) && f16_lane(f, q) => true,
                None => return None,
            },
            /* a constant beside an fp16 lane (`vec4(vec3(1.0), alpha)`) */
            (Val::Const(_), q @ Val::Lane(..)) if f16_lane(f, q) => true,
            _ => return None,
        };
    }
    Some(vec)
}

/// An fp16 lane of a float value: an operation's, a uniform's, a texel.
fn f16_lane(f: &Fs<'_>, v: Val) -> bool {
    match v {
        Val::Lane(n, _) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { .. } | Kind::Tex, bits: 16, .. } => true,
            _ => f.is_f16(v),
        },
        _ => false,
    }
}

/// [`colour_pairs`]' step: nodes `a` and `b` one node of two lanes, `a`'s;
/// false (nothing changed) when they are not alike.
fn pair_lanes(f: &mut Fs<'_>, a: u16, b: u16, depth: u8) -> Result<bool, MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    if alike_lanes(f, a, b, depth).is_none() {
        return Ok(false);
    }
    let (x, y) = (f.nir.nodes[a as usize], f.nir.nodes[b as usize]);
    let Kind::Alu(op) = x.kind else { return Err(defect) };
    let half = |v: u32| f16_rtne(v).map(u32::from).ok_or(MaliError::Fp16Inexact);
    let mut src = [Val::Undef; 3];
    for s in 0..op.arity() {
        src[s] = match (x.src[s], y.src[s]) {
            (Val::Const(p), Val::Const(q)) => Val::Const(half(p)? | half(q)? << 16),
            (p @ Val::Lane(n, _), q) if p == q => {
                let h = lane_half(f, p).ok_or(defect)?;
                Val::Pair(n, if h == 0 { Swz::H00 } else { Swz::H11 })
            }
            /* two lanes of one word: an fp16 look-up's texels (the `vec2`
             * [`texel_word`] makes), a node of two lanes */
            (Val::Lane(n, c), Val::Lane(m, d)) if n == m && c % 2 == 0 && d == c + 1 => match f.nir.nodes[n as usize] {
                NirNode { kind: Kind::Tex, bits: 16, .. } => {
                    let mut at = f.nir.order[..f.nir.len].iter().position(|&o| o == a).ok_or(defect)?;
                    Val::Pair(texel_word(f, n, c / 2, &mut at)?, Swz::H01)
                }
                NirNode { bits: 16, width: 2, .. } if c == 0 => Val::Pair(n, Swz::H01),
                _ => return Err(defect),
            },
            (Val::Lane(n, _), Val::Lane(m, _)) if pair_lanes(f, n, m, depth + 1)? => Val::Pair(n, Swz::H01),
            (p, q) => {
                let at = f.nir.order[..f.nir.len].iter().position(|&o| o == a).ok_or(defect)?;
                /* a `vec2`'s constant is its fp16 half ([`Fs::vec16`]) */
                let k = |v: Val| match v {
                    Val::Const(b) => half(b).map(Val::Const),
                    v => Ok(v),
                };
                let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [k(p)?, k(q)?, Val::Undef], bits: 16, width: 2 };
                let id = f.nir.insert_before(at, v)?;
                f.origin[id as usize] = f.origin[a as usize];
                f.pass[id as usize] = f.pass[a as usize];
                Val::Pair(id, Swz::H01)
            }
        };
    }
    f.nir.nodes[a as usize] = NirNode { kind: x.kind, src, bits: 16, width: 2 };
    Ok(true)
}

/// A TEX_DEPENDENT coordinate's operand `v` ([`multi_forms`]): a constant
/// pair, a converted varying pair, an fp16 look-up's texel word (the
/// `vec2` [`texel_word`] made), or an fp16 sum or product of two lanes
/// over those. Some(whether a texel is under it), each node marked in
/// `seen`; None for any other operand.
pub(super) fn dep_coord(f: &Fs<'_>, v: Val, seen: &mut [bool; MAX_NODES], depth: u8) -> Option<bool> {
    let n = match v {
        Val::Const(_) => return Some(false),
        Val::Pair(n, _) if depth < 16 => n,
        _ => return None,
    };
    let nd = f.nir.nodes[n as usize];
    let tex = |s: Val| matches!(s, Val::Lane(m, _) if f.nir.nodes[m as usize].kind == Kind::Tex);
    let input = |s: Val| matches!(s, Val::Lane(m, _) if matches!(f.nir.nodes[m as usize].kind, Kind::Input { .. }));
    let texel = match nd {
        NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 2, src } if input(src[0]) => {
            matches!(v, Val::Pair(_, Swz::H01)).then_some(false)?
        }
        NirNode { kind: Kind::Alu(Alu::Vec2), bits: 16, width: 2, src } if tex(src[0]) => true,
        NirNode { kind: Kind::Alu(Alu::Fadd | Alu::Fmul), bits: 16, width: 2, src } => {
            let a = dep_coord(f, src[0], seen, depth + 1)?;
            let b = dep_coord(f, src[1], seen, depth + 1)?;
            a || b
        }
        _ => return None,
    };
    seen[n as usize] = true;
    Some(texel)
}

/// The forms of TEX_MULTI ([`multi16`]) measured byte-equal to Mesa 26.2.1's
/// drm-shim (tools/mali/testdata/gm2_texmulti_1..3, _5, _6), checked once
/// [`pair_coords`] made the coordinates pairs: each computed coordinate
/// the converted vec2 varying plus a constant pair (`FADD_IMM.v2f16`) or,
/// terrain's tilt-shift ([`tilt_pair`]), plus a step vector `vec2(0.0, t)`
/// (`fadd`, or `ffma` by `(1, -1)` for `-t`) whose step is fp16 sums,
/// products, `abs` and negations of the varying's lanes and constants read
/// by nothing else; the colour sums and products of texels and constants.
/// Terrain fs c549 and 4d26 (gm2_terrtex_1..3, docs/notes/mali-tilt-shift.md
/// section 4.5): a step may be the `frcp` of a uniform lane, a coordinate
/// `u * v + w` of two uniform words over the converted pair, and the colour
/// may take `ffma`, `frsq` and a `float` uniform.
/// A coordinate of another form (a uniform step, gm2_texmulti_4), and any
/// other operation, uniform or value, is refused as before
/// ([`MaliError::TexCount`]); a product of a constant product with another
/// constant is the constant-product gap ([`MaliError::ArithConstant`]).
pub(super) fn multi_forms(f: &Fs<'_>) -> Result<(), MaliError> {
    let node = |v: Val| match v {
        Val::Lane(n, _) | Val::Pair(n, _) => Some(f.nir.nodes[n as usize]),
        _ => None,
    };
    let conv = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 2, src, .. })
            if matches!(node(src[0]), Some(NirNode { kind: Kind::Input { .. }, .. })))
    };
    /* a uniform of one component (a vector's lanes are a word Mesa reads
     * whole: no reference) */
    let scalar = |dword: u16| f.ubo.row_comps(dword) == Some(1);
    /* a colour operand: a constant, a texel, or a colour operation */
    let colour1 = |v: Val| match node(v) {
        None => matches!(v, Val::Const(_)),
        Some(NirNode { kind: Kind::Tex, .. }) => true,
        Some(NirNode { kind: Kind::Alu(Alu::Fadd | Alu::Fmul), bits: 16, src, .. }) => !conv(src[0]),
        /* terrain fs c549 and 4d26 (gm2_terrtex_2, _3): a `float`
         * uniform, the normalize's dot chain and its `frsq`, a `mix` */
        Some(NirNode { kind: Kind::Uniform { dword, .. }, bits: 16, .. }) => scalar(dword),
        Some(NirNode { kind: Kind::Alu(Alu::Ffma | Alu::Frsq), bits: 16, .. }) => true,
        _ => false,
    };
    /* or the negation of a texel, a kernel's `-1.0` (effect2d's sharpen and
     * emboss, gm2_fx2d_2: `FADD.v2f16 r3, r4^.neg, r6^.neg`, the fneg a
     * source modifier of the sum; docs/notes/mali-tex-multi.md) */
    let neg_texel = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::Fneg), bits: 16, src, .. })
            if matches!(node(src[0]), Some(NirNode { kind: Kind::Tex, .. })))
    };
    let colour = |v: Val| colour1(v) || neg_texel(v);
    /* a tilt-shift step ([`tilt_steps`], [`tilt_pair`]): the one-lane fp16
     * nodes under a coordinate's `vec2(0.0, t)`, read by nothing else */
    let mut step = [false; MAX_NODES];
    for k in (0..f.nir.len).rev() {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        let vec = matches!(nd, NirNode { kind: Kind::Alu(Alu::Vec2), bits: 16, width: 2, .. });
        if !vec && !step[id as usize] {
            continue;
        }
        let Kind::Alu(op) = nd.kind else { continue };
        for v in &nd.src[..op.arity()] {
            if let Some((m, _)) = alu16(f, *v) {
                step[m as usize] = true;
            }
        }
    }
    let upair = |v: Val| {
        matches!(v, Val::Pair(_, Swz::H01))
            && matches!(node(v), Some(NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }))
    };
    let affine = |v: Val| match node(v) {
        Some(NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 2, src }) => {
            upair(src[1])
                && matches!(src[0], Val::Pair(_, Swz::H01))
                && matches!(node(src[0]), Some(NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 2, src: s })
                    if upair(s[0]) && conv(s[1]))
        }
        _ => false,
    };
    let coord_uniform = |u: u16| affine(Val::Lane(u, 0)) || f.nir.uses(u).any(|(t, _)| affine(Val::Lane(t, 0)));
    let rcp_lane = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })) && matches!(v, Val::Lane(..))
    };
    let step_rcp = |u: u16| step[u as usize] && f.nir.nodes[u as usize].kind == Kind::Alu(Alu::Frcp);
    let vec_of = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::Vec2), bits: 16, width: 2, .. }))
            && matches!(v, Val::Pair(_, Swz::H01))
    };
    /* TEX_DEPENDENT (gm2_nbshrf_8, _9; docs/notes/mali-tex-dependent.md):
     * when a coordinate reads an earlier look-up's texel, every coordinate
     * of fp16 pair sums and products over the converted varyings, constant
     * pairs and texel words is the chain Mesa draws */
    let mut dep = [false; MAX_NODES];
    let mut dependent = false;
    for (_, t) in f.live_look_ups() {
        let Val::Lane(root, 0) = f.nir.nodes[t.node as usize].src[0] else { continue };
        if let Some(texel) = dep_coord(f, Val::Pair(root, Swz::H01), &mut dep, 0) {
            dependent |= texel;
        }
    }
    if !dependent {
        dep = [false; MAX_NODES];
    }
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        let read_by_tex = f.nir.uses(id).any(|(u, _)| f.nir.nodes[u as usize].kind == Kind::Tex);
        if step[id as usize] && !dep[id as usize] {
            let only =
                f.nir.uses(id).all(|(u, _)| step[u as usize] || f.nir.nodes[u as usize].kind == Kind::Alu(Alu::Vec2));
            /* or a reciprocal of a uniform lane (terrain fs c549's `1.0 /
             * resolution.x`, gm2_terrtex_1: `FRCP.f16 r3, u2.w1.h00` at the
             * top; docs/notes/mali-tilt-shift.md section 4.3 rule 1) */
            let op_ok = matches!(nd.kind, Kind::Alu(Alu::Fadd | Alu::Fmul | Alu::Fabs | Alu::Fneg))
                || (nd.kind == Kind::Alu(Alu::Frcp) && rcp_lane(nd.src[0]));
            if !(only && op_ok && nd.bits == 16 && nd.width == 1) {
                return Err(MaliError::TexCount);
            }
            continue;
        }
        let ok = match nd.kind {
            _ if dep[id as usize] => true,
            Kind::Input { .. } | Kind::Store { .. } | Kind::Tex => true,
            /* the uniform a step's reciprocal reads, read by nothing else */
            Kind::Uniform { .. } if nd.bits == 16 && f.nir.uses(id).all(|(u, _)| step_rcp(u)) => true,
            /* the uniform words of 4d26's coordinate, read by it alone */
            Kind::Uniform { .. } if nd.bits == 16 && f.nir.uses(id).all(|(u, _)| coord_uniform(u)) => true,
            Kind::Alu(Alu::F2f16) => conv(Val::Lane(id, 0)),
            /* a tilt-shift coordinate's vector: a step lane beside 0.0 */
            Kind::Alu(Alu::Vec2) => {
                nd.bits == 16
                    && nd.width == 2
                    && (nd.src[0] == Val::Const(0)) != (nd.src[1] == Val::Const(0))
                    && f.nir
                        .uses(id)
                        .all(|(u, _)| f.nir.uses(u).any(|(t, _)| f.nir.nodes[t as usize].kind == Kind::Tex))
            }
            /* and its coordinate: `fadd(v, vec)`, `ffma(vec, (1, -1), v)` */
            Kind::Alu(Alu::Fadd) if read_by_tex && vec_of(nd.src[1]) => {
                nd.bits == 16 && nd.width == 2 && conv(nd.src[0]) && matches!(nd.src[0], Val::Pair(_, Swz::H01))
            }
            Kind::Alu(Alu::Ffma) if read_by_tex => {
                nd.bits == 16
                    && nd.width == 2
                    && vec_of(nd.src[0])
                    && matches!(nd.src[1], Val::Const(_))
                    && conv(nd.src[2])
                    && matches!(nd.src[2], Val::Pair(_, Swz::H01))
            }
            /* terrain fs 4d26's coordinate `u * v + w` of two uniform
             * words (gm2_terrtex_3, [`uniform_word`]), and its product */
            Kind::Alu(Alu::Fadd) if read_by_tex && affine(Val::Lane(id, 0)) => true,
            Kind::Alu(Alu::Fmul)
                if nd.bits == 16
                    && nd.width == 2
                    && f.nir.uses(id).all(|(u, _)| {
                        affine(Val::Lane(u, 0)) && f.nir.uses(u).all(|(t, _)| f.nir.nodes[t as usize].kind == Kind::Tex)
                    }) =>
            {
                upair(nd.src[0]) && conv(nd.src[1]) && matches!(nd.src[1], Val::Pair(_, Swz::H01))
            }
            /* a highp coordinate's lane: `FADD_IMM.f32` of a highp
             * varying's lane and a constant (gm2_hpmulti_1, _2) */
            Kind::Alu(Alu::Fadd) if read_by_tex && nd.bits == 32 => {
                nd.width == 1 && f.hp_lane(nd.src[0]) && matches!(nd.src[1], Val::Const(_))
            }
            /* a coordinate: `FADD_IMM.v2f16` of the converted pair */
            Kind::Alu(Alu::Fadd) if read_by_tex => {
                nd.bits == 16
                    && nd.width == 2
                    && conv(nd.src[0])
                    && matches!(nd.src[0], Val::Pair(_, Swz::H01))
                    && matches!(nd.src[1], Val::Const(_))
            }
            /* a product of a product with a constant and another constant
             * the walk left (it reassociates a pair's, [`walk_nodes`]:
             * gm2_constfold_4's `t * Kernel1 * Kernel1`): Mesa folds the
             * two constants, a constant-product gap, not this family's */
            Kind::Alu(Alu::Fmul) if nd.src[..2].iter().any(|&v| matches!(v, Val::Const(_))) => {
                let inner = |v: Val| {
                    matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::Fmul), src, .. })
                        if src[..2].iter().any(|s| matches!(s, Val::Const(_))))
                };
                if nd.src[..2].iter().any(|&v| inner(v)) {
                    return Err(MaliError::ArithConstant);
                }
                nd.bits == 16 && nd.src[..2].iter().all(|&v| colour(v))
            }
            Kind::Alu(Alu::Fadd | Alu::Fmul) => nd.bits == 16 && nd.src[..2].iter().all(|&v| colour(v)),
            Kind::Alu(Alu::Ffma) => nd.bits == 16 && nd.src.iter().all(|&v| colour(v)),
            Kind::Alu(Alu::Frsq) => nd.bits == 16 && colour(nd.src[0]),
            Kind::Uniform { dword, .. } => nd.bits == 16 && scalar(dword),
            Kind::Alu(Alu::Fneg) => neg_texel(Val::Lane(id, 0)),
            _ => false,
        };
        if !ok {
            return Err(MaliError::TexCount);
        }
    }
    Ok(())
}

/// The forms [`kept16`]'s route transcribes (cflow_148_texbranch): fp16
/// sums, products and compares over uniform lanes, constants, texels and
/// each other, the negation of one, the look-ups' copies and the joins'
/// phis, and look-ups of a 2D texture at a constant coordinate or one
/// computed from those. A varying, a discard, an integer or a select has no
/// reference under a kept branch ([`MaliError::ControlFlow`]).
pub(super) fn branch_forms(f: &Fs<'_>) -> Result<(), MaliError> {
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        let ok = match nd.kind {
            Kind::Alu(Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg | Alu::Fcmp(_) | Alu::Mov) => nd.bits == 16,
            Kind::Uniform { .. } | Kind::Phi => nd.bits == 16,
            Kind::Store { .. } => true,
            Kind::Tex => {
                let plain = |t: &TexLookup| t.cube.is_none() && !t.array && !t.fetch;
                nd.bits == 16
                    && f.look_up_of(id)
                        .is_some_and(|j| plain(&f.look_ups[j]) && !matches!(f.look_ups[j].coord, TexCoord::Varying(_)))
            }
            _ => false,
        };
        if !ok {
            return Err(MaliError::ControlFlow);
        }
    }
    Ok(())
}

/// A look-up's coordinate whose two lanes are one fp16 value (`vec2(0.5) -
/// i * vec2(u.w)`: the walk's CSE made one scalar node of the two equal
/// lanes) is NIR's operation of two lanes: `nir_lower_alu_width` keeps a
/// 16-bit vector of two (`bi_vectorize_filter`, bifrost_nir.c:176-179),
/// and `nir_opt_shrink_vectors` does not merge equal lanes. The node and
/// every fp16 operation under it become nodes of two lanes, each source
/// the value's halves ([`Val::Pair`]) or a constant pair, and the look-up
/// reads lane 0 and lane 1 (cflow_148_texbranch: `FADD.v2f16 r3,
/// 0x38000000.h11, u2.w1.h11`, then `F16_TO_F32` of `.h1` and `.h0`). So
/// widened before [`vectorize16`], which pairs one-lane nodes only
/// (`nir_opt_vectorize` leaves a vector alone): the passes' products
/// `k * u.w` stay each pass's own.
pub(super) fn revector_coords(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let half = |b: u32| f16_rtne(b).map(u32::from).ok_or(MaliError::Fp16Inexact);
    let mut stack = [0u16; MAX_LOOK_UPS];
    let mut sp = 0;
    for j in 0..f.nlook {
        let t = f.look_ups[j];
        if !t.live() || t.coord != TexCoord::Computed || t.cube.is_some() || t.array {
            continue;
        }
        let nd = f.nir.nodes[t.node as usize];
        let Val::Lane(n, 0) = nd.src[0] else { continue };
        if nd.src[1] != nd.src[0] || !f.is_f16(nd.src[0]) || f.nir.nodes[n as usize].width != 1 {
            continue;
        }
        f.nir.nodes[t.node as usize].src[1] = Val::Lane(n, 1);
        if sp == stack.len() {
            return Err(MaliError::TooManyValues);
        }
        stack[sp] = n;
        sp += 1;
    }
    while sp > 0 {
        sp -= 1;
        let n = stack[sp] as usize;
        let nd = f.nir.nodes[n];
        let (Kind::Alu(op), 16, 1) = (nd.kind, nd.bits, nd.width) else { continue };
        let mut src = [Val::Undef; 3];
        for s in 0..op.arity() {
            src[s] = match nd.src[s] {
                Val::Const(k) => Val::Const(half(k)? | half(k)? << 16),
                /* an fp16 operation under it is widened too (once: a
                 * product both coordinates of a pass read), and read whole;
                 * a leaf (a uniform lane, a texel) is its half in both lanes */
                v @ Val::Lane(m, _) => match f.nir.nodes[m as usize] {
                    NirNode { kind: Kind::Alu(_), bits: 16, width: 1, .. } => {
                        if sp == stack.len() {
                            return Err(MaliError::TooManyValues);
                        }
                        stack[sp] = m;
                        sp += 1;
                        Val::Pair(m, Swz::H01)
                    }
                    NirNode { kind: Kind::Alu(_), bits: 16, width: 2, .. } => Val::Pair(m, Swz::H01),
                    _ => {
                        let h = lane_half(f, v).ok_or(defect)?;
                        Val::Pair(m, if h == 0 { Swz::H00 } else { Swz::H11 })
                    }
                },
                _ => return Err(defect),
            };
        }
        f.nir.nodes[n] = NirNode { kind: nd.kind, src, bits: 16, width: 2 };
    }
    Ok(())
}

/// The forms [`guarded16`]'s route transcribes (cflow_71_deadloop): fp16
/// sums, products, `fceil`, `fmin`, compares and the selects of the
/// flattening, over uniform lanes, constants and each other. Mesa folds a
/// constant into a product or a sum that already has one
/// (nir_opt_algebraic.py:2406-2411). [`Fs::op`] folds the product (`(acc *
/// 2.0) * 0.5` is `acc`, case 70's loopcarry,
/// fsarith_70_loopcarry.expect.json), so a product's chain is left here
/// only as a guard; the sum's has no reference and is refused
/// ([`MaliError::ArithConstant`]), and any other operation has no
/// reference here ([`MaliError::Arithmetic`]).
pub(super) fn ladder_forms(f: &Fs<'_>) -> Result<(), MaliError> {
    let with_const = |op: Alu, v: Val| match v {
        Val::Lane(n, _) => matches!(
            f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(o), bits: 16, src, .. }
                if o == op && src[..2].iter().any(|s| matches!(s, Val::Const(_)))
        ),
        _ => false,
    };
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        match nd.kind {
            Kind::Alu(op @ (Alu::Fadd | Alu::Fmul)) if nd.bits == 16 => {
                let k = nd.src[..2].iter().position(|s| matches!(s, Val::Const(_)));
                if k.is_some_and(|k| with_const(op, nd.src[1 - k])) {
                    return Err(MaliError::ArithConstant);
                }
            }
            Kind::Alu(Alu::Fceil | Alu::Fmin | Alu::Fcmp(_) | Alu::Bcsel) if nd.bits == 16 => {}
            Kind::Uniform { .. } | Kind::Phi | Kind::Store { .. } => {}
            _ => return Err(MaliError::Arithmetic),
        }
    }
    Ok(())
}
