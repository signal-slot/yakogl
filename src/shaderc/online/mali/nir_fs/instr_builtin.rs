// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The transcendental, dot product, square root, fract, sign and fne arms
//! of [`walk_instr`].

use super::*;

/// The arms of [`walk_instr`] for transcendental functions, dot products,
/// square roots, fract, sign and fne, and the refusal of any other
/// operation, in their order: `None` when none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_builtin(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    op: &ir::Op,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    top: bool,
    lp: Option<Unroll<'_>>,
) -> Result<Option<[Val; 4]>, MaliError> {
    let at = id.0 as usize;
    let mut out = [Val::Undef; 4];
    match *op {
        ir::Op::Alu(a @ (AluOp::Fsin | AluOp::Fcos | AluOp::Flog2), s) => {
            let op = match a {
                AluOp::Fsin => Alu::Fsin,
                AluOp::Fcos => Alu::Fcos,
                _ => Alu::Flog2,
            };
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = lane(vals, s[0], i);
                /* of the fp32 result of another one, or of a mediump
                 * varying's lane a highp local took: the kernel on that
                 * fp32 word ([`Fs::transc32_operand`], deqp_flush_finish), asked
                 * first: such an operand is no mediump operation's
                 * ([`Fs::fp16_operand`]) */
                if f.transc32_operand(x) {
                    *o = f.op32(op, [x, Val::Undef, Val::Undef], at)?;
                    continue;
                }
                /* a mediump operation's operand from here, or a highp
                 * varying's lane under a kernel narrowed at its store
                 * ([`Fs::kernel_operand`]), asked once */
                let xv = f.kernel_operand(m, id.0, x)?;
                /* of a constant lane: NIR's fold, no instruction
                 * (deqp_fstransc_sin_const) */
                if let Val::Const(c) = xv {
                    let l = match op {
                        Alu::Fsin => mesa_fold::Libm::Sin,
                        Alu::Fcos => mesa_fold::Libm::Cos,
                        _ => mesa_fold::Libm::Log2,
                    };
                    *o = Val::Const(fold_libm16(m, l, s[0], i, c)?);
                    continue;
                }
                /* `log2` of a computed fp16 lane too (`pow`'s, gm2_fsarith_1:
                 * `F16_TO_F32 r0, r0^.h0`, then `FREXPE.f32.log`) */
                let computed = f.is_f16(x);
                /* of a mediump varying's lane: the kernel on the
                 * load's fp32 word itself, its `f2fmp` gone at the
                 * link as `exp2`'s (arith step 1b; deqp_arith_op_angle
                 * _sin_fs_mediump: `FMA.f32 r0, r2, u2.w0, u2.w1` of
                 * the loaded lane, no `F16_TO_F32`; [`Leaf::RawLane`]) */
                if f.varying_lane(xv) {
                    *o = f.node(op, [xv, Val::Undef, Val::Undef], at)?;
                    continue;
                }
                if !computed && (f.alu_of(x).is_some() || f.uniform_dword(x).is_none()) {
                    return Err(MaliError::Arithmetic);
                }
                *o = f.node(op, [x, Val::Undef, Val::Undef], at)?;
            }
        }
        /* `exp2` of a mediump lane, evaluated at fp32 (`bi_lower_bit_size`,
         * `bi_fexp_32`; [`exp2_rows`]): of a varying's lane, the load's
         * fp32 word itself, its `f2fmp` gone at the link (`f2f32(f2fmp(
         * a))` is `a`), the results narrowed in pairs (gm2_fsmisc_5:
         * `FMA_RSCALE.f32 r3, r3^, 0x3F800000, 0x0.neg, r4` of the
         * load's words, then `V2F32_TO_V2F16 r2, r2^, r3^`,
         * [`vectorise`]); of a uniform's component or a computed fp16
         * lane, widened and narrowed as `sin`'s is (gm2_fsmisc_6's
         * `F16_TO_F32 r0, r0^.h0` .. `FADD.f32 r0.h0, r0^, 0x0.neg`,
         * [`transc_rows`]). Of a constant there is no reference (no
         * fold here) */
        ir::Op::Alu(AluOp::Fexp2, s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = f.kernel_operand(m, id.0, lane(vals, s[0], i))?;
                /* `fexp2(fmul(flog2(a), b))` is `fpow(a, b)`
                 * (nir_opt_algebraic.py:1872; the front end's `pow`),
                 * `bi_fpow_32`: `log2(a)`, then `bi_fexp_32` with `b` as
                 * the scaled value and the log as the base (gm2_fsarith_1:
                 * `FMA_RSCALE.f32 r0, u8.w1, r0^, 0x0.neg, r2^` of 100.0).
                 * A constant `b` only, other than the exponents :1882-1886
                 * rewrite (1.0 to 4.0) */
                if let Some((a, y)) = f.pow_lanes(x) {
                    *o = f.node(Alu::Fpow, [a, y, Val::Undef], at)?;
                    continue;
                }
                if let Some((a, b)) = f.pow_of(x) {
                    if matches!(f32::from_bits(b), 1.0 | 2.0 | 3.0 | 4.0) {
                        return Err(MaliError::AlgebraicForm);
                    }
                    *o = f.node(Alu::Fpow, [a, Val::Const(b), Val::Undef], at)?;
                    continue;
                }
                /* of an int uniform's float, or of its product with a
                 * constant: an fp32 lane ([`exp2_wide32`]) */
                if exp2_wide32(f, x).is_some() {
                    *o = f.node(Alu::Fexp2, [x, Val::Undef, Val::Undef], at)?;
                    continue;
                }
                let varying = f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
                match x {
                    Val::Undef => return Err(MaliError::ColourForm),
                    Val::Const(c) => {
                        *o = Val::Const(fold_libm16(m, mesa_fold::Libm::Exp2, s[0], i, c)?);
                        continue;
                    }
                    _ if varying || f.uniform_dword(x).is_some() || f.is_f16(x) => {}
                    _ => return Err(MaliError::Arithmetic),
                }
                *o = f.node(Alu::Fexp2, [x, Val::Undef, Val::Undef], at)?;
            }
        }
        /* a mediump dot product (`dot`, and `normalize` and `length`'s
         * `Fdot(v, v)`): `nir_lower_alu_width`'s chain from the last
         * lane, its product then an `ffma` a lane, one 16-bit lane each
         * (fsvec_length_mediump: `FMA.v2f16 r1, r1^.h00, r1^.h00,
         * 0x0.neg` of z, then `.. r0.h11, r0.h11, r1^.h00` of y and
         * `.. r0^.h00, r0^.h00, r1^.h00` of x). The scalar is in every
         * lane the IR reads */
        ir::Op::Alu(a @ (AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4), s) => {
            let n = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                _ => 4,
            };
            let x = |f: &mut Fs<'_>, k: usize, i: usize| f.fp16_operand(lane(vals, s[k], i));
            /* a dot of constants the link made (`dot(v_unrelated,
             * vec4(1.0))` of a varying the vertex shader writes as
             * constants, invariance.*.common_subexpression_{0,3}):
             * NIR's fold of the 16-bit `fdot` ([`fold_fdot16`]); the
             * colour reads the folded lane (deqp_constres_cdot_*) */
            if (0..n).all(|i| (0..2).all(|k| matches!(lane(vals, s[k], i), Val::Const(_)))) {
                let c = |k: usize| {
                    core::array::from_fn(|i| match lane(vals, s[k], i) {
                        Val::Const(b) if i < n => b,
                        _ => 0,
                    })
                };
                out = [Val::Const(fold_fdot16(n, c(0), c(1))?); 4];
            }
            /* by a vector of 1.0s: `fmul(a, 1.0)` is `a` and `ffma(a,
             * 1.0, b)` `fadd(a, b)` (nir_opt_algebraic.py:311-314), the
             * chain a sum from the last lane (deqp_misc2_invariant_cse's
             * `dot(v_unrelated, vec4(1.0))`: `FADD.v2f16 r1, r1^.h00,
             * r1^.h11` of z and w, then `r0.h11, r1^.h00` of y and
             * `r0^.h00, r1^.h00` of x) */
            else if let Some(k) = (0..2).find(|&k| (0..n).all(|i| lane(vals, s[k], i) == Val::Const(F32_ONE))) {
                let mut acc = x(f, 1 - k, n - 1);
                for i in (0..n - 1).rev() {
                    let p = x(f, 1 - k, i);
                    if p == Val::Undef || acc == Val::Undef {
                        return Err(MaliError::ColourForm);
                    }
                    acc = f.node(Alu::Fadd, [p, acc, Val::Undef], at)?;
                }
                out = [acc; 4];
            } else {
                /* the second vector a negation (`reflect(-l, n)`'s
                 * `dot(N, I)`): every lane's product has the negated
                 * operand first ([`Fs::dot_operands`]) */
                let negation = |k: usize| matches!(m.def(s[k].val), Some(ir::Op::Alu(AluOp::Fneg, _)));
                let second = negation(1) && !negation(0);
                let (p, q) = (x(f, 0, n - 1), x(f, 1, n - 1));
                /* a negated lane CSE'd into an earlier product negates
                 * that product's first factor ([`Fs::dot_operands`]) only
                 * in a dot whose last lane does so as well (cel fs fea0's
                 * `reflect(-L, N)` after `dot(N, L)`, every lane): over a
                 * last lane's product that is the earlier dot's own
                 * (`dot(n, -l)` after `dot(n, l)` of `l` whose z is a
                 * negation, which Mesa grafts before it: no reference
                 * draws the walk's order) the lanes keep the earlier
                 * product's order, as before */
                let ((p, q), cse_neg) = f.dot_operands(p, q, second, true);
                let mut acc = f.op(AluOp::Fmul, p, q, at, Rule::None, None)?;
                let last = acc;
                let mut negated = false;
                for i in (0..n - 1).rev() {
                    let (p, q) = (x(f, 0, i), x(f, 1, i));
                    if p == Val::Undef || q == Val::Undef {
                        return Err(MaliError::ColourForm);
                    }
                    /* `ffma(fneg(a), fneg(b), c)` is `ffma(a, b, c)`
                     * (nir_opt_algebraic.py:2389): `dot(-p, -p)`'s lanes
                     * (gm2_cprod_1's `FMA.v2f16 r2, r0.h11, r0.h11, r2^.h00`) */
                    let (p, q) = match (f.alu_of(p), f.alu_of(q)) {
                        (Some((Alu::Fneg, [a, ..])), Some((Alu::Fneg, [b, ..]))) => (a, b),
                        _ => f.dot_operands(p, q, second, cse_neg).0,
                    };
                    negated |= matches!(f.alu_of(p), Some((Alu::Fneg, _)));
                    acc = f.node(Alu::Ffma, [p, q, acc], at)?;
                }
                /* a negated lane's product over a last lane's that is
                 * not negated: the form [`dot_forms`] checks */
                if let (true, Some((Alu::Fmul, _)), Val::Lane(z, _), Val::Lane(top, _)) =
                    (negated, f.alu_of(last), last, acc)
                {
                    *f.neg_dots.get_mut(f.n_neg_dots).ok_or(MaliError::FsOperandForm)? = (z, top);
                    f.n_neg_dots += 1;
                }
                out = [acc; 4];
            }
        }
        /* `inversesqrt` of a computed mediump lane, and `sqrt` as
         * `lower_fsqrt`'s `frcp(frsq(a))`: `FRSQ.f16`, then `FRCP.f16`,
         * on the lane's low half (fsvec_normalize_mediump's `FRSQ.f16
         * r2, r2^.h00`, fsvec_length_mediump's `FRSQ.f16 r0, r0^.h00`
         * then `FRCP.f16 r0, r0^.h00`). `inversesqrt` and `sqrt` of an fp16
         * uniform's half read it in place (fsarith_77_vtransc: `FRSQ.f16
         * r2, u2.w1.h11` of `u_v.w`; deqp_fsqrtu_sqrt_uvec4's `FRSQ.f16 r0,
         * u2.w0.h11`, then `FRCP.f16`), and of a constant lane is NIR's fold
         * (`inversesqrt(vec2(1.0, u_v.w))`'s first lane). Of another lane
         * the walk did not compute (a varying's) there is no reference;
         * nor of `frcp` alone (`1.0 / x`) */
        ir::Op::Alu(a @ (AluOp::Frsq | AluOp::Fsqrt), s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = f.fp16_operand(lane(vals, s[0], i));
                if x == Val::Undef {
                    return Err(MaliError::ColourForm);
                }
                if let (AluOp::Frsq, Val::Const(b)) = (a, x) {
                    *o = Val::Const(fold_rsq16(b)?);
                    continue;
                }
                if let (AluOp::Fsqrt, Val::Const(b)) = (a, x) {
                    *o = Val::Const(fold_libm16(m, mesa_fold::Libm::Sqrt, s[0], i, b)?);
                    continue;
                }
                if f.alu_of(x).is_none() && f.input_lane(x).is_none() && f.uniform_dword(x).is_none() {
                    return Err(MaliError::Arithmetic);
                }
                *o = f.node(Alu::Frsq, [x, Val::Undef, Val::Undef], at)?;
            }
            /* `lower_fsqrt` runs on the vector before the lanes are
             * split: every lane's `frsq`, then every lane's `frcp`
             * (gm2_fsmisc_1's four `FRSQ.f16`, then four `FRCP.f16`) */
            if a == AluOp::Fsqrt {
                for o in out.iter_mut().take(w).filter(|o| !matches!(o, Val::Const(_))) {
                    *o = f.node(Alu::Frcp, [*o, Val::Undef, Val::Undef], at)?;
                }
            }
        }
        /* `fract` of a mediump lane: `lower_ffract` (nir_opt_algebraic.py:
         * 546), `fadd(a, fneg(ffloor(a)))`, one 16-bit lane each
         * (fsvec_fract_mediump: `FROUND.v2f16.rtn r1, r0.h00`, then
         * `FADD.v2f16 r0, r0^.h00, r1^.neg.h00`). Of a constant there
         * is no reference */
        ir::Op::Alu(AluOp::Ffract, s) => {
            let w = width_of(m, ir::ValueId(id.0));
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = f.fp16_operand(lane(vals, s[0], i));
                match x {
                    Val::Undef => return Err(MaliError::ColourForm),
                    Val::Const(_) => return Err(MaliError::Arithmetic),
                    _ => {}
                }
                let fl = f.node(Alu::Ffloor, [x, Val::Undef, Val::Undef], at)?;
                let ng = f.neg(fl, at)?;
                *o = f.node(Alu::Fadd, [x, ng, Val::Undef], at)?;
            }
        }
        /* `sign` of a mediump lane: `lower_fsign` (nir_opt_algebraic.py:
         * 2818), `fsub(b2f(flt(0.0, a)), b2f(flt(a, 0.0)))`, each `b2f16`
         * folded into its compare's `.f1` result
         * (deqp_arith_op_common_sign_fs_mediump: `FCMP_OR.v2f16.lt.f1 r1,
         * 0x0, r0.h00`, `FCMP_OR.v2f16.lt.f1 r0, r0^.h00, 0x0`, `FADD.v2f16
         * r0, r1^.h00, r0^.neg.h00`). Of a constant the front end folds.
         * A highp `sign` is Mesa's fp32 one: of a highp value
         * (op_common_sign_fs_highp's `FCMP_OR.f32.lt.f1`), and `asin`'s
         * and `acos`'s, which the front end builds at 32 bits as Mesa
         * does (lower.rs; op_angle_acos_fs_mediump's `FCMP_OR.f32`):
         * [`sign32`] */
        ir::Op::Alu(AluOp::Fsign, ref s) if super::super::nir::class_of(m, ir::ValueId(id.0))? == ir::Prec::High => {
            out = match sign_consts(m, s[0], vals, width_of(m, ir::ValueId(id.0))) {
                Some(r) => r?,
                None => sign32(f, m, id, s, vals)?,
            };
        }
        ir::Op::Alu(AluOp::Fsign, s) => {
            let w = width_of(m, ir::ValueId(id.0));
            let u = Val::Undef;
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let x = f.fp16_operand(lane(vals, s[0], i));
                match x {
                    Val::Undef => return Err(MaliError::ColourForm),
                    Val::Const(c) => {
                        *o = Val::Const(fold_sign(m, s[0], i, c)?);
                        continue;
                    }
                    _ => {}
                }
                let p = f.node(Alu::Fcmp(Cmpf::Lt), [Val::Const(0), x, u], at)?;
                let p = f.node(Alu::B2f, [p, u, u], at)?;
                let q = f.node(Alu::Fcmp(Cmpf::Lt), [x, Val::Const(0), u], at)?;
                let q = f.node(Alu::B2f, [q, u, u], at)?;
                let n = f.neg(q, at)?;
                *o = f.node(Alu::Fadd, [p, n, u], at)?;
            }
        }
        /* float `!=` of two varyings' lanes: Mesa compares their fp32
         * words at either precision (`fneu_pan`, the `f2fmp` of each
         * gone at the link), the mask 32-bit and its `b2f16` a 16-bit
         * select (deqp_arith_op_binary_not_equal_fs_{mediump,highp},
         * op_float_notequal_fs_*: `FCMP_OR.f32.ne.m1 r0, r4^, r0^`, then
         * `MUX.v2i16 r0, 0x0, 0x3C000000.h11, r0^.h00`). The lanes are
         * read raw, so a highp varying does not make the shader mixed.
         * A varying's lane against a constant or a uniform, or an
         * integer's float against a constant, is [`super::fne_mixed`]'s;
         * another operand (a computed fp16 lane) has no reference */
        ir::Op::Alu(AluOp::Fne, s) => {
            let w = width_of(m, ir::ValueId(id.0));
            let varying = |f: &Fs<'_>, v: Val| f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
                if x == Val::Undef || y == Val::Undef {
                    if i > 0 {
                        break;
                    }
                    return Err(MaliError::ColourForm);
                }
                if let (Val::Const(p), Val::Const(q)) = (x, y) {
                    *o = fold_fne(m, s[0], s[1], i, p, q)?;
                    continue;
                }
                if !varying(f, x) || !varying(f, y) {
                    *o = match super::fne_mixed::fne_mixed(f, x, y, at)? {
                        Some(v) => v,
                        None => super::fs_reduce::fne_lane(f, x, y, at)?.ok_or(MaliError::Arithmetic)?,
                    };
                    continue;
                }
                *o = f.op32(Alu::Fcmp(Cmpf::Ne), [x, y, Val::Undef], at)?;
            }
        }
        ir::Op::Alu(..) => return Err(MaliError::Arithmetic),
        /* fp32: the load Mesa makes, as the vertex stage builds it
         * (nir.rs), CSE'd by what it loads */
        _ => return Ok(None),
    }
    Ok(Some(out))
}

