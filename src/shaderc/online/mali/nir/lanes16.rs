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
//! A lane at 16 bits ([`vs_lane16`]).

use super::*;

/// An fp16 value the vertex walk computed or carried ([`vs_is_f16`]), not
/// an fp16 uniform's lane, whose selects keep their own forms
/// (deqp_t3gap_vsunif_nested_struct_array_dynidx).
pub(super) fn vs_is_f16_value(vs: &Nir<'_>, v: Val) -> bool {
    vs_is_f16(vs, v)
        && !matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. } | Kind::UniformIdx { .. }))
}

/// The 16-bit form of an operand lane of a mediump operation over fp16
/// uniforms ([`vs_uniform16`]): a 16-bit lane itself, an fp16 uniform's
/// lane under the `f2f32` its load gave it (the lane read at 16 bits, the
/// `f2f32` left to [`dce`]), or with `narrow` a 32-bit attribute lane,
/// narrowed (`f2fmp`, `FADD.f32 r0.h0, r0^, 0x0.neg`). None for any other.
pub(super) fn vs_lane16(vs: &Nir<'_>, v: Val, narrow: bool) -> Option<Val> {
    if vs_is_f16(vs, v) {
        return Some(v);
    }
    let Val::Lane(n, c) = v else { return None };
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), src: [s, ..], .. } if vs_is_f16(vs, s) => Some(s),
        NirNode { kind: Kind::Input { .. }, bits: 32, .. } if narrow => Some(Val::Lane(n, c)),
        /* a struct member's fp32 word under a mediump reader
         * ([`vs_is_member32`]), narrowed where read ([`vs_narrow_uniform`]) */
        NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }
            if narrow || vs.member_f16[n as usize / 64] & (1 << (n % 64)) != 0 =>
        {
            Some(Val::Lane(n, c))
        }
        _ => None,
    }
}
