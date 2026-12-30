// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: integer lanes and operations.

use super::*;

impl<'s> Fs<'s> {
    /// `v` is the 32-bit mask of an integer compare of a mediump shader, or
    /// Mesa's `ior` / `iand` chain of them: an `ivec`'s `!=` / `==` lowered
    /// per lane (`nir_lower_alu_to_scalar` of `bany_inequal` /
    /// `ball_iequal`; deqp_cflow2_rnd_cond12's `ICMP_OR.u32.ne.m1 r1, r2^,
    /// 0xFFFFFFFF, r1^`, deqp_ctrlres_fs_ivec_uniform_eq's `ICMP_AND.u32.eq`
    /// and `LSHIFT_AND.i32`). Integers and their booleans stay 32 bits in a
    /// mediump shader ([`Fs::int_lane`]).
    pub(super) fn mask32(&self, v: Val) -> bool {
        fn chain(f: &Fs<'_>, v: Val, depth: u8) -> bool {
            let Val::Lane(n, 0) = v else { return false };
            match f.nir.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. } => true,
                /* an fp32 compare of varying lanes as loaded, constants
                 * and an int uniform's float (the late rule's compare of
                 * a load, [`Fs::varying_cmp16`]; a `vec != vec` of them
                 * lane by lane): its mask is 32 bits as an integer
                 * compare's (`FCMP_OR.f32.ne.m1`, the chain folded into
                 * the compares' third source; fragment_ops.interaction.
                 * basic_shader.36, .43). A side widened from an fp16
                 * operation has no reference */
                NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 32, width: 1, src: [a, b, _] } => {
                    let raw = |v: Val| match v {
                        Val::Const(_) => true,
                        _ => match f.alu_of(v) {
                            None => f.input_lane(v).is_some(),
                            Some((Alu::I2f, [w, ..])) => f.int_word(w),
                            _ => false,
                        },
                    };
                    raw(a) && raw(b)
                }
                NirNode { kind: Kind::Alu(Alu::Ior | Alu::Iand), bits: 32, width: 1, src: [a, b, _] } => {
                    depth < 8 && chain(f, a, depth + 1) && chain(f, b, depth + 1)
                }
                _ => false,
            }
        }
        !self.prec.highp && chain(self, v, 0)
    }

    /// A 32-bit integer node of a mediump shader ([`Fs::int_lane`]),
    /// CSE'd (`nir_opt_cse`), made by IR instruction `at`.
    pub(super) fn int32(&mut self, op: Alu, src: [Val; 3], at: usize) -> Result<Val, MaliError> {
        let nd = NirNode { kind: Kind::Alu(op), src, bits: 32, width: 1 };
        if let Some(i) = self.cse_node(&nd) {
            return Ok(Val::Lane(i as u16, 0));
        }
        let id = self.nir.push_node(nd)?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }

    /// One lane of a mediump shader's integer or boolean operation `a`
    /// over the lane's sources `x` (Mesa's NIR keeps integers and booleans
    /// at 32 bits in a mediump shader: lower_precision lowers floats only,
    /// and `pan_nir_lower_bool_to_bitsize` gives a compare's bool its
    /// operands' width). Folded first ([`nir::fold_int`]), then the forms
    /// the references draw: `f2i32` of an fp16 value (`F16_TO_S32.rtz`),
    /// the integer compares (GLSL's `<=` swapped into `ige`), a boolean's
    /// `inot` folded into its users, `ieq(b, true)` as `b` and `ieq(b,
    /// false)` as `inot(b)` (nir_opt_algebraic.py), a boolean uniform's
    /// `i2b` as the word itself. Another has no reference.
    pub(super) fn int_lane(
        &mut self,
        m: &Module<'_>,
        a: AluOp,
        srcs: &[ir::Src; 3],
        x: [Val; 3],
        at: usize,
    ) -> Result<Val, MaliError> {
        let u = Val::Undef;
        let [p, q, _] = x;
        if let Some(v) = nir::fold_int(a, p, q) {
            return Ok(v);
        }
        let not = |f: &Self, v: Val| match f.alu_of(v) {
            Some((Alu::Inot, [inner, ..])) => Some(inner),
            _ => None,
        };
        let bool_dword = |d: u16| {
            m.uniforms.iter().any(|u| {
                d >= u.dword_off
                    && d < u.dword_off + u.dwords.max(1)
                    && matches!(u.gl_type as u32, GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4)
            })
        };
        let bool_uniform = |k: usize| matches!(m.def(srcs[k].val), Some(ir::Op::LoadUniform { dword_off, .. }) if bool_dword(*dword_off));
        /* a bool uniform's word ([`Fs::uniform_lane`] at 32 bits), read
         * through a local too (a function's parameter, dEQP's `isOk(bvec3 a,
         * bvec3 b)`) */
        let bool_word = |f: &Self, v: Val| match v {
            Val::Lane(n, _) => matches!(f.nir.nodes[n as usize],
                NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } if bool_dword(dword)),
            _ => false,
        };
        /* an `int` / `ivec` uniform's word, a 32-bit integer and no mask
         * (`caps->int16` is false: it stays 32 bits in a mediump shader),
         * which [`Fs::mask_lane`] cannot tell from a bool's: dEQP's
         * `isOk(float a, int b)` reads `float(b)` and `float(b + 1)` of the
         * `ref_out0` word (deqp_intval_reslib_int_vs: `S32_TO_F32 r1,
         * u2.w0`, `IADD_IMM.i32 r2, u2.w0, #0x1`) */
        let int_word = |f: &Self, v: Val| match v {
            Val::Lane(n, _) => matches!(f.nir.nodes[n as usize],
                NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } if !bool_dword(dword)),
            _ => false,
        };
        /* a constant is an int operand too: `in0 - 1` is `iadd(in0, -1)`,
         * whose ~0 is no boolean (deqp_intval3_opfs_pre_decrement_result_int_
         * mediump, `IADD_IMM.i32 r0, r0^, #0xFFFFFFFF`); the boolean
         * readers of 0 and ~0 are the arms above */
        let int = |f: &Self, v: Val| matches!(v, Val::Const(_)) || !f.mask_lane(v) || int_word(f, v);
        let has32 = |f: &Self, op: Alu, src: [Val; 3]| {
            let nd = NirNode { kind: Kind::Alu(op), src, bits: 32, width: 1 };
            f.nir.nodes[..f.nir.n].contains(&nd)
        };
        let icmp_dual = |f: &Self, v: Val| match f.alu_of(v) {
            Some((Alu::Icmp(c), [a, b, _])) => {
                let d = match c {
                    Cmpf::Eq => Cmpf::Ne,
                    Cmpf::Ne => Cmpf::Eq,
                    Cmpf::Lt => Cmpf::Ge,
                    Cmpf::Ge => Cmpf::Lt,
                    Cmpf::Gt | Cmpf::Le => return None,
                };
                Some((d, a, b))
            }
            _ => None,
        };
        match a {
            AluOp::F2i if self.is_f16(p) || self.uniform_dword(p).is_some() => self.int32(Alu::F2i32, [p, u, u], at),
            /* of an fp32 value (case 42's `int(uv.x * float(sz.x))`,
             * `F32_TO_S32.rtz`), or of a varying's lane as loaded: the
             * conversion of its narrowing folds away (`f2i32(f2fmp(a))` is
             * `f2i32(a)`, nir_opt_algebraic.py), so dEQP's `int(v_in0.z)`
             * reads the fp32 word (deqp_intval_reslib_int_fs,
             * deqp_intval_opfs_add_int_mediump: `F32_TO_S32.rtz r0, r0^`
             * right after the load) */
            AluOp::F2i if self.fp32_lane(p) || self.input_lane(p).is_some() => self.int32(Alu::F2i, [p, u, u], at),
            AluOp::I2b if bool_uniform(0) => Ok(p),
            /* `inot(flt(a, b))` is `fge(a, b)` and the reverse
             * (nir_opt_algebraic.py), a mediump compare's 16-bit mask
             * (gm2_fsmisc_8's `step(0.5, x)`, `!(x < 0.5)`: `FCMP_OR.v2f16.ge.m1
             * r0, r0^, 0x38000000.h11, 0x0`) */
            AluOp::Bnot | AluOp::Inot if self.mask16(p) => match self.alu_of(p) {
                Some((Alu::Fcmp(Cmpf::Lt), [a, b, _])) => self.node(Alu::Fcmp(Cmpf::Ge), [a, b, u], at),
                Some((Alu::Fcmp(Cmpf::Ge), [a, b, _])) => self.node(Alu::Fcmp(Cmpf::Lt), [a, b, u], at),
                /* `inot(ieq(a, b))` is `ine(a, b)` and the reverse, at the
                 * masks' 16 bits (deqp_fsint2_fn_bvec2_ne's `!(a.x == a.y)`:
                 * `ICMP_OR.v2u16.ne.m1 r0, r0^.h00, r0^.h11, 0x0`) */
                Some((Alu::Icmp(Cmpf::Eq), [a, b, _])) => self.node(Alu::Icmp(Cmpf::Ne), [a, b, u], at),
                Some((Alu::Icmp(Cmpf::Ne), [a, b, _])) => self.node(Alu::Icmp(Cmpf::Eq), [a, b, u], at),
                /* `inot(fneu(a, b))` is `feq(a, b)` and the reverse, of a
                 * scalar varying (deqp_intval3_reslib_func_bool_fs's
                 * `!bool(v_in0)`: `FCMP_OR.v2f16.eq.m1 r0, r0^.h00, 0x0,
                 * 0x0`). When fp16 compares read other lanes of the load too,
                 * Mesa keeps the `fneu` and its `inot` (deqp_fsintres_fn_arr_
                 * bool's `!bvec4(v)` lanes: `FCMP_OR.v2f16.ne.m1`, then
                 * `LSHIFT_OR.v2i16 r1, 0x0, 0x0.b00, r1^.not`): a 16-bit
                 * `inot` node, placed and paired as Mesa's ([`sink_kept_inots`]) */
                Some((Alu::Fcmp(Cmpf::Ne | Cmpf::Eq), [a, ..])) if self.cmp16_other_lane(a) => {
                    self.node(Alu::Inot, [p, u, u], at)
                }
                Some((Alu::Fcmp(Cmpf::Ne), [a, b, _])) => self.node(Alu::Fcmp(Cmpf::Eq), [a, b, u], at),
                Some((Alu::Fcmp(Cmpf::Eq), [a, b, _])) => self.node(Alu::Fcmp(Cmpf::Ne), [a, b, u], at),
                _ => Err(MaliError::IntValue),
            },
            /* `b2f` of such a mask: one 16-bit node, which a product makes a
             * select ([`Fs::op`]); any other reader has no reference */
            /* a compare of two varyings' lanes takes the late rule's fp32
             * ([`Fs::varying_cmp16`]) where nothing else reads it yet, as
             * [`Fs::and16`]'s does (deqp_fsint_step_float_lowp's lowp
             * `step(v_in0.z, v_in1.x)`: `FCMP_OR.f32.ge.m1 r0, r4^, r2^, 0x0`,
             * then `MUX.v2i16`) */
            AluOp::B2f if self.mask16(p) => {
                if let (Some(_), Val::Lane(n, 0)) = (self.varying_cmp16(p), p) {
                    if !self.nir.nodes[..self.nir.n].iter().any(|nd| nd.src.contains(&p)) {
                        self.nir.nodes[n as usize].bits = 32;
                    }
                }
                self.node(Alu::B2f, [p, u, u], at)
            }
            /* `b2f` of an fp32 compare of two varyings' lanes, into
             * a mediump colour: `f2fmp(b2f32(c))` is `b2f16(c)`
             * (nir_opt_algebraic.py:1980), the lowp `step`'s form at fp32
             * (deqp_intval3_opfs_step_vec3_highp: `FCMP_OR.f32.ge.m1 r0,
             * r0^, r4^, 0x0`, then `MUX.v2i16 r0, 0x0, 0x3C000000.h11,
             * r0^.h00` per lane) */
            AluOp::B2f if self.varying_fcmp32(p) => self.node(Alu::B2f, [p, u, u], at),
            /* `step(edge, x)` of highp varyings' lanes is
             * `b2f(inot(flt(x, edge)))`: the `inot` folds into `fge`
             * ([`Fs::inverse_compare`]; deqp_intval3_opfs_step_vec3_highp's
             * `FCMP_OR.f32.ge.m1`) */
            AluOp::Bnot | AluOp::Inot if self.varying_fcmp32(p) => self.inverse_compare(p),
            /* `float(b)` of a 32-bit boolean (dEQP's `vec4(RES, RES, RES,
             * 1.0)` of an int `isOk`, deqp_intval_reslib_int_fs): the
             * `bcsel_pan(b, 1.0, 0.0)` the colour's store folds into its
             * `MUX.v2i16` ([`mask_colour`]), as the Bcsel arm of the walk
             * makes `b ? 1.0 : 0.0` */
            /* `float(!b)` is `bcsel(b, 0.0, 1.0)` (nir_opt_algebraic.py:
             * `bcsel(inot(a), b, c)` is `bcsel(a, c, b)`): the select's arms
             * swapped and no `inot` (deqp_cfold2_const_call_other_bvec's
             * `false == ref_out0`: `MUX.v2i16 r0, 0x3C000000.h11, 0x0`
             * of the uniform's word) */
            AluOp::B2f if self.bool32(p) && not(self, p).is_some() => {
                let Some(inner) = not(self, p) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                self.op32(Alu::Bcsel, [inner, Val::Const(0), Val::Const(F32_ONE)], at)
            }
            AluOp::B2f if self.bool32(p) => self.op32(Alu::B2f, [p, u, u], at),
            /* `inot` of an integer compare is the dual compare
             * (nir_opt_algebraic.py: `inot(ieq(a, b))` is `ine(a, b)`,
             * `inot(ilt(a, b))` `ige(a, b)` and the reverses; no
             * `is_used_once`): deqp_intval4_not_eq_int_fs's `!(i == 2)`,
             * `ICMP_OR.u32.ne.m1` */
            AluOp::Bnot | AluOp::Inot if self.bool32(p) && icmp_dual(self, p).is_some() => {
                let Some((c, a, b)) = icmp_dual(self, p) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                self.int32(Alu::Icmp(c), [a, b, u], at)
            }
            AluOp::Bnot | AluOp::Inot if self.mask_lane(p) => match not(self, p) {
                Some(inner) => Ok(inner),
                None => self.int32(Alu::Inot, [p, u, u], at),
            },
            /* `bool(x)` is `fneu(x, 0.0)` (glsl_to_nir.cpp's `f2b`): of a
             * mediump lane, the fp16 compare of its converted value
             * (deqp_intval_reslib_bvec_fs's `bvec3(v_in0)`, `FCMP_OR.v2f16
             * .ne.m1 r1, r1^.h00, 0x0, 0x0` of the narrowed lane,
             * [`convert_inputs16`]); of an fp32 value, the fp32 one */
            /* of a mediump float uniform, its fp16 lane (deqp_intval3_
             * rsg_sconv72_fs's `bool(b)`: `FCMP_OR.v2f16.ne.f1 r0, u2.w0.h00,
             * 0x0, 0x0`) */
            AluOp::F2b
                if self.input_lane(p).is_some()
                    || self.is_f16(p)
                    || (!self.prec.highp && self.uniform_dword(p).is_some() && !int_word(self, p)) =>
            {
                self.node(Alu::Fcmp(Cmpf::Ne), [p, Val::Const(0), u], at)
            }
            AluOp::F2b if self.fp32_lane(p) => self.op32(Alu::Fcmp(Cmpf::Ne), [p, Val::Const(0), u], at),
            /* `bvec == bvec` of two fp16 compares' masks: `ieq_pan` at 16
             * bits (deqp_intval_reslib_bvec_fs, deqp_intval_opfs_equal_bvec2:
             * `ICMP_OR.v2u16.eq.m1 r1, r1^.h00, u3.w0.h00, 0x0`); a bool
             * uniform's word takes the mask's width (`make_sources_canonical`,
             * pan_nir_lower_bool_to_bitsize.c: the first source that is no
             * constant), read through its low half */
            AluOp::Ieq | AluOp::Ine if self.mask16(p) && (self.mask16(q) || bool_word(self, q)) => {
                let c = if a == AluOp::Ieq { Cmpf::Eq } else { Cmpf::Ne };
                self.node(Alu::Icmp(c), [p, q, u], at)
            }
            /* `^^` of two masks: `LSHIFT_XOR.v2i16` of fp16 compares'
             * (deqp_intval_opfs_logical_xor), `LSHIFT_XOR.i32` of integer
             * ones */
            AluOp::Ixor if self.mask16(p) && self.mask16(q) => self.node(Alu::Ixor, [p, q, u], at),
            AluOp::Ixor if self.bool32(p) && self.bool32(q) => self.int32(Alu::Ixor, [p, q, u], at),
            /* `&&` of two fp32 compares' masks ([`Fs::and_fcmp32`]): a
             * 32-bit `iand`, `FCMP_AND.f32` once fused */
            AluOp::Iand if self.and_fcmp32(p, q) => self.mask_op(Alu::Iand, p, q, at),
            /* `&&` of a 16-bit mask and a 32-bit compare of two ints
             * ([`Fs::mask_op`]; deqp_intval5_mask1632) */
            AluOp::Iand if (self.mask16(p) && self.int_compare(q)) || (self.int_compare(p) && self.mask16(q)) => {
                self.mask_op(Alu::Iand, p, q, at)
            }
            /* `&&` of a mediump compare's 16-bit mask and another
             * ([`Fs::and16`], BOOL_AND; the shared-operand forms are
             * [`Fs::and_masks`]) */
            AluOp::Iand if self.mask16(p) && self.mask16(q) => self.and16(p, q, at),
            /* `||` of two fp16 compares' masks: the `fmax` / `fmin` rules
             * of nir_opt_algebraic.py ([`Fs::logic_masks`];
             * deqp_intval4_logical_or_fs) */
            AluOp::Ior if self.mask16(p) && self.mask16(q) => self.logic_masks(Alu::Ior, p, q, at),
            /* of two 32-bit booleans (int compares, bool words): a 32-bit
             * `iand` / `ior`, `va_fuse_cmp`'s `ICMP_AND` accumulator or
             * `LSHIFT_AND.i32` (deqp_intval4_and_icmp_fs,
             * deqp_intval5_c_int3, deqp_intval5_c_bool3) */
            AluOp::Iand | AluOp::Ior if self.bool32(p) && self.bool32(q) && !self.fcmp32(p) && !self.fcmp32(q) => {
                let op = if a == AluOp::Iand { Alu::Iand } else { Alu::Ior };
                self.int32(op, [p, q, u], at)
            }
            /* `int(b)` of an fp16 compare's mask: `b2i32` keeps its 16-bit
             * source (no arm of `lower_alu_instr` resizes it), `MUX.i32 0,
             * 1, b` reading the mask replicated into a word
             * (`bi_lower_swizzle`; deqp_intval_reslib_mixed_fs's `ivec3(in0,
             * ..)`: `IADD.v2u16 r0, r0^.h00, 0x0` then `CSEL.u32.eq r0, r0^,
             * 0x0, 0x0, u4.w0`, [`select_highp`]) */
            AluOp::B2i if self.mask16(p) || self.bool32(p) => self.int32(Alu::B2i, [p, u, u], at),
            /* `ieq(b, true)` is `b`, `ieq(b, false)` `inot(b)`; not of an
             * int uniform's word, which is no boolean (deqp_fsunif_arr_ivec4's
             * `u_var[2].y == -1`: `ICMP_OR.u32.eq.m1 r2, u6.w1, 0xFFFFFFFF`) */
            AluOp::Ieq | AluOp::Ine
                if self.mask_lane(p) && !int_word(self, p) && matches!(q, Val::Const(0 | u32::MAX)) =>
            {
                let same = (q == Val::Const(u32::MAX)) == (a == AluOp::Ieq);
                if same {
                    Ok(p)
                } else {
                    self.int_lane(m, AluOp::Bnot, srcs, [p, u, u], at)
                }
            }
            AluOp::Ieq | AluOp::Ine
                if self.mask_lane(q) && !int_word(self, q) && matches!(p, Val::Const(0 | u32::MAX)) =>
            {
                self.int_lane(m, a, srcs, [q, p, u], at)
            }
            /* `!=` / `==` of two bool uniforms' words: the 32-bit compare of
             * the words (deqp_intval4_uni_bool_and_or_fs's `u_a != u_b`,
             * `ICMP_OR.u32.ne.m1 r0, u2.w0, u2.w1, r0^`) */
            AluOp::Ieq | AluOp::Ine if bool_word(self, p) && bool_word(self, q) => {
                let c = if a == AluOp::Ieq { Cmpf::Eq } else { Cmpf::Ne };
                self.int32(Alu::Icmp(c), [p, q, u], at)
            }
            AluOp::Ilt => self.int32(Alu::Icmp(Cmpf::Lt), [p, q, u], at),
            /* GLSL's `a <= b` is `ige(b, a)`, a constant on the left as it
             * comes (intloop_int_compare.expect.json: `ICMP_OR.s32.ge.m1 r3,
             * r0, r1` of `i <= j`, `ICMP_OR.s32.ge.m1 r1, 0x1000000.b3, r1^`
             * of `i <= 1`) */
            AluOp::Ile => self.int32(Alu::Icmp(Cmpf::Ge), [q, p, u], at),
            AluOp::Ieq => self.int32(Alu::Icmp(Cmpf::Eq), [p, q, u], at),
            /* `!=` of two run-time ints, `ICMP_OR.u32.ne.m1` (intval-rest M1,
             * docs/notes/mali-intval-rest-lowering.md 4.1:
             * deqp_intval4_ne_int_fs), and `bool(i)`, `ine(i, 0)` */
            AluOp::Ine if int(self, p) && int(self, q) => self.int32(Alu::Icmp(Cmpf::Ne), [p, q, u], at),
            /* an int converted before it is tested (`float(h)` then
             * `bool(h)`): no reference draws that order, not lowered. The
             * other order compiles ([`AluOp::I2f`] below) */
            AluOp::I2b if int(self, p) && has32(self, Alu::I2f, [p, u, u]) => Err(MaliError::IntValue),
            AluOp::I2b if int(self, p) => self.int32(Alu::Icmp(Cmpf::Ne), [p, Val::Const(0), u], at),
            /* case 79's `int(abs(u_d.z)) + 1` (`IADD_IMM.i32 r1, r1^, #0x2`
             * once fused), `float(q.x)` (an fp32 value: lower_precision
             * lowers no conversion from an integer, intbig_case79.stderr's
             * `i2f32` then `fmul` at 32 bits) and the division */
            /* `a - b` is the front end's `iadd(a, ineg(b))`, Mesa's `isub`
             * (`has_isub`; deqp_intval_opfs_sub_assign_ivec2_lowp's `res -=
             * in1`, `ISUB.s32 r0, r0^, r3^`) */
            AluOp::Iadd if int(self, p) && matches!(self.alu_of(q), Some((Alu::Ineg, _))) => {
                let Some((_, [b, ..])) = self.alu_of(q) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                self.int32(Alu::Isub, [p, b, u], at)
            }
            /* `(x + #b) + #c` is `x + (b + c)`: nir_opt_algebraic.py's
             * reassociation of the constants of an add chain (`iadd(#a,
             * iadd(b(is_not_const), #c))`), the constants' sum folded
             * (deqp_newtext_link_cmp41's `int(j) - -7 - 6`, one
             * `IADD_IMM.i32 r0, r0^, #0x1`) */
            AluOp::Iadd
                if matches!((self.alu_of(p), q), (Some((Alu::Iadd, [x, Val::Const(_), _])), Val::Const(_))
                    if !matches!(x, Val::Const(_)) && int(self, x) && !self.mask_lane(x)) =>
            {
                let (Some((_, [x, Val::Const(b), _])), Val::Const(c)) = (self.alu_of(p), q) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                match b.wrapping_add(c) {
                    0 => Ok(x),
                    k => self.int32(Alu::Iadd, [x, Val::Const(k), u], at),
                }
            }
            AluOp::Iadd if int(self, p) && int(self, q) => self.int32(Alu::Iadd, [p, q, u], at),
            /* `--x` / `x--` of a run-time int: `iadd(x, -1)`, whose constant
             * [`Fs::mask_lane`] takes for a `true` (deqp_fsint_predec_effect_
             * ivec4_lowp: `IADD_IMM.i32 r0, r0^, #0xFFFFFFFF` per lane, at
             * 32 bits for a lowp int too: lower_precision lowers no integer) */
            AluOp::Iadd if int(self, p) && !self.mask_lane(p) && matches!(q, Val::Const(_)) => {
                self.int32(Alu::Iadd, [p, q, u], at)
            }
            /* `imul(a, -1)` is `ineg(a)` and `imul(a, 1)` is `a`
             * (nir_opt_algebraic.py; deqp_intval3_reslib_inout_int_fs's `f *
             * in0` of `f = -1`: `ISUB.s32 r0, 0x0, r0^`) */
            AluOp::Imul
                if int(self, p)
                    && int(self, q)
                    && matches!((p, q), (Val::Const(1 | u32::MAX), _) | (_, Val::Const(1 | u32::MAX))) =>
            {
                let (c, x) = if matches!(p, Val::Const(_)) { (p, q) } else { (q, p) };
                if c == Val::Const(1) {
                    Ok(x)
                } else {
                    self.int32(Alu::Ineg, [x, u, u], at)
                }
            }
            /* the arithmetic of the operator suite (deqp_intval_opfs_mul_
             * ivec4_highp: `IMUL.i32` per lane; a `-i` alone `ISUB.s32 0, a`) */
            AluOp::Imul if int(self, p) && int(self, q) => self.int32(Alu::Imul, [p, q, u], at),
            AluOp::Ineg if int(self, p) => self.int32(Alu::Ineg, [p, u, u], at),
            /* `float(i)`, of an int tested as a bool before it too
             * (`vec4(bool(h), .., float(h))` of a `uniform int`, dEQP's
             * scalar_conversion.{fragment,combined}.58: `ICMP_OR.u32.ne.m1`
             * of the word, its `MUX.v2i16`, then `S32_TO_F32` and `FADD.f32
             * .h0`; select_highp.rs emits the float at the store, after
             * the `MUX`, tests/mali_deqp_c/mali_deqp_i2fbool.rs) */
            /* `float(int(o))` of an fp16 uniform's lane: lower_precision
             * converts the operand of the `f2i32` it leaves at 32 bits,
             * and `i2f32(f2i32(a@32))` is `ftrunc(a)` (nir_opt_algebraic.py:
             * 1250; deqp_lanefp16_cond_frag1: `F16_TO_F32 r0, u2.w0.h0`,
             * then `FROUND.f32.rtz r0, r0^`) */
            AluOp::I2f if super::instr_alu::uniform_f2i32(self, p).is_some() => {
                let o = super::instr_alu::uniform_f2i32(self, p).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let w = self.widen_any(o, at)?;
                self.op32(Alu::Ftrunc, [w, u, u], at)
            }
            AluOp::I2f if int(self, p) => self.op32(Alu::I2f, [p, u, u], at),
            /* `float(v_idx)` of a flat `uint` varying (case 89), fp32 as
             * `i2f32` is; motion.rs moves it into the vertex shader */
            AluOp::U2f if int(self, p) => self.op32(Alu::U2f, [p, u, u], at),
            AluOp::Idiv if int(self, p) && int(self, q) => self.idiv(p, q, at),
            /* `!=` of run-time integers (tri_int's `ine`, whose fp16 operands
             * feed fp32 integer arithmetic, not lowered), the arithmetic,
             * and the mixes of a boolean and its negation (`iand(a,
             * inot(a))`): no reference compiles */
            _ => Err(MaliError::IntValue),
        }
    }

    /// One 32-bit integer node of [`Fs::idiv`], folded as NIR's constant
    /// folding and algebraic rules leave it: a constant's half
    /// (`extract_u16`), a product with 0, a sum with 0, and
    /// `extract_u16(extract_u16(a, 1), 0)` as its source (the half is all
    /// the word holds).
    pub(super) fn iop(&mut self, op: Alu, a: Val, b: Val, at: usize) -> Result<Val, MaliError> {
        let c = |v: Val| match v {
            Val::Const(c) => Some(c),
            _ => None,
        };
        let k = |x: u32| Ok(Val::Const(x));
        match (op, c(a), c(b)) {
            (Alu::Imul, Some(p), Some(q)) => return k(p.wrapping_mul(q)),
            (Alu::Imul, Some(0), _) | (Alu::Imul, _, Some(0)) => return k(0),
            (Alu::Iadd, Some(p), Some(q)) => return k(p.wrapping_add(q)),
            (Alu::Iadd, Some(0), _) => return Ok(b),
            (Alu::Iadd, _, Some(0)) => return Ok(a),
            (Alu::Isub, Some(p), Some(q)) => return k(p.wrapping_sub(q)),
            (Alu::Ixor, Some(p), Some(q)) => return k(p ^ q),
            (Alu::Ineg, Some(p), _) => return k(p.wrapping_neg()),
            (Alu::Iabs, Some(p), _) => return k((p as i32).unsigned_abs()),
            (Alu::Extract16(h), Some(p), _) => return k(p >> (16 * u32::from(h)) & 0xffff),
            _ => {}
        }
        if let (Alu::Extract16(0), Some((Alu::Extract16(1), _))) = (op, self.alu_of(a)) {
            return Ok(a);
        }
        self.int32(op, [a, b, Val::Undef], at)
    }

    /// `umul_high(x, y)` as `nir_lower_idiv` builds it for a GPU without a
    /// high multiply (`nir_umul_high` lowered by `lower_umul_high` into the
    /// 16-bit halves' four products and their carries, the order of
    /// intbig_case79.stderr's `%23`..`%38`). With a constant `x` (`100 /
    /// ..`) the folds leave two products (`%160`..`%168`), and the high
    /// half of a half, `extract_u16(extract_u16(c, 1), 1)`, is the zero
    /// Mesa's BIR folds only after selection: its sum stays, `IADD_IMM.i32
    /// r4, r4^, #0x0`.
    pub(super) fn umul_high(&mut self, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        let x0 = self.iop(Alu::Extract16(0), x, u, at)?;
        let y0 = self.iop(Alu::Extract16(0), y, u, at)?;
        let x1 = self.iop(Alu::Extract16(1), x, u, at)?;
        let y1 = self.iop(Alu::Extract16(1), y, u, at)?;
        let p00 = self.iop(Alu::Imul, x0, y0, at)?;
        let p01 = self.iop(Alu::Imul, x0, y1, at)?;
        let p10 = self.iop(Alu::Imul, x1, y0, at)?;
        let p11 = self.iop(Alu::Imul, x1, y1, at)?;
        let carry = self.iop(Alu::Extract16(1), p00, u, at)?;
        let s1 = self.iop(Alu::Iadd, p10, carry, at)?;
        let s1l = self.iop(Alu::Extract16(0), s1, u, at)?;
        let late = matches!(self.alu_of(s1), Some((Alu::Extract16(1), _)));
        let s1h = if late { Val::Const(0) } else { self.iop(Alu::Extract16(1), s1, u, at)? };
        let s2 = self.iop(Alu::Iadd, p01, s1l, at)?;
        let s2h = self.iop(Alu::Extract16(1), s2, u, at)?;
        let t = if late { self.int32(Alu::Iadd, [s2h, s1h, u], at)? } else { self.iop(Alu::Iadd, s2h, s1h, at)? };
        self.iop(Alu::Iadd, p11, t, at)
    }

    /// `n / d` of two 32-bit signed integers, `nir_lower_idiv`'s sequence
    /// (nir_lower_idiv.c, `emit_udiv` under `nir_lower_idiv_fast`'s
    /// absence: the reciprocal estimate by `frcp` scaled by `0x4f7ffffe`,
    /// refined once by `umul_high`, the quotient by another, then two
    /// corrections and the sign), node for node in the order of case 79's
    /// NIR (intbig_case79.stderr `%13`..`%68`): the first `b2i32` a
    /// `CSEL` (its compare also feeds the remainder's select), the second
    /// folded into its compare (`ICMP_OR.u32.ge.i1`, opt.rs).
    pub(super) fn idiv(&mut self, n: Val, d: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        /* a quotient of two constants is a constant before any lowering:
         * GLSL folds the constant expression (`ir_binop_div` of two
         * `ir_constant`s, C's truncating division), and
         * nir_opt_constant_folding an `idiv` of constants ahead of
         * `nir_lower_idiv` (deqp_fcf2c_const_math_int_fs's `const int a =
         * 5-1 + 2*3 - 9/3`, the 7 of `ICMP_OR.u32.eq.m1 r0, 0x7060504.b3,
         * u2.w0, r0^`). A zero divisor or the one overflow has no
         * reference */
        if let (Val::Const(x), Val::Const(y)) = (n, d) {
            return match (x as i32).checked_div(y as i32) {
                Some(q) => Ok(Val::Const(q as u32)),
                None => Err(MaliError::IntValue),
            };
        }
        let a = self.iop(Alu::Iabs, n, u, at)?;
        let b = self.iop(Alu::Iabs, d, u, at)?;
        let sign = self.iop(Alu::Ixor, n, d, at)?;
        let f = self.int32(Alu::U2f, [b, u, u], at)?;
        let r = self.op32(Alu::Frcp, [f, u, u], at)?;
        let m = self.op32(Alu::Fmul, [r, Val::Const(IDIV_RCP_SCALE), u], at)?;
        let e = self.int32(Alu::F2u, [m, u, u], at)?;
        let t = self.iop(Alu::Imul, b, e, at)?;
        let neg = self.iop(Alu::Ineg, t, u, at)?;
        let hi = self.umul_high(e, neg, at)?;
        let e = self.iop(Alu::Iadd, e, hi, at)?;
        let q = self.umul_high(a, e, at)?;
        let qd = self.iop(Alu::Imul, q, b, at)?;
        let rem = self.iop(Alu::Isub, a, qd, at)?;
        let c1 = self.int32(Alu::Ucmp(Cmpf::Ge), [rem, b, u], at)?;
        let i1 = self.int32(Alu::B2i, [c1, u, u], at)?;
        let q = self.iop(Alu::Iadd, q, i1, at)?;
        let rs = self.iop(Alu::Isub, rem, b, at)?;
        let rem = self.int32(Alu::Bcsel, [c1, rs, rem], at)?;
        let c2 = self.int32(Alu::Ucmp(Cmpf::Ge), [rem, b, u], at)?;
        let i2 = self.int32(Alu::B2i, [c2, u, u], at)?;
        let q = self.iop(Alu::Iadd, q, i2, at)?;
        let nq = self.iop(Alu::Ineg, q, u, at)?;
        let neg_sign = self.int32(Alu::Icmp(Cmpf::Lt), [sign, Val::Const(0), u], at)?;
        self.int32(Alu::Bcsel, [neg_sign, nq, q], at)
    }
}
