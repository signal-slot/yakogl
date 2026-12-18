// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_vectorize` of the one-word narrowings of mediump struct-member
//! words ([`pair_narrowings`]).

use super::*;

/// `nir_opt_vectorize` of the one-word narrowings of mediump struct-member
/// words ([`vs_is_member32`]) once the block's loads are known
/// ([`select::UboLayout::vs`], its `nir_opt_load_store_vectorize` joins):
/// two `f2f16`s of words of one joined load, in one aligned word pair, in
/// one block, become one two-lane `f2f16` (`V2F32_TO_V2F16`, bi_vectorize_filter
/// gives `f2f16` width 2 before v11), the earlier one's word first, in the
/// earlier one's place; the later word's load moves before it
/// (deqp_unif2_arr_struct_array: `s[0].b[1].a` and `s[0].b[1].b[0].x`,
/// words 6 and 7 of one load). Then [`dce`].
///
/// A mediump matrix member's words are such narrowings too (the walk's
/// `LoadUniform` arm, `member_mat`), so a column pairs by the load pieces
/// alignment cuts and the vectorizer joins, not by column
/// (deqp_vsuniarr2_struct_mat4_arr's `m1[1]` from word 17: word 17 alone,
/// then 18-19, 20-21 across columns 0 and 1, ...). First the 16-bit `vec2`s
/// that rebuild each column's pairs from its narrowings stand together
/// ([`rebuild_together`]).
pub fn pair_narrowings(vs: &mut Nir<'_>, ubo: &select::UboLayout) -> Result<(), MaliError> {
    /* a `vec2` of two one-word narrowings of one matrix member's column:
     * the column's load */
    let rebuilt = |vs: &Nir<'_>, id: u16| -> Option<u16> {
        let NirNode {
            kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(a, 0), Val::Lane(b, 0), Val::Undef], bits: 16, ..
        } = vs.nodes[id as usize]
        else {
            return None;
        };
        let col = |x: u16| match vs.nodes[x as usize] {
            NirNode {
                kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(n, _), Val::Undef, Val::Undef], width: 1, ..
            } if vs.member_mat[n as usize / 64] & (1 << (n % 64)) != 0 => Some(n),
            _ => None,
        };
        col(a).filter(|&n| col(b) == Some(n))
    };
    rebuild_together(vs, &rebuilt);
    let word = |vs: &Nir<'_>, v: Val| -> Option<(u16, u16)> {
        let Val::Lane(n, c) = v else { return None };
        let NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } = vs.nodes[n as usize] else { return None };
        Some((n, ubo.word(dword + u16::from(c))?))
    };
    let narrowing = |vs: &Nir<'_>, id: u16| -> Option<(u16, u16)> {
        match vs.nodes[id as usize] {
            NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, Val::Undef, Val::Undef], bits: 16, width: 1 } => {
                word(vs, v)
            }
            _ => None,
        }
    };
    let mut gone = [0u64; MAX_NODES / 64];
    let is_gone = |g: &[u64; MAX_NODES / 64], n: u16| g[n as usize / 64] & (1 << (n % 64)) != 0;
    let mut k = 0;
    while k < vs.len {
        let a = vs.order[k];
        k += 1;
        let Some((_, wa)) = narrowing(vs, a).filter(|_| !is_gone(&gone, a)) else { continue };
        /* a load of its own holds a member's last words (deqp_intvalvs_fv_sia6:
         * `m1.yzw` of the last struct, `V2F32_TO_V2F16 r3, u11.w1, r3^` of
         * y and z and `FADD.f32 r4.h0, u12.w1, 0x0.neg` of w) */
        let Some(load) = ubo.vectorized(wa).or_else(|| ubo.load_of(wa).filter(|l| l.1 > 1)) else { continue };
        let pair = |w: u16| (w - load.0) / 2;
        let found = (k..vs.len).map(|j| vs.order[j]).find(|&b| {
            !is_gone(&gone, b)
                && vs.block[b as usize] == vs.block[a as usize]
                && narrowing(vs, b)
                    .is_some_and(|(_, wb)| wb != wa && wb >= load.0 && wb < load.0 + load.1 && pair(wb) == pair(wa))
        });
        let Some(b) = found else { continue };
        let Some((nb, _)) = narrowing(vs, b) else { continue };
        let (sa, sb) = (vs.nodes[a as usize].src[0], vs.nodes[b as usize].src[0]);
        vs.nodes[a as usize] = NirNode { kind: Kind::Alu(Alu::F2f16), src: [sa, sb, Val::Undef], bits: 16, width: 2 };
        for x in 0..vs.n {
            for s in vs.nodes[x].src.iter_mut() {
                match *s {
                    Val::Lane(n, 0) if n == b => *s = Val::Lane(a, 1),
                    Val::Pair(n, Swz::H00) if n == b => *s = Val::Pair(a, Swz::H11),
                    _ => {}
                }
            }
        }
        gone[b as usize / 64] |= 1 << (b % 64);
        /* the later word's load stands before the joined narrowing */
        let at = vs.order[..vs.len].iter().position(|&x| x == a);
        let lb = vs.order[..vs.len].iter().position(|&x| x == nb);
        if let (Some(at), Some(lb)) = (at, lb) {
            if lb > at {
                vs.order.copy_within(at..lb, at + 1);
                vs.order[at] = nb;
                k += 1;
            }
        }
    }
    /* a 16-bit `vec2` of one joined narrowing's lanes 0 and 1 is that
     * narrowing (`nir_copy_prop`): no `MKVEC` */
    for v in 0..vs.n {
        let NirNode {
            kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(a, 0), Val::Lane(b, 1), Val::Undef], bits: 16, ..
        } = vs.nodes[v]
        else {
            continue;
        };
        if a != b || vs.nodes[a as usize].kind != Kind::Alu(Alu::F2f16) || vs.nodes[a as usize].width != 2 {
            continue;
        }
        for x in 0..vs.n {
            for s in vs.nodes[x].src.iter_mut() {
                match *s {
                    Val::Lane(n, l) if n as usize == v => *s = Val::Lane(a, l),
                    Val::Pair(n, w) if n as usize == v => *s = Val::Pair(a, w),
                    _ => {}
                }
            }
        }
    }
    /* `nir_opt_vectorize` after the loads are joined: two scalar `fadd`s
     * of a constant that read the two lanes of one joined narrowing are
     * one two-lane `fadd`, where the earlier one stood
     * (deqp_intvalvs_fv_ais8: `compare_float(u_var.m2[1], ..)` and
     * `compare_float(u_var.m2[2], ..)`, two statements: `V2F32_TO_V2F16
     * r2, u8.w1, r2^`, `FADD_IMM.v2f16 r2, r2^, #0x48C9C7F6`) */
    let part = |vs: &Nir<'_>, id: u16| match vs.nodes[id as usize] {
        NirNode {
            kind: Kind::Alu(Alu::Fadd),
            src: [Val::Lane(a, l), Val::Const(k), Val::Undef],
            bits: 16,
            width: 1,
        } if k <= 0xffff
            && l < 2
            && vs.nodes[a as usize].width == 2
            && vs.nodes[a as usize].kind == Kind::Alu(Alu::F2f16)
            && vs_is_member16(vs, a) =>
        {
            Some((a, l, k))
        }
        _ => None,
    };
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k];
        k += 1;
        let Some((a, lx, kx)) = part(vs, x) else { continue };
        let found = (k..vs.len).find(|&j| {
            let y = vs.order[j];
            vs.block[y as usize] == vs.block[x as usize] && part(vs, y).is_some_and(|(b, ly, _)| b == a && ly != lx)
        });
        let Some(j) = found else { continue };
        let y = vs.order[j];
        let Some((_, _, ky)) = part(vs, y) else { continue };
        let (klo, khi) = if lx == 0 { (kx, ky) } else { (ky, kx) };
        vs.nodes[y as usize] = NirNode {
            kind: Kind::Alu(Alu::Fadd),
            src: [Val::Lane(a, 0), Val::Const(klo | (khi << 16)), Val::Undef],
            bits: 16,
            width: 2,
        };
        let ly = 1 - lx;
        for n in 0..vs.n {
            if n == usize::from(y) {
                continue;
            }
            for s in vs.nodes[n].src.iter_mut() {
                match *s {
                    Val::Lane(v, 0) if v == x => *s = Val::Lane(y, lx),
                    Val::Lane(v, 0) if v == y => *s = Val::Lane(y, ly),
                    Val::Pair(v, Swz::H00) if v == x || v == y => {
                        let l = if v == x { lx } else { ly };
                        *s = Val::Pair(y, if l == 0 { Swz::H00 } else { Swz::H11 });
                    }
                    _ => {}
                }
            }
        }
        /* the pair stands right after the earlier one
         * (nir_opt_vectorize.c:560, `nir_after_instr(&alu1->instr)`),
         * before what read either: the earlier one's readers stand after
         * it already, the later one's after the later one */
        vs.order.copy_within(k..j, k + 1);
        vs.order[k] = y;
    }
    dce(vs, None);
    abs_pairs_together(vs);
    Ok(())
}

