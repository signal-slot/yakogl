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
//! The fp32 walk's `ffma`, the terms of matrix products and of the built-ins that are written with it ([`super::vs_alu32`]).

use super::super::*;
use super::{Held, Lane32};

/// Lane `q.l` of the operation; None where it is a fold of constants
/// ([`super::fold32`]) or has no form.
pub(super) fn vs_fma32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    q: &Lane32<'_>,
    held: &mut Held,
) -> Result<Option<Val>, MaliError> {
    let Lane32 { a, s, width, lanes, medium, l, xs, .. } = *q;
    let Held(held, _) = held;
    let x = |k: usize| xs[k][l];
    Ok(Some(match a {
        /* a matrix product's last term by a `w` of 1.0
         * (`M * vec4(p, 1.0)`): `fmul(c3, 1.0)` is `c3`
         * (nir_opt_algebraic.py:292) and the term `fadd(acc,
         * c3)`, the sum first as GLSL's `add(acc, term)`
         * (S1 of docs/notes/mali-vs-constant-products.md,
         * vsfold_one.expect.json's `FADD.f32 r1, r1^,
         * u9.w0`). A sum of two terms is S2, which moves the
         * column into the first term, every lane's
         * `ffma(c0, x, c3)` first, then every lane's
         * `ffma(c1, y, ..)` (made at lane 0, `held`;
         * gm2_arithconst_1's `vec4(position, 0.0, 1.0)`,
         * [`vs_two_terms`]) */
        AluOp::Ffma if is_mat_term(m, &s) && mat_column(m, &s) == Some(3) && x(1) == Val::Const(F32_ONE) => {
            vs.note(Prod::MatProduct);
            if l == 0 && vs_two_terms(vs, x(2)).is_some() {
                let mut terms = [[Val::Undef; 4]; 4];
                for (i, t) in terms.iter_mut().enumerate().take(width) {
                    *t = vs_two_terms(vs, lane(w, s[2], i)).ok_or(MaliError::ArithConstant)?;
                }
                let mut first = [Val::Undef; 4];
                for (i, f) in first.iter_mut().enumerate().take(width) {
                    *f = vs.alu(Alu::Ffma, terms[i][0], terms[i][1], lane(w, s[0], i))?;
                }
                for (i, h) in held.iter_mut().enumerate().take(width) {
                    *h = vs.alu(Alu::Ffma, terms[i][2], terms[i][3], first[i])?;
                }
            }
            match held[l] {
                Val::Undef if vs_two_terms(vs, x(2)).is_some() => {
                    return Err(MaliError::ArithConstant);
                }
                Val::Undef => vs.alu(Alu::Fadd, x(2), x(0), Val::Undef)?,
                h => h,
            }
        }
        /* any other term by 1.0 or -1.0 (a `w` of -1.0, a
         * `z` of 1.0): NIR's rules
         * (:311-314) meet it inside the vector sums of the
         * product, which no reference draws in this stage */
        AluOp::Ffma
            if is_mat_term(m, &s) && [x(0), x(1)].iter().any(|v| matches!(v, Val::Const(F32_ONE | F32_MINUS_ONE))) =>
        {
            return Err(MaliError::ArithConstant);
        }
        /* a mat3's or mat2's column has no lane past its rows
         * (the front end's term is four lanes wide) */
        AluOp::Ffma if is_mat_term(m, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) => Val::Undef,
        /* earlier terms folded away: Mesa's order of the
         * sum's first two products ([`vs_mat_refold`]),
         * every lane's head first, at lane 0 (`held`) */
        AluOp::Ffma if is_mat_term(m, &s) => {
            vs.note(Prod::MatProduct);
            let column = mat_column(m, &s);
            let t = |i: usize| [xs[0][i], xs[1][i], xs[2][i]];
            /* a mat3's or mat2's lane past its rows is undef */
            let rows = |i: &usize| xs[0][*i] != Val::Undef && xs[2][*i] != Val::Undef;
            if l == 0 && (0..width).filter(rows).all(|i| vs_mat_refold(vs, column, t(i)).is_some()) {
                let mut head = [Val::Undef; 4];
                for (i, h) in head.iter_mut().enumerate().take(width).filter(|(i, _)| rows(i)) {
                    *h = vs.alu(Alu::Fmul, xs[0][i], xs[1][i], Val::Undef)?;
                }
                for (i, h) in held.iter_mut().enumerate().take(width).filter(|(i, _)| rows(i)) {
                    *h = match vs_mat_refold(vs, column, t(i)) {
                        Some(MatRefold::Swap([p, q])) => vs.alu(Alu::Ffma, p, q, head[i])?,
                        _ => head[i],
                    };
                }
            }
            match held[l] {
                Val::Undef => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                h => h,
            }
        }
        /* the front end's `mod(x, y)`: `FMA.f32 r0,
         * y.neg, floor, x` (gl_test case 221, gm2_fma_6) */
        AluOp::Ffma if is_fmod(m, &s) => vs_fmod(vs, x(2), x(0), x(1))?,
        /* `cross(a, b)`: the front end's `ffma(a.yzx, b.zxy,
         * fneg(fmul(a.zxy, b.yzx)))` is what Mesa's late
         * fusion makes of GLSL's `a.yzx * b.zxy - a.zxy *
         * b.yzx`, the first product fused and the `fneg` the
         * addend's `.neg` (vsfma_cross.expect.json,
         * docs/notes/mali-vs-fma.md) */
        AluOp::Ffma if is_cross(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
        /* `mix(a, b, t)`: Mesa's `lower_flrp` makes `a + t
         * * (b - a)`, the front end's `ffma(t, b - a, a)`
         * (gm2_fma_7: every lane's `FADD.f32 d, b, a.neg`,
         * then `FMA.f32 r, t, d, a`); `smoothstep`'s `3.0 -
         * 2.0 * t`, `FMA.f32 r, 0x40000000.neg, t, 3.0`
         * (gm2_fma_3..5) */
        AluOp::Ffma if is_mix(m, &s) || is_smoothstep_inner(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
        /* `reflect(I, N)`: `dot(N, I) * -2.0` is
         * `fneg(fadd(d, d))` (`fmul(a, 2.0)`, then the
         * `fneg` taken up the product), the `fneg` the
         * `.neg` of each lane's `FMA.f32 r, d.neg, N, I`
         * (gm2_fma_8: `FADD.f32 r4, r4^, r4^`); made once
         * at lane 0 (`held`) */
        AluOp::Ffma if is_reflect(m, &s) => {
            if l == 0 {
                let Some(IrOp::Alu(_, [d, ..])) = m.def(s[0].val) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let d = lane(w, *d, 0);
                let d2 = vs.alu(Alu::Fadd, d, d, Val::Undef)?;
                held[0] = vs.alu(Alu::Fneg, d2, Val::Undef, Val::Undef)?;
            }
            vs.alu(Alu::Ffma, held[0], x(1), x(2))?
        }
        /* `reflect(I, N)` of mediump floats: Mesa's
         * `ffma(-(N + N), I * N, I)` at 16 bits, each
         * attribute lane narrowed alone, I first
         * (deqp_fmares_k7_reflect_mediump_float: `FADD.f32
         * r0.h0` of I and of N, `FADD.v2f16 r2, r1.h00,
         * r1.h00`, `FMA.v2f16 r1, r0.h00, r1^.h00, 0x0.neg`,
         * `FMA.v2f16 r0, r2^.neg.h00, r1^.h00, r0^.h00`);
         * made once at lane 0 (`held`) */
        AluOp::Ffma if medium && is_reflect1(m, &s) && vs_reflect16_ok(vs, x(1), x(2)) => {
            if l == 0 {
                held[0] = vs_reflect16(vs, x(1), x(2))?;
            }
            held[0]
        }
        /* `reflect(I, N)` of floats, fp32: `ffma(-(N + N),
         * I * N, I)` ([`is_reflect1`]), the front end's
         * product `fmul(N, I)` left to [`dce`]; made once
         * at lane 0 (`held`), every lane reads it */
        AluOp::Ffma if !medium && is_reflect1(m, &s) => {
            if l == 0 {
                let (n, i) = (x(1), x(2));
                let n2 = vs.alu(Alu::Fadd, n, n, Val::Undef)?;
                let neg = vs.alu(Alu::Fneg, n2, Val::Undef, Val::Undef)?;
                /* its own node: the front end's `fmul(N,
                 * I)` stands before the sum, and Mesa's
                 * `I * N` after it (the commutative CSE of
                 * [`Nir::alu`] would take the earlier one) */
                let p = Val::Lane(vs.push(Kind::Alu(Alu::Fmul), [i, n, Val::Undef])?, 0);
                held[0] = vs.alu(Alu::Ffma, neg, p, i)?;
            }
            held[0]
        }
        /* K6a, highp: a `const matN` column times an
         * attribute's lane ([`is_const_mat_term`]). A zero
         * entry's term is gone (`fmul(a, 0.0)`), an entry of
         * 1.0 over nothing yet is the lane itself, any other
         * is `FMA.f32 r, #entry, lane, acc`, the entry a
         * FAU word (deqp_fmares_k6_const_highp_mat4_vec4:
         * `FMA.f32 r0, u5.w1, r3, r0^` of the identity with
         * a fourth column). An entry of 1.0 over a sum has
         * no reference and stays refused */
        AluOp::Ffma if !medium && is_const_mat_term(m, &s) && x(2) == Val::Undef => Val::Undef,
        AluOp::Ffma
            if !medium
                && is_const_mat_term(m, &s)
                && matches!(x(0), Val::Const(c) if plain(c))
                && (vs.numbering_walk
                    || is_zero(x(0))
                    || !is_zero(x(2)) && x(0) != Val::Const(F32_ONE)
                    || is_zero(x(2))) =>
        {
            vs.note(Prod::MatProduct);
            if vs.numbering_walk {
                /* the folds are the back end's, after Mesa
                 * numbers the attribute locations
                 * ([`vs_fmul`]): every lane stays read */
                Val::Lane(vs.push(Kind::Alu(Alu::Ffma), [x(0), x(1), x(2)])?, 0)
            } else if is_zero(x(0)) {
                vs.late_fold |= !matches!(x(1), Val::Const(_));
                x(2)
            } else if !is_zero(x(2)) {
                vs.alu(Alu::Ffma, x(0), x(1), x(2))?
            } else if x(0) == Val::Const(F32_ONE) {
                x(1)
            } else {
                vs.alu(Alu::Fmul, x(0), x(1), Val::Undef)?
            }
        }
        /* K6c, highp: an attribute matrix's column times a
         * uniform matrix's lane ([`is_attr_mat_term`]): each
         * lane's `FMA.f32` chain, the uniform's words in the
         * FAU (deqp_fmares_k6_dyn_highp_mat3_mat3,
         * k6_mulassign_highp_mat4) */
        AluOp::Ffma if !medium && is_attr_mat_term(m, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) => Val::Undef,
        AluOp::Ffma if !medium && is_attr_mat_term(m, &s) && (0..3).all(|i| matches!(x(i), Val::Lane(..))) => {
            vs.note(Prod::MatProduct);
            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
        }
        /* K6b, highp: an attribute matrix's column times a
         * splat lane of an attribute vector
         * ([`is_attr_vec_mat_term`]): each lane's `FMA.f32`
         * over the earlier terms, as K6c
         * (deqp_fmaloc_fma_attrmat_vec: `FMA.f32 r0, r8^,
         * r4, r0^` of column 0 over column 1's product) */
        AluOp::Ffma if !medium && is_attr_vec_mat_term(m, a, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) => {
            Val::Undef
        }
        AluOp::Ffma if !medium && is_attr_vec_mat_term(m, a, &s) && (0..3).all(|i| matches!(x(i), Val::Lane(..))) => {
            vs.note(Prod::MatProduct);
            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
        }
        /* of three constants, the fold of a built-in on
         * constants ([`Nir::alu`]'s unfused `a * b + c`):
         * the front end's `atan` polynomial of a constant
         * (deqp_constrnd_atan_zero_lanes_vs) */
        AluOp::Ffma if (0..3).all(|i| matches!(x(i), Val::Const(_))) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
        /* `asin`'s series, Mesa's `ffma(x * (1/6), x, 1.0)`
         * ([`asin_series`]) */
        AluOp::Ffma if asin_series(m, &s).is_some() => {
            let xs = asin_series(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let xl = vs_widen(vs, lane(w, xs, l))?;
            let p = vs.alu(Alu::Fmul, xl, Val::Const(SIXTH), Val::Undef)?;
            vs.alu(Alu::Ffma, p, xl, Val::Const(F32_ONE))?
        }
        /* `refract` of mediump floats: Mesa's whole chain
         * at 16 bits, its select included
         * ([`vs_refract16`]); the walk's select of it
         * reads that select */
        AluOp::Ffma if medium && refract_ffma_float(m, &s) && vs_refract16_ok(vs, m, w, &s, l).is_some() => {
            let [i, n, eta] = vs_refract16_ok(vs, m, w, &s, l).ok_or(MaliError::Defect(Defect::IrIndex))?;
            vs_refract16(vs, i, n, eta)?
        }
        /* `refract`'s `eta * I - t * N` (the fragment walk's
         * `refract_ffma`; of floats, [`refract_ffma_float`]) */
        AluOp::Ffma if !medium && (super::super::super::nir_fs::refract_ffma(m, &s) || refract_ffma_float(m, &s)) => {
            if held[l] == Val::Undef {
                vs_refract(vs, xs, lanes, held)?;
            }
            held[l]
        }
        /* `nir_atan`'s Horner polynomial in `u * u`, its
         * fix-up `ffma(|u|, res, bias)` and atan2's
         * `ffma(b2f(flip), pi/2, atan)` ([`atan_vs`]) of an
         * fp32 operand: each lane's `FMA.f32`, the
         * coefficients FAU words (deqp_fmaloc_fma_atan: five
         * `FMA.f32 r4, r4^, r3, u6.w1`, then `FMA.f32 r0,
         * r0^.abs, r3^, r1^`). Of a mediump operand Mesa's
         * are fp16 (`FMA.v2f16`, `FRCP.f16`, `MUX.v2i16`;
         * K11 of docs/notes/mali-fmares2-lowering.md), no
         * form in this fp32 walk: refused by name */
        AluOp::Ffma
            if atan_vs::is_atan_poly(m, &s) || atan_vs::is_atan_fixup(m, &s) || atan_vs::is_atan2_arc(m, &s) =>
        {
            if medium {
                return Err(MaliError::Arithmetic);
            }
            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
        }
        /* a step of `asin`, `acos`, `atan` or `atan(y, x)`
         * ([`is_trig_ffma`], deqp_fmavs2_trig_*) */
        AluOp::Ffma if is_trig_ffma(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
        AluOp::Ffma => return Err(MaliError::FusedMultiplyAdd),
        _ => return Ok(None),
    }))
}
