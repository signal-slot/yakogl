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
//! The fp32 walk's compares, conversions, integer and boolean operations ([`super::vs_alu32`]).

use super::super::*;
use super::Lane32;

/// Lane `q.l` of the operation; None where it is a fold of constants
/// ([`super::fold32`]) or has no form.
pub(super) fn vs_int32(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    q: &Lane32<'_>,
) -> Result<Option<Val>, MaliError> {
    let Lane32 { a, s, l, xs, .. } = *q;
    let x = |k: usize| xs[k][l];
    Ok(Some(match a {
        /* `imod(a, 2^k)` is `iand(a, 2^k - 1)`
         * (nir_opt_algebraic.py's power-of-two rule;
         * builtin_43's `LSHIFT_AND.i32 r0, r60^, 0x0.b00,
         * u5.w1`, the 3 a FAU word) */
        AluOp::Imod => match x(1) {
            Val::Const(b) if (b as i32) > 0 && b.is_power_of_two() => {
                vs.alu(Alu::Iand, x(0), Val::Const(b - 1), Val::Undef)?
            }
            _ => return Err(MaliError::IntValue),
        },
        /* logic and equality of two 16-bit masks: 16-bit
         * ([`vs_mask_op16`]) */
        AluOp::Iand | AluOp::Ior | AluOp::Ixor | AluOp::Ieq | AluOp::Ine
            if vs_is_mask16(vs, lane(w, s[0], l)) && vs_is_mask16(vs, lane(w, s[1], l)) =>
        {
            vs_mask_op16(vs, a, lane(w, s[0], l), lane(w, s[1], l))?
        }
        /* `ieq(b, true)` is `b` and `ieq(b, false)` is
         * `inot(b)` (nir_opt_algebraic.py, as nir_fs.rs's
         * int_lane): dEQP's `compare_bool(u_var, true)`
         * (deqp_intval_uniapi_bool_vs) */
        AluOp::Ieq | AluOp::Ine
            if (matches!(x(1), Val::Const(0 | u32::MAX)) && vs_is_bool(vs, m, x(0)))
                || (matches!(x(0), Val::Const(0 | u32::MAX)) && vs_is_bool(vs, m, x(1))) =>
        {
            let (b, c) = if matches!(x(1), Val::Const(_)) { (x(0), x(1)) } else { (x(1), x(0)) };
            if (c == Val::Const(u32::MAX)) == (a == AluOp::Ieq) {
                b
            } else {
                vs.alu(Alu::Inot, b, Val::Undef, Val::Undef)?
            }
        }
        /* `ieq_pan`, a 0 / ~0 mask; `ior` of two masks is
         * the compares' `ICMP_OR` (opt.rs `fuse_cmp`) */
        AluOp::Ieq => vs.alu(Alu::Icmp(Cmpf::Eq), x(0), x(1), Val::Undef)?,
        AluOp::Ior => vs.alu(Alu::Ior, x(0), x(1), Val::Undef)?,
        /* a lane past the compared vector's (a vec2 or vec3
         * compared as the front end's four lanes) */
        AluOp::Feq | AluOp::Fne | AluOp::Flt | AluOp::Fle if x(0) == Val::Undef || x(1) == Val::Undef => Val::Undef,
        /* a compare that only an `any` / `all` reads is not
         * kept: [`vs_reduce`] reads its sources, and
         * [`dce`] drops these */
        AluOp::Feq => vs.alu(Alu::Fcmp(Cmpf::Eq), x(0), x(1), Val::Undef)?,
        AluOp::Fne => vs.alu(Alu::Fcmp(Cmpf::Ne), x(0), x(1), Val::Undef)?,
        /* `bool(x)` is `fneu(x, 0.0)` (glsl_to_nir.cpp's
         * `f2b`); `float(b)` is `bcsel_pan(b, 1.0, 0.0)`
         * (bifrost_nir_algebraic.py:127), the `CSEL.u32.eq
         * c, 0, 0, 1.0` of va_lower_isel per lane
         * (deqp_intval_opvs_less_ivec4's `vec4(bvec4)`);
         * of a constant both fold ([`fold_int`]) */
        AluOp::F2b | AluOp::B2f if x(0) == Val::Undef => Val::Undef,
        AluOp::F2b | AluOp::B2f => match fold_int(a, x(0), x(1)) {
            Some(v) => v,
            /* of an fp16 uniform's lane, lower_precision's
             * `f162b` (lower_precision.cpp:804): `fneu` of
             * the half against 0, a 16-bit mask
             * (deqp_ctrlres_vs_nested_bool's `bool(i)`, the
             * `FCMP_OR.v2f16` of `u5.w1.h00`) */
            None if a == AluOp::F2b && vs_uniform16_lane(vs, x(0)).is_some() => {
                let h = vs_uniform16_lane(vs, x(0)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                Val::Lane(vs_node16w(vs, Alu::Fcmp(Cmpf::Ne), [h, Val::Const(0), Val::Undef], 1)?, 0)
            }
            None if a == AluOp::F2b => vs.alu(Alu::Fcmp(Cmpf::Ne), x(0), Val::Const(F32_ZERO), Val::Undef)?,
            /* `inot` of a compare is the inverted compare
             * first ([`vs_inot_cmp`]) */
            None => match vs_inot_cmp(vs, x(0))? {
                Some(c) => {
                    let c = vs_widen(vs, c)?;
                    vs.alu(Alu::B2f, c, Val::Undef, Val::Undef)?
                }
                None => {
                    let x0 = vs_widen(vs, x(0))?;
                    match vs_alu_of(vs, x0) {
                        /* `b2f(inot(a))` is `bcsel_pan(a, 0.0, 1.0)`
                         * (bifrost_nir_algebraic.py:129) */
                        Some((Alu::Inot, [c, ..])) => {
                            vs.alu(Alu::Bcsel, c, Val::Const(F32_ZERO), Val::Const(F32_ONE))?
                        }
                        _ => vs.alu(Alu::B2f, x0, Val::Undef, Val::Undef)?,
                    }
                }
            },
        },
        AluOp::Flt => vs.alu(Alu::Fcmp(Cmpf::Lt), x(0), x(1), Val::Undef)?,
        /* GLSL's `<=` is `fge` with its sources swapped
         * (glsl_to_nir.cpp:2488), as nir_fs.rs */
        AluOp::Fle => vs.alu(Alu::Fcmp(Cmpf::Ge), x(1), x(0), Val::Undef)?,
        /* the 32-bit conversions and shifts of
         * intbool_199_vsc and intbool_89_flatlast
         * (docs/notes/mali-int-and-size.md, vs-int-convert):
         * `F32_TO_S32.rtz`, `F32_TO_U32.rtz`, `S32_TO_F32`,
         * `U32_TO_F32`, `FROUND.f32.rtz`, `LSHIFT_OR.i32`,
         * `ARSHIFT_OR.i32`, `RSHIFT_OR.i32`, `ISUB.s32`;
         * constants fold as NIR's (`fold_int`). The front end
         * gives a conversion of a scalar no width (four
         * lanes): the lanes past its source's stay undefined */
        AluOp::Ftrunc
        | AluOp::F2i
        | AluOp::F2u
        | AluOp::I2f
        | AluOp::U2f
        | AluOp::Ishl
        | AluOp::Ishr
        | AluOp::Ushr
        | AluOp::Ineg
        | AluOp::Iadd
            if x(0) == Val::Undef =>
        {
            Val::Undef
        }
        AluOp::Ftrunc => vs.alu(Alu::Ftrunc, x(0), Val::Undef, Val::Undef)?,
        AluOp::F2i
        | AluOp::F2u
        | AluOp::I2f
        | AluOp::U2f
        | AluOp::Ishl
        | AluOp::Ishr
        | AluOp::Ushr
        | AluOp::Ineg
        | AluOp::Iadd => match fold_int(a, x(0), x(1)) {
            Some(v) => v,
            None => {
                let alu_of = |v: Val| match v {
                    Val::Lane(n, 0) => match vs.nodes[n as usize] {
                        NirNode { kind: Kind::Alu(op), src, width: 1, .. } => Some((op, src)),
                        _ => None,
                    },
                    _ => None,
                };
                let (p, q) = (x(0), x(1));
                let (op, s0, s1) = match a {
                    /* of an fp16 sum ([`vs_f2i_sum16`]):
                     * `F16_TO_S32.rtz` */
                    AluOp::F2i if vs_is_f16(vs, p) => (Alu::F2i32, p, Val::Undef),
                    AluOp::F2i => (Alu::F2i, p, Val::Undef),
                    AluOp::F2u => (Alu::F2u, p, Val::Undef),
                    /* `i2f32(f2i32(a))` is `ftrunc(a)`
                     * (nir_opt_algebraic.py:1250) */
                    AluOp::I2f => match alu_of(p) {
                        Some((Alu::F2i, [t, ..])) => (Alu::Ftrunc, t, Val::Undef),
                        _ => (Alu::I2f, p, Val::Undef),
                    },
                    AluOp::U2f => (Alu::U2f, p, Val::Undef),
                    AluOp::Ishl => (Alu::Ishl, p, q),
                    AluOp::Ishr => (Alu::Ishr, p, q),
                    AluOp::Ushr => (Alu::Ushr, p, q),
                    AluOp::Ineg => (Alu::Ineg, p, Val::Undef),
                    /* GLSL's `a - b` is `iadd(a, ineg(b))`,
                     * which is `isub(a, b)`
                     * (nir_opt_algebraic.py); the `ineg`
                     * is left to `nir_opt_dce` */
                    _ => match (alu_of(p), alu_of(q)) {
                        (_, Some((Alu::Ineg, [b, ..]))) => (Alu::Isub, p, b),
                        (Some((Alu::Ineg, [b, ..])), _) => (Alu::Isub, q, b),
                        /* any other sum: `IADD.s32`, or
                         * `IADD_IMM.i32` with a constant
                         * (opt.rs; deqp_intval_opvs_add_int_highp
                         * and _post_increment_int, plan #377
                         * lower-intval-2) */
                        _ => (Alu::Iadd, p, q),
                    },
                };
                vs.alu(op, s0, s1, Val::Undef)?
            }
        },
        /* one of constants folds as NIR's ([`fold_int`]):
         * the `&&` of two compares of constants
         * (deqp_constop_struct_param_out_vs's `s.red ==
         * vec3(1.0, 0.0, 0.0) && s.blue == ..`) */
        AluOp::Iand | AluOp::Ixor | AluOp::Inot | AluOp::Bnot
            if matches!(fold_int(a, x(0), x(1)), Some(Val::Const(_)))
                && matches!(x(0), Val::Const(_))
                && (matches!(a, AluOp::Inot | AluOp::Bnot) || matches!(x(1), Val::Const(_))) =>
        {
            fold_int(a, x(0), x(1)).ok_or(MaliError::Defect(Defect::IrIndex))?
        }
        /* a lane past the operands' (a scalar's conversion
         * is four lanes wide, as above) */
        AluOp::Imul
        | AluOp::Idiv
        | AluOp::Iand
        | AluOp::Ixor
        | AluOp::Ilt
        | AluOp::Ile
        | AluOp::Ine
        | AluOp::Ult
        | AluOp::Ule
        | AluOp::Imin
        | AluOp::Imax
            if x(0) == Val::Undef || x(1) == Val::Undef =>
        {
            Val::Undef
        }
        /* `/` of two run-time integers: the `nir_lower_idiv`
         * sequence ([`vs_idiv`]) */
        AluOp::Idiv => vs_idiv(vs, x(0), x(1))?,
        AluOp::B2i | AluOp::I2b | AluOp::Inot | AluOp::Bnot if x(0) == Val::Undef => Val::Undef,
        /* the 32-bit integer operations of the dEQP
         * operator suite's `*_vertex` cases, the compares
         * and bool logic (plan #377 lower-intval-2,
         * docs/notes/mali-deqp-intval.md section 8): an
         * integer stays 32 bits in every precision
         * (`caps->int16` is false), a boolean is a 0 / ~0
         * mask of its compare's width. Constants fold as
         * NIR's ([`fold_int`]). */
        AluOp::Imul
        | AluOp::Iand
        | AluOp::Ixor
        | AluOp::Ilt
        | AluOp::Ile
        | AluOp::Ine
        | AluOp::Ult
        | AluOp::Ule
        | AluOp::Imin
        | AluOp::Imax
        | AluOp::B2i
        | AluOp::I2b
        | AluOp::Inot
        | AluOp::Bnot => match fold_int(a, x(0), x(1)) {
            Some(v) => v,
            None => {
                let (p, q) = (x(0), x(1));
                match a {
                    /* `IMUL.i32` (deqp_intval_opvs_mul_ivec3_mediump) */
                    AluOp::Imul => vs.alu(Alu::Imul, p, q, Val::Undef)?,
                    /* `LSHIFT_AND.i32`, `LSHIFT_XOR.i32` */
                    AluOp::Iand => vs.alu(Alu::Iand, p, q, Val::Undef)?,
                    AluOp::Ixor => vs.alu(Alu::Ixor, p, q, Val::Undef)?,
                    /* `ICMP_OR.s32.lt.m1` (deqp_intval_opvs_less_ivec4);
                     * GLSL's `<=` is `ige` with its sources
                     * swapped (glsl_to_nir.cpp:2488) */
                    AluOp::Ilt => vs.alu(Alu::Icmp(Cmpf::Lt), p, q, Val::Undef)?,
                    AluOp::Ile => vs.alu(Alu::Icmp(Cmpf::Ge), q, p, Val::Undef)?,
                    AluOp::Ine => vs.alu(Alu::Icmp(Cmpf::Ne), p, q, Val::Undef)?,
                    AluOp::Ult => vs.alu(Alu::Ucmp(Cmpf::Lt), p, q, Val::Undef)?,
                    AluOp::Ule => vs.alu(Alu::Ucmp(Cmpf::Ge), q, p, Val::Undef)?,
                    /* `CSEL.s32.lt` / `.gt` (bifrost_compile.c:3061-3070) */
                    AluOp::Imin => vs.alu(Alu::Imin, p, q, Val::Undef)?,
                    AluOp::Imax => vs.alu(Alu::Imax, p, q, Val::Undef)?,
                    /* `MUX.i32 0, 1, b` */
                    AluOp::B2i => vs.alu(Alu::B2i, p, Val::Undef, Val::Undef)?,
                    /* `i2b(a)` is `ine(a, 0)`: of a bool
                     * uniform's word (0 / ~0 in the FAU,
                     * `UniformBooleanTrue`) it is the word
                     * itself (deqp_intval_uniapi_bool_vs's
                     * `CSEL.u32.eq r0, u5.w1, 0x0, ..`); of
                     * another integer the compare */
                    AluOp::I2b if vs_is_uniform_word(vs, m, p) => p,
                    AluOp::I2b => vs.alu(Alu::Icmp(Cmpf::Ne), p, Val::Const(0), Val::Undef)?,
                    /* `!` of a run-time boolean; the walk's
                     * users fold it (`bcsel(inot(a), b, c)`
                     * is `bcsel(a, c, b)` below) */
                    _ => vs.alu(Alu::Inot, p, Val::Undef, Val::Undef)?,
                }
            }
        },
        /* `%` with a run-time divisor and the unsigned
         * forms have no reference (ES 1.00 has neither) */
        AluOp::Udiv | AluOp::Umod | AluOp::Umin | AluOp::Umax => return Err(MaliError::IntValue),
        _ => return Ok(None),
    }))
}
