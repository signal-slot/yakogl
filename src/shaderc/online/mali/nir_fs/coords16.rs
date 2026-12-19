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

/// A highp local's island ([`Fs::hp_local`]) is drawn beside several
/// look-ups alone (gm2_terrtex_5, whose forms [`multi_forms`] checks): on
/// any other route than [`multi16`]'s the shader `f` is mixed, as it was
/// before the island was walked. Asked once the layout knows the
/// look-ups' coordinates.
pub fn island_route(f: &mut Fs<'_>) {
    f.mixed |= f.hp_locals() && !multi16(f);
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
        (Val::Lane(n, c), Val::Lane(m, d)) if n == m && c % 2 == 0 && d == c + 1 => {
            let nd = f.nir.nodes[n as usize];
            return Ok(match (nd.kind, nd.bits, nd.width) {
                (Kind::Alu(_), 16, 2) if c == 0 => Some(Val::Pair(n, Swz::H01)),
                _ => None,
            });
        }
        /* two fp16 uniform lanes that are the halves of one word of the
         * uniform block (terrain fs 4d26's `uRepeatOverlay` and `uOffset`,
         * gm2_terrtex_3: `FMA.v2f16 r2, u2.w0, r2^, u2.w1`) */
        (Val::Lane(n, 0), Val::Lane(m, 0)) if uniform_word(f, a, b) => {
            let _ = m;
            return Ok(Some(Val::Pair(n, Swz::H01)));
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
    let id = f.nir.insert_before(*at, NirNode { kind: x.kind, src, bits: 16, width: 2 })?;
    f.origin[id as usize] = origin;
    *at += 1;
    Ok(Some(Val::Pair(id, Swz::H01)))
}

/// The fp16 uniform lanes `a` and `b` are the low and the high half of one
/// word of the uniform block.
pub(super) fn uniform_word(f: &Fs<'_>, a: Val, b: Val) -> bool {
    let uniform = |v: Val| matches!(v, Val::Lane(n, 0) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
    uniform(a)
        && uniform(b)
        && lane_key(f, a).is_some()
        && lane_key(f, a) == lane_key(f, b)
        && lane_half(f, a) == Some(0)
        && lane_half(f, b) == Some(1)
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
        let half = |k: u32| f16_rtne(k).map(|h| f32::from_bits(super::super::select::f16_bits(h)));
        /* `fmul(a, 1.0)` on the half lower_precision made: 1.0001 is
         * 0x3c00, so it is `a` (fold-fs-tiltone,
         * tools/mali/testdata/foldfs_one_mp); the node is fp16 here */
        if half(kc) == Some(1.0) {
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
        let (Some(hb), Some(hc)) = (half(kb), half(kc)) else { continue };
        let Ok(folded) = round16((hb * hc).to_bits()) else { continue };
        /* a folded `b * c` that rounds to the half 1.0 leaves `fmul(a,
         * 1.0)`, which is `a` (nir_opt_algebraic.py; 0x2e66 * 10.0 is
         * 0.999755859375, rounded once 0x3c00; tiltone-unit,
         * tools/mali/testdata/foldfs_one1) */
        if folded == 1.0f32.to_bits() {
            redirect(f, id, inner.src[1 - b]);
            continue;
        }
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
    /* a lit colour's conversions stand where the varying is read in the
     * tree ([`graft_order`]) */
    let lit = lit_taps(f);
    while k < f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        let input = matches!(nd.src[0], Val::Lane(n, _) if matches!(f.nir.nodes[n as usize].kind, Kind::Input { .. }));
        if nd.kind != Kind::Alu(Alu::F2f16) || nd.bits != 16 || !input || lit {
            k += 1;
            continue;
        }
        /* a varying no look-up reads as loaded is converted where the
         * expression that names it stands, which is where its load does:
         * a constructor's operands are converted there, one after the
         * other, before the first operation on the vector built (terrain
         * fs 4d26's `mat3(vTangent, vBinormal, vNormal)`, gm2_terrtex_4:
         * the five `V2F32_TO_V2F16` and the `FADD.f32 r8.h0` of the three
         * varyings, then the products) */
        let arity = usize::from(nd.width).min(2);
        let raw = nd.src[..arity].iter().any(|&v| {
            f.input_lane(v).is_some_and(|(loc, _)| f.live_look_ups().any(|(_, t)| t.coord == TexCoord::Varying(loc)))
        });
        if !raw {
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
    /* the coordinates made: one value that several look-ups read is one
     * operation of two lanes for them all (`nir_opt_cse`; terrain fs 4d26's
     * `uvOverlay`, gm2_terrtex_3: one `FMA.v2f16`, one widening, each
     * look-up's staging words copies) */
    let mut made = [(Val::Undef, Val::Undef, 0u16); MAX_LOOK_UPS];
    let mut nmade = 0;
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
        let shared = made[..nmade].iter().find(|m| (m.0, m.1) == (nd.src[0], nd.src[1])).map(|m| m.2);
        let id = match shared {
            Some(id) => id,
            None => {
                let Some(Val::Pair(id, _)) = coord_pair(f, nd.src[0], nd.src[1], &mut at, origin, 0)? else {
                    return Err(MaliError::TexCount);
                };
                if uniform_coord(f, id) {
                    made[nmade] = (nd.src[0], nd.src[1], id);
                    nmade += 1;
                }
                id
            }
        };
        f.nir.nodes[t.node as usize].src[..2].copy_from_slice(&[Val::Lane(id, 0), Val::Lane(id, 1)]);
    }
    Ok(())
}

/// The two-lane node `id` is terrain fs 4d26's coordinate
/// (gm2_terrtex_3): `fadd(fmul(u, v), w)` of the converted varying pair
/// `v` and two words of the uniform block.
pub(super) fn uniform_coord(f: &Fs<'_>, id: u16) -> bool {
    let word = |v: Val| matches!(v, Val::Pair(n, Swz::H01) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
    let conv = |v: Val| {
        matches!(v, Val::Pair(n, Swz::H01) if matches!(f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 2, src, .. }
                if matches!(src[0], Val::Lane(i, _) if matches!(f.nir.nodes[i as usize].kind, Kind::Input { .. }))))
    };
    let NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 2, src: [Val::Pair(p, Swz::H01), w, _] } =
        f.nir.nodes[id as usize]
    else {
        return false;
    };
    let NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 2, src: [u, v, _] } = f.nir.nodes[p as usize] else {
        return false;
    };
    word(u) && conv(v) && word(w)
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
/// by nothing else; the colour sums and products of texels and constants,
/// or, beside taps at a highp coordinate only, a lit colour's operations
/// over converted varying lanes too ([`lit_taps`]; gm2_bumph_1..3).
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
    let under = under_coords(f);
    let built = |src: [Val; 3]| src[..2].iter().all(|&v| alu16(f, v).is_some());
    /* the lit colour of terrain fs 4d26 (gm2_terrtex_4, _5; [`lit_colour`]):
     * its varyings' conversions, its narrowings and its selects are colour
     * operands, and its fp32 island's nodes stand among the colour's */
    let litb = lit_taps(f);
    let lit = !litb && lit_colour(f, &under);
    let narrowing = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src, .. })
            if matches!(node(src[0]), Some(NirNode { kind: Kind::Alu(_), bits: 32, width: 1, .. })))
    };
    let frame = |v: Val| matches!(v, Val::Lane(n, _) if !under[n as usize] && frame_lane(f, v));
    /* a colour operand: a constant, a texel, or a colour operation */
    let colour1 = |v: Val| match node(v) {
        None => matches!(v, Val::Const(_)),
        Some(NirNode { kind: Kind::Tex, .. }) => true,
        _ if lit && (frame(v) || narrowing(v)) => true,
        Some(NirNode { kind: Kind::Alu(Alu::Fclamp(_) | Alu::Bcsel), bits: 16, width: 1, .. }) => lit,
        Some(NirNode { kind: Kind::Alu(Alu::Fadd | Alu::Fmul), bits: 16, src, .. }) => {
            !conv(src[0]) || (lit && frame(src[0]))
        }
        /* terrain's colours (gm2_terrtex_2, _3): a multiply-add, a
         * normalize's `frsq`, a uniform's lane */
        Some(NirNode { kind: Kind::Alu(Alu::Ffma | Alu::Frsq), bits: 16, width: 1, src }) => {
            !conv(src[0]) || (lit && frame(src[0]))
        }
        Some(NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }) => true,
        /* the `vec2` of two of its scalars ([`pair_built`]) */
        Some(NirNode { kind: Kind::Alu(Alu::Vec2), bits: 16, width: 2, src }) => built(src),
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
        let vec = matches!(nd, NirNode { kind: Kind::Alu(Alu::Vec2), bits: 16, width: 2, .. }) && !built(nd.src);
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
    /* a uniform's fp16 lanes: read by a step's reciprocal only (terrain fs
     * c549's `resolution`, gm2_terrtex_1) */
    let coord_product = |id: u16| f.nir.uses(id).next().is_some() && f.nir.uses(id).all(|(u, _)| uniform_coord(f, u));
    let uniform_ok = |id: u16| {
        let rcp = |u: u16| step[u as usize] && uniform_rcp(f, f.nir.nodes[u as usize]);
        let word = |u: u16| uniform_coord(f, u) || coord_product(u);
        f.nir.uses(id).all(|(u, _)| rcp(u))
            || f.nir.uses(id).all(|(u, _)| word(u))
            || !f.nir.uses(id).any(|(u, _)| step[u as usize] || under[u as usize])
    };
    /* a lit colour beside taps at a highp coordinate ([`lit_taps`];
     * gm2_bumph_1..3, bump fs 77c5): its fp16 operations of one lane are
     * sums, products, multiply-adds, negations, `inversesqrt` and `max(x,
     * 0.0)` over constants, texels, converted varying lanes and each other,
     * and a `pow` by a constant is the fp32 island [`lit_pow32`] made */
    let lit_kind = |k: Kind| {
        matches!(k, Kind::Alu(Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg | Alu::Frsq | Alu::Fclamp(clamp::ZERO_INF)))
    };
    let pow32 = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::Fpow), bits: 32, width: 1, src })
            if matches!(src[1], Val::Const(_))
                && matches!(node(src[0]), Some(NirNode { kind: Kind::Alu(Alu::F2f32), bits: 32, width: 1, .. })))
    };
    let lit_operand = |v: Val| match node(v) {
        None => matches!(v, Val::Const(_)),
        Some(NirNode { kind: Kind::Tex, .. }) => true,
        Some(NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, src, .. }) => converted_lane(f, v) || pow32(src[0]),
        Some(NirNode { kind, bits: 16, width: 1, .. }) => lit_kind(kind),
        _ => false,
    };
    let lit_op = |nd: &NirNode| {
        let Kind::Alu(op) = nd.kind else { return false };
        litb && nd.bits == 16
            && nd.width == 1
            && lit_kind(nd.kind)
            && nd.src[..op.arity()].iter().all(|&v| lit_operand(v))
    };
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        let read_by_tex = f.nir.uses(id).any(|(u, _)| f.nir.nodes[u as usize].kind == Kind::Tex);
        if step[id as usize] && !dep[id as usize] {
            let only =
                f.nir.uses(id).all(|(u, _)| step[u as usize] || f.nir.nodes[u as usize].kind == Kind::Alu(Alu::Vec2));
            /* or the reciprocal of a uniform's lane (terrain fs c549's
             * `1.0 / resolution.x`, gm2_terrtex_1: `FRCP.f16 r3,
             * u2.w1.h00`) */
            let op_ok =
                matches!(nd.kind, Kind::Alu(Alu::Fadd | Alu::Fmul | Alu::Fabs | Alu::Fneg)) || uniform_rcp(f, nd);
            if !(only && op_ok && nd.bits == 16 && nd.width == 1) {
                return Err(MaliError::TexCount);
            }
            continue;
        }
        let ok = match nd.kind {
            _ if dep[id as usize] => true,
            Kind::Input { .. } | Kind::Store { .. } | Kind::Tex => true,
            /* beside a lit colour at a highp coordinate a uniform has no
             * reference (gm2_bumph: `u * dx * v_t`) */
            Kind::Uniform { .. } => !litb && nd.bits == 16 && uniform_ok(id),
            Kind::Alu(Alu::F2f16) if lit && (frame(Val::Lane(id, 0)) || narrowing(Val::Lane(id, 0))) => true,
            /* the island of a local declared highp ([`Fs::hp_local`]) and
             * `pow` ([`pow16`]): fp32 operations of one lane on each other,
             * on constants and on widened fp16 lanes */
            Kind::Alu(Alu::F2f32) if lit => {
                nd.bits == 32
                    && nd.width == 1
                    && (colour(nd.src[0])
                        || matches!(node(nd.src[0]), Some(NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, .. })))
            }
            Kind::Alu(
                Alu::Fadd
                | Alu::Fmul
                | Alu::Ffma
                | Alu::Fneg
                | Alu::Frsq
                | Alu::Frcp
                | Alu::Fmin
                | Alu::Fclamp(_)
                | Alu::Fpow,
            ) if lit && nd.bits == 32 => {
                let Kind::Alu(op) = nd.kind else { return Err(MaliError::TexCount) };
                nd.width == 1
                    && nd.src[..op.arity()].iter().all(|&v| {
                        matches!(v, Val::Const(_))
                            || matches!(node(v), Some(NirNode { kind: Kind::Alu(_), bits: 32, width: 1, .. }))
                    })
            }
            /* the light's range test and the select on it, the clamp of a
             * dot product (`max(d, 0.0)`) */
            Kind::Alu(Alu::Fcmp(_)) if lit => {
                nd.bits == 16
                    && nd.width == 1
                    && nd.src[..2].iter().all(|&v| colour(v))
                    && f.nir.uses(id).all(|(u, _)| f.nir.nodes[u as usize].kind == Kind::Alu(Alu::Bcsel))
            }
            Kind::Alu(Alu::Bcsel) if lit => {
                nd.bits == 16
                    && nd.width == 1
                    && matches!(node(nd.src[0]), Some(NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, .. }))
                    && nd.src[1..].iter().all(|&v| colour(v))
            }
            Kind::Alu(Alu::Fclamp(_)) if lit => nd.bits == 16 && nd.width == 1 && colour(nd.src[0]),
            Kind::Alu(Alu::F2f16) => {
                conv(Val::Lane(id, 0))
                    || (litb && nd.bits == 16 && (converted_lane(f, Val::Lane(id, 0)) || pow32(nd.src[0])))
            }
            /* a lit colour's `pow`: the widened fp16 base, then the power */
            Kind::Alu(Alu::F2f32) if litb => {
                nd.bits == 32
                    && matches!(nd.src[0], Val::Lane(..))
                    && lit_operand(nd.src[0])
                    && f.nir.uses(id).all(|(u, _)| pow32(Val::Lane(u, 0)))
            }
            Kind::Alu(Alu::Fpow) if litb => {
                pow32(Val::Lane(id, 0))
                    && f.nir.uses(id).all(|(u, _)| {
                        matches!(
                            f.nir.nodes[u as usize],
                            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, .. }
                        )
                    })
            }
            /* a tilt-shift coordinate's vector: a step lane beside 0.0 */
            Kind::Alu(Alu::Vec2) if built(nd.src) => nd.bits == 16 && nd.width == 2 && !read_by_tex,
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
            /* terrain fs 4d26's coordinate and its product
             * ([`uniform_coord`], gm2_terrtex_3) */
            Kind::Alu(Alu::Fadd) if read_by_tex && uniform_coord(f, id) => true,
            Kind::Alu(Alu::Fmul) if coord_product(id) => true,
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
                nd.bits == 16 && (nd.src[..2].iter().all(|&v| colour(v)) || lit_op(&nd))
            }
            Kind::Alu(Alu::Fadd | Alu::Fmul) => {
                nd.bits == 16 && (nd.src[..2].iter().all(|&v| colour(v)) || lit_op(&nd))
            }
            Kind::Alu(Alu::Fneg) => neg_texel(Val::Lane(id, 0)) || lit_op(&nd),
            Kind::Alu(Alu::Ffma) => {
                (nd.bits == 16 && nd.width == 1 && nd.src.iter().all(|&v| colour(v))) || lit_op(&nd)
            }
            Kind::Alu(Alu::Frsq) => (nd.bits == 16 && nd.width == 1 && colour(nd.src[0])) || lit_op(&nd),
            Kind::Alu(Alu::Fclamp(_)) => lit_op(&nd),
            _ => false,
        };
        if !ok {
            return Err(MaliError::TexCount);
        }
    }
    Ok(())
}

