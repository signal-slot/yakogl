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
//! The end of a kept loop ([`vs_kept_end`]).

use super::*;

/// The end of kept loop `s`'s body: the header's phis take the body's last
/// values (the latch's), the exit block follows, entered by the head
/// test's `break` alone, with the locals there. A load or look-up first
/// made in the loop (its node would stand in a block the exit does not
/// follow) has no reference. `split`: the loop has no jumps, so its header
/// has two predecessors ([`vs_split_alu_of_phi`]).
pub(super) fn vs_kept_end(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    split: bool,
    nested: bool,
) -> Result<(), MaliError> {
    if s.next == Val::Undef {
        return Err(MaliError::LoopVertex);
    }
    for id in s.first..vs.n {
        if matches!(vs.nodes[id].kind, Kind::Input { .. } | Kind::VsTex { .. } | Kind::UniformIdx { .. })
            && vs.block[id] != s.pre
        {
            return Err(MaliError::LoopVertex);
        }
    }
    let latch = vs.cur;
    for &(id, l, c) in &s.phis[..s.nphi] {
        if c & VS_PAIR != 0 {
            continue;
        }
        let v = locals[l as usize][c as usize];
        /* a lane the body leaves as it found it (`nir_opt_remove_phis`) */
        if v == Val::Lane(id, 0) || v == Val::Undef {
            return Err(MaliError::LoopVertex);
        }
        vs.nodes[id as usize].src[1] = v;
    }
    vs.nodes[s.cap_phi as usize].src[1] = s.next;
    /* before the pairs' `vec2`s: the split's step stands after the
     * body's last store, as a `for`'s step does, so the `vec2`s go before
     * it (deqp_vsloop3_wh_uni_function_call_inout) */
    if split {
        vs_split_alu_of_phi(vs, s, latch, locals, nested)?;
    }
    /* a pair's `vec2` at the latch, the later pair's first
     * (deqp_loops_vs_for_uni: `MKVEC.v2i16 r1, r3.h1, r0.h0` of `res.zw`
     * before `res.xy`'s, as the fragment walk's `walk_kept_loop`): the
     * pairs in the reverse of their phis' order, a local's pairs by their
     * low half's lane, the last first (`(w, x)` before `(y, z)`:
     * deqp_vsloop3_do_uni_sequence's second loop, `%20 = vec2 %13.y,
     * %14.x` first); a vec3's lone half after the pairs
     * (deqp_vsloop4_idx_vec3_dl_direct: Mesa's `vec2 %25.x, %26`, then
     * `mov %25.y`) */
    let mut latch_order = [(0u16, 0u16, 0u8); 2 * VS_PAIR_LOCALS];
    let mut nlo = 0;
    for &(id, l, c) in s.phis[..s.nphi].iter().rev() {
        if c & VS_PAIR == 0 || c & VS_LONE != 0 {
            continue;
        }
        if nlo == latch_order.len() {
            return Err(MaliError::LoopVertex);
        }
        let mut j = nlo;
        while j > 0 && latch_order[j - 1].1 == l && vs_pair_lanes(latch_order[j - 1].2).0 < vs_pair_lanes(c).0 {
            latch_order[j] = latch_order[j - 1];
            j -= 1;
        }
        latch_order[j] = (id, l, c);
        nlo += 1;
    }
    for &(id, l, c) in s.phis[..s.nphi].iter().filter(|p| p.2 & VS_PAIR != 0 && p.2 & VS_LONE != 0) {
        if nlo == latch_order.len() {
            return Err(MaliError::LoopVertex);
        }
        latch_order[nlo] = (id, l, c);
        nlo += 1;
    }
    for &(id, l, c) in &latch_order[..nlo] {
        let lone = c & VS_LONE != 0;
        let (ca, cb) = vs_pair_lanes(c);
        /* a lane a highp local took from the pair and gave back unchanged
         * (an inlined `inout` parameter, deqp_vsloop3_*_function_call_inout's
         * `coords = coords.yzwx`): `f2f16(f2f32(x))` is `x` for an fp16 `x`
         * (nir_opt_algebraic.py), so the pair takes `x` */
        let unwiden = |v: Val| match v {
            Val::Lane(n, 0) => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, Val::Undef, Val::Undef], bits: 32, width: 1 }
                    if vs_is_f16(vs, x) =>
                {
                    x
                }
                _ => v,
            },
            _ => v,
        };
        if lone {
            let v0 = unwiden(locals[l as usize][ca]);
            if v0 == Val::Lane(id, 0) || !vs_is_f16(vs, v0) {
                return Err(MaliError::LoopVertex);
            }
            /* the high half of a two-lane value: moved to a register of
             * its own, the half zero-extended (deqp_vsloop4_idx_vec3_dl_direct:
             * `U16_TO_U32 r1, r5^.h1` of `coords.yzx * 0.5`'s x) */
            let v0 = match v0 {
                Val::Lane(n, 1) if vs.nodes[n as usize].width == 2 => {
                    let nd = NirNode {
                        kind: Kind::Alu(Alu::Vec2),
                        src: [v0, Val::Const(0), Val::Undef],
                        bits: 16,
                        width: 2,
                    };
                    Val::Lane(vs.push_node(nd)?, 0)
                }
                v => v,
            };
            vs.nodes[id as usize].src[1] = v0;
            continue;
        }
        let (v0, v1) = (unwiden(locals[l as usize][ca]), unwiden(locals[l as usize][cb]));
        let (v0, v1) = vs_pair_bcsel16(vs, v0, v1)?;
        if (v0, v1) == (Val::Lane(id, 0), Val::Lane(id, 1)) || !vs_is_f16(vs, v0) || !vs_is_f16(vs, v1) {
            return Err(MaliError::LoopVertex);
        }
        /* the halves of two arithmetic results ([`vs_alu16_by_source`]'s
         * split of a crossed swizzle): `nir_opt_vectorize` joins the
         * loop's 16-bit phis, so their `vec2` stands at the end of the latch,
         * after the counter's step (Mesa's NIR of
         * deqp_vsloop4_idx_vec3_dl_direct: `iadd %12, 1`, then `vec2 %25.x,
         * %26`) */
        let arith = |v: Val| match v {
            Val::Lane(n, _) => matches!(vs.nodes[n as usize].kind, Kind::Alu(a) if a != Alu::Vec2 && a != Alu::Bcsel),
            _ => false,
        };
        let crossed = matches!((v0, v1), (Val::Lane(a, _), Val::Lane(b, _)) if a != b) && arith(v0) && arith(v1);
        let at = match s.pair_at[..s.npair].iter().find(|p| p.0 == l) {
            Some(p) if !crossed => p.1,
            _ => u16::MAX,
        };
        let len = vs.len;
        vs.nodes[id as usize].src[1] = vs_latch_vec16(vs, v0, v1, usize::from(at))?;
        /* a `vec2` put at `at`: what stands there moves one on, and the
         * next one put there goes after it (the earlier pair's last); in a
         * loop without jumps one put at the end (the body's last store is
         * its last node, a `while (i++ < n)` body:
         * deqp_vsloop3_wh_dyn_sequence, `zw`'s first) is no different. A
         * loop with jumps keeps its latch's order ([`vs_kj_exit`]) */
        if vs.len > len && (usize::from(at) < len || (split && usize::from(at) == len)) {
            for p in s.pair_at[..s.npair].iter_mut().filter(|p| p.1 >= at && p.1 != u16::MAX) {
                p.1 += 1;
            }
        }
    }
    let exit = vs.new_block(s.brk)?;
    vs.cur = exit;
    *locals = s.brk_locals;
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.loops[s.lp as usize] = LoopRegion { pre: s.pre, header: s.header, latch, exit, seq };
    Ok(())
}

