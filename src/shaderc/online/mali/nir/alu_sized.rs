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
//! [`Nir::alu_sized`]: one operation as NIR's constant folding and
//! algebraic rules leave it.

use super::*;

impl<'s> Nir<'s> {
    /// The same at the value's bit size `bits`.
    pub(super) fn alu_sized(&mut self, op: Alu, bits: u8, a: Val, b: Val, c: Val) -> Result<Val, MaliError> {
        /* a compare reads a -0.0 operand as +0.0: the rules of
         * nir_opt_algebraic.py:771-776 make a new 0.0 for the compare, and
         * the IR's sides are already where those rules put them
         * (glsl.rs `neg_zero_compares`) */
        let pz = |v: Val| if v == Val::Const(F32_NEG_ZERO) { Val::Const(F32_ZERO) } else { v };
        let (a, b) = if matches!(op, Alu::Fcmp(_)) && bits == 32 { (pz(a), pz(b)) } else { (a, b) };
        let srcs = [a, b, c];
        if srcs[..op.arity()].contains(&Val::Undef) {
            return Err(MaliError::PositionLane);
        }
        let consts: [Option<u32>; 3] = srcs.map(|v| match v {
            Val::Const(x) => Some(x),
            _ => None,
        });
        if consts[..op.arity()].iter().all(|c| c.is_some()) && !op.is_intrinsic() {
            /* the fp16 operations: `f2f16` of a value fp16 holds exactly
             * (then the rounding cannot matter), `fmax` of two fp16 */
            match (op, bits) {
                (Alu::F2f16, _) => {
                    let h = select::f16_exact(consts[0].unwrap_or(0)).ok_or(MaliError::Fp16Inexact)?;
                    return Ok(Val::Const(h as u32));
                }
                (Alu::Fmax, 16) => {
                    let f = |k: usize| f32::from_bits(fau::half_to_float(consts[k].unwrap_or(0) as u16));
                    return Ok(Val::Const(if f(0) >= f(1) { consts[0] } else { consts[1] }.unwrap_or(0)));
                }
                _ => {}
            }
            if op == Alu::Fneg {
                /* the sign bit, as NIR's constant folding flips it */
                return Ok(Val::Const(consts[0].unwrap_or(0) ^ F32_NEG_ZERO));
            }
            if op == Alu::Fabs {
                return Ok(Val::Const(consts[0].unwrap_or(0) & !F32_NEG_ZERO));
            }
            let k = |i: usize| consts[i].unwrap_or(0);
            /* the boolean operands (0 / ~0, a NaN pattern as a float):
             * `bcsel` of a constant condition is the arm it takes, `b2f`
             * is 1.0 or 0.0 (nir_opt_constant_folding; the GLSL front end
             * folds `c ? a : b` of constants the same) */
            match op {
                Alu::Bcsel => {
                    let r = if k(0) != 0 { k(1) } else { k(2) };
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(r));
                }
                Alu::B2f => {
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(if k(0) != 0 { F32_ONE } else { F32_ZERO }));
                }
                _ => {}
            }
            /* an integer operation of constants reads its operands as
             * ints, not float bits ([`fold_int_const`]: an explicit
             * level of a constant, an `ior` of bools) */
            if let Some(r) = fold_int_const(op, bits, [k(0), k(1), k(2)]) {
                self.note_user(Prod::Folded);
                return Ok(Val::Const(r));
            }
            /* the other integer and boolean operations of constants, which
             * `nir_opt_constant_folding` folds once a loop is unrolled or
             * a constant lane meets a compare (deqp_cfold2_zero_operand_icmp's
             * counter, deqp_cfold2_random_mixed_inot's `inot` of false): the
             * operands are ints (an int below 2^23 is a denormal as a
             * float, `~0` a NaN), so this stands before the float test */
            if bits == 32 {
                if let Some(r) = fold_int_alu(op, k(0), k(1)) {
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(r));
                }
            }
            let f = |k: usize| f32::from_bits(consts[k].unwrap_or(0));
            /* the viewport transform's clamp of `1/w`: `frcp` of a zero w
             * is the IEEE infinity of its sign, which `fmax` and `fmin`
             * with ±2^15 take to a bound (nir_lower_viewport_transform.c:
             * 83-88; deqp_cfold2_zero_operand_rcp_inf, `gl_Position =
             * vec4(0.0)`: w is 32768.0). The shader's own code still
             * refuses an infinity in or out */
            let clamp_inf = !self.user && bits == 32 && matches!(op, Alu::Fmax | Alu::Fmin);
            let ok = |c: u32| plain(c) || (clamp_inf && f32::from_bits(c).is_infinite());
            if consts[..op.arity()].iter().any(|c| !ok(c.unwrap_or(0))) {
                return Err(MaliError::ConstantFold);
            }
            /* exact, from the shared fold (no libm): what the GLSL front
             * end's `floorf`, `ceilf`, `truncf` and compares give
             * (ir_expression_operation.py:561-563, :642-645) */
            let exact = |a: AluOp| fold::fold_float(a, k(0), k(1), 0).ok_or(MaliError::ConstantFold);
            let r = match op {
                Alu::Fadd => f(0) + f(1),
                Alu::Fmul => f(0) * f(1),
                /* unfused, `a * b` then `+ c`: a constant `ffma` is the
                 * front end's expansion of a built-in on constants
                 * (`smoothstep`, `mod`, `dot`), which Mesa's GLSL front end
                 * folds as `a * b + c` with two roundings
                 * (ir_expression_operation.py:755; deqp_constop_ce_mod's
                 * 0x40233340 against the fused 0x40233335) */
                Alu::Ffma => f(0) * f(1) + f(2),
                Alu::Ffloor => f32::from_bits(exact(AluOp::Ffloor)?),
                Alu::Fceil => f32::from_bits(exact(AluOp::Fceil)?),
                Alu::Ftrunc => f32::from_bits(exact(AluOp::Ftrunc)?),
                /* `fmin(fmax(a, lo), hi)` of the clamp's bounds */
                Alu::Fclamp(m) => match m {
                    clamp::ZERO_INF => f(0).max(0.0),
                    clamp::M1_1 => f(0).clamp(-1.0, 1.0),
                    clamp::ZERO_ONE => f(0).clamp(0.0, 1.0),
                    _ => f(0),
                },
                Alu::Fcmp(c) => {
                    let (x, y) = (f(0), f(1));
                    let t = match c {
                        Cmpf::Eq => x == y,
                        Cmpf::Gt => x > y,
                        Cmpf::Ge => x >= y,
                        Cmpf::Ne => x != y,
                        Cmpf::Lt => x < y,
                        Cmpf::Le => x <= y,
                    };
                    self.note_user(Prod::Folded);
                    return Ok(Val::Const(if t { u32::MAX } else { 0 }));
                }
                Alu::Frcp => 1.0 / f(0),
                Alu::Fmax => f(0).max(f(1)),
                Alu::Fmin => f(0).min(f(1)),
                /* `1.0F / sqrtf(x)`, the GLSL front end's `rsq`
                 * (ir_expression_operation.py:453) and NIR's (:267), with
                 * the correctly rounded root: `normalize` of a constant
                 * (gm2_arithconst_3/4, [`const_dot`]) */
                Alu::Frsq => match fold::fold_float(AluOp::Frsq, consts[0].unwrap_or(0), 0, 0) {
                    Some(r) => f32::from_bits(r),
                    None => return Err(MaliError::ConstantFold),
                },
                /* the front end folds a constant expression: a constant
                 * operand here comes from a shape no reference draws */
                Alu::Icmp(_)
                | Alu::F2i
                | Alu::I2f
                | Alu::U2f32
                | Alu::U2u32
                | Alu::F2f32
                | Alu::Iadd
                | Alu::Ishl
                | Alu::BitfieldSelect
                | Alu::Iand
                | Alu::Ior
                | Alu::Imax
                | Alu::Imin
                | Alu::Umax
                | Alu::Umin
                | Alu::UaddSat
                | Alu::Iabs
                | Alu::Ushr
                | Alu::Imul
                | Alu::I2i32
                | Alu::F2i32
                | Alu::Inot
                | Alu::Ishr
                | Alu::U8f32(_)
                | Alu::Ixor
                | Alu::Isub
                | Alu::Ineg
                | Alu::U2f
                | Alu::F2u
                | Alu::Extract8(_)
                | Alu::Extract16(_)
                | Alu::Insert16(_)
                | Alu::B2i
                | Alu::Ucmp(_)
                | Alu::Fsin
                | Alu::Fcos
                | Alu::Flog2
                | Alu::Fexp2
                | Alu::Fpow
                | Alu::Ldexp
                | Alu::Fddx
                | Alu::Fddy => return Err(MaliError::ConstantFold),
                Alu::F2f16
                | Alu::Bcsel
                | Alu::B2f
                | Alu::Fneg
                | Alu::Fabs
                | Alu::Vec2
                | Alu::Mov
                | Alu::Cubeface1
                | Alu::Cubeface2
                | Alu::CubeSsel
                | Alu::CubeTsel => return Err(MaliError::Defect(Defect::IrIndex)),
            };
            /* an overflow to infinity or a denormal of `+`, `*`, `min`, `max`
             * stays as IEEE gives it: the GL path sets no float controls, so
             * `nir_eval_const_opcode` neither flushes nor rounds toward zero
             * (nir_constant_expressions.py:97-98; deqp_constop_cf_inf_fs's
             * 0x7f800000, cf_denorm_fs's 0x00000001). A NaN and the
             * reciprocals' (`rcp(0.0)`) have no reference */
            /* `frcp(±0.0)` is IEEE's `±inf` the same way: the arm of
             * the front end's `atan` a constant select drops (`u =
             * bcsel(|x| <= 1.0, x, rcp(x))`, deqp_constrnd_atan_zero_lanes_vs's
             * 0 lanes). An infinity that another fold reads is not
             * `plain` and stays refused there, but in the viewport
             * transform's clamp of `1/w` (`clamp_inf` above) */
            let ieee = (matches!(op, Alu::Fadd | Alu::Fmul | Alu::Fmin | Alu::Fmax) && !r.is_nan())
                || (op == Alu::Frcp && r.is_infinite());
            if !plain(r.to_bits()) && !ieee {
                return Err(MaliError::ConstantFold);
            }
            self.note_user(Prod::Folded);
            return Ok(Val::Const(r.to_bits()));
        }
        /* the rules on one constant value match the IR's vector constant
         * whole ([`Nir::nonuniform_const`]) */
        let uniform = !self.nonuniform_const;
        match op {
            /* `bcsel(true, b, c)` is `b`, `bcsel(false, b, c)` `c`
             * (nir_opt_algebraic.py): the select of an unrolled loop's
             * `arr[i]` once the counter's compare has folded
             * (deqp_cfold2_zero_operand_icmp: no `CSEL` is left) */
            Alu::Bcsel if bits == 32 && matches!(a, Val::Const(_)) => {
                self.note_user(Prod::Folded);
                return Ok(if a == Val::Const(0) { c } else { b });
            }
            /* `iadd(bcsel(c, #x, #y), #d)` is `bcsel(c, x + d, y + d)` in
             * Mesa (nir_opt_algebraic.py:3430-3433, `imul` too), and the
             * `i2f` of that select then reads two float constants
             * (deqp_constrnd_int_bits_vs: `CSEL.u32.eq` of two FAU floats, no
             * `IADD_IMM`, no `S32_TO_F32`). Not lowered: refused by name */
            Alu::Iadd | Alu::Imul
                if bits == 32
                    && [(a, b), (b, a)].iter().any(|&(k, s)| {
                        matches!(k, Val::Const(_))
                            && matches!(vs_alu_of(self, s), Some((Alu::Bcsel, [_, Val::Const(_), Val::Const(_)])))
                    }) =>
            {
                return Err(MaliError::AlgebraicForm);
            }
            Alu::Fadd if uniform && (is_zero(a) || is_zero(b)) => {
                self.note_user(Prod::Identity);
                return Ok(if is_zero(a) { b } else { a });
            }
            /* `fadd(fneg(a), fadd(a, b))` and `fadd(a, fadd(fneg(a), b))`
             * are `fcanonicalize(b)`, which is `b` (nir_opt_algebraic.py:271-272,
             * inexact `~fadd`: GLSL ES 1.00 has no `precise`; a commutative
             * match on both sums): the terrain noise's `abs(x2 - x1)` of
             * `x2 = x1 + x0` is `abs(x0)` (gm2_locals_noise,
             * docs/notes/mali-local-arrays.md section 7) */
            Alu::Fadd if bits == 32 => {
                /* `fadd(a, fneg(a))` is 0.0 (nir_opt_algebraic.py's inexact
                 * `~fadd(a, fneg(a))`; the eager CSE here made the two
                 * products of `a * b - a * b` one node,
                 * deqp_misc2_invariant_cse's `v_unrelated`) */
                let neg_of = |s: &Self, n: Val, x: Val| matches!(n, Val::Lane(id, 0) if s.is_alu(n, Alu::Fneg) && s.nodes[id as usize].src[0] == x);
                if !self.exact_build && (neg_of(self, a, b) || neg_of(self, b, a)) {
                    self.note_user(Prod::Identity);
                    return Ok(Val::Const(F32_ZERO));
                }
                /* `~fadd`: not in an invariant output's exact arithmetic
                 * (deqp_foldvs_exact_cancel) */
                if !self.exact_build {
                    if let Some(r) = self.cancelled_sum(a, b).or_else(|| self.cancelled_sum(b, a)) {
                        self.note_user(Prod::Identity);
                        return Ok(r);
                    }
                }
            }
            _ => {}
        }
        match op {
            /* `fmul(nsz,nnan)`: an invariant output's product keeps NaN and
             * is kept (deqp_foldvs_exact_mulzero) */
            Alu::Fmul if uniform && !self.exact_build && (is_zero(a) || is_zero(b)) => {
                self.note_user(Prod::Identity);
                /* the zero's own sign: GLSL's `-0.0` is `neg(0.0)`, and
                 * `fmul(a, fneg(b))` is `fneg(fmul(a, b))` before
                 * `fmul(a, 0.0)` is 0.0 (nir_opt_algebraic.py:277), so
                 * `a * -0.0` is -0.0 (deqp_constop_nz_shared_vs: Mesa's
                 * `bcsel(c, -0.0, ..)` of `a_position * z`) */
                return Ok(if is_zero(a) { a } else { b });
            }
            /* `ffma(0.0, a, b)` is `b` (nir_opt_algebraic.py:305-306). With
             * no `exact_build` guard: the walk's `ffma` of a zero is a
             * matrix product's term, which Mesa builds inexact
             * ([`is_mat_product_term`]; deqp_foldvs_exact_fmazero) */
            Alu::Ffma if uniform && (is_zero(a) || is_zero(b)) => {
                self.note_user(Prod::Identity);
                return Ok(c);
            }
            Alu::Fmul if uniform && (a == Val::Const(F32_ONE) || b == Val::Const(F32_ONE)) => {
                self.note_user(Prod::Identity);
                return Ok(if a == Val::Const(F32_ONE) { b } else { a });
            }
            /* `fadd(#a, fadd(b, #c))` is `fadd(fadd(a, c), b)`
             * (nir_opt_algebraic.py:2410, inexact, no use count), the two
             * constants folded: deqp_ctrlflow_vs_statement_side's `-11.5 +
             * g - 6.75 * -1.25` is `FADD_IMM.f32 r0, r0^, #0xC0440000`
             * (`g - 3.0625`, in a shader with a mediump varying:
             * the sum's nodes are 32-bit ones). As the product's rule
             * below, a sum that is not a plain float and exact arithmetic
             * stay refused */
            Alu::Fadd
                if self.user
                    && bits == 32
                    && consts[..2].iter().any(|c| c.is_some())
                    && (self.is_const_sum(a) || self.is_const_sum(b)) =>
            {
                if self.exact_build {
                    return Err(MaliError::ArithConstant);
                }
                let (Some(k), p) = (if consts[0].is_some() { (consts[0], b) } else { (consts[1], a) }) else {
                    return Err(MaliError::ArithConstant);
                };
                let Val::Lane(n, _) = p else { return Err(MaliError::ArithConstant) };
                let nd = self.nodes[n as usize];
                let (c, x) = match (nd.src[0], nd.src[1]) {
                    (Val::Const(c), x) | (x, Val::Const(c)) if !matches!(x, Val::Const(_)) => (c, x),
                    _ => return Err(MaliError::ArithConstant),
                };
                let r = f32::from_bits(k) + f32::from_bits(c);
                if !plain(r.to_bits()) {
                    return Err(MaliError::ArithConstant);
                }
                self.note_user(Prod::Folded);
                return self.alu(Alu::Fadd, Val::Const(r.to_bits()), x, Val::Undef);
            }
            /* `fadd(fmul(a, b), fmul(a, c))` is `fmul(a, fadd(b, c))`
             * (nir_opt_algebraic.py:246, the distributive law, a commutative
             * match on both products, no use count): the shared factor
             * first, then the sum, which folds when both are constants. An
             * unrolled loop's `acc += v * float(i + 1)` collapses into one
             * product by this (tools/mali/testdata/s6_discloop: Mesa's
             * `fmul %2.y, 10.0`); NIR saw the two products as distinct
             * instructions where this graph may hold one node (the CSE here
             * is eager), so `fadd(x, x)` of a product is the same rule, not
             * nir_opt_algebraic.py:274's `fmul(a, 2.0)`. The rule is
             * inexact (`~fadd`): not in an invariant output's exact
             * arithmetic (deqp_res_const_other_cse3_highp's `x * (a + b +
             * c)` of `a_input.xxyx * 0.7` and `a_input.yxyz * 0.7`: Mesa's
             * two products, then their sum) */
            Alu::Fadd if bits == 32 && self.user && !self.exact_build => {
                let product = |v: Val| match v {
                    Val::Lane(n, 0) => match self.nodes[n as usize] {
                        NirNode { kind: Kind::Alu(Alu::Fmul), src, bits: 32, width: 1 } => Some((n, [src[0], src[1]])),
                        _ => None,
                    },
                    _ => None,
                };
                /* an exact product is not matched through (nir_search: an
                 * inexact rule matches no exact instruction of its tree) */
                let product = |v: Val| product(v).filter(|&(n, _)| !self.exact[n as usize]);
                if let (Some((na, pa)), Some((nb, pb))) = (product(a), product(b)) {
                    /* the matcher binds `a` to the first product's first
                     * source, then the swapped order: a value before a
                     * constant here, since the product a distributive step
                     * made has the value first and the eager CSE may have
                     * folded it into an earlier constant-first node (lane 0
                     * of s6_discloop's third pass: `fadd(x, x)` of `fmul(3.0,
                     * u)`, which NIR held as `fmul(u, 3)` and `fmul(3, u)`) */
                    let shared = pa
                        .iter()
                        .copied()
                        .find(|x| pb.contains(x) && !matches!(x, Val::Const(_)))
                        .or_else(|| pa.iter().copied().find(|x| pb.contains(x)));
                    if let Some(x) = shared {
                        let other = |p: [Val; 2]| if p[0] == x { p[1] } else { p[0] };
                        let (y, z) = (other(pa), other(pb));
                        let nonuni = self.nonuniform[na as usize] || self.nonuniform[nb as usize];
                        let saved = self.nonuniform_const;
                        self.nonuniform_const |= nonuni;
                        let sum = self.alu(Alu::Fadd, y, z, Val::Undef);
                        let r = sum.and_then(|s| self.alu(Alu::Fmul, x, s, Val::Undef));
                        self.nonuniform_const = saved;
                        return r;
                    }
                }
            }
            /* a multiply by a constant keeps the source's order (Mesa's GLSL
             * path, measured on the board: `0.75 * x` is `FMA 0.75, x`, `x *
             * 0.75` is `FMA x, 0.75`; pan_shc's SPIR-V path puts a scalar
             * after a vector, 0dce654a8:tools/mali/board-ref/2026-10-19-const-order),
             * `-1.0` an fneg (nir_opt_algebraic.py:296), `2.0` turned into
             * `fadd(a, a)` after the fusion ([`late_rules`]) */
            Alu::Fmul if uniform && (a == Val::Const(F32_MINUS_ONE) || b == Val::Const(F32_MINUS_ONE)) => {
                let x = if a == Val::Const(F32_MINUS_ONE) { b } else { a };
                self.note_user(Prod::FmulMinusOne);
                return self.alu(Alu::Fneg, x, Val::Undef, Val::Undef);
            }
            /* `fmul(fneg(a), b)` is `fneg(fmul(a, b))`, `a` the fneg's source
             * on whichever side it stood (nir_opt_algebraic.py:2387, a
             * commutative match); the viewport transform's products too,
             * which bifrost's optimisation loop runs the rules on after
             * `nir_lower_viewport_transform` (a negated position lane,
             * `gl_Position = -a_position`, negmul_vs_neg: the fneg moves to
             * the transform's `ffma`, `FMA.f32 r0, r0^.neg, u0.w0, u0.w1`) */
            Alu::Fmul if self.is_alu(a, Alu::Fneg) && self.is_alu(b, Alu::Fneg) => {
                return Err(MaliError::ArithConstant);
            }
            Alu::Fmul if self.is_alu(a, Alu::Fneg) || self.is_alu(b, Alu::Fneg) => {
                let (n, other) = if self.is_alu(a, Alu::Fneg) { (a, b) } else { (b, a) };
                let Val::Lane(id, _) = n else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let inner = self.nodes[id as usize].src[0];
                self.note_user(Prod::FnegProduct);
                let m = self.alu(Alu::Fmul, inner, other, Val::Undef)?;
                return self.alu(Alu::Fneg, m, Val::Undef, Val::Undef);
            }
            /* `fneg(fneg(a))` is `fcanonicalize(a)` (nir_opt_algebraic.py:230),
             * which is `a` when fp32 denormals are not flushed (:161-167):
             * no instruction (algfold_negneg.expect.json) */
            Alu::Fneg if self.is_alu(a, Alu::Fneg) => {
                let Val::Lane(id, _) = a else { return Err(MaliError::Defect(Defect::IrIndex)) };
                self.note_user(Prod::Identity);
                return Ok(self.nodes[id as usize].src[0]);
            }
            /* `fabs(fneg(a))` and `fabs(fabs(a))` are `fabs(a)` (nir_opt_algebraic.py) */
            Alu::Fabs if self.is_alu(a, Alu::Fneg) => {
                let Val::Lane(id, _) = a else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let inner = self.nodes[id as usize].src[0];
                return self.alu(Alu::Fabs, inner, Val::Undef, Val::Undef);
            }
            Alu::Fabs if self.is_alu(a, Alu::Fabs) => return Ok(a),
            /* `fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)`
             * (nir_opt_algebraic.py:2406, inexact, no use count): the
             * constants folded at fp32 and the product with the value run
             * through the rules of a constant again, `* 1.0` the value
             * itself, `* -1.0` an fneg, `* 2.0` the late `fadd(b, b)`.
             * gm2_cprod_4 (jellyfish 08a2's `t / 15.0 * 15.0`: 1/15 at fp32
             * times 15.0 is 1.0, the sine's argument `FMA.f32 r3, r1,
             * 0x38000000.h1, u11.w0`, `t` itself) and gm2_cprod_5
             * (`t / 15.0 * 30.0` is `t * 2.0`, which the distributive rule
             * takes with `pos.y / 0.5`: `FADD.f32 r3, r1, u11.w0`, then
             * `FADD.f32 r3, r3^, r3^`). GLSL IR's `reassociate_constant`
             * (opt_algebraic.cpp:175-215) folds the same pair where the
             * tree is grafted, to the same constant. A product with a
             * value is left as written (panfrost runs no
             * nir_opt_algebraic_before_ffma; measured: `2.0 * x / u` is
             * `ffma(fadd(x, x), frcp(u), ...)`). A folded constant that is
             * not a plain normal float stays refused, and so does the fold
             * in an invariant output's exact arithmetic (the rule is
             * inexact). In a shader with a tree Mesa computes at 16 bits
             * ([`Nir::medium_build`]) a highp product of highp values folds
             * at fp32 as in any other (dEQP's random.basic_expression.vertex.24:
             * `m * -0.25 * 0.25` is Mesa's `FMA.f32 r2, u7.w0, r2^, 0x0.neg`
             * of -0.0625, beside fp16 pairs). Refused there: a mediump
             * product or one with a mediump source ([`Nir::medium_value`]),
             * and one of a 16-bit value or its widening
             * ([`Nir::cprod_reads16`]). Mesa has no fp32 fold of either:
             * lower_precision puts an `f2f16` or `f2f32` between the two
             * products or computes both at 16 bits, which this fp32 walk
             * does not build (deqp_vscprod_rnd_sconv4: `f16(i * 0.75) *
             * -0.75` as `FMA.v2f16`; deqp_vscprod_rnd_expr24: `f2f32(0.75 *
             * d) * -1.5`, `d` a mediump uniform). An exact product that is not
             * mediump is built as written: `propagate_invariance` makes an
             * invariant output's variable precise, every store of it, so no
             * inexact rule matches (deqp_cfold3_inv_highp_loop2,
             * invariance.highp.loop_0: each `value *= 1.9` its own `FMA.f32
             * r, r, u3.w0, 0x0.neg`, `/ 1e2` a product by 0.01). An exact
             * mediump one stays refused: Mesa narrows it, the fp32 walk does
             * not ([`Nir::exact_medium`], deqp_vscprod_inv_cse2_mediump) */
            Alu::Fmul
                if self.user
                    && !(self.exact_build && !self.exact_medium)
                    && consts[..2].iter().any(|c| c.is_some())
                    && (self.is_const_product(a) || self.is_const_product(b)) =>
            {
                if self.exact_build || (self.medium_build && (self.medium_value || self.cprod_reads16(a, b))) {
                    return Err(MaliError::ArithConstant);
                }
                let (k, p) = if consts[0].is_some() { (consts[0], b) } else { (consts[1], a) };
                let Val::Lane(n, _) = p else { return Err(MaliError::ArithConstant) };
                let nd = self.nodes[n as usize];
                let inner = |v: Val| match v {
                    Val::Const(c) => Some(c),
                    _ => None,
                };
                let (c, x) = match (inner(nd.src[0]), inner(nd.src[1])) {
                    (Some(c), None) => (c, nd.src[1]),
                    (None, Some(c)) => (c, nd.src[0]),
                    _ => return Err(MaliError::ArithConstant),
                };
                let (Some(k), true) = (k, bits == 32 && nd.bits == 32 && nd.width == 1) else {
                    return Err(MaliError::ArithConstant);
                };
                let r = f32::from_bits(k) * f32::from_bits(c);
                if !plain(r.to_bits()) {
                    return Err(MaliError::ArithConstant);
                }
                self.note_user(Prod::Folded);
                return self.alu(Alu::Fmul, Val::Const(r.to_bits()), x, Val::Undef);
            }
            /* `ffma(1.0, a, b)` is `fadd(a, b)` and `ffma(-1.0, a, b)` is
             * `fadd(fneg(a), b)` (nir_opt_algebraic.py:311-314, a
             * commutative match on the factors), which the late fusion may
             * fuse again: `dot(v, vec2(1.0, 2.0))` is `ffma(v.y, 2.0, v.x)`
             * and `dot(v, vec2(-1.0, 3.0))` `ffma(v.y, 3.0, fneg(v.x))`
             * (algfold_constfma.expect.json). Any other constant factor
             * keeps its FMA: a dot product by a constant vector,
             * `dot(v.xy, vec2(2.0, 3.0))`, is `FMA v.x, 2.0, t` after `FMA
             * t, v.y, 3.0, -0.0` (tools/mali/testdata/pan_shc-out/
             * s4_motion_dot.json, both stages) */
            Alu::Ffma if consts[..2].iter().any(|c| matches!(c, Some(F32_ONE | F32_MINUS_ONE))) => {
                let k = if matches!(consts[0], Some(F32_ONE | F32_MINUS_ONE)) { 0 } else { 1 };
                let x = if k == 0 { b } else { a };
                let x =
                    if consts[k] == Some(F32_MINUS_ONE) { self.alu(Alu::Fneg, x, Val::Undef, Val::Undef)? } else { x };
                self.note_user(Prod::Identity);
                return self.alu(Alu::Fadd, x, c, Val::Undef);
            }
            _ => {}
        }
        let kind = Kind::Alu(op);
        /* `nir_opt_cse`: an equal instruction in this block or a block that
         * dominates it */
        for k in 0..self.len {
            let i = self.order[k] as usize;
            let nd = self.nodes[i];
            if nd.kind != kind || nd.bits != bits || !self.dominates(self.block[i], self.cur) {
                continue;
            }
            let same = nd.src == srcs
                || (op.commutes() && nd.src[0] == srcs[1] && nd.src[1] == srcs[0] && nd.src[2] == srcs[2]);
            if same {
                self.note_user(Prod::Cse);
                return Ok(Val::Lane(i as u16, 0));
            }
        }
        self.note_user(match op {
            Alu::Fadd if consts[..2].iter().any(|c| c.is_some()) => Prod::FaddConst,
            Alu::Fadd => Prod::Fadd,
            Alu::Fmul if consts[..2].iter().any(|c| c.is_some()) => Prod::FmulConst,
            Alu::Fmul => Prod::Fmul,
            _ => {
                let id = self.push_sized(kind, srcs, bits)?;
                self.nonuniform[id as usize] = self.nonuniform_const;
                return Ok(Val::Lane(id, 0));
            }
        });
        let id = self.push_sized(kind, srcs, bits)?;
        self.nonuniform[id as usize] = self.nonuniform_const;
        Ok(Val::Lane(id, 0))
    }

    /// The `b` of `x + s` when `s` is the fp32 sum `fneg(x) + b` or `b +
    /// fneg(x)`, or when `x` is `fneg(a)` and `s` is `a + b` or `b + a`
    /// (nir_opt_algebraic.py:271-272).
    pub(super) fn cancelled_sum(&self, x: Val, s: Val) -> Option<Val> {
        let Val::Lane(n, 0) = s else { return None };
        let NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 32, width: 1 } = self.nodes[n as usize] else {
            return None;
        };
        let neg_of = |v: Val| match v {
            Val::Lane(id, 0) if self.is_alu(v, Alu::Fneg) && self.nodes[id as usize].bits == 32 => {
                Some(self.nodes[id as usize].src[0])
            }
            _ => None,
        };
        for (p, q) in [(src[0], src[1]), (src[1], src[0])] {
            if neg_of(x) == Some(p) || neg_of(p) == Some(x) {
                return Some(q);
            }
        }
        None
    }

    /// `v` is a lane of an ALU operation `op`.
    pub(super) fn is_alu(&self, v: Val, op: Alu) -> bool {
        matches!(v, Val::Lane(n, _) if self.nodes[n as usize].kind == Kind::Alu(op))
    }

    /// `v` is a product with a constant.
    pub(super) fn is_const_product(&self, v: Val) -> bool {
        match v {
            Val::Lane(n, _) => {
                let nd = self.nodes[n as usize];
                nd.kind == Kind::Alu(Alu::Fmul) && nd.src[..2].iter().any(|v| matches!(v, Val::Const(_)))
            }
            _ => false,
        }
    }

    /// The product with a constant of `fmul(a, b)` ([`Nir::is_const_product`]
    /// of `a` or `b`) has an operand that is a 16-bit value or the `f2f32`
    /// of one: Mesa's product is fp16 there (a mediump uniform's 16-bit
    /// load times a constant, deqp_vscprod_rnd_expr24).
    fn cprod_reads16(&self, a: Val, b: Val) -> bool {
        let w16 = |v: Val| match v {
            Val::Lane(n, _) | Val::Pair(n, _) => {
                let nd = self.nodes[n as usize];
                nd.bits == 16
                    || (nd.kind == Kind::Alu(Alu::F2f32)
                        && matches!(nd.src[0], Val::Lane(x, _) | Val::Pair(x, _) if self.nodes[x as usize].bits == 16))
            }
            _ => false,
        };
        [a, b].iter().any(|&p| {
            self.is_const_product(p)
                && matches!(p, Val::Lane(n, _) if self.nodes[n as usize].src[..2].iter().any(|&x| w16(x)))
        })
    }

    /// `v` is a 32-bit scalar sum with a constant.
    pub(super) fn is_const_sum(&self, v: Val) -> bool {
        match v {
            Val::Lane(n, _) => {
                let nd = self.nodes[n as usize];
                nd.kind == Kind::Alu(Alu::Fadd)
                    && nd.bits == 32
                    && nd.width == 1
                    && nd.src[..2].iter().any(|v| matches!(v, Val::Const(_)))
            }
            _ => false,
        }
    }
}

