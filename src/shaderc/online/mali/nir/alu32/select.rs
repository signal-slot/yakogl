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
//! The fp32 walk's `bcsel` ([`super::vs_alu32`]).

use super::super::*;
use super::Lane32;

/// Lane `q.l` of the operation; None where it is a fold of constants
/// ([`super::fold32`]) or has no form.
pub(super) fn vs_select32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    q: &Lane32<'_>,
) -> Result<Option<Val>, MaliError> {
    let Lane32 { a, s, lanes, l, xs, .. } = *q;
    let x = |k: usize| xs[k][l];
    Ok(Some(match a {
        /* `refract`'s select, made whole at 16 bits
         * with its chain ([`vs_refract16`]) */
        AluOp::Bcsel if vs_is_refract16(vs, x(2)) => vs_refract16_select(vs, x(2)),
        /* `bcsel(a, b, b)` is `b` and `bcsel(a, 1.0, 0.0)`
         * is `b2f32(a)` (nir_opt_algebraic.py), the
         * `CSEL.u32.eq c, 0, 0, 1.0` of va_lower_isel */
        AluOp::Bcsel if x(1) == x(2) => x(1),
        /* `bcsel(inot(a), b, c)` is `bcsel(a, c, b)`
         * (nir_opt_algebraic.py; deqp_intval_uniapi_bool_initial_vs's
         * `u_var == false ? 1.0 : 0.0`: the `CSEL.u32.eq`
         * with its arms swapped) */
        AluOp::Bcsel if matches!(vs_alu_of(vs, x(0)), Some((Alu::Inot, _))) => {
            let c = vs_alu_of(vs, x(0)).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
            if x(2) == Val::Const(F32_ONE) && x(1) == Val::Const(F32_ZERO) {
                vs.alu(Alu::B2f, c, Val::Undef, Val::Undef)?
            } else {
                vs.alu(Alu::Bcsel, c, x(2), x(1))?
            }
        }
        AluOp::Bcsel if x(1) == Val::Const(F32_ONE) && x(2) == Val::Const(F32_ZERO) => {
            vs.alu(Alu::B2f, x(0), Val::Undef, Val::Undef)?
        }
        /* two fp16 halves on a 32-bit compare's mask (a
         * run-time lane write of a carried pair,
         * deqp_vsloop4_*: `MUX.v2i16 r1, r1^, r0.h00, r3^`):
         * a 16-bit select, as [`vs_join`]'s */
        AluOp::Bcsel
            if vs_is_icmp32(vs, x(0))
                && vs_lane16(vs, x(1), false).is_some_and(|v| vs_is_f16_value(vs, v))
                && vs_lane16(vs, x(2), false).is_some_and(|v| vs_is_f16_value(vs, v)) =>
        {
            let (t, e) =
                (vs_lane16(vs, x(1), false).unwrap_or(Val::Undef), vs_lane16(vs, x(2), false).unwrap_or(Val::Undef));
            match vs_bisect16(vs, x(0), t, e)? {
                Some(v) => v,
                None => {
                    let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [x(0), t, e], bits: 16, width: 1 };
                    Val::Lane(vs.push_node(nd)?, 0)
                }
            }
        }
        AluOp::Bcsel => match vs_index_tree(vs, m, w, &s, lanes, l, x(0), &xs[1], &xs[2])? {
            /* an element of a store at a run-time index
             * into a four-element array: Mesa's `ilt` tree */
            Some(v) => v,
            None => vs.alu(Alu::Bcsel, x(0), x(1), x(2))?,
        },
        _ => return Ok(None),
    }))
}
