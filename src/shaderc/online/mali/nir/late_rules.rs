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
//! The late algebraic rules ([`late_rules`]) and the `bcsel` of `fadd`s.

use super::*;

/// `bifrost_nir_lower_algebraic_late` (bifrost_nir_algebraic.py:31), after
/// the fusion (nir_opt_algebraic_late, bifrost_nir.c:338-358): a product
/// with 2.0 left is `fadd(a, a)`. The rule has no bit size, so a mediump
/// product does the same: a 16-bit node's constant is its half, both lanes
/// of a pair 2.0 when the pair is one half (deqp_fcr4_q_comp_const_mp's
/// `a_coords * 2.0`: Mesa's `FADD.v2f16 r0, r0^, r0^`).
pub(in super::super) fn late_rules(vs: &mut Nir<'_>) {
    for k in 0..vs.len {
        let x = vs.order[k] as usize;
        let nd = vs.nodes[x];
        let two = match nd.bits {
            16 => Val::Const(F16_TWO),
            _ => Val::Const(F32_TWO),
        };
        let two = nd.src[..2].iter().position(|v| *v == two);
        if let (Kind::Alu(Alu::Fmul), Some(k)) = (nd.kind, two) {
            let a = nd.src[1 - k];
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [a, a, Val::Undef], ..nd };
            if x < vs.user_end {
                vs.note(Prod::FmulTwo);
            }
        }
    }
}

/// `bcsel(a, fadd(b, c), fadd(b, d))`, one of the sums used once, is
/// `fadd(b, bcsel(a, c, d))` (nir_opt_algebraic.py:4139-4143, a late rule:
/// "These kinds of sequences can occur after nir_opt_peephole_select").
/// Each `fadd` is matched both ways round, the first sum's order before
/// the second's (nir_search's commutative combinations: the second
/// expression's swap is the higher bit). The new select stands before the
/// `fadd`, which takes the old select's place. Measured:
/// fbload_predlive_fs_coord.stderr's `s = b - a` / `s = a + b`, `%18 =
/// bcsel_pan %17, %13 (fneg a), %3 (a)` then `%19 = fadd %5 (b), %18`.
pub(in super::super) fn bcsel_fadd(vs: &mut Nir<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k] as usize;
        let nd = vs.nodes[x];
        k += 1;
        let (Kind::Alu(Alu::Bcsel), 32, 1) = (nd.kind, nd.bits, nd.width) else { continue };
        let sum = |vs: &Nir<'_>, v: Val| match v {
            Val::Lane(n, 0) => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 32, width: 1 } => Some((n, [src[0], src[1]])),
                _ => None,
            },
            _ => None,
        };
        let (Some((t, ts)), Some((e, es))) = (sum(vs, nd.src[1]), sum(vs, nd.src[2])) else { continue };
        if vs.uses(t).count() != 1 && vs.uses(e).count() != 1 {
            continue;
        }
        let found = (0..4u8).find_map(|comb| {
            let (tb, tc) = if comb & 1 == 0 { (ts[0], ts[1]) } else { (ts[1], ts[0]) };
            let (eb, ed) = if comb & 2 == 0 { (es[0], es[1]) } else { (es[1], es[0]) };
            (tb == eb).then_some((tb, tc, ed))
        });
        let Some((b, c, d)) = found else { continue };
        let sel = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [nd.src[0], c, d], ..nd };
        let n = vs.insert_before(k - 1, sel)?;
        vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [b, Val::Lane(n, 0), Val::Undef], ..nd };
        k += 1;
    }
    Ok(())
}

/// [`bcsel_fadd`] on the one-lane 16-bit nodes of a mediump shader's
/// flattened ladder (nir_fs.rs `guarded16`), as bifrost's late loop runs it
/// (bifrost_nir.c:335-344): each `nir_opt_algebraic_late` call walks the
/// instructions last first (nir_search.c:879-906) and tries a fired rule's
/// users again after the walk (`nir_algebraic_update_automaton`, :617-638,
/// the new instructions themselves not); a fired rule's new select stands
/// before the `fadd` that takes the old select's place (:687-714); the
/// first rule (the then side's sum used once) before the second, each
/// trying the commutative combinations in order. `is_used_once` counts
/// every use still in the program, a dead one's too, until the `nir_opt_dce`
/// after the call; the calls repeat while one makes progress. So a ladder
/// of `acc += u` sums peels one `fadd` a call down to the first that is
/// no sum (cflow_71_deadloop: `%10 = bcsel_pan %9, %3.y, %7` of `2 * u_k.y`
/// and `3 * u_k.y`, then `%11 = fadd %1.y, %10`, docs/notes/mali-control-flow.md).
pub(in super::super) fn bcsel_fadd16(vs: &mut Nir<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    let sum = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 16, width: 1 } => Some((n, [src[0], src[1]])),
            _ => None,
        },
        _ => None,
    };
    let work = scratch.alloc_filled(2 * MAX_NODES, 0u16).map_err(|_| MaliError::OutOfScratch)?;
    loop {
        let mut progress = false;
        let mut nw = 0;
        for k in (0..vs.len).rev() {
            work[nw] = vs.order[k];
            nw += 1;
        }
        let mut next = 0;
        while next < nw {
            let x = work[next] as usize;
            next += 1;
            let nd = vs.nodes[x];
            let (Kind::Alu(Alu::Bcsel), 16, 1) = (nd.kind, nd.bits, nd.width) else { continue };
            let Some(k) = vs.order[..vs.len].iter().position(|&id| id as usize == x) else { continue };
            let (Some((t, ts)), Some((e, es))) = (sum(vs, nd.src[1]), sum(vs, nd.src[2])) else { continue };
            let once = [vs.uses(t).count() == 1, vs.uses(e).count() == 1];
            let found = (0..2).filter(|&r| once[r]).find_map(|_| {
                (0..4u8).find_map(|comb| {
                    let (tb, tc) = if comb & 1 == 0 { (ts[0], ts[1]) } else { (ts[1], ts[0]) };
                    let (eb, ed) = if comb & 2 == 0 { (es[0], es[1]) } else { (es[1], es[0]) };
                    (tb == eb).then_some((tb, tc, ed))
                })
            });
            let Some((b, c, d)) = found else { continue };
            let sel = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [nd.src[0], c, d], ..nd };
            let n = vs.insert_before(k, sel)?;
            vs.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [b, Val::Lane(n, 0), Val::Undef], ..nd };
            progress = true;
            for (id, _) in vs.uses(x as u16) {
                if nw == work.len() {
                    return Err(MaliError::TooManyValues);
                }
                work[nw] = id;
                nw += 1;
            }
        }
        if !progress {
            return Ok(());
        }
        dce(vs, None);
    }
}