/// Lane `v` is a lane of the conversion of a varying ([`convert_inputs16`]).
pub(super) fn frame_lane(f: &Fs<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, src, .. }
        if f.input_lane(src[0]).is_some()))
}

/// The colour of the TEX_MULTI shader `f` reads varyings beside its
/// look-ups as terrain fs 4d26's lit colour does (gm2_terrtex_4, _5): each
/// varying it reads, through a conversion no coordinate reads (`under`,
/// [`under_coords`]), is a `vec3` whose three lanes it reads (the tangent
/// frame's columns, the eye vector). A lane or two of a varying beside the
/// look-ups has no reference.
pub(super) fn lit_colour(f: &Fs<'_>, under: &[bool; MAX_NODES]) -> bool {
    let mut read = [0u8; MAX_VARYINGS];
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        if nd.kind != Kind::Alu(Alu::F2f16) || nd.bits != 16 || under[id as usize] {
            continue;
        }
        for &v in &nd.src[..usize::from(nd.width).min(2)] {
            if let Some((loc, c)) = f.input_lane(v) {
                if let Some(r) = read.get_mut(loc as usize) {
                    *r |= 1 << (c & 3);
                }
            }
        }
    }
    read.iter().any(|&r| r != 0) && read.iter().all(|&r| r == 0 || r == 7)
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

