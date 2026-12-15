// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP's `isOk` of the `swizzles.vector_swizzles.mediump_ivecN_*_vertex`
//! cases, `ivecN(floor(a + 0.5)) == b` of a varying `a` and an int-vector
//! uniform `b` (plan #494 item fix-swz-floor, cause U1;
//! tests/mali_deqp_swz_ivec.rs).

use super::*;

/// `floor` of a computed fp16 lane that is a sum (`floor(a + 0.5)`): Mesa's
/// `FROUND.v2f16.rtn` of the sum's pair (deqp_swz_ivec_*: `FADD.v2f16`
/// of the varying's narrowed pair and the constant, then
/// `FROUND.v2f16.rtn`), as `floor` of a quotient is.
pub(super) fn floor_of_sum(f: &Fs<'_>, x: Val) -> bool {
    matches!(f.alu_of(x), Some((Alu::Fadd, _)))
}

/// Live node `k`, a 16-bit `ffloor`, is a lane of the `isOk` harness's
/// `ivecN(floor(a + 0.5))` in a [`bool_colour`] shader: the floor of a sum
/// ([`floor_of_sum`]) read only by its `f2i32` (Mesa's `FROUND.v2f16.rtn`,
/// then `F16_TO_S32.rtz` a lane before the `ICMP` chain).
pub(super) fn floor16(f: &Fs<'_>, k: usize) -> bool {
    let nd = f.nir.nodes[k];
    if nd.kind != Kind::Alu(Alu::Ffloor) || nd.bits != 16 || !floor_of_sum(f, nd.src[0]) {
        return false;
    }
    let live = |j: usize| f.live[j / 64] >> (j % 64) & 1 != 0;
    let mut readers = (0..f.nir.n).filter(|&j| live(j)).filter(|&j| {
        let r = f.nir.nodes[j];
        matches!(r.kind, Kind::Alu(_)) && r.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n as usize == k))
    });
    readers.clone().next().is_some()
        && readers.all(|j| matches!(f.nir.nodes[j], NirNode { kind: Kind::Alu(Alu::F2i32), bits: 32, .. }))
}