/// `exp2` of the fp32 lane `x` of a mediump fragment shader: the float of
/// an int uniform's word (`i2f32`, which lower_precision does not lower),
/// alone or times a constant (`exp(float(c))`'s `fmul(i2f32(c), log2(e))`).
/// Mesa keeps that expression at fp32 and narrows its result where the
/// value is stored, as for the vertex stage's highp lanes: `exp2(i2f32(a))`
/// is `ldexp(1.0, a)` (nir_opt_algebraic.py:3300, `has_ldexp`; `LDEXP.f32
/// r0, 0x3F800000, u2.w0`, deqp_fexp2w32_exp2_int), any other operand
/// `bi_fexp_32` (bifrost_compile.c:2915-2921) of the product (`S32_TO_F32
/// r0, u2.w0`, `FMA.f32 r0, r0^, u2.w1, 0x0.neg`, then `FMA_RSCALE.f32`,
/// `F32_TO_S32`, `FEXP.f32`, deqp_fexp2w32_exp_int), each narrowed alone
/// (`FADD.f32 r0.h0, r0^, 0x0.neg`; [`Leaf::Exp32`]). Some((the int
/// uniform's front-end dword, the constant and whether it is the product's
/// first source)), the constant None for `ldexp`.
pub(super) fn exp2_wide32(f: &Fs<'_>, x: Val) -> Option<(u16, Option<(u32, bool)>)> {
    let Val::Lane(n, _) = x else { return None };
    if f.nir.nodes[n as usize].bits != 32 {
        return None;
    }
    if let Some(d) = f.int_uniform_float(x) {
        return Some((d, None));
    }
    match f.alu_of(x)? {
        (Alu::Fmul, [a, Val::Const(k), _]) => Some((f.int_uniform_float(a)?, Some((k, false)))),
        (Alu::Fmul, [Val::Const(k), a, _]) => Some((f.int_uniform_float(a)?, Some((k, true)))),
        _ => None,
    }
}