/// A lit colour beside taps at a highp coordinate (bump fs 77c5, scene 11;
/// tools/mali/testdata/gm2_bumph_1..3; docs/notes/mali-tex-multi.md section
/// 6): the shader of [`multi16`] whose every computed coordinate is a highp
/// varying's fp32 lanes ([`Fs::hp32`], section 5's form) and whose fp16
/// arithmetic reads a converted varying lane. Its coordinates need nothing
/// [`pair_coords`] makes; its colour is fp16 arithmetic over texel lanes,
/// converted varying lanes and constants ([`multi_forms`]'s lit operations).
/// One texture: several beside a lit colour have no reference.
pub(super) fn lit_taps(f: &Fs<'_>) -> bool {
    let hp = f.live_look_ups().all(|(_, t)| {
        t.coord != TexCoord::Computed || f.nir.nodes[t.node as usize].src[..2].iter().all(|&v| f.hp32(v, 0))
    });
    let mut samplers = f.live_look_ups().map(|(_, t)| t.sampler);
    let one = samplers.next().is_some_and(|s| samplers.all(|x| x == s));
    multi16(f)
        && hp
        && one
        && f.nir.order[..f.nir.len].iter().any(|&id| {
            let nd = f.nir.nodes[id as usize];
            matches!(nd.kind, Kind::Alu(op) if op != Alu::F2f16 && nd.bits == 16
                && nd.src[..op.arity()].iter().any(|&v| converted_lane(f, v)))
        })
}

