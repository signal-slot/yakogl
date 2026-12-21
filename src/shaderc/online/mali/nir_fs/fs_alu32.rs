// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: the fp32 lanes and their operations.

use super::*;

impl<'s> Fs<'s> {
    /// One lane of a highp shader's IR operation, as Mesa's NIR has it
    /// after the lowerings its options ask for (`bifrost_compile.h`
    /// `DEFINE_OPTIONS`, nir_opt_algebraic.py), each named at its arm; `s`
    /// are the lane's sources.
    pub(super) fn lane32(
        &mut self,
        m: &Module<'_>,
        a: AluOp,
        srcs: &[ir::Src; 3],
        s: [Val; 3],
        at: usize,
    ) -> Result<Val, MaliError> {
        let [x, y, z] = s;
        let u = Val::Undef;
        const F32_ZERO: u32 = 0;
        const F32_ONE: u32 = 0x3f80_0000;
        /* `nir_opt_constant_folding` of the integer arithmetic an unrolled
         * loop's counter leaves (its step, its test, its conversion): the
         * walk folds them so the loop's test is a constant ([`walk_loop`]);
         * a test that also reads the counter (`top > 0.5 && i == 2`,
         * gl_test's databreak) by `iand(a, 0)` and `iand(a, -1)`
         * (nir_opt_algebraic.py:1716-1717) */
        if let Some(v) = nir::fold_int(a, x, y) {
            return Ok(v);
        }
        match a {
            /* `fadd(fadd(a, b), #c)`, the inner sum used once and of no
             * constant, is `fadd(fadd(a, c), b)`, a product kept for `b`
             * (nir_opt_algebraic.py:2399-2400, "Prefer moving out a
             * multiplication", a commutative match: the inner sum's own
             * order first, then swapped). Measured: femtovg's dither,
             * `fract(52.98 * t) - 0.5`, whose lowered `ffract` is `fadd(p,
             * fneg(ffloor(p)))`: `FADD -floor, -0.5` then `FADD .., p`
             * (fvg_fill_gradient*.expect.json) */
            /* a matrix product's lane, the front end's `ffma(c0, x0,
             * fmul(c1, y1))` (GLSL's `fadd(fmul(c0, x0), fmul(c1, y1))`,
             * lower_mat_op_to_vec.cpp:132-150), used once, plus a value that
             * is not a product: `fadd(fadd(a(is_fmul), b(is_fmul)), c)` is
             * `fadd(fadd(a, c), b)` (nir_opt_algebraic.py:2419), which the
             * late fusion makes `ffma(c1, y1, ffma(c0, x0, c))`, the inner
             * term first ([`Fs::alu32`]'s `mat3 * vec3(p, 1.0)` is the same
             * rule). Measured: case 80's `m[1][0] - m[0][0]` of `m *= m`,
             * `FMA.f32 r3, r9^, r6, r3^.neg` then `FMA.f32 r3, r6^, r9^, r3^`
             * (other_80_matdyn.expect.json words 29 and 31) */
            AluOp::Fadd if self.mat_sum(m, srcs, x, y).is_some() => match self.mat_sum(m, srcs, x, y) {
                Some((c0, x0, c1, y1, c)) => {
                    let inner = self.op32(Alu::Ffma, [c0, x0, c], at)?;
                    self.op32(Alu::Ffma, [c1, y1, inner], at)
                }
                None => Err(MaliError::Defect(Defect::IrIndex)),
            },
            AluOp::Fadd => {
                let once = |k: usize| ir_uses(m, srcs[k].val) == 1;
                let inner = match (x, y) {
                    (o, Val::Const(_)) if once(0) => Some((o, y)),
                    (Val::Const(_), o) if once(1) => Some((o, x)),
                    _ => None,
                };
                let sum = inner.and_then(|(o, c)| match self.alu_of(o) {
                    Some((Alu::Fadd, [p, q, _])) if !matches!(p, Val::Const(_)) && !matches!(q, Val::Const(_)) => {
                        Some((p, q, c))
                    }
                    _ => None,
                });
                match sum {
                    Some((p, q, c)) => {
                        let (a, b) = if !self.is_fmul(q) && self.is_fmul(p) { (q, p) } else { (p, q) };
                        let s = self.op32(Alu::Fadd, [a, c, u], at)?;
                        self.op32(Alu::Fadd, [s, b, u], at)
                    }
                    /* `fadd(a, a)` is `fmul(a, 2.0)` (nir_opt_algebraic.py:274),
                     * which fuses with its sum: case 80's `s[1][1]` of `s = m +
                     * m`, `FMA.f32 r3, u3.w1, 0x40000000, r3^`
                     * (other_80_matdyn.expect.json word 43). Not in an
                     * unrolled loop, whose passes' sums of products the
                     * reassociation above folds as they are (s6_discloop's
                     * byte-equal `fmul u_w, 10.0`) */
                    /* a product with a constant, though, is two products in
                     * NIR (the lanes of two vector products CSE'd here), so
                     * the distributive law takes it first, the graph's
                     * `fadd(fmul(a, b), fmul(a, c))` ([`nir::Nir::alu`]):
                     * deqp_misc_constmat_mat4_highp's `res[0].x + res[1].y`
                     * of `1.0 * v` twice, then `v * 4.0` (`FMA.f32 r1, r0,
                     * 0x44000000.h1, 0x0.neg`) */
                    None if x == y && self.loops == 0 && self.prod_of(x).is_none() => {
                        self.op32(Alu::Fmul, [x, Val::Const(F32_TWO), u], at)
                    }
                    None => self.op32(Alu::Fadd, [x, y, u], at),
                }
            }
            /* `fmul(fneg(b2f(a)), b)` is `bcsel(a, fneg(b), 0.0)`
             * (nir_opt_algebraic.py:1696), a form no reference draws: refused
             * before the graph's `fmul(fneg(a), b)` rule rewrites it */
            AluOp::Fmul if [x, y].iter().any(|v| self.is_neg_b2f(*v)) => Err(MaliError::AlgebraicForm),
            /* a mediump shader's product of a constant and a boolean's float
             * (case 218's `32.0 * right`, `right = step(32.0, gl_FragCoord.x)`
             * a mediump local): both operands mediump, lower_precision lowers
             * the product to fp16 inside the fp32 tree of the highp
             * gl_FragCoord ([`Fs::fc32`]), where NIR's `fmul(b2f(a), #b)` is
             * `bcsel(a, b, 0.0)` (nir_opt_algebraic.py:1695: the product's one
             * user is the `f2f32` back into the tree, not an `fadd`), and the
             * `f2f32` of a select of two constants is the select of the
             * converted constants (:1022-1032). Measured: `CSEL.u32.eq r3,
             * r2, 0x0, u3.w1, r3^` (fsarith_218_shadowcmp.expect.json, with
             * the `fneg` folded in below). A highp shader's product stays
             * fp32 and, used by an `fadd`, fuses ([`b2f_products`]) */
            AluOp::Fmul
                if !self.prec.highp
                    && [(x, y), (y, x)]
                        .iter()
                        .any(|&(k, b)| matches!(k, Val::Const(_)) && matches!(self.alu_of(b), Some((Alu::B2f, _)))) =>
            {
                let (k, b) = if matches!(x, Val::Const(_)) { (x, y) } else { (y, x) };
                match self.alu_of(b) {
                    Some((Alu::B2f, [c, ..])) => self.op32(Alu::Bcsel, [c, k, Val::Const(0)], at),
                    _ => Err(MaliError::Defect(Defect::IrIndex)),
                }
            }
            /* a select of constants times a constant is the select of the
             * products (nir_opt_algebraic.py:1032, then each enclosing
             * select): case 80's `arr[i] * 0.5` over `(0.125, 0.25, 0.5)` is
             * `bcsel(ilt(i, 1), 0.0625, bcsel(ilt(i, 2), 0.125, 0.25))`,
             * other_80_matdyn.expect.json words 1-5 */
            AluOp::Fmul
                if [(x, y), (y, x)].iter().any(|&(t, k)| {
                    matches!(k, Val::Const(_)) && !matches!(t, Val::Const(_)) && self.const_select(t, 3)
                }) =>
            {
                let (t, k) = if matches!(y, Val::Const(_)) { (x, y) } else { (y, x) };
                match k {
                    Val::Const(k) => self.scaled_select(t, k, at),
                    _ => Err(MaliError::Defect(Defect::IrIndex)),
                }
            }
            /* a lane of a constant matrix column holding -1.0 times a
             * vector's lane (`const_col_chain` leaves it): `fmul(a, -1.0)`
             * is `fneg(a)` (nir_opt_algebraic.py:296) on the scalar lane, the
             * column's other lanes not -1.0, which the late fusion takes as
             * the `ffma`'s negated addend
             * (deqp_s3b_hpmat_mul_const_mat2_vec2: `FMA.f32 r1, u2.w1, r0,
             * r1^.neg` of `0.6 * v.x - v.y`) */
            AluOp::Fmul if self.nir.nonuniform_const && minus_one_lane(x, y).is_some() => {
                let o = minus_one_lane(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                self.op32(Alu::Fneg, [o, u, u], at)
            }
            /* a constant GLSL IR's `reassociate_constant` never saw, times a
             * product with a constant: `fmul(#a, fmul(b, #c))` is
             * `fmul(fmul(a, c), b)`, the folded constant first
             * (nir_opt_algebraic.py:2406, "Reassociate constants"). Two
             * shapes reach NIR so: in an unrolled loop the counter's
             * constant (computed; measured: s6_discloop's `acc +=
             * vec3(1.0, 2.0, 3.0) * u_w * float(i + 1)`, whose passes end as
             * Mesa's `fmul u_w, 10.0`), and a source constant times a local
             * `opt_tree_grafting` keeps, so the product was another tree
             * (measured: fbload_predlive_fs_coord's `a * 2.0` of `float a =
             * u_q * 3.0`, `fmul 6.0, u_q`). A constant on the right of one
             * tree ends the same when GLSL IR reassociates it
             * (opt_algebraic.cpp:175-217: `(b * #c) * #a` and `(#c * b) *
             * #a` are `(a * c) * b` and `(c * a) * b`) and when it does not
             * (a division, which GLSL IR keeps and NIR's `lower_fdiv` makes
             * a product; measured: prec_82's `p.x * 4.0 / 255.0`, `FMA.f32
             * r1, u3.w0, r1^, 0x0.neg` with `u3.w0` = 4/255). One on the
             * left of one tree GLSL IR makes `b * (a * c)`, the other
             * order: the vertex stage's refusal ([`Nir::alu`]) */
            AluOp::Fmul
                if self.loops > 0
                    || matches!(y, Val::Const(_))
                    || [0, 1].iter().any(|&k| kept_local(m, self.grafted, srcs[k])) =>
            {
                /* the counter's conversion (`float(i + 1)`), not a constant
                 * of the source (a constructor's reach through a temporary) */
                let computed = |k: usize| matches!(m.def(srcs[k].val), Some(ir::Op::Alu(..)));
                let local = |k: usize| kept_local(m, self.grafted, srcs[k]);
                let outer = match (x, y) {
                    (Val::Const(c), o) if computed(0) || local(1) => Some((c, o)),
                    (o, Val::Const(c)) => Some((c, o)),
                    _ => None,
                };
                let inner = outer.and_then(|(c2, o)| match (o, self.alu_of(o)) {
                    (
                        Val::Lane(n, _),
                        Some((Alu::Fmul, [Val::Const(c1), b, _]) | (Alu::Fmul, [b, Val::Const(c1), _])),
                    ) => Some((c2, c1, b, n)),
                    _ => None,
                });
                /* `fmul(fmul(a, b), #c)`, the inner product used once and of
                 * no constant, is `fmul(fmul(a, c), b)` (nir_opt_algebraic.py:
                 * 2394, "Reassociate constants"): glmark2's `FragCoord.x *
                 * FragCoord.y * 0.0001` of the island, `FMA.f32 r0, r0^,
                 * u3.w0, 0x0.neg` then `FMA.f32 r0, r0^, r1^, 0x0.neg`
                 * (gm2_cf_call_fs.expect.json). Only on the island
                 * ([`Fs::fc32`]): the highp shaders' products no reference
                 * of this rule draws keep their order */
                let plain =
                    outer.filter(|_| inner.is_none() && matches!(y, Val::Const(_))).and_then(|(c, o)| {
                        match self.alu_of(o) {
                            Some((Alu::Fmul, [p, q, _]))
                                if ir_uses(m, srcs[0].val) == 1
                                    && !matches!(p, Val::Const(_))
                                    && !matches!(q, Val::Const(_))
                                    && self.fc32(o) =>
                            {
                                Some((c, p, q))
                            }
                            _ => None,
                        }
                    });
                match (inner, plain) {
                    (Some((c2, c1, b, n)), _) => {
                        let saved = self.nir.nonuniform_const;
                        self.nir.nonuniform_const |= self.nir.nonuniform[n as usize];
                        let folded = self.op32(Alu::Fmul, [Val::Const(c2), Val::Const(c1), u], at);
                        let r = folded.and_then(|c| self.op32(Alu::Fmul, [c, b, u], at));
                        self.nir.nonuniform_const = saved;
                        r
                    }
                    (None, Some((c, p, q))) => {
                        let pc = self.op32(Alu::Fmul, [p, Val::Const(c), u], at)?;
                        self.op32(Alu::Fmul, [pc, q, u], at)
                    }
                    (None, None) => self.op32(Alu::Fmul, [x, y, u], at),
                }
            }
            AluOp::Fmul => self.op32(Alu::Fmul, [x, y, u], at),
            /* `fneg` of a select of two constants used once is the select of
             * the negated constants (nir_opt_algebraic.py:1126): case 218's
             * `x - 32.0 * right` is `fadd(x, bcsel(c, -32.0, -0.0))`, `CSEL
             * .u32.eq r3, r2, 0x0, u3.w1, r3^` of `0x80000000` and
             * `0xC2000000` then `FADD.f32 r0, r0^, r3^` */
            AluOp::Fneg
                if ir_uses(m, srcs[0].val) == 1
                    && matches!(self.alu_of(x), Some((Alu::Bcsel, [_, Val::Const(_), Val::Const(_)]))) =>
            {
                match self.alu_of(x) {
                    Some((Alu::Bcsel, [c, Val::Const(p), Val::Const(q)])) => {
                        self.op32(Alu::Bcsel, [c, Val::Const(p ^ F32_NEG_ZERO), Val::Const(q ^ F32_NEG_ZERO)], at)
                    }
                    _ => Err(MaliError::Defect(Defect::IrIndex)),
                }
            }
            AluOp::Fneg => self.op32(Alu::Fneg, [x, u, u], at),
            /* `fabs(a)` of a value range analysis finds not negative is `a`
             * (nir_opt_algebraic.py:2020; measured: atan2's `|tan|` and
             * `|u|`, a select of `1.0` and a product of two `fabs`, and its
             * reciprocal: `FCMP.ge 1.0, tan` and `FMA u, ..` with no `.abs`,
             * fvg_fill_gradient_conic*.expect.json) */
            AluOp::Fabs if self.not_negative(x) => Ok(x),
            AluOp::Fabs => self.op32(Alu::Fabs, [x, u, u], at),
            /* `fmax(a, 0.0)` is `fclamp_pos(a)` (bifrost_nir_algebraic.py:34),
             * `FCLAMP .clamp_0_inf`: measured on femtovg's `max(d, 0.0)`
             * (fvg_fill_color_nodiscard.expect.json, `FADD.f32.clamp_0_inf`
             * where the producer has another use) */
            AluOp::Fmax if y == Val::Const(F32_ZERO) => self.op32(Alu::Fclamp(clamp::ZERO_INF), [x, u, u], at),
            AluOp::Fmax if x == Val::Const(F32_ZERO) => self.op32(Alu::Fclamp(clamp::ZERO_INF), [y, u, u], at),
            AluOp::Fmax => self.op32(Alu::Fmax, [x, y, u], at),
            /* `fmin(fmax(a, 0.0), 1.0)` is `fsat(a)` (nir_opt_algebraic.py:1088;
             * both commutative, so in either order) */
            AluOp::Fmin => {
                /* the `fmax(a, 0.0)` is already the `fclamp_pos` node the
                 * Fmax arm made (NIR makes `fsat` first, in the loop, and
                 * `fclamp_pos` of what is left, late) */
                let sat = |f: &Self, p: Val, q: Val| match (f.alu_of(p), q) {
                    (Some((Alu::Fclamp(clamp::ZERO_INF), [a, ..])), Val::Const(F32_ONE)) => Some(a),
                    _ => None,
                };
                match sat(self, x, y).or_else(|| sat(self, y, x)) {
                    Some(a) => self.op32(Alu::Fclamp(clamp::ZERO_ONE), [a, u, u], at),
                    None => self.op32(Alu::Fmin, [x, y, u], at),
                }
            }
            /* `a / b` is `a * rcp(b)` from the front end */
            AluOp::Frcp => self.op32(Alu::Frcp, [x, u, u], at),
            /* `lower_fsqrt`: `frcp(frsq(a))` (nir_opt_algebraic.py:1908) */
            /* of a constant: the GLSL front end's `sqrtf`, as the vertex
             * walk folds it (`frcp(frsq(0.0))` is no fold of `sqrt(0.0)`;
             * deqp_kfold_k4_acos_vec2_fs's `acos(1.0)`, whose expansion
             * holds `sqrt(1.0 - 1.0)`) */
            AluOp::Fsqrt if matches!(x, Val::Const(_)) => {
                let Val::Const(c) = x else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let r = crate::shaderc::online::fold::fold_float(AluOp::Fsqrt, c, 0, 0);
                r.filter(|r| nir::plain(*r)).map(Val::Const).ok_or(MaliError::ConstantFold)
            }
            AluOp::Fsqrt => {
                let r = self.op32(Alu::Frsq, [x, u, u], at)?;
                self.op32(Alu::Frcp, [r, u, u], at)
            }
            AluOp::Frsq => self.op32(Alu::Frsq, [x, u, u], at),
            AluOp::Ffloor => self.op32(Alu::Ffloor, [x, u, u], at),
            AluOp::Fceil => self.op32(Alu::Fceil, [x, u, u], at),
            /* `lower_ffract` (arch < 11): `fsub(a, ffloor(a))` (:546) */
            AluOp::Ffract => {
                let fl = self.op32(Alu::Ffloor, [x, u, u], at)?;
                let n = self.op32(Alu::Fneg, [fl, u, u], at)?;
                self.op32(Alu::Fadd, [x, n, u], at)
            }
            /* `lower_fsign`: `fsub(b2f(flt(0.0, a)), b2f(flt(a, 0.0)))` (:2818) */
            AluOp::Fsign => {
                let p = self.op32(Alu::Fcmp(Cmpf::Lt), [Val::Const(F32_ZERO), x, u], at)?;
                let p = self.op32(Alu::B2f, [p, u, u], at)?;
                let q = self.op32(Alu::Fcmp(Cmpf::Lt), [x, Val::Const(F32_ZERO), u], at)?;
                let q = self.op32(Alu::B2f, [q, u, u], at)?;
                let n = self.op32(Alu::Fneg, [q, u, u], at)?;
                self.op32(Alu::Fadd, [p, n, u], at)
            }
            /* `flt(#a, b2f(c))` of a constant in (0, 1) is `c`: bifrost
             * lowers `b2f` to `bcsel_pan(c, 1.0, 0.0)` (bifrost_nir_algebraic.py:
             * 128), NIR moves the compare into the select's constants
             * (nir_opt_algebraic.py:3415-3432, `flt(bcsel(a, #b, #c), #d)`
             * to `bcsel(a, flt(b, d), flt(c, d))`, and the mirrored form),
             * folds them and makes `bcsel(c, true, false)` `c`. Measured:
             * case 218's `right > 0.5` of `right = step(32.0, gl_FragCoord.x)`
             * tests `step`'s own `FCMP_OR.f32.ge.m1` mask
             * (fsarith_218_shadowcmp.expect.json) */
            AluOp::Flt
                if matches!(x, Val::Const(k) if f32::from_bits(k) > 0.0 && f32::from_bits(k) < 1.0)
                    && matches!(self.alu_of(y), Some((Alu::B2f, _))) =>
            {
                match self.alu_of(y) {
                    Some((Alu::B2f, [c, ..])) => Ok(c),
                    _ => Err(MaliError::Defect(Defect::IrIndex)),
                }
            }
            AluOp::Flt => self.op32(Alu::Fcmp(Cmpf::Lt), [x, y, u], at),
            /* GLSL's `<=` is `fge` with its sources swapped (glsl_to_nir.cpp:2488) */
            AluOp::Fle => self.op32(Alu::Fcmp(Cmpf::Ge), [y, x, u], at),
            AluOp::Feq => self.op32(Alu::Fcmp(Cmpf::Eq), [x, y, u], at),
            AluOp::Ilt => self.op32(Alu::Icmp(Cmpf::Lt), [x, y, u], at),
            AluOp::Ile => self.op32(Alu::Icmp(Cmpf::Ge), [y, x, u], at),
            /* `ieq_pan` (femtovg's `texType == 1`); measured:
             * fvg_texture_copy_unclipped.expect.json's `ICMP_OR.u32.eq.m1` */
            /* `ieq(b, true)` of a boolean is `b` (nir_opt_algebraic.py),
             * the mediump arm's rule ([`Fs::int_lane`]): dEQP's `isOk(a,
             * b)` of a `true` constant and a `bool` uniform is the
             * uniform's word (deqp_misc_cmp_notequal_vec2, no compare) */
            AluOp::Ieq if x == Val::Const(u32::MAX) && bool_uniform32(m, srcs[1]) => Ok(y),
            AluOp::Ieq if y == Val::Const(u32::MAX) && bool_uniform32(m, srcs[0]) => Ok(x),
            AluOp::Ieq => self.op32(Alu::Icmp(Cmpf::Eq), [x, y, u], at),
            AluOp::B2f => self.op32(Alu::B2f, [x, u, u], at),
            /* a `bool` uniform's `i2b` is its word itself: GL stores true
             * as ~0 (`UniformBooleanTrue`), and Mesa's NIR reads the 32-bit
             * word as the boolean, no compare (deqp_misc_cmp_notequal_vec2:
             * `MOV.i32 r0, u2.w0`, then the `MUX.v2i16` of its `b2f16`),
             * as the mediump arm does ([`Fs::int_lane`]) */
            AluOp::I2b if bool_uniform32(m, srcs[0]) => Ok(x),
            /* `bcsel(a, 1.0, 0.0)` is `b2f(a)` (nir_opt_algebraic.py:2067),
             * so the colour's conversion is `b2f16` (measured: gl_test's
             * databreak, `top > 0.5 ? 1.0 : 0.0`, `MUX.v2i16 r0, 0x0,
             * 0x3C000000.h11, r0^.h00` in case87_databreak.expect.json) */
            AluOp::Bcsel if y == Val::Const(F32_ONE) && z == Val::Const(F32_ZERO) => self.op32(Alu::B2f, [x, u, u], at),
            /* `bcsel(a, b, b)` is `b` (nir_opt_algebraic.py): builtin_98's
             * alpha `cond ? 1.0 : 1.0` */
            AluOp::Bcsel if y == z => Ok(y),
            AluOp::Bcsel => self.op32(Alu::Bcsel, [x, y, z], at),
            /* `f2i(fadd(a, b))` of an integral, non-negative `a` and a `b` in
             * (0, 1) is `f2i(a)`, and `f2i32(u2f32(a@16))` is `u2u32(a)`
             * (nir_opt_algebraic.py:1955-1958): `int(gl_FragCoord.x)` is the
             * pixel's own x, `U16_TO_U32 r1, r59^.h0`
             * (fbload_fbload.expect.json) */
            AluOp::F2i => match self.pixel_lane(x) {
                Some(px) => self.op32(Alu::U2u32, [px, u, u], at),
                None => self.op32(Alu::F2i, [x, u, u], at),
            },
            /* the same rules of `f2u` (:1955, :1957): `uint(gl_FragCoord.x)`
             * is `U16_TO_U32 r3, r59^.h0` (intuni_intrt.expect.json) */
            AluOp::F2u => match self.pixel_lane(x) {
                Some(px) => self.op32(Alu::U2u32, [px, u, u], at),
                None => self.op32(Alu::F2u, [x, u, u], at),
            },
            /* `i2f32(iand(a, 0xff))` and `i2f32(iand(ishr(a, 8k), 0xff))`
             * are `u2f32(extract_u8(a, k))` (nir_opt_algebraic.py's
             * extract rules), `U8_TO_F32 a.bk` (intuni_ishr.expect.json) */
            AluOp::I2f => {
                let byte = match self.alu_of(x) {
                    Some((Alu::Iand, [a, Val::Const(0xff), _] | [Val::Const(0xff), a, _])) => match self.alu_of(a) {
                        Some((Alu::Ishr | Alu::Ushr, [b, Val::Const(s @ (8 | 16 | 24)), _])) => Some((b, s / 8)),
                        _ => Some((a, 0)),
                    },
                    _ => None,
                };
                match (byte, self.alu_of(x)) {
                    (Some((b, k)), _) => self.op32(Alu::U8f32(k as u8), [b, u, u], at),
                    /* `i2f32(f2i32(a))` is `ftrunc(a)` (nir_opt_algebraic.py:
                     * 1250): intloop_loop_exit's `float(n)` of `int n =
                     * int(x)`, `FROUND.f32.rtz` of the product */
                    (None, Some((Alu::F2i, [a, ..]))) => self.op32(Alu::Ftrunc, [a, u, u], at),
                    (None, _) => self.op32(Alu::I2f, [x, u, u], at),
                }
            }
            /* `u2f32` of a smooth lane: case 199's `float(u >> 2u)`, which
             * the link moves into the vertex shader (fsarith_199_es3trunc,
             * its varying program's `U32_TO_F32`) */
            AluOp::U2f => self.op32(Alu::U2f, [x, u, u], at),
            /* GLSL's `a - b` is `iadd(a, ineg(b))`, which is `isub(a, b)`
             * (nir_opt_algebraic.py, as the vertex stage's arm, nir.rs);
             * the `ineg` is left to the colour's reach: case 199's
             * `(i >> 1) - (i << 3)`, `ISUB.s32` (fsarith_199_es3trunc) */
            AluOp::Iadd => match (self.alu_of(x), self.alu_of(y)) {
                (_, Some((Alu::Ineg, [b, ..]))) => self.op32(Alu::Isub, [x, b, u], at),
                (Some((Alu::Ineg, [b, ..])), _) => self.op32(Alu::Isub, [y, b, u], at),
                _ => self.op32(Alu::Iadd, [x, y, u], at),
            },
            AluOp::Ineg => self.op32(Alu::Ineg, [x, u, u], at),
            /* `imul`, `IMUL.i32` (`bi_imul_i32`; the vertex stage's, which
             * the link moves gl_test 241/242's `v_in0 * v_in1` into:
             * es3prec_int_highp_mul.expect.json's varying program) */
            AluOp::Imul => self.op32(Alu::Imul, [x, y, u], at),
            AluOp::Iand => self.op32(Alu::Iand, [x, y, u], at),
            AluOp::Ishl => self.op32(Alu::Ishl, [x, y, u], at),
            AluOp::Ishr => self.op32(Alu::Ishr, [x, y, u], at),
            AluOp::Ushr => self.op32(Alu::Ushr, [x, y, u], at),
            /* `trunc()`, `FROUND.f32.rtz`; of `-v.x` the `fneg` node stays,
             * a source modifier (fsarith_199_es3trunc's `FROUND.f32.rtz r1,
             * r2^.neg`) */
            AluOp::Ftrunc => self.op32(Alu::Ftrunc, [x, u, u], at),
            /* every front-end ffma is `FMA.f32` with its sources in order: a
             * matrix product's term (the vertex stage's rule, here also of a
             * mat3 built from a vec4 array's elements, femtovg's
             * `scissorMat`; a last column scaled by the constant 1.0 is
             * [`Fs::alu32`]'s) and a built-in's, `mix()` (nir_lower_flrp)
             * and atan's polynomial (fvg_fill_gradient*.expect.json) */
            /* `ffma(k, fneg(b), c)` of a constant `k`: NIR moves the fneg
             * out of the product and folds it into the constant
             * (`fmul(a, fneg(b))` is `fneg(fmul(a, b))`, the late fusion's
             * `ffma(fneg(a), b, c)`): `mod(n, 16.0)`'s `FMA.f32 r4,
             * u3.w0, r4^, r3` of -16.0 (builtin_98.expect.json) */
            AluOp::Ffma => match (x, self.alu_of(y)) {
                (Val::Const(k), Some((Alu::Fneg, [b, ..]))) => {
                    self.op32(Alu::Ffma, [Val::Const(k ^ F32_NEG_ZERO), b, z], at)
                }
                _ => self.op32(Alu::Ffma, [x, y, z], at),
            },
            /* `!=`: `fneu_pan`/`ine_pan`, the operands in order as `Feq`/`Ieq`,
             * `FCMP_OR.f32.ne.m1` and `ICMP_OR.u32.ne.m1`
             * (deqp_misc_cmp_fne_hp, deqp_misc_cmp_ine0_hp) */
            AluOp::Fne => self.op32(Alu::Fcmp(Cmpf::Ne), [x, y, u], at),
            AluOp::Ine => self.op32(Alu::Icmp(Cmpf::Ne), [x, y, u], at),
            /* `inot` of a compare used once is the inverse compare
             * (nir_opt_algebraic.py: `inot(flt(a, b))` is `fge(a, b)`):
             * `step(e, x)`'s `!(x < e)` is `fge_pan x, e`, `FCMP_OR.f32.ge.m1`
             * (case 218, fsarith_218_shadowcmp.expect.json) */
            AluOp::Bnot | AluOp::Inot if ir_uses(m, srcs[0].val) == 1 => self.inverse_compare(x),
            /* the masks of a run-time index's store tree (glsl.rs
             * `ilt_trees`): `iand(d2, inot(d1))` and `ior(d1, d2)` of a
             * compare used more than once, which nir_opt_algebraic.py:742
             * leaves (other_80_matdyn.expect.json words 8-12) */
            AluOp::Inot => self.op32(Alu::Inot, [x, u, u], at),
            AluOp::Ior => self.op32(Alu::Ior, [x, y, u], at),
            /* `pow(a, #b)`, the front end's `exp2(b * log2(a))`
             * (nir_opt_algebraic.py:1872's `fpow`, `bi_fpow_32`; gm2_fsarith_2:
             * `FREXPE.f32.log` .. `FMA_RSCALE.f32 r0, u11.w1, r0^, 0x0.neg,
             * r2^`): the `log2` a node the `pow` reads, left to the dead
             * code; `log2` and `exp2` alone have no highp reference */
            AluOp::Flog2 => self.op32(Alu::Flog2, [x, u, u], at),
            /* `sin`, `cos` of a highp varying's island in a mediump shader
             * ([`Fs::hp32`]): the fp32 kernel on the load's word, narrowed
             * where a mediump variable takes it (deqp_highpfs_hp_sin_vec3:
             * the three kernels, then three `FADD.f32 rN.h0`). A highp
             * shader's has no reference (deqp_arith_constexpr_fsin_fs_highp
             * keeps its refusal) */
            AluOp::Fsin if !self.prec.highp => self.op32(Alu::Fsin, [x, u, u], at),
            AluOp::Fcos if !self.prec.highp => self.op32(Alu::Fcos, [x, u, u], at),
            AluOp::Fexp2 => match self.pow32_of(x) {
                Some((a, b)) if !matches!(f32::from_bits(b), 1.0 | 2.0 | 3.0 | 4.0) => {
                    self.op32(Alu::Fpow, [a, Val::Const(b), u], at)
                }
                /* `fpow(a, 2.0)` is `fmul(a, a)` (nir_opt_algebraic.py:1883;
                 * gm2_fclane_2's `pow(vd.r, 2.0)`, `FMA.f32 r0, r0^, r0^, r4^`
                 * with the sum it is read by, byte-equal to gm2_fclane_3's
                 * `vd.r * vd.r`); 1.0, 3.0 and 4.0 have no reference */
                Some((a, b)) if f32::from_bits(b) == 2.0 => self.op32(Alu::Fmul, [a, a, u], at),
                /* `pow` of two highp varyings' lanes in a mediump shader
                 * (the island, [`Fs::hp32`]): `fpow(a, y)` on the loads'
                 * fp32 words, the mediump shape's words
                 * (deqp_arith_op_exponential_pow_fs_highp) */
                None => match self.hp_pow32_of(x) {
                    Some((a, y)) => self.op32(Alu::Fpow, [a, y, u], at),
                    None => Err(MaliError::Arithmetic),
                },
                _ => Err(MaliError::Arithmetic),
            },
            _ => Err(MaliError::Arithmetic),
        }
    }

    /// `v` is the fp32 `fmul(flog2(a), y)` (either order) of two highp
    /// varyings' lanes in a mediump shader ([`Fs::hp_lane`]): Some((a, y)),
    /// the operands of the fp32 `fpow` an `exp2` of it is
    /// ([`Fs::pow_lanes`]'s in the highp varying's island).
    pub(super) fn hp_pow32_of(&self, v: Val) -> Option<(Val, Val)> {
        let Val::Lane(n, _) = v else { return None };
        let nd = self.nir.nodes[n as usize];
        let (Kind::Alu(Alu::Fmul), 32) = (nd.kind, nd.bits) else { return None };
        let log_of = |l: Val| match l {
            Val::Lane(m, _) => match self.nir.nodes[m as usize] {
                NirNode { kind: Kind::Alu(Alu::Flog2), bits: 32, src: [a, ..], .. } if self.hp_lane(a) => Some(a),
                _ => None,
            },
            _ => None,
        };
        match (log_of(nd.src[0]), log_of(nd.src[1])) {
            (Some(a), None) if self.hp_lane(nd.src[1]) => Some((a, nd.src[1])),
            (None, Some(a)) if self.hp_lane(nd.src[0]) => Some((a, nd.src[0])),
            _ => None,
        }
    }

    /// `v` is the fp32 `fmul(flog2(a), #b)` (either order): Some((a, b))
    /// ([`Fs::pow_of`]'s at fp32).
    pub(super) fn pow32_of(&self, v: Val) -> Option<(Val, u32)> {
        let Val::Lane(n, _) = v else { return None };
        let nd = self.nir.nodes[n as usize];
        let (Kind::Alu(Alu::Fmul), 32) = (nd.kind, nd.bits) else { return None };
        let (l, b) = match (nd.src[0], nd.src[1]) {
            (l, Val::Const(b)) | (Val::Const(b), l) => (l, b),
            _ => return None,
        };
        let Val::Lane(m, _) = l else { return None };
        match self.nir.nodes[m as usize] {
            NirNode { kind: Kind::Alu(Alu::Flog2), bits: 32, src: [a, ..], .. } => Some((a, b)),
            _ => None,
        }
    }

    /// A highp shader's IR operation `a` over its lanes (`nir_lower_alu_width`
    /// at width 1: one scalar node a lane; a dot product as the vertex
    /// stage's chain, nir.rs). A vector constant source whose lanes differ
    /// (`vec3(1.0, 2.0, 3.0) * u`) is marked for the rules on one value,
    /// which NIR matches against the vector whole
    /// ([`Nir::nonuniform_const`]).
    pub(super) fn alu32(
        &mut self,
        m: &Module<'_>,
        a: AluOp,
        srcs: &[ir::Src; 3],
        vals: &[[Val; 4]],
        id: usize,
    ) -> Result<[Val; 4], MaliError> {
        let w = width_of(m, ir::ValueId(id as u32));
        /* a float `reflect(I, N)`: the front end's `ffma(N * I * -2.0, N,
         * I)` is GLSL's `I - 2.0 * ((N * I) * N)` (builtin_functions.cpp
         * `_reflect`, ir_builder's `dot` of two floats a product), whose
         * chain of three products `do_rebalance_tree` makes `(2.0 * N) *
         * (I * N)` (opt_rebalance_tree.cpp, the leaves in order), `2.0 * N`
         * then `N + N` (deqp_mixprec6_reflect_float: `FADD.f32 r2, r1, r1`,
         * `FMA.f32 r1, r0, r1^, 0x0.neg`, `FMA.f32 r0, r2^.neg, r1^, r0^`) */
        if reflect_inner(m, a, id, vals) {
            return Ok([Val::Undef; 4]);
        }
        if let Some(out) = smoothstep_tail32(self, m, a, srcs, vals, id)? {
            return Ok(out);
        }
        if let Some((n, i)) = float_reflect(m, a, srcs, vals) {
            let u = Val::Undef;
            let t = self.op32(Alu::Fadd, [n, n, u], id)?;
            let p = self.op32(Alu::Fmul, [i, n, u], id)?;
            let nt = self.op32(Alu::Fneg, [t, u, u], id)?;
            let r = self.op32(Alu::Ffma, [nt, p, i], id)?;
            return Ok([r, u, u, u]);
        }
        /* a matrix times a constant vector: Mesa's sums of the scalar
         * terms, as its rules leave them ([`MatSum`]) */
        if matches!(a, AluOp::Fmul | AluOp::Ffma) {
            match const_mat_chain(m, vals, id) {
                ChainAt::Inner => return Ok([Val::Undef; 4]),
                ChainAt::Top(terms, n) => return self.const_mat_product(&terms[..n], vals, w, id),
                ChainAt::None => {}
            }
            /* a constant matrix times a vector (deqp_mixprec6_mat4_vec4's
             * `const highp mat4 in0 * v_coords`): the same sums, each term
             * the column's constant lane times the vector's lane */
            match const_col_chain(m, vals, id) {
                ChainAt::Inner => return Ok([Val::Undef; 4]),
                ChainAt::Top(terms, n) => return self.const_col_product(&terms[..n], vals, w, id),
                ChainAt::None => {}
            }
        }
        /* by the lanes' values: a constructor's constants reach the
         * operation through a temporary (`order_keys`), not a `ConstF32` */
        let lane = |k: usize, i: usize| -> Val {
            vals.get(srcs[k].val.0 as usize).map_or(Val::Undef, |v| v[srcs[k].swizzle[i] as usize & 3])
        };
        let nonuniform = (0..ir_arity(a)).any(|k| {
            let first = lane(k, 0);
            matches!(first, Val::Const(_))
                && (1..w.min(4)).any(|i| matches!(lane(k, i), Val::Const(_)) && lane(k, i) != first)
        });
        /* atan2's last select, `bcsel(flt(fmin(y, rcp), 0.0), fneg(arc),
         * arc)`: Mesa builds its arguments right to left, the `fneg` before
         * the `fmin` (nir_builtin_builder.c `nir_atan2`; measured:
         * fvg_fill_gradient_conic*.expect.json, `FADD -arc` then `FMIN`),
         * the front end the other way round. The `fneg` is made here, and
         * found again (CSE) where its IR instruction stands */
        if let Some((neg, arc)) = atan2_fneg(m, a, id) {
            let wn = width_of(m, neg);
            for i in 0..wn.min(4) {
                let v = vals.get(arc.val.0 as usize).map_or(Val::Undef, |v| v[arc.swizzle[i] as usize & 3]);
                self.op32(Alu::Fneg, [v, Val::Undef, Val::Undef], id)?;
            }
        }
        /* a vector sum of products that share a factor in every lane (a
         * highp matrix over a float, its columns summed: `res[0] + res[1]
         * + res[2]`): `fadd(fmul(a, b), fmul(a, c))` is `fmul(a, fadd(b,
         * c))` (nir_opt_algebraic.py:246) on the vector, each operand
         * bound in nir_search's order ([`Fs::shared_factor32`]), so a
         * three-term sum is `fadd(c, fadd(a, b))`; every lane's sum, then
         * every lane's product (deqp_arithres_matdiv_hp_mat3_float:
         * `FADD.f32 r1, u5.w0, r1^` to `r3, u6.w0, r3^`, then three
         * `FMA.f32 r, r0, r^, 0x0.neg`; deqp_ar4dyn_mat3_float the same of
         * the varying's lanes) */
        if a == AluOp::Fadd && w > 1 {
            let mut terms = [(Val::Undef, Val::Undef, Val::Undef); 4];
            if (0..w.min(4)).all(|i| self.shared_factor32(lane(0, i), lane(1, i)).is_some()) {
                for (i, t) in terms.iter_mut().enumerate().take(w.min(4)) {
                    *t = self.shared_factor32(lane(0, i), lane(1, i)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                }
                let u = Val::Undef;
                let mut sums = [Val::Undef; 4];
                for (s, &(_, b, c)) in sums.iter_mut().zip(&terms).take(w.min(4)) {
                    *s = self.op32(Alu::Fadd, [b, c, u], id)?;
                }
                let mut out = [Val::Undef; 4];
                for ((o, &(x, ..)), &s) in out.iter_mut().zip(&terms).zip(&sums).take(w.min(4)) {
                    *o = self.op32(Alu::Fmul, [x, s, u], id)?;
                }
                return Ok(out);
            }
        }
        let saved = self.nir.nonuniform_const;
        self.nir.nonuniform_const = nonuniform;
        let r = self.alu32_lanes(m, a, srcs, vals, id, w);
        self.nir.nonuniform_const = saved;
        r
    }

    /// `x` and `y` are fp32 products that share a factor `a`, one of them
    /// of no constant: Some((`a`, `b`, `c`)) of `fmul(a, fadd(b, c))`, the
    /// operands bound in nir_search's order (nir_search.c:660-672, :360-376:
    /// bit 0 of `comb` flips the `fadd`'s sources, bit 1 the first
    /// product's, bit 2 the second's; the first `comb` that binds one `a`
    /// in both wins), as [`Fs::shared_factor`] binds the fp16 ones.
    pub(super) fn shared_factor32(&self, x: Val, y: Val) -> Option<(Val, Val, Val)> {
        let prod = |v: Val| match v {
            Val::Lane(n, _) => match self.nir.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::Fmul), src: [a, b, _], bits: 32, width: 1 } => Some([a, b]),
                _ => None,
            },
            _ => None,
        };
        let (p, q) = (prod(x)?, prod(y)?);
        let k = |v: Val| matches!(v, Val::Const(_));
        if p.iter().any(|&a| k(a)) || q.iter().any(|&a| k(a)) {
            return None;
        }
        (0..8u32).find_map(|comb| {
            let (s0, s1) = if comb & 1 == 0 { (p, q) } else { (q, p) };
            let f = |v: [Val; 2], bit: u32| if comb & bit == 0 { v } else { [v[1], v[0]] };
            let ([a, b], [a2, c]) = (f(s0, 2), f(s1, 4));
            (a == a2).then_some((a, b, c))
        })
    }

    /// `m * v` by a constant `v` ([`const_mat_chain`]'s `terms`, column j
    /// and its scale): each lane's sum of terms simplified as NIR's rules
    /// leave it ([`MatSum`]), then built in its instructions' order, lane
    /// after lane, for the late fusion to fuse (algfold_189_half: `fmul(0.5,
    /// fadd(b, fadd(q, a)))`, `ffma(fneg(q), 0.5, a)`, `fmul(0.5, fadd(q,
    /// x))`; algfold_189_mulone: `ffma(a, 0.5, ffma(q, 0.5, b))`,
    /// `fadd(fneg(q), a)`, `ffma(q, 0.5, x)`).
    pub(super) fn const_mat_product(
        &mut self,
        terms: &[(ir::Src, u32)],
        vals: &[[Val; 4]],
        w: usize,
        id: usize,
    ) -> Result<[Val; 4], MaliError> {
        let col_lane = |col: ir::Src, i: usize| {
            vals.get(col.val.0 as usize).map_or(Val::Undef, |v| v[col.swizzle[i] as usize & 3])
        };
        /* the columns' lanes (the front end's width may be the vector's) */
        let rows = (0..w.min(4)).take_while(|&i| terms.iter().all(|&(c, _)| col_lane(c, i) != Val::Undef)).count();
        let mut out = [Val::Undef; 4];
        for (i, o) in out.iter_mut().enumerate().take(rows) {
            let mut s = MatSum::new();
            let mut acc: Option<u8> = None;
            for &(col, k) in terms {
                let c = col_lane(col, i);
                let leaf = match self.alu_of(c) {
                    Some((Alu::Fneg, [x, ..])) => {
                        let fm = matches!(self.alu_of(x), Some((Alu::Fmul, _)));
                        let l = s.leaf(x, fm)?;
                        s.mk(Term::Neg(l))?
                    }
                    found => s.leaf(c, matches!(found, Some((Alu::Fmul, _))))?,
                };
                /* a term by 1.0 is the column (GLSL's `is_vec_one`) */
                let t = if k == F32_ONE {
                    leaf
                } else {
                    let kk = s.leaf(Val::Const(k), false)?;
                    s.mk(Term::Mul(leaf, kk))?
                };
                acc = Some(match acc {
                    None => t,
                    Some(x) => s.mk(Term::Add(x, t))?,
                });
            }
            let root = acc.ok_or(MaliError::Defect(Defect::IrIndex))?;
            let root = s.simplify(root)?;
            *o = self.emit_term(&s, root, id)?;
        }
        Ok(out)
    }

    /// `m * v` by a constant matrix `m` ([`const_col_chain`]'s `terms`,
    /// column j and the vector's lane j): each lane's sum of the column's
    /// constant lane times the vector's lane, simplified as NIR's rules leave
    /// it ([`MatSum`]: a term by 0.0 dropped, by 1.0 the lane itself), then
    /// built in its instructions' order, lane after lane, for the late
    /// fusion (deqp_mixprec6_mat4_vec4: `FMA.f32 r0, u2.w0, r3, r0^` of
    /// `x + 0.2 * w`).
    pub(super) fn const_col_product(
        &mut self,
        terms: &[(ir::Src, u32)],
        vals: &[[Val; 4]],
        w: usize,
        id: usize,
    ) -> Result<[Val; 4], MaliError> {
        let col_lane = |col: ir::Src, i: usize| {
            vals.get(col.val.0 as usize).map_or(Val::Undef, |v| v[col.swizzle[i] as usize & 3])
        };
        let rows = (0..w.min(4)).take_while(|&i| terms.iter().all(|&(c, _)| col_lane(c, i) != Val::Undef)).count();
        let mut out = [Val::Undef; 4];
        for (i, o) in out.iter_mut().enumerate().take(rows) {
            let mut s = MatSum::new();
            let mut acc: Option<u8> = None;
            for &(col, x) in terms {
                let k = s.leaf(col_lane(col, i), false)?;
                let v = Val::Lane(x as u16, (x >> 16) as u8);
                let leaf = s.leaf(v, matches!(self.alu_of(v), Some((Alu::Fmul, _))))?;
                let t = s.mk(Term::Mul(k, leaf))?;
                acc = Some(match acc {
                    None => t,
                    Some(a) => s.mk(Term::Add(a, t))?,
                });
            }
            let root = acc.ok_or(MaliError::Defect(Defect::IrIndex))?;
            let root = s.simplify(root)?;
            *o = self.emit_term(&s, root, id)?;
        }
        Ok(out)
    }

    /// Term `i` of `s` as nodes, its sources first.
    pub(super) fn emit_term(&mut self, s: &MatSum, i: u8, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        match s.t[i as usize] {
            Term::Leaf(v) => Ok(v),
            Term::Neg(x) => {
                let x = self.emit_term(s, x, at)?;
                self.op32(Alu::Fneg, [x, u, u], at)
            }
            Term::Add(x, y) | Term::Mul(x, y) => {
                let op = if matches!(s.t[i as usize], Term::Add(..)) { Alu::Fadd } else { Alu::Fmul };
                let x = self.emit_term(s, x, at)?;
                let y = self.emit_term(s, y, at)?;
                self.op32(op, [x, y, u], at)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn alu32_lanes(
        &mut self,
        m: &Module<'_>,
        a: AluOp,
        srcs: &[ir::Src; 3],
        vals: &[[Val; 4]],
        id: usize,
        w: usize,
    ) -> Result<[Val; 4], MaliError> {
        let lane = |k: usize, i: usize| -> Val {
            vals.get(srcs[k].val.0 as usize).map_or(Val::Undef, |v| v[srcs[k].swizzle[i] as usize & 3])
        };
        let mut out = [Val::Undef; 4];
        if matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4) {
            let n = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                _ => 4,
            };
            let u = Val::Undef;
            let mut acc = self.op32(Alu::Fmul, [lane(0, n - 1), lane(1, n - 1), u], id)?;
            for i in (0..n - 1).rev() {
                acc = self.op32(Alu::Ffma, [lane(0, i), lane(1, i), acc], id)?;
            }
            return Ok([acc; 4]);
        }
        /* `mat3 * vec3(p, 1.0)` (femtovg's `scissorMat`, `paintMat`): the
         * last column's product by 1.0 folds in GLSL's front end, so NIR
         * holds `fadd(fadd(fmul(m0, x), fmul(m1, y)), m2)`, which
         * nir_opt_algebraic reassociates to `fadd(fadd(fmul(m0, x), m2),
         * fmul(m1, y))` (nir_opt_algebraic.py:2419: a single-use sum of two
         * products plus a non-product) and the late fusion makes
         * `ffma(m1, y, ffma(m0, x, m2))`, the inner term of every lane
         * before the outer ones (`nir_lower_alu_width` splits one vector
         * operation at a time). Measured: fvg_fill_color_nodiscard.expect.json
         * (`FMA m0.x, p.x, m2.x`, `FMA m0.y, p.y, m2.y`, then `FMA m1.x,
         * p.y, ..`). The front end's chain is `ffma(m2, 1.0, ffma(m0, x,
         * fmul(m1, y)))`; any other shape under a constant scale has no
         * reference ([`MaliError::ArithConstant`] by `Nir::alu`). */
        if a == AluOp::Ffma && is_mat_term_fs(m, srcs) && lane(1, 0) == Val::Const(F32_ONE) {
            /* `mat4 * vec4(v, 1.0)`: `fadd(fadd(fadd(fmul(m0, x), fmul(m1,
             * y)), fmul(m2, z)), m3)`, which `reassoc_fma_optimizations`
             * (nir_opt_algebraic.py:4355-4356) makes `fadd(m2 z, fadd(m0 x,
             * fadd(m1 y, m3)))`, fused: `ffma(m2, z, ffma(m0, x, ffma(m1, y,
             * m3)))` (gm2_fsarith_2: `FMA.f32 r3, u2.w0, r1, u2.w1`, then
             * `u8.w0, r0, r3^` and `u9.w1, r2, r3^`; gm2_fsarith_1 the same
             * at fp16). The front end's chain is `ffma(m3, 1.0, ffma(m2, z,
             * ffma(m0, x, fmul(m1, y))))` */
            let three = |f: &Self, v: Val| match f.alu_of(v) {
                Some((Alu::Ffma, [c2, z2, acc])) => match f.alu_of(acc) {
                    Some((Alu::Ffma, [c0, x0, acc])) => match f.alu_of(acc) {
                        Some((Alu::Fmul, [c1, y1, _])) => Some([(c1, y1), (c0, x0), (c2, z2)]),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            if (0..w).all(|i| three(self, lane(2, i)).is_some()) {
                let mut terms = [[(Val::Undef, Val::Undef); 3]; 4];
                for (i, t) in terms.iter_mut().enumerate().take(w) {
                    *t = three(self, lane(2, i)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                }
                let mut acc = [Val::Undef; 4];
                for (i, a) in acc.iter_mut().enumerate().take(w) {
                    *a = lane(0, i);
                }
                /* each lane's chain whole, x first (the order Mesa's program
                 * has; the scheduler keeps it) */
                for i in 0..w {
                    for t in terms[i] {
                        acc[i] = self.op32(Alu::Ffma, [t.0, t.1, acc[i]], id)?;
                    }
                }
                return Ok(acc);
            }
            let mut inner = [Val::Undef; 4];
            let mut outer = [(Val::Undef, Val::Undef); 4];
            for i in 0..w {
                let chain = match self.alu_of(lane(2, i)) {
                    Some((Alu::Ffma, [c0, x0, acc])) => match self.alu_of(acc) {
                        Some((Alu::Fmul, [c1, y1, _])) => Some((c0, x0, c1, y1)),
                        _ => None,
                    },
                    _ => None,
                };
                let Some((c0, x0, c1, y1)) = chain else { return Err(MaliError::ArithConstant) };
                inner[i] = self.op32(Alu::Ffma, [c0, x0, lane(0, i)], id)?;
                outer[i] = (c1, y1);
            }
            for i in 0..w {
                out[i] = self.op32(Alu::Ffma, [outer[i].0, outer[i].1, inner[i]], id)?;
            }
            return Ok(out);
        }
        /* atan2's `arc = ffma(b2f(x <= 0), pi/2, atan(tan))` of constants
         * `y`, `x`: the GLSL front end folds `atan(y, x)` once, its `atan2`
         * of the C library (`mesa_fold::fold_glsl(Libm::Atan2, ..)`;
         * deqp_constop_ce_atan_separate_fs's `atan(-1.0, -1.0)` is
         * 0xc016cbe4, our expansion folded op by op 0xc016cbd6). `arc` is
         * the result's magnitude; the select after it puts the sign back
         * (`flt(fmin(y, 1/t), 0.0)`), which must agree with the C result's
         * (`atan2(-0.0, x > 0)` is -0.0, the select's +0.0: refused) */
        if let Some((xs, ys)) = atan2_arc(m, a, srcs) {
            let fb = |i: usize| srcs[0].swizzle[i] as usize & 3;
            let half_pi = |i: usize| const_lane(vals, srcs[1], i).map(f32::to_bits);
            let konst = |i: usize| Some((const_lane(vals, ys, fb(i))?, const_lane(vals, xs, fb(i))?));
            if (0..w).all(|i| konst(i).is_some() && half_pi(i) == Some(core::f32::consts::FRAC_PI_2.to_bits())) {
                for (i, o) in out.iter_mut().enumerate().take(w) {
                    let (y, x) = konst(i).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let r = mesa_fold::fold_glsl(mesa_fold::Libm::Atan2, y, x);
                    let t = if x <= 0.0 { y } else { x.abs() };
                    let neg = y.min(1.0 / t) < 0.0;
                    if !nir::plain(r.to_bits()) || neg != r.is_sign_negative() {
                        return Err(MaliError::ConstantFold);
                    }
                    *o = Val::Const(r.abs().to_bits());
                }
                return Ok(out);
            }
        }
        /* any other front-end `ffma` (a matrix product's term) by a
         * constant 1.0 or -1.0: a product by a constant vector is
         * [`Fs::const_mat_product`]'s (algfold_189_mulone.expect.json); a
         * scale of -1.0, or 1.0 beside a scale that is not a constant, in
         * any other shape has no reference. A dot product's own `ffma`s are
         * made here and fold (`Nir::alu`). An `ffma` of three constants
         * folds whatever rule would move it: its product by 1.0 or -1.0 is
         * exact (atan's polynomial of `tan` 1.0, `u * u`, in atan2 of
         * `|y| == |x|`: deqp_constop_ce_atan_separate_fs) */
        let all_const = (0..w).all(|i| (0..3).all(|k| matches!(lane(k, i), Val::Const(_))));
        if a == AluOp::Ffma
            && !all_const
            && (0..w).any(|i| [lane(0, i), lane(1, i)].iter().any(|v| matches!(v, Val::Const(F32_ONE | F32_MINUS_ONE))))
        {
            return Err(MaliError::ArithConstant);
        }
        /* `log2`, `exp2`, `pow`, `exp` and `log` of constants: the GLSL
         * front end folds the call with the C library at fp32
         * ([`libm_call`]), once, where the op-by-op fold of our expansion
         * rounds three times (`pow(1.7, 3.5)`: 0x40ccfc0f, op by op
         * 0x40ccfc0e; deqp_cfold2_const_call_transcendental_*,
         * deqp_arith_constexpr_fexp2_fs_highp). A result that is not zero or
         * a normal float has no reference */
        if (0..w).any(|i| libm_call(m, a, srcs, vals, i).is_some()) {
            for (i, o) in out.iter_mut().enumerate().take(w) {
                let (f, x, y) = libm_call(m, a, srcs, vals, i).ok_or(MaliError::ConstantFold)?;
                let r = mesa_fold::fold_glsl(f, x, y).to_bits();
                if !nir::plain(r) {
                    return Err(MaliError::ConstantFold);
                }
                *o = Val::Const(r);
            }
            return Ok(out);
        }
        /* atan's sign fix-up: the front end's `fabs(t) * fsign(x)`
         * (builtin_call.rs `atan`, whose `t` is `ffma(fabs(u), res,
         * bias)`) is Mesa's `nir_copysign(t, x)` (nir_builtin_builder.h:
         * `ior(iand(t, 0x7fffffff), iand(x, 0x80000000))`, its arguments
         * built right to left: the sign's mask first). Measured:
         * fvg_fill_gradient_conic*.expect.json, `LSHIFT_AND x, 0x80000000`,
         * `LSHIFT_AND t, 0x7FFFFFFF`, `LSHIFT_OR` */
        if let Some((t, x)) = atan_sign(m, a, srcs) {
            let u = Val::Undef;
            let at = |s: ir::Src, c: u8| {
                vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[c as usize & 3] as usize & 3])
            };
            /* `atan` of a constant: the GLSL front end's `atanf` of the
             * argument (deqp_cfold2_const_call_transcendental_atan's
             * 0x3f8db70d, where the polynomial folded op by op gives
             * 0x3f8db716) */
            let konst = |i: usize| match at(x, srcs[1].swizzle[i]) {
                Val::Const(c) if nir::plain(c) => Some(f32::from_bits(c)),
                _ => None,
            };
            if (0..w).all(|i| konst(i).is_some()) {
                for (i, o) in out.iter_mut().enumerate().take(w) {
                    let c = konst(i).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let r = mesa_fold::fold_glsl(mesa_fold::Libm::Atan, c, 0.0);
                    if !nir::plain(r.to_bits()) {
                        return Err(MaliError::ConstantFold);
                    }
                    *o = Val::Const(r.to_bits());
                }
                return Ok(out);
            }
            for i in 0..w {
                let sign = self.op32(Alu::Iand, [at(x, srcs[1].swizzle[i]), Val::Const(0x8000_0000), u], id)?;
                let mag = self.op32(Alu::Iand, [at(t, srcs[0].swizzle[i]), Val::Const(0x7fff_ffff), u], id)?;
                out[i] = self.op32(Alu::Ior, [mag, sign, u], id)?;
            }
            return Ok(out);
        }
        /* a signed divide by a positive constant power of two `2^k`:
         * `imul(isign(a), ushr(iabs(a), k))` (nir_opt_algebraic.py:208,
         * the constant `find_lsb(b)` folded), whose `isign` is `imin(imax(a,
         * -1), 1)` (:2812, `lower_isign`, bifrost_compile.h:89). The rule
         * rewrites the vector operation, building its replacement source
         * first, and `nir_lower_alu_width` splits each vector operation in
         * place: every lane's `imax`, then every lane's `imin`, and so on
         * (fbload_isamp.expect.json: `CSEL.s32.gt` x2, `CSEL.s32.lt` x2,
         * `IABS.s32` x2, `RSHIFT_OR.i32` x2, `IMUL.i32` x2). Another
         * divisor has no reference */
        if a == AluOp::Idiv {
            let k = match lane(1, 0) {
                Val::Const(d) if d > 1 && d.is_power_of_two() && d < 1 << 31 => d.trailing_zeros(),
                _ => return Err(MaliError::Arithmetic),
            };
            let n = (0..w).take_while(|&i| lane(0, i) != Val::Undef).count();
            if (0..n).any(|i| lane(1, i) != lane(1, 0)) {
                return Err(MaliError::Arithmetic);
            }
            let u = Val::Undef;
            let mut sign = [u; 4];
            let mut mag = [u; 4];
            for (i, s) in sign.iter_mut().enumerate().take(n) {
                *s = self.op32(Alu::Imax, [lane(0, i), Val::Const(u32::MAX), u], id)?;
            }
            for s in sign.iter_mut().take(n) {
                *s = self.op32(Alu::Imin, [*s, Val::Const(1), u], id)?;
            }
            for (i, m) in mag.iter_mut().enumerate().take(n) {
                *m = self.op32(Alu::Iabs, [lane(0, i), u, u], id)?;
            }
            for m in mag.iter_mut().take(n) {
                *m = self.op32(Alu::Ushr, [*m, Val::Const(k), u], id)?;
            }
            for i in 0..n {
                out[i] = self.op32(Alu::Imul, [sign[i], mag[i], u], id)?;
            }
            return Ok(out);
        }
        /* the recorded width can pass the lanes the sources have (a
         * module with no width table answers 4, and a source may be read
         * through a narrower value's swizzle): a lane past the sources'
         * ends is not one of the value's */
        let arity = ir_arity(a);
        for (i, o) in out.iter_mut().enumerate().take(w) {
            let s = [lane(0, i), lane(1, i), lane(2, i)];
            if i > 0 && s[..arity].contains(&Val::Undef) {
                break;
            }
            /* `fadd(fmul(a, 0.0), fmul(#c, a))` of a zero product the walk
             * folded ([`zero_product`]): the link's vector factoring makes it
             * `fmul(a, c)`, `a` first, an instruction of its own (the vector
             * product's lane is no scalar to CSE with): deqp_misc_constmat
             * _mat4_highp's `y` and `z`, `FMA.f32 r2, r0, u2.w0, 0x0.neg` */
            if a == AluOp::Fadd {
                let factored = (0..2).find_map(|k| {
                    let p = zero_product(self, m, vals, srcs[k], i, 0)?;
                    match self.alu_of(s[1 - k]) {
                        Some((Alu::Fmul, [q, Val::Const(c), _]) | (Alu::Fmul, [Val::Const(c), q, _]))
                            if q == p && !matches!(c, 0 | F32_NEG_ZERO) =>
                        {
                            Some((p, c))
                        }
                        _ => None,
                    }
                });
                if let Some((p, c)) = factored {
                    let n = self.nir.push_node(NirNode {
                        kind: Kind::Alu(Alu::Fmul),
                        src: [p, Val::Const(c), Val::Undef],
                        bits: 32,
                        width: 1,
                    })?;
                    self.origin[n as usize] = id as u16;
                    *o = Val::Lane(n, 0);
                    continue;
                }
            }
            *o = self.lane32(m, a, srcs, s, id)?;
        }
        Ok(out)
    }
}

/// The other operand of a product by the constant -1.0, when it is not a
/// constant.
fn minus_one_lane(x: Val, y: Val) -> Option<Val> {
    match (x, y) {
        (Val::Const(F32_MINUS_ONE), o) | (o, Val::Const(F32_MINUS_ONE)) if !matches!(o, Val::Const(_)) => Some(o),
        _ => None,
    }
}
