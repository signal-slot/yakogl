// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `inot` of a boolean vector's own `==` reduction beside a zero test
//! in a vertex chain of compares ([`vs_reduction_inot_first`]).

use super::*;

/// The load whose lanes alone `r` joins by `ior`: a `bvecN ==
/// bvecN(false)` as [`vs_reduce`] leaves it, one `ior` chain of the
/// vector's words (Mesa's `lower_reduction` of `ball_iequalN`, each
/// lane's `ieq(x, false)` an `inot`, then nir_opt_algebraic.py:1783 up the
/// `iand` chain). An `ior` the mixed model made of two factors
/// ([`vs_model_mixed`]) joins words of different loads.
fn own_reduction(vs: &Nir<'_>, r: u16) -> Option<u16> {
    let nd = vs.nodes[r as usize];
    if nd.kind != Kind::Alu(Alu::Ior) || nd.bits != 32 {
        return None;
    }
    let mut load = None;
    for s in &nd.src[..2] {
        let Val::Lane(n, _) = *s else { return None };
        let l = match vs.nodes[n as usize].kind {
            Kind::Uniform { .. } => n,
            _ => own_reduction(vs, n)?,
        };
        if load.is_some_and(|x| x != l) {
            return None;
        }
        load = Some(l);
    }
    load
}

/// Where `v`'s node stands.
fn stands(vs: &Nir<'_>, v: Val) -> Option<usize> {
    let Val::Lane(n, _) = v else { return None };
    vs.order[..vs.len].iter().position(|&o| o == n)
}

/// A 32-bit `iand(ieq(x, 0), inot(r))` whose `r` is a boolean vector's own
/// reduction ([`own_reduction`]) made before `x`: the `inot` stands before
/// the `ieq`. Mesa makes that `inot` where the vector's `==` stood, at its
/// statement, far before the `iand`; the `ieq` of the next statement's
/// `ivecN == ivecN(0)` stands right before the `iand`. `nir_opt_move`
/// runs twice with both as comparisons (`nir_alu_instr_is_comparison`,
/// nir.c:3292-3314): the first run brings the `inot` between the `ieq`
/// and the `iand`, the second, which finds the `inot` in place, the `ieq`
/// between the `inot` and the `iand`. So the two keep the order they were
/// made in (measured on Mesa 26.2.1's per-pass NIR of
/// deqp_vsboolchain_rnd2, `NIR_DEBUG=print_vs`: `compare_bvec2` then
/// `compare_ivec3`, `LSHIFT_OR.i32 r3, 0x0, 0x0.b00, r3^.not` then
/// `ICMP_OR.u32.eq.m1` before their `LSHIFT_AND.i32`).
///
/// An `inot` made at the `iand` itself (a scalar `bool == false`, or the
/// `ior` of two factors: `ieq`, `inot`, `iand` in Mesa's NIR before the
/// runs) swaps twice and stays after the `ieq`, where the walk's move of
/// the `inot`s leaves every one of them (deqp_vsuarr_init_multi); this is
/// the case that move does not hold, and it runs after it.
pub(super) fn vs_reduction_inot_first(vs: &mut Nir<'_>) {
    for k in 2..vs.len {
        let (c, i, a) = (vs.order[k - 2], vs.order[k - 1], vs.order[k]);
        let (cn, inn, an) = (vs.nodes[c as usize], vs.nodes[i as usize], vs.nodes[a as usize]);
        if an.kind != Kind::Alu(Alu::Iand)
            || an.bits != 32
            || an.src[0] != Val::Lane(c, 0)
            || an.src[1] != Val::Lane(i, 0)
            || cn.kind != Kind::Alu(Alu::Icmp(Cmpf::Eq))
            || cn.bits != 32
            || cn.src[1] != Val::Const(0)
            || inn.kind != Kind::Alu(Alu::Inot)
            || inn.bits != 32
            || vs.uses(c).any(|(u, _)| u != a)
            || vs.uses(i).any(|(u, _)| u != a)
        {
            continue;
        }
        let Val::Lane(r, _) = inn.src[0] else { continue };
        if own_reduction(vs, r).is_none() {
            continue;
        }
        let (Some(pr), Some(px)) = (stands(vs, inn.src[0]), stands(vs, cn.src[0])) else { continue };
        if pr < px {
            vs.order.swap(k - 2, k - 1);
        }
    }
}