/// `v` is a lane of a varying's conversion ([`convert_inputs16`]).
pub(super) fn converted_lane(f: &Fs<'_>, v: Val) -> bool {
    let (Val::Lane(n, _) | Val::Pair(n, _)) = v else { return false };
    matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, src, .. }
        if matches!(src[0], Val::Lane(i, _) if matches!(f.nir.nodes[i as usize].kind, Kind::Input { .. })))
}

/// The program order of a lit colour's grafted statements ([`lit_taps`]).
/// The nodes of a statement grafted into another's read all take the
/// read's place ([`order_keys`]: one key), and stand among themselves in
/// the order the IR made them, the inner statement's first. glsl_to_nir
/// visits the grafted tree instead, children first and left to right, so
/// an operand written before the grafted local's read comes before the
/// local's tree (gm2_bumph_1's `v_n - 13.0 * dx * v_t - ..` written to the
/// colour, `dx` a look-up's difference: `v_n`'s conversions, then the
/// look-up of `dx`, then `v_t`'s). The nodes are put in the order of their
/// places, as the rows are issued, so that the pairing ([`vectorize16`])
/// meets them in NIR's order (gm2_bumph_3's two dots: the highlight's,
/// read first by the colour, is the pair's low lane); those of one grafted
/// place in the order of a walk from the stores, each IR operation's
/// nodes (one origin) together where its first lane is reached, after
/// every lane's operands, a load where its first reader is. An order that
/// would read a value before it is made is not taken.
pub(super) fn graft_order(f: &mut Fs<'_>) {
    struct Walk {
        rank: [u16; MAX_NODES],
        entered: [bool; MAX_VALUES],
        next: u16,
    }
    fn key(f: &Fs<'_>, id: u16) -> u32 {
        f.keys.get(f.origin[id as usize] as usize).copied().unwrap_or(u32::MAX)
    }
    /* a node of a grafted tree: its key's place is another instruction's */
    fn grafted(f: &Fs<'_>, id: u16) -> bool {
        let k = key(f, id);
        k != u32::MAX
            && k & 0xffff != u32::from(f.origin[id as usize])
            && !matches!(f.nir.nodes[id as usize].kind, Kind::Store { .. })
    }
    fn arity(nd: &NirNode) -> usize {
        match nd.kind {
            Kind::Alu(op) => op.arity(),
            Kind::Tex => 2,
            _ => 0,
        }
    }
    fn inner(f: &Fs<'_>, id: u16, w: &mut Walk, depth: u8) -> bool {
        if w.rank[id as usize] != u16::MAX {
            return true;
        }
        let nd = f.nir.nodes[id as usize];
        for &v in &nd.src[..arity(&nd)] {
            if let Val::Lane(m, _) | Val::Pair(m, _) = v {
                if !visit(f, m, w, depth + 1) {
                    return false;
                }
            }
        }
        w.rank[id as usize] = w.next;
        w.next += 1;
        true
    }
    fn visit(f: &Fs<'_>, id: u16, w: &mut Walk, depth: u8) -> bool {
        if depth > 96 {
            return false;
        }
        if w.rank[id as usize] != u16::MAX || !grafted(f, id) {
            return true;
        }
        let o = f.origin[id as usize] as usize;
        let input = matches!(f.nir.nodes[id as usize].kind, Kind::Input { .. });
        if !input && o < MAX_VALUES && !core::mem::replace(&mut w.entered[o], true) {
            let unit = |f: &Fs<'_>, y: u16| {
                f.origin[y as usize] as usize == o
                    && grafted(f, y)
                    && !matches!(f.nir.nodes[y as usize].kind, Kind::Input { .. })
            };
            /* a vector operation's operands, every lane's, then its lanes */
            for k in 0..f.nir.len {
                let y = f.nir.order[k];
                let nd = f.nir.nodes[y as usize];
                if !unit(f, y) {
                    continue;
                }
                for &v in &nd.src[..arity(&nd)] {
                    if let Val::Lane(m, _) | Val::Pair(m, _) = v {
                        if !visit(f, m, w, depth + 1) {
                            return false;
                        }
                    }
                }
            }
            for k in 0..f.nir.len {
                let y = f.nir.order[k];
                if unit(f, y) && !inner(f, y, w, depth) {
                    return false;
                }
            }
        }
        inner(f, id, w, depth)
    }
    let len = f.nir.len;
    let mut w = Walk { rank: [u16::MAX; MAX_NODES], entered: [false; MAX_VALUES], next: 0 };
    for k in 0..len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        if let (Kind::Store { .. }, Val::Lane(m, _) | Val::Pair(m, _)) = (nd.kind, nd.src[0]) {
            if !visit(f, m, &mut w, 0) {
                return;
            }
        }
    }
    let mut before = [0u16; MAX_NODES];
    before[..len].copy_from_slice(&f.nir.order[..len]);
    /* by place ([`order_keys`]), as the rows are issued; the nodes of one
     * grafted place by the walk's rank; the stores last, as they stand */
    let mut at = [0u16; MAX_NODES];
    for (k, &id) in before[..len].iter().enumerate() {
        at[id as usize] = k as u16;
    }
    let place = |f: &Fs<'_>, id: u16| {
        let store = matches!(f.nir.nodes[id as usize].kind, Kind::Store { .. });
        let tie = if grafted(f, id) { w.rank[id as usize] } else { 0 };
        (store, if store { 0 } else { key(f, id) }, tie, at[id as usize])
    };
    let mut sorted = before;
    sorted[..len].sort_unstable_by_key(|&id| place(f, id));
    f.nir.order[..len].copy_from_slice(&sorted[..len]);
    /* every value made before it is read */
    let mut pos = [0u16; MAX_NODES];
    for (k, &id) in f.nir.order[..len].iter().enumerate() {
        pos[id as usize] = k as u16;
    }
    let sound = f.nir.order[..len].iter().all(|&id| {
        let nd = f.nir.nodes[id as usize];
        let arity = match nd.kind {
            Kind::Store { .. } => 1,
            _ => arity(&nd),
        };
        nd.src[..arity]
            .iter()
            .all(|&v| !matches!(v, Val::Lane(m, _) | Val::Pair(m, _) if pos[m as usize] >= pos[id as usize]))
    });
    if !sound {
        f.nir.order[..len].copy_from_slice(&before[..len]);
    }
}