/// The rebuilt pairs of one member load's lanes ([`vs_member_lane16`]'s
/// `vec2`s) that only `fabs`es read, the member's lanes checked against
/// 0.0 (`compare_vec4(u.m, vec4(0.0))`), stand together in lane order,
/// each with its `fabs`es, where the first stood: Mesa's `fabs` of each
/// lane is the inlined function body's, before the product whose `fmax`
/// joins them (deqp_c1_ffu1_initial_multi_nested_both's vertex shader:
/// `MKVEC.v2i16` of `x, y` and of `z, w`, then the `FMAX.v2f16`s; the
/// walk makes a lane's `fabs` at its join).
fn abs_pairs_together(vs: &mut Nir<'_>) {
    /* (the load, its lane) a narrowed lane reads */
    let lane = |vs: &Nir<'_>, v: Val| -> Option<(u16, u8)> {
        let Val::Lane(a, l) = v else { return None };
        let NirNode { kind: Kind::Alu(Alu::F2f16), src, bits: 16, width, .. } = vs.nodes[a as usize] else {
            return None;
        };
        if l >= width {
            return None;
        }
        match src[usize::from(l)] {
            Val::Lane(u, c) if matches!(vs.nodes[u as usize].kind, Kind::Uniform { .. }) => Some((u, c)),
            _ => None,
        }
    };
    let pos = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    /* a pair of lanes `c, c + 1` of one load that only `fabs`es read */
    let group = |vs: &Nir<'_>, id: u16| -> Option<(u16, u8)> {
        let NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 } = vs.nodes[id as usize]
        else {
            return None;
        };
        let ((u, c), (w, d)) = (lane(vs, p)?, lane(vs, q)?);
        let abs =
            |o: u16| matches!(vs.nodes[o as usize], NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, .. });
        let mut readers = vs.uses(id).map(|(r, _)| r).filter(|&r| pos(vs, r).is_some()).peekable();
        (u == w && d == c + 1 && readers.peek().is_some() && readers.all(abs)).then_some((u, c))
    };
    let mut k = 0;
    while k < vs.len {
        let first = vs.order[k];
        k += 1;
        let Some((u, _)) = group(vs, first) else { continue };
        /* the load's pairs, in lane order, each with its `fabs`es */
        let mut pairs = [(0u8, 0u16); 4];
        let mut np = 0;
        for &o in &vs.order[k - 1..vs.len] {
            if let Some((_, c)) = group(vs, o).filter(|g| g.0 == u) {
                if np < pairs.len() {
                    pairs[np] = (c, o);
                    np += 1;
                }
            }
        }
        if np < 2 {
            continue;
        }
        pairs[..np].sort_unstable();
        let mut seq = [0u16; 16];
        let mut ns = 0;
        for &(_, v) in &pairs[..np] {
            if ns < seq.len() {
                seq[ns] = v;
                ns += 1;
            }
            for &o in &vs.order[..vs.len] {
                let nd = vs.nodes[o as usize];
                let reads = matches!(nd.src[0], Val::Lane(m, _) if m == v);
                if reads && nd.kind == Kind::Alu(Alu::Fabs) && ns < seq.len() {
                    seq[ns] = o;
                    ns += 1;
                }
            }
        }
        let seq = &seq[..ns];
        /* where the first stood; every value they read stands before */
        let at = k - 1;
        let moved = |o: u16| seq.contains(&o);
        let ok = seq.iter().all(|&o| {
            vs.nodes[o as usize].src.iter().all(|v| match *v {
                Val::Lane(m, _) | Val::Pair(m, _) if !moved(m) => pos(vs, m).is_none_or(|p| p < at),
                _ => true,
            })
        });
        if !ok {
            continue;
        }
        /* each up to its place, the others keeping their order */
        for (i, &o) in seq.iter().enumerate() {
            if let Some(p) = vs.order[at + i..vs.len].iter().position(|&x| x == o) {
                vs.order[at + i..=at + i + p].rotate_right(1);
            }
        }
        k = at + ns;
    }
}
