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
//! The head of a kept loop ([`vs_kept_head`]).

use super::*;

/// The head test of kept loop `s` on mask `c` (`if (c) {} else break;`):
/// `opt_if_simplification` swaps the sides under `inot(c)`, the inverse
/// compare (nir_opt_algebraic.py: `inot(ilt(a, b))` is `ige(a, b)`), and
/// the pass counter's `count - 1`, its compare with 0, is OR-ed into it
/// ([`vs_kept_begin`]). The `if`'s then side is the `break`, its else side
/// empty; the rest of the body follows in the join, as the fragment walk's
/// `walk_if` builds the head of a kept loop.
pub(super) fn vs_kept_head(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    c: Val,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> Result<(), MaliError> {
    let Val::Lane(n, 0) = c else { return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex }) };
    let nd = vs.nodes[n as usize];
    let inv = match nd.kind {
        Kind::Alu(Alu::Icmp(Cmpf::Lt)) => Alu::Icmp(Cmpf::Ge),
        Kind::Alu(Alu::Icmp(Cmpf::Ge)) => Alu::Icmp(Cmpf::Lt),
        Kind::Alu(Alu::Icmp(Cmpf::Eq)) => Alu::Icmp(Cmpf::Ne),
        Kind::Alu(Alu::Icmp(Cmpf::Ne)) => Alu::Icmp(Cmpf::Eq),
        /* a float counter's `ndx < uf_one`: `inot(flt(a, b))` is
         * `fge(a, b)` (nir_opt_algebraic.py), `FCMP_OR.f32.ge.m1`
         * (deqp_loops_vs_float_uni) or at 16 bits `FCMP_OR.v2f16.ge.m1`;
         * the cap's compare is OR-ed in by its own `LSHIFT_OR`, as the
         * fragment walk's float tests */
        Kind::Alu(Alu::Fcmp(Cmpf::Lt)) => Alu::Fcmp(Cmpf::Ge),
        /* an unsigned or other float test has no vertex reference */
        _ => return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex }),
    };
    /* a 16-bit test (the fp16 counter's, [`vs_kept_cmp16`]) stays one:
     * `FCMP_OR.v2f16.ge.m1`, its mask OR-ed with the cap's as `.h0` */
    let test = if nd.bits == 16 {
        let u = Val::Undef;
        Val::Lane(
            vs.push_node(NirNode { kind: Kind::Alu(inv), src: [nd.src[0], nd.src[1], u], bits: 16, width: 1 })?,
            0,
        )
    } else {
        vs.alu(inv, nd.src[0], nd.src[1], Val::Undef)?
    };
    let next = vs.alu(Alu::Iadd, Val::Lane(s.cap_phi, 0), Val::Const(u32::MAX), Val::Undef)?;
    let stop = vs.alu(Alu::Icmp(Cmpf::Lt), next, Val::Const(0), Val::Undef)?;
    let cond = vs.alu(Alu::Ior, test, stop, Val::Undef)?;
    s.next = next;
    /* the cap's values, which `bi_iterator_schedule`'s transcription looks
     * through as Mesa's block has none of them ([`Nir::cap_head`]) */
    for v in [Val::Lane(s.cap_phi, 0), next, stop] {
        if let (Val::Lane(n, _), Some(slot)) = (v, vs.cap_head.get_mut(usize::from(vs.ncap_head))) {
            *slot = n;
            vs.ncap_head += 1;
        }
    }
    let before = vs.cur;
    let then_first = vs.new_block(before)?;
    let else_first = vs.new_block(before)?;
    let after = vs.new_block(before)?;
    vs.cur = after;
    s.brk = then_first;
    s.brk_locals = *locals;
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.ifs[vs.nifs] = IfRegion {
        cond,
        before,
        then_first,
        then_last: then_first,
        else_first,
        else_last: else_first,
        after,
        live: true,
        guard: false,
        brk: Some(s.lp),
        seq,
        single: false,
        inot: false,
    };
    vs.nifs += 1;
    Ok(())
}