/// A lit colour's `pow` by a constant ([`lit_taps`]): GLSL's lower_precision
/// leaves `pow` at 32 bits (`glsl_float16_funcs_to_lower`), so its fp16
/// base is widened, the power is the fp32 island and its value is narrowed
/// where the mediump expression takes it (gm2_bumph_3: `F16_TO_F32 r1,
/// r0.h0`, the `FREXPE.f32.log` .. `FEXP.f32` rows, then `FADD.f32 r1.h0,
/// r1^, 0x0.neg`). The walk's fp16 node becomes those three.
pub(super) fn lit_pow32(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        let (Kind::Alu(Alu::Fpow), 16, 1, [x, e @ Val::Const(_), _]) = (nd.kind, nd.bits, nd.width, nd.src) else {
            k += 1;
            continue;
        };
        let wide = NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, Val::Undef, Val::Undef], bits: 32, width: 1 };
        let a = f.nir.insert_before(k, wide)?;
        let pow = NirNode { kind: Kind::Alu(Alu::Fpow), src: [Val::Lane(a, 0), e, Val::Undef], bits: 32, width: 1 };
        let b = f.nir.insert_before(k + 1, pow)?;
        f.origin[a as usize] = f.origin[id as usize];
        f.origin[b as usize] = f.origin[id as usize];
        f.nir.nodes[id as usize] =
            NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(b, 0), Val::Undef, Val::Undef], bits: 16, width: 1 };
        k += 3;
    }
    Ok(())
}

