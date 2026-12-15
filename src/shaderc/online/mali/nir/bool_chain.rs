// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The order of a vertex bool chain's last two masks before the `iand`
//! that joins them ([`keep_inot_order`]).

use super::*;

/// An `inot` and a 32-bit compare that one 32-bit `iand` reads, both
/// right before it, stand in the order the walk made them.
///
/// `nir_move_comparisons` takes an `inot` as a comparison
/// (`nir_alu_instr_is_comparison`, nir.c:3313) and runs twice on a vertex
/// shader (bifrost_nir.c:381 and the link's run). Two comparisons whose
/// first user is the same instruction swap at each run (nir_opt_move.c:
/// the later one is already in place and keeps its index, the earlier one
/// lands between), so after both runs they stand in their original order,
/// the order of the statements they come from. The vertex walk moves the
/// compares and then the `inot`s once each, which puts every `inot` after
/// the compare beside it; that is Mesa's order only when the compare's
/// statement comes first (deqp_vsuarr_init_multi: the `ivec3 ==` chain,
/// then the `bvec2 == false`s' `inot`). When the `inot`'s statement comes
/// first, Mesa keeps it first (deqp_intvalvs_rnd2, uniform_api.random.2:
/// `compare_bvec2(.., false)`'s `LSHIFT_OR.i32 .. .not`, then
/// `compare_ivec3(.., 0)`'s `ICMP_OR.u32.eq`, then `LSHIFT_AND.i32`).
/// The walk makes its nodes in statement order, so a node's index is that
/// order.
pub(super) fn keep_inot_order(vs: &mut Nir<'_>) {
    let mut k = 2;
    while k < vs.len {
        let (a, b, u) = (vs.order[k - 2], vs.order[k - 1], vs.order[k]);
        k += 1;
        let and = vs.nodes[u as usize];
        if and.kind != Kind::Alu(Alu::Iand) || and.bits != 32 {
            continue;
        }
        let read = |x: u16| {
            (and.src[0] == Val::Lane(x, 0) || and.src[1] == Val::Lane(x, 0)) && vs.uses(x).all(|(r, _)| r == u)
        };
        let cmp32 = |x: u16| {
            matches!(
                vs.nodes[x as usize],
                NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_)), bits: 32, .. }
            )
        };
        let inot = |x: u16| matches!(vs.nodes[x as usize], NirNode { kind: Kind::Alu(Alu::Inot), bits: 32, .. });
        if cmp32(a) && inot(b) && b < a && read(a) && read(b) {
            vs.order.swap(k - 3, k - 2);
        }
    }
}
