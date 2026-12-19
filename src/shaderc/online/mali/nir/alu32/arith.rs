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
//! The fp32 walk's `fadd`, `fneg`, `frcp` and `fmul` ([`super::vs_alu32`]).

use super::super::*;
use super::Lane32;

/// Lane `q.l` of the operation; None where it is a fold of constants
/// ([`super::fold32`]) or has no form.
pub(super) fn vs_arith32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    q: &Lane32<'_>,
) -> Result<Option<Val>, MaliError> {
    let Lane32 { a, s, medium, split, l, xs, .. } = *q;
    let x = |k: usize| xs[k][l];
    Ok(Some(match a {
        AluOp::Fadd => vs_fadd(vs, m, &s, x(0), x(1))?,
        AluOp::Fneg => vs.alu(Alu::Fneg, x(0), Val::Undef, Val::Undef)?,
        /* `a / b` is `a * rcp(b)` from the front end */
        AluOp::Frcp => vs.alu(Alu::Frcp, x(0), Val::Undef, Val::Undef)?,
        /* a lane past the source's: the front end gives
         * `normalize`'s product of a vec3 and its `rsq` four
         * lanes (builtin_call.rs), the last undefined */
        AluOp::Fmul if x(0) == Val::Undef || x(1) == Val::Undef => Val::Undef,
        /* `atan`'s `fabs(t) * fsign(x)` is Mesa's
         * `copysign(t, x)` ([`vs_atan_sign`]) */
        AluOp::Fmul
            if vs_atan_sign(m, &s).is_some() && !(matches!(x(0), Val::Const(_)) && matches!(x(1), Val::Const(_))) =>
        {
            let (t, xv) = vs_atan_sign(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let (t, xv) = (lane(w, t, l), lane(w, xv, l));
            let sign = vs.alu(Alu::Iand, xv, Val::Const(0x8000_0000), Val::Undef)?;
            let mag = vs.alu(Alu::Iand, t, Val::Const(0x7fff_ffff), Val::Undef)?;
            vs.alu(Alu::Ior, mag, sign, Val::Undef)?
        }
        /* `refract`'s `eta * (eta * (1.0 - d * d))`
         * ([`refract_eta2`]) */
        AluOp::Fmul if !medium && refract_eta2(m, &s).is_some() => {
            let e = refract_eta2(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let e = vs_widen(vs, lane(w, e, l))?;
            let inner = vs.alu(Alu::Fmul, e, x(1), Val::Undef)?;
            vs.alu(Alu::Fmul, e, inner, Val::Undef)?
        }
        /* `asin`'s sign times its body, Mesa's operand order
         * ([`is_asin_sign`]) */
        AluOp::Fmul if is_asin_sign(m, &s) => vs.alu(Alu::Fmul, x(1), x(0), Val::Undef)?,
        /* `smoothstep`'s last product: the front end's `(t *
         * t) * (3.0 - 2.0 * t)` is Mesa's `t * (t * (3.0 -
         * 2.0 * t))` (builtin_functions.cpp `_smoothstep`, as
         * nir_fs.rs; gm2_fma_3..5: `FMA.f32 r2, r1, r2^,
         * 0x0.neg`, then `FMA.f32 r1, r1^, r2^, 0x0.neg`) */
        AluOp::Fmul if vs_smoothstep_tail(vs, x(0), x(1)).is_some() => {
            let t = vs_smoothstep_tail(vs, x(0), x(1)).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let ti = vs.alu(Alu::Fmul, t, x(1), Val::Undef)?;
            vs.alu(Alu::Fmul, t, ti, Val::Undef)?
        }
        /* a constant over a product read once (:2393); not
         * a lane whose zero only the back end folds
         * ([`split_const`], [`vs_fmul`]). The other lanes of
         * such a vector take the rule once the back end has
         * scalarised them (deqp_varylink_draw_multi's
         * `vec4(u * color, 1.0) * 0.5`: `u * 0.5` first,
         * `FMA.f32 r0, u3.w1, 0x38000000.h1, r0^.neg`, then
         * each lane's `FMA.f32 r, r0, a, 0.5`) */
        AluOp::Fmul if medium && vs_cmp_side(vs, x(0)).is_some() && vs_cmp_side(vs, x(1)).is_some() => {
            match vs_cmp_and(vs, x(0), x(1))? {
                Some(v) => v,
                None => vs_fmul(vs, split, x(0), x(1))?,
            }
        }
        /* the product of two `b2f` of a 32-bit integer's
         * compare against 0 (dEQP's `compare_ivecN`, the
         * product of `compare_int`s of an int uniform's
         * words): `b2f(iand(a, b))` and `ieq(umax(x, y), 0)`
         * ([`vs_zero_and`]) */
        AluOp::Fmul if vs_zero_test(vs, x(0)).is_some() && vs_zero_test(vs, x(1)).is_some() => {
            vs_zero_and(vs, x(0), x(1))?
        }
        /* any other product of two `b2f` of 32-bit
         * booleans: `b2f(iand(a, b))` (nir_opt_algebraic.py:1679),
         * the `iand` of a compare its `ICMP_AND` (opt.rs
         * `fuse_cmp`); deqp_unif2_arr_int_array's three
         * `compare_int`s: `ICMP_OR.u32.eq.m1`, two
         * `ICMP_AND.u32.eq.m1`, one `CSEL.u32.eq`;
         * arr_bool_array's `[0] == false`, `[1] == true`,
         * `[2] == true`: `LSHIFT_OR.i32 .. u5.w1.not`, two
         * `LSHIFT_AND.i32` ([`vs_b2f_mask`]) */
        AluOp::Fmul if vs_b2f_mask(vs, m, x(0)).is_some() && vs_b2f_mask(vs, m, x(1)).is_some() => {
            vs_b2f_and(vs, m, x(0), x(1))?
        }
        AluOp::Fmul if split == [false; 2] || !(is_zero(x(0)) || is_zero(x(1))) => {
            match vs_fmul_const_up(vs, m, &s, x(0), x(1))? {
                Some(v) => v,
                None => vs_fmul(vs, split, x(0), x(1))?,
            }
        }
        AluOp::Fmul => vs_fmul(vs, split, x(0), x(1))?,
        _ => return Ok(None),
    }))
}