/// The most lanes [`lit_lanes16`] keeps track of: each matching node's
/// first lane and every lane it gives a node of its own.
const MAX_LIT_LANES: usize = 32;

/// A lit colour's vector lanes ([`lit_taps`]): the walk makes an IR vector
/// operation lane by lane, and lanes of equal value are one node (bump
/// height's `ambient + specular + diffuse`, whose r, g and b are the same
/// sum). NIR keeps the operation a `vec4`, which `nir_lower_alu_width`
/// cuts into (x, y) and (z, w) (`bi_vectorize_filter`'s width 2), each of
/// two lanes whatever their values (deqp_glbump_height: `FMA.v2f16 r2,
/// u5.w0, r1.h00, 0x2E660000.h11` of rg by `0x311e311e`, then `FMA.v2f16
/// r1, u5.w1, r1^.h00, r3^` of ba by `0x3c00311e`). So every lane of such
/// an operation after its first that is a node already taken gets a node
/// of its own, reading its lane of each operand that was cut the same way,
/// and the colour's stores read their own lane; the pairing
/// ([`vectorize16`]) then meets the lanes as NIR has them. More lanes
/// (first lanes included) than [`MAX_LIT_LANES`] leave the shader as it was.
pub(super) fn lit_lanes16(f: &mut Fs<'_>) -> Result<(), MaliError> {
    /* (the node, the lane, its own node) */
    let mut own = [(0u16, 0u8, 0u16); MAX_LIT_LANES];
    let mut n = 0;
    let lanes_of = |f: &Fs<'_>, id: u16| -> Option<[Val; 4]> {
        let o = f.origin[id as usize] as usize;
        let comps = *f.ir_comps.get(o)?;
        let vals = *f.ir_vals.get(o)?;
        let nd = f.nir.nodes[id as usize];
        let one = matches!(nd, NirNode { kind: Kind::Alu(_), bits: 16, width: 1, .. });
        (one && comps > 1 && vals[..comps as usize].iter().filter(|&&v| v == Val::Lane(id, 0)).count() > 1)
            .then_some(vals)
    };
    /* the count first, every entry of `own` (a node's first lane as well
     * as the lanes given a node of their own): all lanes or none */
    let mut need = 0;
    for &id in &f.nir.order[..f.nir.len] {
        if let Some(vals) = lanes_of(f, id) {
            need += vals.iter().filter(|&&v| v == Val::Lane(id, 0)).count();
        }
    }
    if need == 0 || need > MAX_LIT_LANES {
        return Ok(());
    }
    let mut k = 0;
    while k < f.nir.len {
        let id = f.nir.order[k];
        k += 1;
        let Some(vals) = lanes_of(f, id) else { continue };
        let lane = |own: &[(u16, u8, u16)], v: Val, i: u8| match v {
            Val::Lane(m, 0) => own.iter().find(|e| e.0 == m && e.1 == i).map_or(v, |e| Val::Lane(e.2, 0)),
            _ => v,
        };
        let mut first = true;
        for (i, &v) in vals.iter().enumerate() {
            if v != Val::Lane(id, 0) {
                continue;
            }
            if core::mem::replace(&mut first, false) {
                own[n] = (id, i as u8, id);
                n += 1;
                continue;
            }
            let mut nd = f.nir.nodes[id as usize];
            for s in 0..3 {
                nd.src[s] = lane(&own[..n], nd.src[s], i as u8);
            }
            let c = f.nir.insert_before(k, nd)?;
            f.origin[c as usize] = f.origin[id as usize];
            k += 1;
            own[n] = (id, i as u8, c);
            n += 1;
        }
    }
    /* each lane of the colour reads its own node */
    if let Some(c) = f.colour.as_mut() {
        for (i, v) in c.iter_mut().enumerate() {
            if let Val::Lane(m, 0) = *v {
                if let Some(e) = own[..n].iter().find(|e| e.0 == m && e.1 == i as u8) {
                    *v = Val::Lane(e.2, 0);
                }
            }
        }
    }
    Ok(())
}

