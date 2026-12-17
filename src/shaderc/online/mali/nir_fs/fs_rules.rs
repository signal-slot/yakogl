// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: the algebraic rules applied where a node is made ([`Fs::op`]).

use super::*;

impl<'s> Fs<'s> {
    /// `fmul(x, y)` of a 32-bit boolean's float and a varying's lane as
    /// loaded, or of such a boolean's float and the select of a lane by
    /// another ([`Fs::op`]): Some((the boolean, whether its float is of its
    /// `inot` ([`Fs::bool_float`]), the other select's mask, the lane)).
    pub(super) fn lane_select_product(&self, x: Val, y: Val) -> Option<(Val, bool, Option<Val>, Val)> {
        let raw = |v: Val| {
            self.alu_of(v).is_none() && self.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
        };
        for (b, v) in [(x, y), (y, x)] {
            let Some((c, inv)) = self.bool_float(b) else { continue };
            if raw(v) {
                return Some((c, inv, None, v));
            }
            if let Some((Alu::Bcsel, [m, l, Val::Const(0)])) = self.alu_of(v) {
                if self.bool32(m) && raw(l) {
                    return Some((c, inv, Some(m), l));
                }
            }
        }
        None
    }

    /// One lane of `fmul` or `fadd` under the pair's `rule`. `pair`: `None`
    /// for an operation of one lane; for a lane of the pair walk, whether
    /// the pair's operand is an fneg in each of its lanes, so that the
    /// rules on `fneg` match the pair's vector source (a `vec2(fneg(a),
    /// 0.0)` source is no `fneg`: deqp_constop_op_minus).
    pub(super) fn op(
        &mut self,
        a: AluOp,
        x: Val,
        y: Val,
        at: usize,
        rule: Rule,
        pair: Option<bool>,
    ) -> Result<Val, MaliError> {
        if x == Val::Undef || y == Val::Undef {
            return Err({ std::eprintln!("CFTRACE ColourForm {}:{}", file!(), line!()); MaliError::ColourForm });
        }
        let (cx, cy) = (matches!(x, Val::Const(_)), matches!(y, Val::Const(_)));
        let neg = |s: &Self, v: Val| pair != Some(false) && matches!(s.alu_of(v), Some((Alu::Fneg, _)));
        /* a product of dEQP's uniform check over 16-bit compares and
         * 32-bit booleans ([`Fs::mix_product`]) */
        if a == AluOp::Fmul && !cx && !cy {
            if let Some(r) = self.mix_product(x, y, at)? {
                return Ok(r);
            }
        }
        match (a, rule) {
            (AluOp::Fmul | AluOp::Fadd, Rule::IdentitySecond | Rule::IdentityFirst) => {
                let v = if rule == Rule::IdentitySecond { x } else { y };
                /* the varying the link folded to 1.0 times a compare's
                 * float: the start of a select chain ([`Fs::chain_product`]) */
                if a == AluOp::Fmul && self.link_one {
                    if let Some(m) = self.b2f16(v).filter(|&m| self.chain_leaf(m).is_some()) {
                        self.chain_start(v, m);
                    } else if let Some(m) = self.cmp_select(v) {
                        self.mix_start(v, m, at);
                    }
                }
                Ok(v)
            }
            /* `fmul(a, 0.0)` is 0.0 (nir_opt_algebraic.py's inexact rule, in
             * force without `precise`): case 122's `t.w * 0.0` (uniidx_i,
             * no FMA in Mesa's program). Like the others it holds for a
             * lane pair whose constant is 0.0 in both lanes: case 166's
             * `u_p[58].y * vec4(1.0, 0.0, ..)` keeps its x and y lanes as
             * `ffma %6.yy, (1.0, 0.0), %4` (unitype_166a.stderr) */
            (AluOp::Fmul, Rule::Zero) => Ok(Val::Const(0)),
            /* the same rule on a 32-bit boolean's float times a varying's
             * lane (a fragment shader compiled before the link folds the
             * varying: deqp_fsunif_arr_ivec4's `v_vtxOut * compare(..)`):
             * the 32-bit select of the lane as loaded, narrowed at the
             * store ([`bool_colour`]); a select of such a lane times
             * another boolean's float is the select by both. No reference
             * draws this program, the linked one is the reference's */
            (AluOp::Fmul, _) if self.lane_select_product(x, y).is_some() => {
                let Some((c, inv, m, l)) = self.lane_select_product(x, y) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let c = if inv { self.int32(Alu::Inot, [c, Val::Undef, Val::Undef], at)? } else { c };
                let leaf = c;
                let c = match m {
                    Some(m) => self.op32(Alu::Iand, [m, c, Val::Undef], at)?,
                    None => c,
                };
                let r = self.op32(Alu::Bcsel, [c, l, Val::Const(0)], at)?;
                /* its masks in source order, for a later product with a
                 * 16-bit compare ([`Fs::mix_product`]) */
                let prev = if x == l || y == l { None } else { Some(if self.bool_float(x).is_some() { y } else { x }) };
                self.mix_note(r, l, prev, leaf, at);
                Ok(r)
            }
            /* `fmul(b2f(a), b)` is `bcsel(a, b, 0.0)` (nir_opt_algebraic.py:1695;
             * gm2_fsmisc_8's `step(0.5, x) * y`, `MUX.v2i16 r0, 0x0, r2^, r0^`).
             * By a constant the `b2f` stays and the product its own
             * (deqp_fsint_step_float_lowp's `color * 0.5 + 0.25` of `color.x
             * = step(..)`: `MUX.v2i16`, `U16_TO_U32`, then `FMA.v2f16 r0, r0^,
             * 0x38000000.h11, 0x34000000.h11`) */
            (AluOp::Fmul, _) if (self.b2f16(x).is_some() && !cy) || (self.b2f16(y).is_some() && !cx) => {
                let (m, b) = match self.b2f16(x) {
                    Some(m) => (m, y),
                    None => (self.b2f16(y).ok_or(MaliError::Defect(Defect::IrIndex))?, x),
                };
                if matches!(b, Val::Const(_)) || self.b2f16(b).is_some() {
                    return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
                }
                if let Some(r) = self.chain_fold(m, b, at)? {
                    return Ok(r);
                }
                self.node(Alu::Bcsel, [m, b, Val::Const(0)], at)
            }
            /* two constants in a pair with a computed lane: the pair is
             * one 16-bit vec2 operation, not all constant, so constant
             * folding leaves it and the lane stays an ALU lane
             * (deqp_constop_op_minus: `FMA.v2f16 r0, r0^, 0x38000000.h11,
             * 0x38000000.h11`, the y lane `0.0 * 0.5 + 0.5`) */
            (AluOp::Fmul, _) if cx && cy && pair.is_some() => self.node(Alu::Fmul, [x, y, Val::Undef], at),
            /* two constants alone, outside a pair: the front end folds
             * them at fp32 and lower_precision rounds the result once
             * (a built-in on constants is [`const_tree32`]'s, before the
             * lane walk; docs/notes/mali-nonfinite-const.md) */
            (AluOp::Fmul, _) if cx && cy => Ok(Val::Const(fold_const32(AluOp::Fmul, x, y)?)),
            /* `* -1.0` is an fneg (nir_opt_algebraic.py:296) */
            (AluOp::Fmul, Rule::Negate) => self.neg(if cx { y } else { x }, at),
            /* `fmul(fneg(a), b)` is `fneg(fmul(a, b))` (nir_opt_algebraic.py:2387) */
            /* `fmul(fneg(a), fneg(b))` is that rule twice, then
             * `fneg(fneg(m))` is `m` (:230, :161-167): `fmul(a, b)`. The
             * dot product of a negated vector with itself is one
             * (`normalize(-p)`: gm2_cprod_1, cel fs fea0, phong fs 8a64) */
            (AluOp::Fmul, _) if neg(self, x) && neg(self, y) => {
                let (Some((_, [a, ..])), Some((_, [b, ..]))) = (self.alu_of(x), self.alu_of(y)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                self.node(Alu::Fmul, [a, b, Val::Undef], at)
            }
            (AluOp::Fmul, _) if neg(self, x) || neg(self, y) => {
                let (n, other) = if neg(self, x) { (x, y) } else { (y, x) };
                let Some((_, [inner, ..])) = self.alu_of(n) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let (a, b) = if n == x { (inner, other) } else { (other, inner) };
                let m = self.node(Alu::Fmul, [a, b, Val::Undef], at)?;
                self.neg(m, at)
            }
            /* `fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)`
             * (nir_opt_algebraic.py:2406), the constants folded and the
             * product run through the rules of a constant: case 70's
             * unrolled `(acc * 2.0) * 0.5` is `acc` (:292, :161-167;
             * fsarith_70_loopcarry.expect.json, docs/notes/mali-constant-products.md).
             * Mesa keeps both multiplies where the folded constant is not
             * exact in fp16 (deqp_constop_op_degrees: `x * 57.28125` then
             * `* 0.04 + 0.5`, two `FMA.v2f16`): measured on these two only,
             * the cause not established (docs/notes/mali-deqp-constop.md
             * 10.5), so the product of two constants exact in fp16 is the
             * criterion. A product of ±0.0 is that constant, `b`'s lanes
             * still read: Mesa keeps a lane's product by 0.0 or -0.0 beside
             * a computed lane (the pair's `fmul(a, 0.0)` is 0.0 only where
             * both its lanes are zero, `Rule::Zero` above,
             * nir_opt_algebraic.py:277-278 on the vec2), so its link keeps
             * the varyings `b` reads ([`Fs::zero_kept`];
             * link_varyread_bx49's `(2.375 * e) * -0.0`: `e` laid out
             * between `d` and `f`). In the pair walk a product that folds
             * to +0.0 is kept, `fmul(x, 0.0)`, its reads kept too: Mesa's
             * program has the pair's product (random.scalar_conversion
             * .fragment.96's `(b * 0.5) * 0.0` beside `-0.25 * b`, one
             * `FMA.v2f16` of `U16_TO_U32 r0, r0^.h0`: deqp_ba65_regress
             * _scf96, deqp_defects_lanecycle_*; the gate's
             * `zero_kept_products`). So is one that folds to -0.0
             * (deqp_rest2_linkoff_basic49's `(2.375 * e) * -0.0` beside
             * `(4.0 * d) * f`: `MKVEC.v2i16 r2, u2.w1.h0, r2^.h1` of the
             * half 0x8000 and `f`, then `FMA.v2f16 r1, r1^, r2^, 0x0.neg`) */
            (AluOp::Fmul, _)
                if self.const_product(x, y).is_some_and(|(_, c1, c2)| {
                    f16_exact((f32::from_bits(c1) * f32::from_bits(c2)).to_bits()).is_some()
                }) =>
            {
                let (b, c1, c2) = self.const_product(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let r = (f32::from_bits(c1) * f32::from_bits(c2)).to_bits();
                match r {
                    F32_ONE => Ok(b),
                    F32_MINUS_ONE => self.neg(b, at),
                    0 | F32_NEG_ZERO if pair.is_some() => {
                        self.keep_zero_reads(b);
                        self.node(Alu::Fmul, [x, y, Val::Undef], at)
                    }
                    0 | F32_NEG_ZERO => {
                        self.keep_zero_reads(b);
                        Ok(Val::Const(r))
                    }
                    /* the rule's folded constant first, as it stands in
                     * the `ffma` the sum fuses it into
                     * (deqp_loops2_fs_idx_tmp_float_dldl's `FMA.v2f16 r2,
                     * 0x34000000.h11, r0.h00, r1.h00` of `(x * 0.5) * 0.5`);
                     * measured on [`read16`]'s shaders alone, another
                     * keeps the order it had */
                    _ if self.read16 => self.node(Alu::Fmul, [Val::Const(r), b, Val::Undef], at),
                    _ => self.node(Alu::Fmul, [b, Val::Const(r), Val::Undef], at),
                }
            }
            /* `fmul(fmul(a, b), #c)` of no other constant is `fmul(fmul(a,
             * c), b)` (nir_opt_algebraic.py:2394), here of the narrowed
             * position's two lanes alone (an ES 1.00 mediump shader's
             * `gl_FragCoord.x * gl_FragCoord.y * 0.0001`: gm2_fcoord16_2
             * .expect.json, `FMA.v2f16 r0, r0^.h00, u3.w0, 0x0.neg` then
             * `FMA.v2f16 r0, r0^.h00, r1^.h00, 0x0.neg`). The walk cannot
             * see the inner product's other readers yet (the rule's
             * `is_used_once`): no reference reads it twice */
            (AluOp::Fmul, _) if self.position_product(x, y).is_some() => {
                let (p, q, c) = self.position_product(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let pc = self.node(Alu::Fmul, [p, c, Val::Undef], at)?;
                self.node(Alu::Fmul, [pc, q, Val::Undef], at)
            }
            (AluOp::Fmul, _) => self.node(Alu::Fmul, [x, y, Val::Undef], at),
            (AluOp::Fadd, _) if cx && cy && pair.is_some() => self.node(Alu::Fadd, [x, y, Val::Undef], at),
            (AluOp::Fadd, _) if cx && cy => Ok(Val::Const(fold_const32(AluOp::Fadd, x, y)?)),
            /* `fadd(fmul(a, b), fmul(a, c))` is `fmul(a, fadd(b, c))`
             * (nir_opt_algebraic.py's factoring), the constants' sum
             * folded and `fmul(a, 1.0)` `a`: cflow_68_armselect's `v * 0.5
             * + w * 0.5` once both arms' selects are one (no `FMA` in
             * Mesa's program). Another sum is folded at fp16 ([`fold_const16`],
             * lower_precision narrowed the constants first) and the product
             * is `fmul(a, b + c)`, `a` first, under the rules of a constant
             * (-1.0 an fneg; a sum of ±0.0 keeps the product, as the
             * vector rule leaves `fmul(a, 0.0)` to `Rule::Zero`'s pair
             * fold, which needs both lanes zero): deqp_misc_constmat_mat2
             * _mediump's `res[0][1] + res[1][1]`, `FMA.v2f16 r0, r0^.h00,
             * u2.w1, 0x0.neg` by `0x3c663c66` (0.7 + 0.4), and the mat4's
             * `FMA.v2f16 r1, r0.h00, u2.w0` by `0x32664400` (four 1.0) */
            (AluOp::Fadd, _) if self.factor(x, y).is_some() => {
                let (a, b, c) = self.factor(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let r = fold_const16(AluOp::Fadd, b, c).map_err(|_| MaliError::AlgebraicForm)?;
                match r {
                    F32_ONE => Ok(a),
                    F32_MINUS_ONE => self.neg(a, at),
                    _ => self.node(Alu::Fmul, [a, Val::Const(r), Val::Undef], at),
                }
            }
            /* `fadd(#a, fneg(fadd(b, #c)))` is `fadd(fadd(a, fneg(c)),
             * fneg(b))` (nir_opt_algebraic.py's reassociation of constants
             * separated by one value, the `fneg` form), the constants' sum
             * folded at fp16: `1.0 - f1` of `f1 = 0.5 + (x - y) * 0.5` is
             * `0.5 - (x - y) * 0.5`, which the late fusion makes one `ffma`
             * of the negated factor (deqp_fclane_tex_coord_ramp: `FMA.v2f16
             * r0, r0^.neg.h00, 0x38000000.h11, 0x38000000.h11`). A sum
             * that folds to 0.0 has no reference */
            (AluOp::Fadd, _) if self.neg_sum_const(x, y).is_some() => {
                let (a, b, c) = self.neg_sum_const(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let r = fold_const16(AluOp::Fadd, a, c ^ F32_NEG_ZERO).map_err(|_| MaliError::AlgebraicForm)?;
                if r & !F32_NEG_ZERO == 0 {
                    return Err({ std::eprintln!("CFTRACE AlgebraicForm {}:{}", file!(), line!()); MaliError::AlgebraicForm });
                }
                let nb = self.neg(b, at)?;
                self.node(Alu::Fadd, [Val::Const(r), nb, Val::Undef], at)
            }
            /* `fadd(a, a)` is `fmul(a, 2.0)` (nir_opt_algebraic.py:274): an
             * unrolled `acc += u` at its second pass (cflow_71_deadloop's
             * `%3 = fmul .., (3.0, 2.0)`, whose `y` lane is `2 * u_k.y`) */
            (AluOp::Fadd, _) if x == y => self.node(Alu::Fmul, [x, Val::Const(F32_TWO), Val::Undef], at),
            /* the same factoring of two products that share a computed
             * factor, the others no constants: Mesa adds the other factors
             * first and multiplies once (deqp_irindex_mat3_uniform_conv's
             * `u_in0 * v_coords` columns summed: `FADD.v2f16 r1, u2.w0,
             * u2.w1`, .., then one `FMA.v2f16 r1, r0.h00, r1^, 0x0.neg`),
             * the shared factor first and the sum second, as Mesa's
             * `fmul(a, fadd(b, c))` (nir_opt_algebraic.py:246): the matrix
             * times (or over) a float's column sums, `res[0][1] + res[1][1]`
             * (`FADD.v2f16 r0, r0^.h11, r1^.h11`, then `FMA.v2f16 r0,
             * r2^.h00, r0^.h00, 0x0.neg`); a three-term sum factors twice */
            (AluOp::Fadd, _) if self.shared_factor(x, y).is_some() => {
                let (a, b, c) = self.shared_factor(x, y).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let sum = self.node(Alu::Fadd, [b, c, Val::Undef], at)?;
                let n = self.nir.n;
                let r = self.node(Alu::Fmul, [a, sum, Val::Undef], at)?;
                /* after every lane's sum of the instruction ([`Fs::key`]);
                 * in an unrolled loop the pass is the key and the product
                 * stands after its sum by its index (gm2_ideaslane_7's
                 * `fmul` of the summed diffuse terms) */
                if let Val::Lane(id, _) = r {
                    if id as usize >= n && self.loops == 0 {
                        self.pass[id as usize] = self.pass[id as usize].saturating_add(1);
                    }
                }
                Ok(r)
            }
            (AluOp::Fadd, _) => self.node(Alu::Fadd, [x, y, Val::Undef], at),
            _ => Err({ std::eprintln!("CFTRACE Arithmetic {}:{}", file!(), line!()); MaliError::Arithmetic }),
        }
    }

    /// `v` is the 16-bit `b2f` of a mediump compare's mask: Some(the mask).
    pub(super) fn b2f16(&self, v: Val) -> Option<Val> {
        let Val::Lane(n, _) = v else { return None };
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::B2f), bits: 16, src: [m, ..], .. } => Some(m),
            _ => None,
        }
    }

    /// `v` is a product of a non-constant `a` with a constant: Some(`a`).
    pub(super) fn prod_of(&self, v: Val) -> Option<Val> {
        match self.alu_of(v)? {
            (Alu::Fmul, [a, Val::Const(_), _]) | (Alu::Fmul, [Val::Const(_), a, _]) if !matches!(a, Val::Const(_)) => {
                Some(a)
            }
            _ => None,
        }
    }

    /// `x` and `y` are products of one 16-bit value `a` with the constants
    /// `b` and `c` ([`Fs::op`]'s factoring).
    pub(super) fn factor(&self, x: Val, y: Val) -> Option<(Val, u32, u32)> {
        let prod = |v: Val| match self.alu_of(v) {
            Some((Alu::Fmul, [a, Val::Const(k), _])) | Some((Alu::Fmul, [Val::Const(k), a, _])) => Some((a, k)),
            _ => None,
        };
        let ((a, b), (a2, c)) = (prod(x)?, prod(y)?);
        (a == a2 && !matches!(a, Val::Const(_))).then_some((a, b, c))
    }

    /// `x` and `y` are a constant `a` and the `fneg` of a 16-bit sum of a
    /// computed value `b` and a constant `c`, either way round: Some((a, b,
    /// c)) ([`Fs::op`]'s reassociation).
    pub(super) fn neg_sum_const(&self, x: Val, y: Val) -> Option<(u32, Val, u32)> {
        let (a, n) = match (x, y) {
            (Val::Const(a), n) | (n, Val::Const(a)) => (a, n),
            _ => return None,
        };
        let (Alu::Fneg, [sum, ..]) = self.alu_of(n)? else { return None };
        let Val::Lane(id, _) = sum else { return None };
        if self.nir.nodes[id as usize].bits != 16 {
            return None;
        }
        match self.alu_of(sum)? {
            (Alu::Fadd, [b, Val::Const(c), _]) | (Alu::Fadd, [Val::Const(c), b, _]) if !matches!(b, Val::Const(_)) => {
                Some((a, b, c))
            }
            _ => None,
        }
    }

    /// `x` and `y` are 16-bit products of one computed value with two
    /// other values that are not both constants ([`Fs::factor`]'s rule on
    /// operands it does not fold): a varying's lane by two uniform lanes.
    /// Some((the shared value, `x`'s other factor, `y`'s other factor)).
    pub(super) fn shared_factor(&self, x: Val, y: Val) -> Option<(Val, Val, Val)> {
        let prod = |v: Val| match v {
            Val::Lane(n, _) => match self.nir.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::Fmul), src: [a, b, _], bits: 16, .. } => Some([a, b]),
                _ => None,
            },
            _ => None,
        };
        let (p, q) = (prod(x)?, prod(y)?);
        let k = |v: Val| matches!(v, Val::Const(_));
        let both = p.iter().any(|&a| k(a)) && q.iter().any(|&a| k(a));
        /* nir_search's order (nir_search.c:660-672, :360-376): bit 0 of
         * `comb` flips the fadd's sources, bit 1 the first product's, bit
         * 2 the second's (nir_algebraic.py's pre-order comm_expr_idx); the
         * first `comb` that binds one `a` in both products wins, so a
         * three-term column sum is `fadd(c, fadd(a, b))` */
        (0..8u32).find_map(|comb| {
            let (s0, s1) = if comb & 1 == 0 { (p, q) } else { (q, p) };
            let f = |v: [Val; 2], bit: u32| if comb & bit == 0 { v } else { [v[1], v[0]] };
            let ([a, b], [a2, c]) = (f(s0, 2), f(s1, 4));
            /* the shared factor a constant, the others computed: the
             * same rule (gm2_ideaslane_7's diffuse terms, `d0 * k + d1 *
             * k`: `%105 = fadd %67, %104`, then one product by the
             * constants) */
            (a == a2 && if k(a) { !k(b) && !k(c) } else { !both }).then_some((a, b, c))
        })
    }

    /// Lane `v` is a node of a vector IR operation (its lanes CSE'd into
    /// one): Mesa pairs it as an operation of two lanes reading its
    /// operands' halves (gm2_fsarith_1's `vec3(0.1) + vec3(0.8 * d) + ..`,
    /// `FMA.v2f16 r1, u8.w0, r1^.h00, 0x2E660000.h11`), where a scalar's is
    /// one lane, packed (gm2_fsmisc_4's `vec4(smoothstep(..))`).
    pub(super) fn wide(&self, v: Val) -> bool {
        match v {
            Val::Lane(n, _) => self.ir_comps.get(self.origin[n as usize] as usize).is_some_and(|&c| c > 1),
            _ => false,
        }
    }

    /// Lane `v` is lane `i` of a vector IR operation that `nir_opt_vectorize`
    /// pairs (an `fadd`, `fmul` or `ffma` of 16-bit lanes): Some((the
    /// operation's lanes, `i`, its width)). A lane the walk's last pass of
    /// a loop no longer holds is none.
    pub(super) fn pair_lane(&self, v: Val, hint: Option<usize>) -> Option<([Val; 4], usize, usize)> {
        let Val::Lane(n, _) = v else { return None };
        if self.nir.nodes[n as usize].bits != 16 || !self.wide(v) {
            return None;
        }
        if !matches!(self.alu_of(v), Some((Alu::Fadd | Alu::Fmul | Alu::Ffma, _))) {
            return None;
        }
        let o = self.origin[n as usize] as usize;
        let mut w = usize::from(*self.ir_comps.get(o)?).min(4);
        let lanes = *self.ir_vals.get(o)?;
        /* the lanes past the last one read are gone (`nir_opt_shrink_vectors`:
         * `vec3(nm * vec4(n, 1.0))`'s `w`, so `z` is an operation of its own) */
        /* (a `vec3` operation on a matrix varying's column has no fourth
         * lane: deqp_fcr4_mat3_vec3_mul_mp's `v_mat3 * v_coords`, x and y
         * one `FMA.v2f16` and z its own after it, instruction by
         * instruction; only the product that is the colour itself, the
         * chain of `ffma`s under the colour's lanes: the columns of a
         * `mat3 * mat3` summed into the colour are fused into one another
         * in Mesa's program, deqp_fcr4_mat3_mat3_mul_mp, and stay refused;
         * the same of a product by a `mat3` uniform's column where no
         * varying is a matrix, [`Fs::uniform_column`]) */
        let mat = |l: u8| self.mat_col.checked_shr(u32::from(l)).is_some_and(|m| m & 3 != 0);
        let chain = || {
            let mut cur = self.colour.map(|c| c[0]);
            for _ in 0..4 {
                let Some(Val::Lane(k, _)) = cur else { break };
                if self.origin[k as usize] == self.origin[n as usize] {
                    return true;
                }
                cur = match self.alu_of(Val::Lane(k, 0)) {
                    Some((Alu::Ffma, [_, _, a])) => Some(a),
                    _ => None,
                };
            }
            false
        };
        let column = self.mat_col != 0
            && self.alu_of(v).is_some_and(|(op, s)| {
                s[..op.arity()]
                    .iter()
                    .any(|&x| self.alu_of(x).is_none() && self.input_lane(x).is_some_and(|(l, _)| mat(l)))
            })
            && chain();
        let odd = column || self.uniform_column(v);
        while w > 1 && ((lanes[w - 1] == Val::Undef && odd) || !self.read(lanes[w - 1])) {
            w -= 1;
        }
        /* a value in several lanes (CSE'd) is the lane the reader names, when
         * it names one ([`Pairs::hint`]): the colour's `z` of `vec3(0.1) +
         * ..` is the operation of one lane, not a half of the `(x, y)` pair */
        let i = match hint {
            Some(h) if h < w && lanes[h] == v => h,
            _ => lanes[..w].iter().position(|&x| x == v)?,
        };
        Some((lanes, i, w))
    }

    /// [`Fs::pair_lane`] for a node of an unrolled loop's pass, whose
    /// vector instruction [`Fs::loop_lane`] names: the lanes that pass made
    /// (gm2_ideaslane_7's `normalize` of each lamp's direction, `fmul
    /// %61, %60.xx` of x and y and `fmul %56, %60` of z). None when the
    /// pass did not make every lane read (one CSE'd with another pass's).
    pub(super) fn loop_pair_lane(&self, v: Val) -> Option<([Val; 4], usize, usize)> {
        let Val::Lane(n, _) = v else { return None };
        let (at, mask) = *self.loop_lane.get(n as usize)?;
        let (op, _) = self.alu_of(v)?;
        if at == u16::MAX
            || mask == 0
            || self.nir.nodes[n as usize].bits != 16
            || !matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma)
        {
            return None;
        }
        let mut w = usize::from(*self.ir_comps.get(at as usize)?).min(4);
        let mut lanes = [Val::Undef; 4];
        for k in 0..self.nir.n {
            let (a, m) = self.loop_lane[k];
            if a == at && self.pass[k] == self.pass[n as usize] {
                for (j, l) in lanes.iter_mut().enumerate() {
                    if m >> j & 1 != 0 {
                        *l = Val::Lane(k as u16, 0);
                    }
                }
            }
        }
        while w > 1 && (lanes[w - 1] == Val::Undef || !self.read(lanes[w - 1])) {
            w -= 1;
        }
        let i = mask.trailing_zeros() as usize;
        let whole = lanes[..w].iter().all(|&x| matches!(self.alu_of(x), Some((o, _)) if o == op));
        (w > 1 && i < w && lanes[i] == v && whole).then_some((lanes, i, w))
    }

    /// An unrolled loop's pass made lane `v`'s node ([`Fs::loop_lane`]).
    pub(super) fn in_loop(&self, v: Val) -> bool {
        matches!(v, Val::Lane(n, _) if self.loop_lane.get(n as usize).is_some_and(|l| l.0 != u16::MAX))
    }

    /// Node `n` is both lanes of an aligned pair of a vector instruction an
    /// unrolled loop's pass made ([`Fs::loop_lane`]): a `vec2` of its own
    /// in Mesa, which `nir_opt_vectorize` joins with no scalar
    /// (gm2_ideas_3's `%147 = ffma %145.xx, %146.xx, %93.xx` beside the
    /// scalar `%148`, `%149`).
    pub(super) fn loop_vec2(&self, n: usize) -> bool {
        self.loop_lane.get(n).is_some_and(|&(at, m)| at != u16::MAX && (m & 3 == 3 || m & 12 == 12))
    }

    /// `v` is a sum an unrolled loop's pass made at a vector IR instruction
    /// and no lane of its result: the factoring rule's `fadd(b, c)`
    /// ([`Fs::op`]), one node for every lane. Under a product whose other
    /// factor differs by lane it is a sum of two lanes
    /// (gm2_ideaslane_7's `%144 = fadd %143.xx, %105.xx`, read whole by
    /// `fmul %146, %144`); read `.xx` it is one lane
    /// (`nir_opt_shrink_vectors`: `%105 = fadd %67, %104`).
    pub(super) fn loop_vector_sum(&self, v: Val) -> Option<[Val; 2]> {
        let Val::Lane(n, _) = v else { return None };
        let (at, lanes) = *self.loop_lane.get(n as usize)?;
        let wide = at != u16::MAX && lanes == 0 && self.ir_comps.get(at as usize).is_some_and(|&c| c > 1);
        match self.alu_of(v) {
            Some((Alu::Fadd, [a, b, _])) if wide && self.nir.nodes[n as usize].bits == 16 => Some([a, b]),
            _ => None,
        }
    }

    /// Lane `v` is a lane of a `vec3` product by a uniform's components (a
    /// `mat3` uniform's column times a scalar, the terms of `u_mat3 * v`) in
    /// a shader with no matrix varying: an `fmul` or `ffma` of four IR lanes
    /// whose last is undefined and one of whose factors is a uniform's
    /// component. `nir_lower_alu_width` splits it into its (x, y) pair and
    /// z alone where it stands, so the term's two instructions follow each
    /// other ([`column_origin`]) and z is an operation of one lane on the
    /// column's second word (deqp_fclane3_mat_mul_uniform_lowp_mat3_vec3:
    /// `FMA.v2f16 r2, u3.w0, r0.h11, 0x0.neg`, then `FMA.v2f16 r3,
    /// u3.w1.h00, r0.h11, 0x0.neg`).
    pub(super) fn uniform_column(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        let o = self.origin[n as usize] as usize;
        self.mat_col == 0
            && self.ir_comps.get(o) == Some(&4)
            && self.ir_vals.get(o).is_some_and(|l| l[3] == Val::Undef && l[2] != Val::Undef)
            && matches!(self.alu_of(v), Some((Alu::Fmul | Alu::Ffma, [p, q, _]))
                if self.uniform_dword(p).is_some() || self.uniform_dword(q).is_some())
    }

    /// `fmul(x, y)` is a product of the narrowed position's two lanes
    /// ([`Fs::frag16_lane`]) and a constant, in either order: (the first
    /// lane, the second, the constant).
    pub(super) fn position_product(&self, x: Val, y: Val) -> Option<(Val, Val, Val)> {
        let (o, c) = match (x, y) {
            (o, Val::Const(_)) => (o, y),
            (Val::Const(_), o) => (o, x),
            _ => return None,
        };
        let (Alu::Fmul, [p, q, _]) = self.alu_of(o)? else { return None };
        (self.frag16_lane(p).is_some() && self.frag16_lane(q).is_some()).then_some((p, q, c))
    }

    /// Lane `v` has one reader among the live nodes and the colour's lanes
    /// (`is_used_once`: the late `ffma` fusion takes only such a product,
    /// nir_opt_algebraic.py `('fmul(is_used_once)', a, b)`; gm2_fsmisc_2's
    /// `3.0 * x.x`, read by `fract`'s floor and its sum, stays a product).
    pub(super) fn used_once(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        let mut uses = self.colour.map_or(0, |c| usize::from(c.contains(&v)));
        for (k, nd) in self.nir.nodes[..self.nir.n].iter().enumerate() {
            if self.live[k / 64] >> (k % 64) & 1 == 0 {
                continue;
            }
            if nd.src[..nd.arity().min(3)].iter().any(|s| matches!(*s, Val::Lane(x, _) if x == n)) {
                uses += 1;
            }
        }
        uses == 1
    }

    /// Every reader of lane `v` among the live nodes is an `fadd`, or an
    /// `fneg` or `fabs` read by such alone, and the colour does not store
    /// it: `is_only_used_by_fadd` (nir_search_helpers.h), the late `ffma`
    /// fusion's condition on the product. One reader is the case
    /// [`Fs::used_once`] names; a product two sums read is fused into both
    /// (deqp_fclane_tex_coord_ramp's `(x - y) * 0.5`, read by `0.5 + ..`
    /// and by the reassociated `0.5 - ..`: two `FMA.v2f16`, no product).
    pub(super) fn only_used_by_fadd(&self, v: Val, depth: u8) -> bool {
        let Val::Lane(n, _) = v else { return false };
        if depth > 8 || self.colour.is_some_and(|c| c.contains(&v)) {
            return false;
        }
        let mut users = 0;
        for (k, nd) in self.nir.nodes[..self.nir.n].iter().enumerate() {
            if self.live[k / 64] >> (k % 64) & 1 == 0 {
                continue;
            }
            if !nd.src[..nd.arity().min(3)].iter().any(|s| matches!(*s, Val::Lane(x, _) if x == n)) {
                continue;
            }
            users += 1;
            let ok = match nd.kind {
                Kind::Alu(Alu::Fadd) => true,
                Kind::Alu(Alu::Fneg | Alu::Fabs) => self.only_used_by_fadd(Val::Lane(k as u16, 0), depth + 1),
                _ => false,
            };
            if !ok {
                return false;
            }
        }
        users > 0
    }

    /// Lane `v` is live ([`Fs::live`]).
    pub(super) fn read(&self, v: Val) -> bool {
        match v {
            Val::Lane(n, _) => self.live[n as usize / 64] >> (n % 64) & 1 != 0,
            _ => true,
        }
    }

    /// The nodes the program reads ([`Fs::live`]): the colour's, the other
    /// targets', the discards and what they read, the way `nir_opt_dce`
    /// leaves them.
    pub(super) fn mark_live(&mut self) {
        let mut stack = [0u16; MAX_NODES];
        let mut n = 0;
        let push = |live: &mut [u64], stack: &mut [u16], n: &mut usize, v: Val| {
            if let Val::Lane(x, _) | Val::Pair(x, _) = v {
                if live[x as usize / 64] >> (x % 64) & 1 == 0 && *n < stack.len() {
                    live[x as usize / 64] |= 1 << (x % 64);
                    stack[*n] = x;
                    *n += 1;
                }
            }
        };
        let roots = self.colour.into_iter().chain(self.targets.iter().flatten().copied()).flatten();
        for v in roots {
            push(&mut self.live, &mut stack, &mut n, v);
        }
        for k in 0..self.nir.n {
            if self.nir.nodes[k].kind == Kind::Discard {
                push(&mut self.live, &mut stack, &mut n, Val::Lane(k as u16, 0));
            }
        }
        /* a kept loop's tests: what its branches read (the fp16 counter's
         * compare with `uf_one * one` of a varying, which
         * [`convert_inputs16`] converts; deqp_loops2_fs_for_dyn_basic_
         * mediump_float) */
        if self.nir.nloops > 0 {
            for k in 0..self.nir.nifs {
                let r = self.nir.ifs[k];
                if r.live {
                    push(&mut self.live, &mut stack, &mut n, r.cond);
                }
            }
        }
        while n > 0 {
            n -= 1;
            let nd = self.nir.nodes[stack[n] as usize];
            for &s in &nd.src[..nd.arity().min(3)] {
                push(&mut self.live, &mut stack, &mut n, s);
            }
        }
    }

    /// `a` and `b` are lanes of one vector IR operation ([`Fs::wide`]).
    pub(super) fn same_op(&self, a: Val, b: Val) -> bool {
        match (a, b) {
            (Val::Lane(x, _), Val::Lane(y, _)) => self.wide(a) && self.origin[x as usize] == self.origin[y as usize],
            _ => false,
        }
    }

    /// `ffma(a, 1.0, acc)` of a mediump lane, `acc` a chain of `ffma`s down
    /// to an `fmul` (the front end's `M * vec4(v, 1.0)`: `fmul(c1, v.y)`,
    /// `ffma(c0, v.x, ..)`, `ffma(c2, v.z, ..)`, then `ffma(c3, 1.0, ..)`):
    /// `fadd(acc, a)`, which `reassoc_fma_optimizations` (nir_opt_algebraic.py:
    /// 4353-4360) makes `fadd(c2 v.z, fadd(c0 v.x, fadd(c1 v.y, a)))`, then
    /// fused: `a` the addend of the first product (gm2_fsarith_1: `FMA.v2f16
    /// r2, u2.w0, r0.h11, u2.w1`, `.. u6.w0, r0.h00, r2^`, `.. u7.w0, r1.h00,
    /// r2^`). None for any other `acc`.
    pub(super) fn reassoc_last(&mut self, a: Val, acc: Val, at: usize) -> Result<Option<Val>, MaliError> {
        /* two terms (`mat3 * vec3(p, 1.0)`) are `ffma(m1, y, ffma(m0, x,
         * m2))` at fp32 ([`Fs::alu32_lanes`]); at fp16 no reference draws
         * them, nor four */
        let mut terms = [(Val::Undef, Val::Undef); 4];
        let mut n = 0;
        let mut v = acc;
        loop {
            match self.alu_of(v) {
                Some((Alu::Ffma, [p, q, r])) if n < 3 => {
                    terms[n] = (p, q);
                    n += 1;
                    v = r;
                }
                Some((Alu::Fmul, [p, q, _])) => {
                    terms[n] = (p, q);
                    n += 1;
                    break;
                }
                _ => return Ok(None),
            }
        }
        if n != 3 {
            return Ok(None);
        }
        let mut m = a;
        for &(p, q) in terms[..n].iter().rev() {
            m = self.node(Alu::Ffma, [p, q, m], at)?;
        }
        Ok(Some(m))
    }

    /// `v` is the 16-bit `fmul(flog2(a), #b)` (either order): Some((a, b)),
    /// the operands of the `fpow` an `exp2` of it is ([`walk_nodes`]).
    pub(super) fn pow_of(&self, v: Val) -> Option<(Val, u32)> {
        let Val::Lane(n, _) = v else { return None };
        if self.nir.nodes[n as usize].bits != 16 {
            return None;
        }
        let (Alu::Fmul, [p, q, _]) = self.alu_of(v)? else { return None };
        let (l, b) = match (p, q) {
            (l, Val::Const(b)) | (Val::Const(b), l) => (l, b),
            _ => return None,
        };
        match self.alu_of(l)? {
            (Alu::Flog2, [a, ..]) => Some((a, b)),
            _ => None,
        }
    }

    /// `v` is `fmul(flog2(a), y)` (either order) of two varyings' lanes:
    /// Some((a, y)), the operands of the `fpow` an `exp2` of it is, both
    /// read as their loads' fp32 words ([`Leaf::RawLane`];
    /// deqp_arith_op_exponential_pow_fs_mediump's `pow(in0, in1)`).
    pub(super) fn pow_lanes(&self, v: Val) -> Option<(Val, Val)> {
        let (Alu::Fmul, [p, q, _]) = self.alu_of(v)? else { return None };
        let log_of = |l: Val| match self.alu_of(l) {
            Some((Alu::Flog2, [a, ..])) if self.varying_lane(a) => Some(a),
            _ => None,
        };
        match (log_of(p), log_of(q)) {
            (Some(a), None) if self.varying_lane(q) => Some((a, q)),
            (None, Some(a)) if self.varying_lane(p) => Some((a, p)),
            _ => None,
        }
    }

    /// `x * y` is `smoothstep`'s last product as the front end writes it
    /// (builtin_call.rs): `x` the 16-bit `t * t` and `y` `ffma(-2.0, t,
    /// 3.0)` of the same `t`, a saturate. Some(`t`).
    pub(super) fn smoothstep_tail(&self, x: Val, y: Val) -> Option<Val> {
        const F32_THREE: u32 = 0x4040_0000;
        let Val::Lane(n, _) = x else { return None };
        if self.nir.nodes[n as usize].bits != 16 {
            return None;
        }
        let (Alu::Fmul, [t, t2, _]) = self.alu_of(x)? else { return None };
        let (Alu::Ffma, [Val::Const(F32_MINUS_TWO), t3, Val::Const(F32_THREE)]) = self.alu_of(y)? else { return None };
        let sat = matches!(self.alu_of(t), Some((Alu::Fclamp(clamp::ZERO_ONE), _)));
        (t == t2 && t == t3 && sat).then_some(t)
    }

    /// The varying lanes `b` reads, kept read ([`Fs::zero_kept`]): `b`'s
    /// product by ±0.0 was folded to the constant ([`Fs::op`]).
    fn keep_zero_reads(&mut self, b: Val) {
        for loc in 0..MAX_VARYINGS {
            let Some(node) = self.inputs[loc] else { continue };
            for c in 0..4u8 {
                if reaches(self, b, Val::Lane(node, c)) {
                    self.zero_kept[loc] |= 1 << c;
                }
            }
        }
    }

    /// One of `x` and `y` is a constant `c2` and the other a 16-bit product
    /// of a non-constant `b` with a constant `c1`: `(b, c1, c2)`
    /// ([`Fs::op`]'s reassociation).
    pub(super) fn const_product(&self, x: Val, y: Val) -> Option<(Val, u32, u32)> {
        let (c2, p) = match (x, y) {
            (Val::Const(c), p) | (p, Val::Const(c)) => (c, p),
            _ => return None,
        };
        let Val::Lane(n, _) = p else { return None };
        if self.nir.nodes[n as usize].bits != 16 {
            return None;
        }
        match self.alu_of(p)? {
            (Alu::Fmul, [b, Val::Const(c1), _]) | (Alu::Fmul, [Val::Const(c1), b, _])
                if !matches!(b, Val::Const(_)) =>
            {
                Some((b, c1, c2))
            }
            _ => None,
        }
    }

    /// One lane of `fneg`: a constant's is folded, `fneg(fneg(a))` is
    /// `fcanonicalize(a)` (nir_opt_algebraic.py:230), which is `a`
    /// (:161-167).
    pub(super) fn neg(&mut self, x: Val, at: usize) -> Result<Val, MaliError> {
        match x {
            Val::Undef => Err({ std::eprintln!("CFTRACE ColourForm {}:{}", file!(), line!()); MaliError::ColourForm }),
            Val::Const(b) => Ok(Val::Const(b ^ F32_NEG_ZERO)),
            _ if matches!(self.alu_of(x), Some((Alu::Fneg, _))) => {
                let Some((_, [inner, ..])) = self.alu_of(x) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                Ok(inner)
            }
            _ => self.node(Alu::Fneg, [x, Val::Undef, Val::Undef], at),
        }
    }

    /// One lane of `fabs`: a constant's is folded, `fabs(fneg(a))` and
    /// `fabs(fabs(a))` are `fabs(a)` (nir_opt_algebraic.py). `fabs` of a
    /// derivative (`fwidth`'s form) has no reference: Mesa leaves the
    /// derivative's sign fix out when every use ignores the sign bit
    /// (`bi_emit_derivative`'s `nir_def_all_uses_ignore_sign_bit`), a shape
    /// no reference draws ([`MaliError::FsOperandForm`];
    /// docs/notes/mali-derivatives.md 6.1).
    pub(super) fn abs(&mut self, x: Val, at: usize) -> Result<Val, MaliError> {
        match (x, self.alu_of(x)) {
            (Val::Undef, _) => Err({ std::eprintln!("CFTRACE ColourForm {}:{}", file!(), line!()); MaliError::ColourForm }),
            (Val::Const(b), _) => Ok(Val::Const(b & !F32_NEG_ZERO)),
            (_, Some((Alu::Fneg, [y, ..]))) => self.abs(y, at),
            (_, Some((Alu::Fabs, _))) => Ok(x),
            (_, Some((Alu::Fddx | Alu::Fddy, _))) => Err({ std::eprintln!("CFTRACE FsOperandForm {}:{}", file!(), line!()); MaliError::FsOperandForm }),
            _ => self.node(Alu::Fabs, [x, Val::Undef, Val::Undef], at),
        }
    }

    /// A phi's source `v` as the side whose last block is `block` leaves
    /// it: a 16-bit lane of a vector (a texel, `c.r = texture2D(..).r`) is
    /// a `mov` of the lane at the end of the side, which
    /// `nir_lower_phis_to_scalar` makes for each scalar phi it splits off
    /// (nir_lower_phis_to_scalar.c: `nir_mov_alu` of the source with the
    /// lane's swizzle, inserted before the block's jump) and copy
    /// propagation keeps, a phi source taking no swizzle ([`Alu::Mov`];
    /// cflow_148_texbranch.stderr's `%8 = mov %7.x` on each side of the
    /// first `if`). A scalar value or a constant is the source itself
    /// (`nir_opt_copy_propagate`; the constant a move `bi_out_of_ssa`
    /// makes, s5_phi_const). An fp32 lane of a vector has no reference.
    pub(super) fn phi_src(&mut self, v: Val, block: u8, at: usize) -> Result<Val, MaliError> {
        let Val::Lane(n, _) = v else { return Ok(v) };
        let nd = self.nir.nodes[n as usize];
        let vector = nd.kind == Kind::Tex || nd.width > 1;
        if !vector || nd.bits != 16 {
            return Ok(v);
        }
        let saved = self.nir.cur;
        self.nir.cur = block;
        let mov = NirNode { kind: Kind::Alu(Alu::Mov), src: [v, Val::Undef, Val::Undef], bits: 16, width: 1 };
        let r = self.nir.push_node(mov);
        self.nir.cur = saved;
        let id = r?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }

    /// The join's value of a lane the sides of an `if` left as `a` (then)
    /// and `b` (else): one of them when they agree or the other is
    /// unwritten (`nir_opt_remove_phis`, `nir_opt_undef`), else a phi node
    /// in the join block ([`Kind::Phi`]).
    pub(super) fn phi(&mut self, a: Val, b: Val, at: usize) -> Result<Val, MaliError> {
        if a == b || b == Val::Undef {
            return Ok(a);
        }
        if a == Val::Undef {
            return Ok(b);
        }
        let bits = match (a, b) {
            (Val::Lane(n, _), _) | (_, Val::Lane(n, _)) => self.nir.nodes[n as usize].bits,
            _ => 32,
        };
        /* a guard's join of a mediump loop unrolled by the array it reads
         * ([`read_trips`]): a varying lane on a side is the fp16 value
         * `nir_lower_mediump_io` converts ([`convert_inputs16`]) */
        let input = |v: Val| self.input_lane(v).is_some();
        let half = |v: Val| matches!(v, Val::Const(_)) || input(v) || self.is_f16(v);
        let bits =
            if self.read16 && !self.prec.highp && (input(a) || input(b)) && half(a) && half(b) { 16 } else { bits };
        let id = self.nir.push_node(NirNode { kind: Kind::Phi, src: [a, b, Val::Undef], bits, width: 1 })?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }
}