/// The inverse of compare mask `c`, a new node (nir_opt_algebraic.py:
/// `inot(ilt(a, b))` is `ige(a, b)`, `inot(flt(a, b))` is `fge(a, b)`): what
/// `opt_if_simplification` leaves of a test whose taken side is empty
/// ([`vs_kept_head`]). An unsigned test or another float one has no vertex
/// reference.
pub(super) fn vs_inverse_test(vs: &mut Nir<'_>, c: Val) -> Result<Val, MaliError> {
    let Val::Lane(n, 0) = c else { return Err(MaliError::LoopVertex) };
    let nd = vs.nodes[n as usize];
    let inv = match nd.kind {
        Kind::Alu(Alu::Icmp(Cmpf::Lt)) => Alu::Icmp(Cmpf::Ge),
        Kind::Alu(Alu::Icmp(Cmpf::Ge)) => Alu::Icmp(Cmpf::Lt),
        Kind::Alu(Alu::Icmp(Cmpf::Eq)) => Alu::Icmp(Cmpf::Ne),
        Kind::Alu(Alu::Icmp(Cmpf::Ne)) => Alu::Icmp(Cmpf::Eq),
        Kind::Alu(Alu::Fcmp(Cmpf::Lt)) if nd.bits == 32 => Alu::Fcmp(Cmpf::Ge),
        _ => return Err(MaliError::LoopVertex),
    };
    if nd.bits != 32 || nd.width != 1 {
        return Err(MaliError::LoopVertex);
    }
    vs.alu(inv, nd.src[0], nd.src[1], Val::Undef)
}

/// The value is a 32-bit integer compare's mask, which a loop's jump may
/// test ([`vs_kj_exit`], [`KjFrame`]).
pub(super) fn vs_is_icmp32(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, 0) if matches!(vs.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. }))
}
