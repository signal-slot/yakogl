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
//! The fp32 walk's the clamps, the rounding and sign operations, the roots and the kernels ([`super::vs_alu32`]).

use super::super::*;
use super::{Held, Lane32};

/// Lane `q.l` of the operation; None where it is a fold of constants
/// ([`super::fold32`]) or has no form.
pub(super) fn vs_math32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    q: &Lane32<'_>,
    held: &mut Held,
) -> Result<Option<Val>, MaliError> {
    let Lane32 { a, s, width, lanes, medium, l, xs, .. } = *q;
    let Held(held, held2) = held;
    let x = |k: usize| xs[k][l];
    Ok(Some(match a {
        /* the clamps of vsarith_182_fsat and _fsatfolded
         * (docs/notes/mali-vs-compare-clamp.md section 3) */
        /* of two computed highp operands, a plain fp32
         * `FMAX` / `FMIN` (arith step 2;
         * deqp_arith_op_common_clamp_vs_highp's `clamp(in0,
         * in1, in2)`: `FMAX.f32 r0, r2^, r0^`, then
         * `FMIN.f32 r0, r0^, r5^`). A mediump one is
         * Mesa's fp16 pair (step 6): refused in
         * [`vs_clamp`] */
        AluOp::Fmax | AluOp::Fmin if !medium && !matches!(x(0), Val::Const(_)) && !matches!(x(1), Val::Const(_)) => {
            vs.alu(if a == AluOp::Fmax { Alu::Fmax } else { Alu::Fmin }, x(0), x(1), Val::Undef)?
        }
        AluOp::Fmax | AluOp::Fmin => vs_clamp(vs, a, x(0), x(1))?,
        /* `ceil` of a highp lane is one `FROUND.f32.rtp`
         * (deqp_arith_op_common_ceil_vs_highp); `sign` is
         * `b2f(0 < x) - b2f(x < 0)` (nir_opt_algebraic.py's
         * `lower_fsign`), two `FCMP_OR.f32.lt.f1` and an
         * `FADD.f32 a, b.neg` (deqp_arith_op_common_sign_vs
         * _highp). The mediump ones are fp16 in Mesa (step
         * 6): no form here */
        /* `sin`, `cos`, `log2`, `exp2` of a computed fp32
         * lane: Mesa's kernels (emit.rs `fsincos`,
         * `flog2`, `fexp2`; deqp_arith_op_angle_sin_vs
         * _highp). `exp2(log2(a) * b)` is `fpow(a, b)`
         * (nir_opt_algebraic.py:1872; the front end's
         * `pow`), the exponent scaled by the log
         * (deqp_arith_op_exponential_pow_vs_highp) */
        AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 if !matches!(x(0), Val::Const(_)) => {
            let op = match a {
                AluOp::Fsin => Alu::Fsin,
                AluOp::Fcos => Alu::Fcos,
                _ => Alu::Flog2,
            };
            let v = vs.alu(op, x(0), Val::Undef, Val::Undef)?;
            /* a mediump lane's result is narrowed where it
             * is made (lower_precision's `f2fmp` of each
             * scalarised lane: the vec2 `sin`'s `FADD.f32
             * r2.h0` between the two kernels); a highp one
             * at its assignment ([`vs_narrow_assigned`]) */
            if medium {
                vs_narrow_stored(vs, v)?;
            }
            v
        }
        AluOp::Fexp2 if !matches!(x(0), Val::Const(_)) => match vs_alu_of(vs, x(0)) {
            Some((Alu::Fmul, [p, q, _])) if vs.is_alu(p, Alu::Flog2) || vs.is_alu(q, Alu::Flog2) => {
                /* an invariant output's: the rules below are
                 * `fexp2(contract)` and NIR's exact `fpow` is
                 * kept, the product by the exponent an
                 * `FMA_RSCALE` factor of the `FEXP`
                 * (deqp_foldvs_exact_pow2); not lowered */
                if vs.exact_build {
                    return Err(MaliError::AlgebraicForm);
                }
                let (l, b) = if vs.is_alu(p, Alu::Flog2) { (p, q) } else { (q, p) };
                let base = vs_alu_of(vs, l).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                /* `fexp2(fmul(flog2(a), 2.0))` is `fmul(a,
                 * a)` (nir_opt_algebraic.py:1876; jellyfish
                 * vs 08a2's `pow(max(1.0 - d / r, 0.0),
                 * 2.0)`: one `FMA.f32 r, a, a, 0x0.neg`, no
                 * `FPOW_SC_DET`; gm2_pow2_1.._4). Only in a
                 * shader with no tree Mesa computes at 16
                 * bits ([`Nir::medium_build`], as the
                 * constant products' fold): there Mesa's
                 * `pow` is 16-bit under lower_precision and
                 * its square an `FMA.v2f16`, which this fp32
                 * walk does not make. The exponents the
                 * rules beside it rewrite have no reference */
                let two = b == Val::Const(2.0f32.to_bits());
                if matches!(b, Val::Const(c) if matches!(f32::from_bits(c), 1.0 | 3.0 | 4.0))
                    || (two && (medium || vs.medium_build))
                {
                    return Err(MaliError::AlgebraicForm);
                }
                if two {
                    vs.alu(Alu::Fmul, base, base, Val::Undef)?
                } else {
                    vs.alu(Alu::Fpow, base, b, Val::Undef)?
                }
            }
            _ => vs.alu(Alu::Fexp2, x(0), Val::Undef, Val::Undef)?,
        },
        AluOp::Fceil if !medium && !matches!(x(0), Val::Const(_)) => {
            vs.alu(Alu::Fceil, x(0), Val::Undef, Val::Undef)?
        }
        AluOp::Fsign if !medium && !matches!(x(0), Val::Const(_)) => {
            /* on the vector before it is scalarised: every
             * lane's `0 < x`, then every lane's `x < 0`,
             * then each lane's `fadd` (made at lane 0,
             * `held`; a vec2's four `FCMP_OR.f32.lt.f1`
             * before its two `FADD.f32`). Made at the first
             * lane that reaches this arm: a constant lane 0
             * folds in another, and the vector is refused */
            if held[l] == Val::Undef {
                let zero = Val::Const(F32_ZERO);
                if (0..lanes).any(|i| matches!(xs[0][i], Val::Const(_))) {
                    return Err(MaliError::Arithmetic);
                }
                /* a lane past the operand's has none */
                let live = |i: usize| xs[0][i] != Val::Undef;
                for (i, h) in held.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                    let pos = vs.alu(Alu::Fcmp(Cmpf::Lt), zero, xs[0][i], Val::Undef)?;
                    *h = vs.alu(Alu::B2f, pos, Val::Undef, Val::Undef)?;
                }
                for (i, h) in held2.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                    let neg = vs.alu(Alu::Fcmp(Cmpf::Lt), xs[0][i], zero, Val::Undef)?;
                    let n = vs.alu(Alu::B2f, neg, Val::Undef, Val::Undef)?;
                    *h = vs.alu(Alu::Fneg, n, Val::Undef, Val::Undef)?;
                }
            }
            vs.alu(Alu::Fadd, held[l], held2[l], Val::Undef)?
        }
        /* `abs` is the `.abs` modifier on its consumer and
         * `floor` one `FROUND.f32.rtn` (vsarith_181_fmactrl,
         * docs/notes/mali-vs-abs-if.md) */
        /* `fabs` of a value never negative is the value
         * ([`vs_not_negative`]) */
        AluOp::Fabs if vs_not_negative(vs, x(0)) => x(0),
        /* `abs` of a select of values known not to be
         * negative is the select (nir_opt_algebraic.py's
         * `('fabs', 'a(is_not_negative)')`): atan2's `tan`,
         * `bcsel(|x| == |y|, 1.0, |s| * |1 / t|)`, and the
         * `u` `nir_atan` reduces it to
         * (deqp_fmaloc_fma_atan2: `FCMP_OR.f32.ge.m1 r4,
         * 0x3F800000, r0, 0x0` and `FMA.f32 r3, r3^, r5^,
         * r4^`, no `.abs`) */
        AluOp::Fabs if !medium && atan_vs::vs_abs_is_self(vs, x(0)) => x(0),
        AluOp::Fabs => vs.alu(Alu::Fabs, x(0), Val::Undef, Val::Undef)?,
        AluOp::Ffloor => vs.alu(Alu::Ffloor, x(0), Val::Undef, Val::Undef)?,
        /* `fract(a)` is `fadd(a, fneg(ffloor(a)))`
         * (nir_opt_algebraic.py's `lower_ffract`, then
         * `lower_fsub`), rewritten on the vector before
         * it is scalarised: every lane's `ffloor` first
         * (made at lane 0, `held`), then each lane's
         * `fadd`; `FROUND.f32.rtn` and `FADD.f32 a, r.neg`
         * (vsarith_fract.expect.json, whose pressure
         * schedule differs in the lane-by-lane order) */
        AluOp::Ffract if x(0) == Val::Undef => Val::Undef,
        AluOp::Ffract => {
            if l == 0 {
                /* a lane past the operand's (a local vec2
                 * copy, the front end's four lanes) has no
                 * `ffloor` (deqp_posvary_fract_*) */
                for (i, h) in held.iter_mut().enumerate().take(width) {
                    let a = lane(w, s[0], i);
                    *h = if a == Val::Undef { Val::Undef } else { vs.alu(Alu::Ffloor, a, Val::Undef, Val::Undef)? };
                }
            }
            let n = vs.alu(Alu::Fneg, held[l], Val::Undef, Val::Undef)?;
            vs.alu(Alu::Fadd, x(0), n, Val::Undef)?
        }
        /* `inversesqrt` is one `FRSQ.f32`
         * (vsarith_vrcp.expect.json); `sqrt` is
         * `frcp(frsq(a))` (`lower_fsqrt`,
         * nir_opt_algebraic.py:1908, as nir_fs.rs):
         * `FRSQ.f32` then `FRCP.f32` (gm2_vsarith_6,
         * glmark2 function's `fract(sqrt(d))`) */
        AluOp::Frsq => vs.alu(Alu::Frsq, x(0), Val::Undef, Val::Undef)?,
        AluOp::Fsqrt if x(0) == Val::Undef => Val::Undef,
        /* of a constant, `sqrtf` (correctly rounded): the
         * GLSL folder's (ir_expression_operation.py's
         * `sqrt`) and NIR's `fsqrt` fold, both before
         * `lower_fsqrt` (deqp_constrnd_sqrt_zero_vs's
         * `exp2(sqrt(0.0))`; `frcp(frsq(0.0))` is a
         * reciprocal of an infinity) */
        AluOp::Fsqrt if matches!(x(0), Val::Const(_)) => {
            let Val::Const(c) = x(0) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            vs.note_user(Prod::Folded);
            Val::Const(fold::fold_float(AluOp::Fsqrt, c, 0, 0).ok_or(MaliError::ConstantFold)?)
        }
        /* `sqrt(exp2(a))` is `exp2(0.5 * a)`
         * (nir_opt_algebraic.py's `('fsqrt', ('fexp2',
         * a))`), and the half folds into a constant
         * factor of `a` (`exp`'s `a * log2 e`), the
         * constant first (deqp_constrnd_sqrt_zero_vs:
         * `FMA.f32 r0, u.w, r0^, 0x0.neg` of log2 e / 2,
         * one `FEXP.f32` and no `FRSQ`/`FRCP`) */
        /* `fsqrt(contract)`: not in an invariant output's
         * tree (deqp_foldvs_exact_sqrtexp, _sqrtexp2) */
        AluOp::Fsqrt if !vs.exact_build && vs.is_alu(x(0), Alu::Fexp2) => {
            let e = vs_alu_of(vs, x(0)).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
            let half = |k: u32| {
                let h = f32::from_bits(k) * 0.5;
                (h.is_normal() && h * 2.0 == f32::from_bits(k)).then(|| h.to_bits())
            };
            let m = match vs_alu_of(vs, e) {
                Some((Alu::Fmul, [Val::Const(k), b, _])) | Some((Alu::Fmul, [b, Val::Const(k), _]))
                    if !matches!(b, Val::Const(_)) && half(k).is_some() =>
                {
                    vs.alu(Alu::Fmul, Val::Const(half(k).unwrap_or(k)), b, Val::Undef)?
                }
                _ => vs.alu(Alu::Fmul, Val::Const(F32_HALF), e, Val::Undef)?,
            };
            vs.alu(Alu::Fexp2, m, Val::Undef, Val::Undef)?
        }
        /* `asin`'s root: every lane's `frsq`, then every
         * lane's `frcp` ([`is_asin_root`]), made at the
         * first lane walked (`held`) */
        AluOp::Fsqrt if is_asin_root(m, &s) && !(0..lanes).any(|i| matches!(xs[0][i], Val::Const(_))) => {
            if held[l] == Val::Undef {
                let mut r = [Val::Undef; 4];
                for (i, ri) in r.iter_mut().enumerate().take(lanes) {
                    if xs[0][i] != Val::Undef {
                        *ri = vs.alu(Alu::Frsq, xs[0][i], Val::Undef, Val::Undef)?;
                    }
                }
                for (i, ri) in r.iter().enumerate().take(lanes) {
                    if *ri != Val::Undef {
                        held[i] = vs.alu(Alu::Frcp, *ri, Val::Undef, Val::Undef)?;
                    }
                }
            }
            held[l]
        }
        AluOp::Fsqrt => {
            let r = vs.alu(Alu::Frsq, x(0), Val::Undef, Val::Undef)?;
            vs.alu(Alu::Frcp, r, Val::Undef, Val::Undef)?
        }
        _ => return Ok(None),
    }))
}