/// The vertex shader has a tree Mesa computes at 16 bits
/// ([`Nir::medium_build`]): a value of `Prec::Medium` other than a store
/// of an output. A mediump varying's store is not such a tree: the value
/// stored is of its own precision, and Mesa's vertex shader computes a
/// highp tree it stores into a mediump varying at fp32 and stores the
/// 32 bits (`STORE.i32.estream`), so the constant products in it fold as
/// in a shader with no mediump at all (deqp_cfoldr1_*: dEQP's
/// shaders.random vertex cases, `v_color = d * c * vec4(-0.25, b, a, a)`
/// with `d` a constant, `FMA.f32 r0, u5.w1, r0^, 0x0.neg`). A mediump
/// uniform's load is such a value: a highp tree that reads one is not
/// Mesa's fp32 words (deqp_cfoldr1_expr_vs78).
pub(super) fn vs_medium_tree(m: &Module<'_>) -> bool {
    (0..m.instrs.len())
        .any(|i| m.prec_of(ValueId(i as u32)) == Prec::Medium && !matches!(m.instrs[i], IrOp::StoreOutput { .. }))
}

/// The IR value `id` of the vertex walk is mediump, or an operation with a
/// source that is (a mediump value or a load of a mediump local, as
/// [`medium_src`] reads it). A class the front end does not know counts as
/// mediump: the fold it guards stays refused, the walk's own refusal of the
/// value is not moved.
pub(super) fn vs_medium_value(m: &Module<'_>, id: ir::InstrId) -> bool {
    let medium = |v: ValueId| match (m.prec_of(v), m.def(v)) {
        (Prec::Medium, _) => true,
        (_, Some(IrOp::LoadLocal { local, .. })) => matches!(m.local_prec_of(*local), Prec::Medium | Prec::Unknown),
        (p, _) => p == Prec::Unknown,
    };
    if medium(ValueId(id.0)) {
        return true;
    }
    match m.instr(id) {
        Some(IrOp::Alu(a, s)) => s[..a.arity()].iter().any(|sk| medium(sk.val)),
        _ => false,
    }
}
