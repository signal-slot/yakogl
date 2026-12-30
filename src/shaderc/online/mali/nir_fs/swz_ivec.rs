// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The integer-vector check of dEQP's shader library in a mediump fragment
//! shader, `bool isOk (vecN a, ivecN b) { return (ivecN(floor(a + 0.5)) ==
//! b); }` under `vec4(RES, RES, RES, 1.0)`: the fragment shader of every
//! `_vertex` case with an `ivecN` output (swizzles.vector_swizzles.
//! mediump_ivec*_vertex, tests/mali_deqp_d/mali_deqp_swz_ivec.rs). The colour is a
//! colour of booleans ([`super::bool_colour`]) whose 32-bit integer
//! compares read the `f2i32` of an fp16 `floor` of a computed fp16 lane.
//! The route took the `f2i32` already (of a varying's lane narrowed); the
//! `floor` under it is what this file admits to it. Mesa's program
//! (deqp_swz_ivec_ivec2_xy: `V2F32_TO_V2F16`, `FADD_IMM.v2f16 r0, r0^,
//! #0x38003800`, `FROUND.v2f16.rtn r0, r0^`, `F16_TO_S32.rtz` of each half,
//! `ICMP_OR.u32.eq.m1`, `ICMP_AND.u32.eq.m1`, `MUX.v2i16`) is a highp
//! shader's over them ([`super::select_highp`]), the fp16 lanes paired
//! ([`super::vectorize16`]).

use super::*;

/// An fp16 `floor` of one computed fp16 lane (`floor(a + 0.5)`'s, the sum
/// an fp16 node) that only `f2i32`s read: `src` the sources of node `k`.
/// A `floor` another fp16 operation reads, or one of a load's lane, has no
/// reference on this route.
pub(super) fn floor16(f: &Fs<'_>, k: usize, src: [Val; 3]) -> bool {
    let computed = matches!(src[0], Val::Lane(n, _)
        if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 16, width: 1, .. }
            if op != Alu::Ffloor && !op.is_int()));
    let live = |j: usize| f.live[j / 64] >> (j % 64) & 1 != 0;
    let mut readers = (0..f.nir.n).filter(|&j| live(j)).filter(|&j| {
        let nd = f.nir.nodes[j];
        matches!(nd.kind, Kind::Alu(_)) && nd.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n as usize == k))
    });
    computed
        && readers.clone().next().is_some()
        && readers.all(|j| matches!(f.nir.nodes[j], NirNode { kind: Kind::Alu(Alu::F2i32), bits: 32, width: 1, .. }))
}
