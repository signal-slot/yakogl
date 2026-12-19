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
//! The fp32 walk's the dot products and the reductions `any` and `all` ([`super::vs_alu32`]).

use super::super::*;
use super::Lane32;

/// Lane `q.l` of the operation; None where it is a fold of constants
/// ([`super::fold32`]) or has no form.
pub(super) fn vs_dot32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    q: &Lane32<'_>,
) -> Result<Option<Val>, MaliError> {
    let Lane32 { id, a, s, l, .. } = *q;
    Ok(Some(match a {
        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 if l == 0 => {
            vs.note(Prod::Dot);
            let n = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                _ => 4,
            };
            /* the dot product of two negated vectors is that
             * of the vectors (`fdot(fneg(a), fneg(b))`,
             * nir_opt_algebraic.py:4237-4239; `normalize` of
             * a select of negations, [`vs_join`]:
             * gm2_cf_earlyret_vs's `FMA.f32 r1, r2, r2,
             * 0x0.neg` of the select) */
            let unneg = |v: Val| match v {
                Val::Lane(id, 0) if vs.is_alu(v, Alu::Fneg) => Some(vs.nodes[id as usize].src[0]),
                _ => None,
            };
            let (mut la, mut lb) = ([Val::Undef; 4], [Val::Undef; 4]);
            for i in 0..n {
                (la[i], lb[i]) = (lane(w, s[0], i), lane(w, s[1], i));
            }
            if (0..n).all(|i| unneg(la[i]).is_some() && unneg(lb[i]).is_some()) {
                for i in 0..n {
                    (la[i], lb[i]) = (unneg(la[i]).unwrap_or(la[i]), unneg(lb[i]).unwrap_or(lb[i]));
                }
            }
            let swap: [bool; 4] = core::array::from_fn(|i| i < n && unneg(la[i]).is_none() && unneg(lb[i]).is_some());
            let (va, vb) = (|i: usize| la[i], |i: usize| lb[i]);
            if let Some(c) = const_dot(n, va, vb)? {
                vs.note_user(Prod::Folded);
                c
            } else if (0..n).all(|i| lb[i] == Val::Const(F32_ONE) && vs_is_f16(vs, la[i]))
                && vs_class_of(vs, m, ValueId(id.0))? == Prec::Medium
            {
                /* a mediump `dot(v, vec3(1.0))` of fp16
                 * lanes: `fdot`'s products by 1.0 dropped,
                 * the sums at 16 bits from the last lane
                 * (deqp_vsloop4_idx_vec3_dl_direct:
                 * `FADD.v2f16 r0, r2.h11, r3^.h00`, then
                 * `FADD.v2f16 r0, r2^.h00, r0^.h00`) */
                let mut acc = la[n - 1];
                for i in (0..n - 1).rev() {
                    acc = Val::Lane(vs_node16w(vs, Alu::Fadd, [la[i], acc, Val::Undef], 1)?, 0);
                }
                acc
            } else if let Some(d) = vs_dot_factored(vs, m, w, &s, n)? {
                d
            } else {
                let mut acc = vs.alu(Alu::Fmul, va(n - 1), vb(n - 1), Val::Undef)?;
                for i in (0..n - 1).rev() {
                    /* each term is an `fmul` before the late
                     * fusion: `fmul(a, fneg(b))` is
                     * `fneg(fmul(b, a))` (nir_opt_algebraic.py
                     * :2387, `a` bound to the fneg's source),
                     * fused as `ffma(fneg(b), a, acc)`, the
                     * negated factor first (gm2_cprod_6's
                     * `dot(n, -eye)`: `FMA.f32 r0, r2^.neg,
                     * r5^, r0^.neg`) */
                    let (p, q) = if swap[i] { (vb(i), va(i)) } else { (va(i), vb(i)) };
                    acc = vs.alu(Alu::Ffma, p, q, acc)?;
                }
                acc
            }
        }
        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 => Val::Undef,
        AluOp::Bany | AluOp::Ball if l == 0 => vs_reduce(vs, m, w, a, s[0])?,
        AluOp::Bany | AluOp::Ball => Val::Undef,
        _ => return Ok(None),
    }))
}
