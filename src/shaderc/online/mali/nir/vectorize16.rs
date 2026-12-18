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
//! The 16-bit vectorisation ([`vs_vectorize16`]).

use super::*;

/// `nir_opt_vectorize` (bifrost_nir.c, `bi_vectorize_filter`: two lanes at
/// 16 bits) on the two fp16 values `x` and `y` of a join: two scalar
/// `fadd`s of the two halves of one fp16 uniform word, each with a
/// constant (dEQP's `abs(a.x - b.x)` and `abs(a.y - b.y)` of an assigned
/// value), are one two-lane `fadd` of the word and the constants' pair,
/// which stands where the later of the two stood (deqp_vsuniarr_mat4:
/// `FADD_IMM.v2f16 r0, u5.w1, #0x467B3E8F` then `FMAX.v2f16 r0,
/// r0^.abs.h00, r0^.abs.h11`). Any other pair is returned as it is.
pub(super) fn vs_vectorize16(vs: &mut Nir<'_>, x: Val, y: Val) -> Result<(Val, Val), MaliError> {
    let u = Val::Undef;
    /* (the `fadd`, the node its lane is of, the lane, the constant, and for
     * a struct member's word narrowed alone its narrowing and its load) */
    let part = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(id, 0) => match vs.nodes[id as usize] {
            NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(n, c), Val::Const(k), _], bits: 16, width: 1 }
                if (matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })
                    || vs_is_member16(vs, n) && vs.nodes[n as usize].width == 2
                    || vs_is_tex16(vs, n))
                    && k <= 0xffff =>
            {
                Some((id, n, c, k, None))
            }
            /* a lane of the member's rebuilt 16-bit vector
             * ([`vs_member_lane16`]): the narrowing under it */
            NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(v, l), Val::Const(k), _], bits: 16, width: 1 }
                if k <= 0xffff && l < 2 && matches!(vs.nodes[v as usize].kind, Kind::Alu(Alu::Vec2)) =>
            {
                match vs.nodes[v as usize] {
                    NirNode { kind: Kind::Alu(Alu::Vec2), src: [a, b, Val::Undef], bits: 16, width: 2 } => {
                        match if l == 0 { a } else { b } {
                            Val::Lane(n, 0) => match vs.nodes[n as usize] {
                                NirNode {
                                    kind: Kind::Alu(Alu::F2f16),
                                    src: [Val::Lane(w, c), Val::Undef, Val::Undef],
                                    bits: 16,
                                    width: 1,
                                } if vs_is_member32(vs, Val::Lane(w, c), false) => Some((id, w, c, k, Some(n))),
                                _ => None,
                            },
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(n, 0), Val::Const(k), _], bits: 16, width: 1 }
                if k <= 0xffff =>
            {
                match vs.nodes[n as usize] {
                    NirNode {
                        kind: Kind::Alu(Alu::F2f16),
                        src: [Val::Lane(w, c), Val::Undef, Val::Undef],
                        bits: 16,
                        width: 1,
                    } if vs_is_member32(vs, Val::Lane(w, c), false) => Some((id, w, c, k, Some(n))),
                    _ => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    let (Some((ix, n, a, ka, sa)), Some((iy, m, b, kb, sb))) = (part(vs, x), part(vs, y)) else { return Ok((x, y)) };
    if n != m || a / 2 != b / 2 || a == b {
        return Ok((x, y));
    }
    let lo = a & !1;
    let n0 = vs.n;
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let (klo, khi) = if a < b { (ka, kb) } else { (kb, ka) };
    /* two words of one mediump struct member, each narrowed alone until
     * the block's loads are known ([`pair_narrowings`]): the `vec2` of the
     * two halves, which is the narrowed pair itself when the two words are
     * one aligned pair ([`pair_vec2`]; deqp_intvalvs_fv_sia6: `MKVEC.v2i16
     * r0, r0^.h1, r2.h0` of `m1.x` and `m1.y`, then `FADD_IMM.v2f16 r0,
     * r0^, #0xBA143D66`, and `FADD_IMM.v2f16 r1, r1^, #0x48C9C7F6` of the
     * next struct's, whose words are aligned) */
    if let (Some(na), Some(nb)) = (sa, sb) {
        let (nlo, nhi) = if a < b { (na, nb) } else { (nb, na) };
        let vec =
            NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(nlo, 0), Val::Lane(nhi, 0), u], bits: 16, width: 2 };
        let (Some(px), Some(py)) = (at(vs, ix), at(vs, iy)) else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        /* the member is narrowed whole where it is first read (`f2fmp` of
         * the vector), so the pair stands after the last of its
         * narrowings, the pairs of one member in lane order */
        let mut k = px.max(py) + 1;
        for j in 0..vs.len {
            let o = vs.order[j];
            let nd = vs.nodes[o as usize];
            let narrowing = matches!(nd, NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(w, _), ..], bits: 16, width: 1 } if w == n);
            let earlier = matches!(nd, NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Lane(v, 0), ..], bits: 16, width: 2 }
                if matches!(vs.nodes[v as usize], NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(p, 0), ..], .. }
                    if matches!(vs.nodes[p as usize], NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(w, c), ..], .. } if w == n && c < lo)));
            if narrowing || earlier {
                k = k.max(j + 1);
            }
        }
        let v = match vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == vec) {
            Some(v) => v,
            None if k < vs.len => vs.insert_before(k, vec)?,
            None => vs.push_node(vec)?,
        };
        let nd = NirNode {
            kind: Kind::Alu(Alu::Fadd),
            src: [Val::Lane(v, 0), Val::Const(klo | (khi << 16)), u],
            bits: 16,
            width: 2,
        };
        let f = match vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == nd) {
            Some(f) => f,
            None => {
                let k = at(vs, v).ok_or(MaliError::Defect(Defect::IrIndex))? + 1;
                if k < vs.len {
                    vs.insert_before(k, nd)?
                } else {
                    vs.push_node(nd)?
                }
            }
        };
        /* a pair made at an earlier join of the product stands after the
         * narrowings the walk made since, unless a node between reads it
         * (an earlier statement's join of the same pair, which a statement
         * chain's model makes again at each statement: `uniform_api.random.3`
         * at its 32nd, nir/model_mixed.rs `vs_model_mixed`) */
        if let (Some(pv), Some(pf)) = (at(vs, v), at(vs, f)) {
            let k = k.min(vs.len);
            let reads_f = |o: u16| {
                vs.nodes[o as usize].src.iter().any(|s| matches!(*s, Val::Lane(x, _) | Val::Pair(x, _) if x == f))
            };
            let read = vs.order[(pf + 1).min(k)..k].iter().any(|&o| reads_f(o));
            if pf == pv + 1 && pf + 1 < k && !read {
                vs.order[pv..k].rotate_left(2);
            }
        }
        return Ok((Val::Lane(f, a - lo), Val::Lane(f, b - lo)));
    }
    if sa.is_some() || sb.is_some() {
        return Ok((x, y));
    }
    /* a mediump matrix member's narrowed pair is one register whole
     * (`FADD_IMM.v2f16 r0, r0^, #0xC666C898`, deqp_vsuniarr_unused_mat2) */
    let word = if vs_is_member16(vs, n) {
        Val::Pair(n, Swz::H01)
    } else {
        vs_pair16(vs, Val::Lane(n, lo), Val::Lane(n, lo + 1))?
    };
    /* the word's own load, when this made it: beside the uniform's (a
     * load moves to its first reader, [`opt_move`]) */
    if let Val::Lane(w, _) | Val::Pair(w, _) = word {
        if usize::from(w) >= n0 && vs.order[vs.len - 1] == w {
            if let Some(pn) = vs.order[..vs.len].iter().position(|&o| o == n) {
                vs.order[pn + 1..vs.len].rotate_right(1);
            }
        }
    }
    let nd = NirNode { kind: Kind::Alu(Alu::Fadd), src: [word, Val::Const(klo | (khi << 16)), u], bits: 16, width: 2 };
    let v = match vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == nd) {
        Some(v) => v,
        None => {
            let (Some(px), Some(py)) = (at(vs, ix), at(vs, iy)) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let k = px.max(py) + 1;
            if k < vs.len {
                vs.insert_before(k, nd)?
            } else {
                vs.push_node(nd)?
            }
        }
    };
    Ok((Val::Lane(v, a - lo), Val::Lane(v, b - lo)))
}
