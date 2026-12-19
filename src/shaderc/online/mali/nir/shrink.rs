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
//! `nir_opt_shrink_vectors` for the loads ([`shrink`]).

use super::*;

/// `nir_opt_shrink_vectors` for the loads: the lanes up to the highest one
/// read.
pub(super) fn shrink(vs: &mut Nir<'_>, m: &Module<'_>) -> Result<(), MaliError> {
    super::cmp16::shrink_cmp16(vs);
    /* a two-lane 16-bit product by a constant of another such product or
     * of an attribute's narrowed pair ([`vs_fmul16_input`]) whose high lane
     * nothing reads is the product of the low lane alone (`FMA.v2f16 r3,
     * r3^.h00, u3.w0, 0x0.neg`): a chain's last products once only its low
     * lane is read (deqp_loops2_vs_inv_lowp_loop_1: `value *= 1.1` six
     * times, `v_unrelated = value` in the third pass and `value.xyz` after
     * the loop: the z, w pair's last three products). Last first, so that
     * a shrunk product frees the high lane of the one it reads */
    for k in (0..vs.len).rev() {
        let id = vs.order[k];
        let NirNode { kind: Kind::Alu(Alu::Fmul), src: [Val::Lane(x, 0), c @ Val::Const(_), _], bits: 16, width: 2 } =
            vs.nodes[id as usize]
        else {
            continue;
        };
        let chain = match vs.nodes[x as usize] {
            NirNode { kind: Kind::Alu(Alu::Fmul), src: [_, Val::Const(_), _], bits: 16, width: 2 } => true,
            NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(n, _), ..], bits: 16, width: 2 } => {
                matches!(vs.nodes[n as usize].kind, Kind::Input { .. })
            }
            _ => false,
        };
        let high = vs.uses(id).any(|(u, s)| {
            let un = vs.nodes[u as usize];
            match un.src[s] {
                Val::Lane(_, 0) => un.bits == 16 && un.width == 2 && matches!(un.kind, Kind::Alu(_)),
                Val::Pair(_, Swz::H00) => false,
                _ => true,
            }
        });
        if chain && !high && vs.uses(id).next().is_some() {
            vs.nodes[id as usize].width = 1;
            vs.nodes[id as usize].src = [Val::Lane(x, 0), c, Val::Undef];
        }
    }
    for k in 0..vs.len {
        let id = vs.order[k];
        let mut top = 0u8;
        let input = matches!(vs.nodes[id as usize].kind, Kind::Input { .. });
        for (u, s) in vs.uses(id) {
            let un = vs.nodes[u as usize];
            match un.src[s] {
                /* an attribute lane narrowed alone is lane `c` of the
                 * `f2fmp` of the whole vector's aligned pair, shrunk only
                 * after the load was (deqp_posvary_fract_mediump_vec3:
                 * `a_in0.zxy` narrowed, `FADD.f32 r1.h0, r2^` of z, the
                 * load `.v4`) */
                Val::Lane(_, c)
                    if input
                        && un.kind == Kind::Alu(Alu::F2f16)
                        && un.bits == 16
                        && un.width == 1
                        && un.src[2] != SCALAR_F2F16 =>
                {
                    top = top.max((c | 1) + 1)
                }
                Val::Lane(_, c) => top = top.max(c + 1),
                /* a 16-bit node's first word ([`vs_pair16`]) */
                Val::Pair(_, Swz::H00) => top = top.max(1),
                Val::Pair(..) => top = top.max(2),
                _ => {}
            }
        }
        let nd = &mut vs.nodes[id as usize];
        match nd.kind {
            Kind::Input { loc, comps } => {
                nd.kind = Kind::Input { loc, comps: top.min(comps) };
                vs.prods |= 1 << Prod::AttrLane as u32;
            }
            Kind::Uniform { dword, comps } => {
                let (u, total) = uniform_of_stage(m, dword, true)?;
                let p = match total {
                    _ if matrix_cols(u.gl_type).is_some() => Prod::UniformMat4Column,
                    _ if u.array_len > 1 => Prod::UniformVec4,
                    1 => Prod::UniformFloat,
                    2 => Prod::UniformVec2,
                    3 => Prod::UniformVec3,
                    4 => Prod::UniformVec4,
                    _ => Prod::UniformMat4Column,
                };
                vs.prods |= 1 << p as u32;
                if top < comps {
                    vs.prods |= 1 << Prod::UniformShrunk as u32;
                }
                vs.nodes[id as usize].kind = Kind::Uniform { dword, comps: top };
            }
            _ => {}
        }
    }
    Ok(())
}
