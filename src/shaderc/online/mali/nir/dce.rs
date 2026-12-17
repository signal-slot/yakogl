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
//! Dead code elimination ([`dce`], [`variant_dce`]).

use super::*;

/// The two 32-bit compares of a lane write's mask `vec2`
/// ([`vs_pair_bcsel16`]) into a vec3 or vec4 right before it, the higher
/// lane's first, as Mesa's NIR has them (deqp_vsloop4_idx_vec3_dl_direct:
/// `ieq_pan %12, 1`, then `ieq_pan %12, 0`, their `i2i16`s, `vec2 %17,
/// %18`; _vec4_dl_static: `ieq 1`, `ieq 0`, then `ieq 3`, `ieq 2`). A
/// vec2's stay lower lane first (_vec2_dl_static: `ieq 0`, `ieq 1`): the
/// write is a vec3 or vec4 when another lane's equality compare of the same
/// index stands in the program. A compare another node reads stays where
/// it is.
pub(super) fn vs_mask_compares(vs: &mut Nir<'_>) {
    let mut k = 0;
    while k < vs.len {
        let id = vs.order[k];
        let nd = vs.nodes[id as usize];
        k += 1;
        let (Val::Lane(lo, 0), Val::Lane(hi, 0)) = (nd.src[0], nd.src[1]) else { continue };
        if nd.kind != Kind::Alu(Alu::Vec2)
            || nd.bits != 16
            || lo == hi
            || !vs_is_icmp32(vs, nd.src[0])
            || !vs_is_icmp32(vs, nd.src[1])
            || [lo, hi].iter().any(|&c| vs.uses(c).any(|(u, _)| u != id))
        {
            continue;
        }
        let index = vs.nodes[lo as usize].src[0];
        let wide = vs.order[..vs.len].iter().any(|&o| {
            o != lo
                && o != hi
                && vs_is_icmp32(vs, Val::Lane(o, 0))
                && matches!(vs.nodes[o as usize], NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), src: [i, Val::Const(_), _], .. } if i == index)
        });
        if !wide {
            continue;
        }
        let at = |vs: &Nir<'_>, c: u16| vs.order[..vs.len].iter().position(|&o| o == c);
        let (Some(pl), Some(ph)) = (at(vs, lo), at(vs, hi)) else { continue };
        /* the nodes from the earlier compare to the `vec2`, the two
         * compares taken out and put last, `hi` first */
        let start = pl.min(ph);
        let end = k - 1;
        let mut w = start;
        for q in start..end {
            let o = vs.order[q];
            if o != lo && o != hi {
                vs.order[w] = o;
                w += 1;
            }
        }
        vs.order[w] = hi;
        vs.order[w + 1] = lo;
    }
}

/// `nir_opt_dce`: what no store needs leaves the order. With `only` the
/// stores of one IDVS variant are the roots (bifrost_compile.c:4374-4399):
/// 0 the position's and the point size's, 1 the varyings'; `live` says
/// what stays.
pub fn dce(vs: &mut Nir<'_>, only: Option<u8>) {
    for l in vs.live.iter_mut() {
        *l = false;
    }
    /* an `if`'s condition is read by the `if` (`nir_if::condition` is a
     * use), so it lives as long as the region does */
    for r in vs.ifs[..vs.nifs].iter().filter(|r| r.live) {
        if let Val::Lane(c, _) = r.cond {
            vs.live[c as usize] = true;
        }
    }
    /* in reverse order, again while a loop header's phi made a node of the
     * body (later in the order) live */
    let mut progress = true;
    while progress {
        progress = false;
        for k in (0..vs.len).rev() {
            let id = vs.order[k] as usize;
            let nd = vs.nodes[id];
            let root = match nd.kind {
                Kind::Store { out, .. } | Kind::Lea { out } | Kind::Addr { out, .. } => {
                    only.is_none_or(|o| o == out || (o == 0 && out == 2))
                }
                /* a side effect (`nir_instr_is_dead`: an intrinsic that
                 * cannot be eliminated) */
                Kind::Discard => true,
                _ => false,
            };
            if !(root || vs.live[id]) {
                continue;
            }
            vs.live[id] = true;
            for v in nd.src {
                if let Val::Lane(n, _) | Val::Pair(n, _) = v {
                    if nd.kind == Kind::Phi && !vs.live[n as usize] {
                        progress |= vs.order[k + 1..vs.len].contains(&n);
                    }
                    vs.live[n as usize] = true;
                }
            }
        }
    }
    if only.is_none() {
        let mut j = 0;
        for k in 0..vs.len {
            if vs.live[vs.order[k] as usize] {
                vs.order[j] = vs.order[k];
                j += 1;
            }
        }
        vs.len = j;
    }
}

/// [`dce`] of IDVS variant `out` of a vertex shader with kept loops
/// ([`vs_kept_begin`]): whether the variant keeps them. A loop none of the
/// variant's stores needs (no node of its body, header phi included, is
/// live without the head test's `if`) is dead whole, its `if` with it
/// (`nir_opt_dead_cf`): the variant is one block (gm2_intloop_uniform_vs's
/// varying program, where the loop feeds only the position). A variant
/// that needs one loop and not another has no reference.
pub fn variant_dce(vs: &mut Nir<'_>, out: u8) -> Result<bool, MaliError> {
    /* a [`VsLadder`]'s kept `if`s: the variant keeps them when it needs a
     * node of theirs (a side's or a join's phi); else it is one block, the
     * `if`s dead (`nir_opt_dead_cf`; the position program of
     * deqp_res_runtime_index_vec2_dyn_vs) */
    if vs.nloops == 0 && vs.live_ifs().next().is_some() {
        let saved = vs.ifs;
        for r in vs.ifs[..vs.nifs].iter_mut() {
            r.live = false;
        }
        dce(vs, Some(out));
        vs.ifs = saved;
        let needed = vs.live_ifs().any(|r| {
            vs.order[..vs.len].iter().any(|&id| {
                let b = vs.block[id as usize];
                vs.live[id as usize] && (vs.inside(r, b) || (b == r.after && vs.nodes[id as usize].kind == Kind::Phi))
            })
        });
        if !needed {
            for r in vs.ifs[..vs.nifs].iter_mut() {
                r.live = false;
            }
            dce(vs, Some(out));
            vs.ifs = saved;
            return Ok(false);
        }
        dce(vs, Some(out));
        return Ok(true);
    }
    if vs.nloops == 0 {
        dce(vs, Some(out));
        return Ok(false);
    }
    let saved = vs.ifs;
    for r in vs.ifs[..vs.nifs].iter_mut() {
        r.live = false;
    }
    dce(vs, Some(out));
    vs.ifs = saved;
    let mut kept = 0;
    for r in &vs.loops[..vs.nloops] {
        let inside = |b: u8| b >= r.header && b <= r.latch;
        if vs.order[..vs.len].iter().any(|&id| vs.live[id as usize] && inside(vs.block[id as usize])) {
            kept += 1;
        }
    }
    if kept == 0 {
        return Ok(false);
    }
    if kept != vs.nloops {
        return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
    }
    dce(vs, Some(out));
    Ok(true)
}