/// "Propagate constants up multiplication chains" (nir_opt_algebraic.py:
/// 2394, `fmul(fmul(a, b), #c)` with the inner product read once and
/// neither `a` nor `b` a constant: `fmul(fmul(a, c), b)`, `a` the inner
/// product's first operand) on a lit colour ([`lit_taps`]) once its lanes
/// are paired ([`vectorize16`]): the two dots' z products of a normalised
/// vector, `fmul(fmul(n.z, rsq), (H.z, L.z))` once the pairing made them one
/// pair and the inner product read once (deqp_glbump_height: `FMA.v2f16
/// r0, r0^.h00, u3.w0, 0x0.neg`, then `FMA.v2f16 r0, r0^, r2^.h00, 0x0.neg`).
/// The two nodes are rewritten where they stand.
pub(super) fn lit_chain16(f: &mut Fs<'_>) {
    let half = |v: Val| match v {
        Val::Lane(n, 0) => Some(Val::Pair(n, Swz::H00)),
        Val::Lane(n, 1) => Some(Val::Pair(n, Swz::H11)),
        _ => None,
    };
    for k in 0..f.nir.len {
        let x = f.nir.order[k];
        let NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 2, src } = f.nir.nodes[x as usize] else {
            continue;
        };
        let (Val::Pair(i, Swz::H00), c @ Val::Const(_)) = (src[0], src[1]) else { continue };
        let NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, src: [a, b, _] } = f.nir.nodes[i as usize] else {
            continue;
        };
        if f.nir.uses(i).any(|(u, _)| u != x) || f.nir.uses(i).count() != 1 {
            continue;
        }
        let (Some(pa), Some(pb)) = (half(a), half(b)) else { continue };
        f.nir.nodes[i as usize] = NirNode { kind: Kind::Alu(Alu::Fmul), src: [pa, c, Val::Undef], bits: 16, width: 2 };
        f.nir.nodes[x as usize].src = [Val::Pair(i, Swz::H01), pb, Val::Undef];
    }
}