impl Fs<'_> {
    /// `x` is what a fragment `sin`, `cos` or `log2` takes at fp32 with no
    /// conversion: the lane of a mediump varying that a local declared
    /// highp took ([`Fs::hp_root`]; Mesa's local holds the load's fp32
    /// word), or the fp32 result of such an operation
    /// ([`Fs::transc32_lane`]). deqp_flush_finish: `highp vec4 color =
    /// v_coord; color = sin(color);` ten times, each kernel reading the
    /// one before it. A highp varying's own lane is not one: its `sin` and
    /// `cos` stay with the varying's arm (`tan`'s kernels,
    /// deqp_highpfs_hp_tan_vec3).
    pub(super) fn transc32_operand(&self, x: Val) -> bool {
        let root = !self.prec.highp
            && self.input_lane(x).is_some_and(|(loc, c)| {
                loc < 32
                    && self.prec.other >> (self.mat_base(loc) & 31) & 1 == 0
                    && self.hp_root >> (4 * u32::from(loc) + u32::from(c & 3)) & 1 != 0
            });
        root || self.transc32_lane(x)
    }

    /// `v` is the fp32 `sin`, `cos` or `log2` of such an operand
    /// ([`Fs::transc32_operand`]): a value of the highp local's island
    /// ([`Fs::hp32`]), narrowed where a mediump variable takes it.
    pub(super) fn transc32_lane(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Fsin | Alu::Fcos | Alu::Flog2), bits: 32, width: 1, src } => {
                self.transc32_operand(src[0])
            }
            _ => false,
        }
    }
}
