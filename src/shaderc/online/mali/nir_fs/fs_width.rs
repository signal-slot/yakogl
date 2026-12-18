// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: the 16- and 32-bit widths of a lane, and the 16-bit nodes.

use super::*;

impl<'s> Fs<'s> {
    /// `v` is a value of the highp gl_FragCoord's island in a mediump ES
    /// 3.00 shader: one of the position's fp32 lanes ([`Fs::frag_coord`]),
    /// or a 32-bit operation reading one, through any depth of such
    /// operations. GLSL's lower_precision cannot lower a tree with a highp
    /// leaf (`handle_precision`, lower_precision.cpp:304-305: highp is
    /// `CANT_LOWER`, and a child that cannot be lowered makes its parent so,
    /// `stack_leave`), so every operation on the built-in or on a result of
    /// one stays fp32 until its value is assigned to a mediump variable
    /// ([`Fs::fc32_float`]). Measured: case 218's `step(32.0, gl_FragCoord.x)`,
    /// `(gl_FragCoord.x - 32.0 * right) / 8.0` and its `floor`, `floor(gl_
    /// FragCoord.y / 16.0)` are `FCMP_OR.f32`, `CSEL.u32`, `FADD.f32`,
    /// `FMA.f32 .., 0x0.neg` and `FROUND.f32.rtn` (fsarith_218_shadowcmp
    /// .expect.json; docs/notes/mali-fragcoord-fp16-ops.md).
    pub(super) fn fc32(&self, v: Val) -> bool {
        /* an ES 1.00 mediump shader's read is the narrowed one
         * ([`Fs::frag_coord16`]): no island */
        if self.prec.highp || !(self.prec.frag_coord_highp || self.fc_copy) {
            return false;
        }
        let Some(xy) = self.frag_xy else { return false };
        self.reaches_fc(v, xy, 0)
    }

    pub(super) fn reaches_fc(&self, v: Val, xy: [Val; 2], depth: u8) -> bool {
        if xy.contains(&v) {
            return true;
        }
        let Val::Lane(n, _) = v else { return false };
        let nd = self.nir.nodes[n as usize];
        let Kind::Alu(op) = nd.kind else { return false };
        nd.bits == 32 && depth < 24 && nd.src[..op.arity()].iter().any(|&s| self.reaches_fc(s, xy, depth + 1))
    }

    /// `v` is a float of the island ([`Fs::fc32`]): the position's lane or
    /// float arithmetic on it, which lower_precision narrows (`f2fmp`) where
    /// a mediump variable takes it; not a compare's mask, nor a boolean's
    /// float (`b2f`, a select of constants), which has no precision and
    /// is read as it is (NIR's `f2fmp(b2f32(a))` is `b2f16(a)`,
    /// nir_opt_algebraic.py:1980, and `f2f32` of that `b2f32(a)` again).
    pub(super) fn fc32_float(&self, v: Val) -> bool {
        let float = |op: Alu| float32_op(op) || op == Alu::U2f32;
        matches!(v, Val::Lane(n, _) if matches!(self.nir.nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 32, .. } if float(op)))
            && self.fc32(v)
    }

    /// `v` is a lane of a generic varying a mediump shader declares highp
    /// (`FsPrecision::other`): Mesa loads every varying at fp32 and
    /// lower_precision lowers no operation that reads a highp one
    /// (`handle_precision`'s `CANT_LOWER`, lower_precision.cpp:304-305).
    /// So is a mediump varying's lane stored as loaded to a local the
    /// shader declares highp ([`Fs::hp_root`]).
    pub(super) fn hp_lane(&self, v: Val) -> bool {
        !self.prec.highp
            && self.input_lane(v).is_some_and(|(loc, c)| {
                (loc as usize) < MAX_VARYINGS
                    && (self.prec.other >> (self.mat_base(loc) & 31) & 1 != 0
                        || (loc < 32 && self.hp_root >> (4 * u32::from(loc) + u32::from(c & 3)) & 1 != 0))
            })
    }

    /// `v` is such a lane ([`Fs::hp_lane`]) or fp32 float arithmetic on
    /// one: the highp varying's island, as [`Fs::fc32`] is the highp
    /// gl_FragCoord's. Every operation on it stays fp32 until its value
    /// is assigned to a mediump variable ([`Fs::hp32_float`]). Measured:
    /// deqp_fclane_op_pair_yz's `degrees(v_in0.wy)`, `FMA.f32 r0, r3^,
    /// u2.w0, 0x0.neg` a lane, then `FADD.f32 r0.h0, r0^, 0x0.neg` where
    /// `color.yz = res` stores it.
    pub(super) fn hp32(&self, v: Val, depth: u8) -> bool {
        if self.hp_lane(v) || self.sign32_lane(v) || self.transc32_lane(v) {
            return true;
        }
        let Val::Lane(n, _) = v else { return false };
        if self.int_hi[n as usize / 64] >> (n % 64) & 1 != 0
            || self.hp_local[..usize::from(self.n_hp_local)].contains(&n)
        {
            return true;
        }
        /* or `asin`'s last select over it ([`asincos::asin_colour`]) */
        if asincos::asin_colour::hp_root(self, v, depth) {
            return true;
        }
        let nd = self.nir.nodes[n as usize];
        let Kind::Alu(op) = nd.kind else { return false };
        !self.prec.highp
            && nd.bits == 32
            && depth < 24
            && float32_op(op)
            && nd.src[..op.arity()].iter().any(|&s| self.hp32(s, depth + 1))
    }

    /// A local the mediump shader declares highp took an fp16 value
    /// ([`Fs::hp_local`]): its island's operations read fp16 values beside
    /// it.
    pub(super) fn hp_locals(&self) -> bool {
        self.n_hp_local != 0
    }

    /// `v` is float arithmetic of the highp varying's island
    /// ([`Fs::hp32`]), which lower_precision narrows (`f2fmp`) where a
    /// mediump variable takes it; not the varying's own lane (a bare
    /// dereference, the pair graph's leaf).
    pub(super) fn hp32_float(&self, v: Val) -> bool {
        self.alu_of(v).is_some() && self.hp32(v, 0)
    }

    /// `v` is the island's value narrowed to fp16 ([`Fs::fc32_float`] at a
    /// mediump local's store), or an fp16 operation of two lanes on such
    /// values ([`Fs::alu16`]'s vectors, the only two-lane nodes a mediump
    /// shader's walk makes).
    pub(super) fn narrowed(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        match self.nir.nodes[n as usize] {
            /* or of an integer's float (`i2f32`, `u2f32`) stored to a mediump
             * variable: dEQP's `color.x = float(res)` then `color * 0.10 +
             * 0.50` (deqp_intval_opfs_add_int_mediump: `S32_TO_F32`, `FADD.f32
             * r0.h0`, then `U16_TO_U32` and `FMA.v2f16` of the pair;
             * [`Fs::narrow_stored`]). Not the narrowed position of an ES
             * 1.00 shader ([`Fs::frag_coord16`], fp32 arithmetic too): the
             * pair graph's leaf ([`Leaf::Frag`]) */
            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src } => {
                self.fc32_float(src[0]) || self.int_float(src[0]) || self.hp32(src[0], 0) || self.int_sum(src[0])
            }
            NirNode { kind: Kind::Alu(_), bits: 16, width: 2, .. } => !self.prec.highp,
            /* or a `?:` of two fp16 varying lanes ([`super::fselect::select16`]) */
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, .. } => super::fselect::select16(self, v),
            _ => false,
        }
    }

    /// `v` is one lane computed from the island's narrowed value in a
    /// mediump shader: the `f2f16` of an island float ([`Fs::fc32_float`]
    /// at a mediump local's store), or an fp16 operation of one lane on
    /// such values (`fract(3.0 * d)`, a select of two of them).
    pub(super) fn island16(&self, v: Val, depth: u8) -> bool {
        /* no island, nothing to search (the walk asks of every operand of
         * a mediump shader) */
        if self.prec.highp || !(self.prec.frag_coord_highp || self.fc_copy) || self.frag_xy.is_none() {
            return false;
        }
        let Val::Lane(n, _) = v else { return false };
        let nd = self.nir.nodes[n as usize];
        match nd.kind {
            Kind::Alu(Alu::F2f16) if nd.width == 1 => self.fc32_float(nd.src[0]),
            Kind::Alu(op) if nd.bits == 16 && nd.width == 1 && depth < 32 => {
                nd.src[..op.arity()].iter().any(|&s| self.island16(s, depth + 1))
            }
            _ => false,
        }
    }

    /// The operands `p` and `q` (`Undef` for a unary operation) of a
    /// one-lane fp16 operation [`Fs::alu16`] takes in a mediump shader:
    /// each a constant (already an fp16 half) or a one-lane value of the
    /// island ([`Fs::island16`]), not both constants.
    pub(super) fn lone16(&self, p: Val, q: Val) -> bool {
        let one = |v: Val| matches!(v, Val::Const(_)) || self.island16(v, 0);
        !self.prec.highp && (self.island16(p, 0) || self.island16(q, 0)) && one(p) && (q == Val::Undef || one(q))
    }

    /// `v` is an integer's float (`i2f32`, `u2f32`) of a mediump shader,
    /// fp32 as the conversion leaves it (lower_precision lowers no
    /// conversion from an integer). So is the `ftrunc` NIR folds such a
    /// float of an fp16 value's integer into when a constructor's temporary
    /// takes it (`ftrunc(f2f32(a))`, the `StoreLocal` arm of instr.rs).
    pub(super) fn int_float(&self, v: Val) -> bool {
        let trunc = || match self.alu_of(v) {
            Some((Alu::Ftrunc, [w, ..])) => matches!(self.alu_of(w), Some((Alu::F2f32, [h, ..])) if self.is_f16(h)),
            _ => false,
        };
        (matches!(self.alu_of(v), Some((Alu::I2f | Alu::U2f, _))) || trunc()) && !self.prec.highp
    }

    /// `v` is an fp32 sum of a mediump shader over an integer's float and
    /// fp16 uniforms' widenings (`f2f32`, negated or not): dEQP's
    /// `float(s[0].c) + s[1].b[2].a - s[1].b[1].a` of a struct local, whose
    /// float members lower_precision leaves fp32
    /// (deqp_mixprec2_struct_nested, [`int_sum_colour16`]). `int` is
    /// whether an integer's float was met.
    pub(super) fn int_sum32(&self, v: Val, depth: u8, int: &mut bool) -> bool {
        let Val::Lane(n, _) = v else { return false };
        if self.prec.highp || depth > 8 {
            return false;
        }
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::I2f | Alu::U2f), bits: 32, .. } => {
                *int = true;
                true
            }
            NirNode { kind: Kind::Alu(Alu::F2f32), bits: 32, src: [Val::Lane(u, _), ..], .. } => {
                matches!(self.nir.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })
            }
            NirNode { kind: Kind::Alu(Alu::Fneg), bits: 32, src: [x, ..], .. } => self.int_sum32(x, depth + 1, int),
            NirNode { kind: Kind::Alu(Alu::Fadd), bits: 32, src: [x, y, _], .. } => {
                self.int_sum32(x, depth + 1, int) && self.int_sum32(y, depth + 1, int)
            }
            _ => false,
        }
    }

    /// [`Fs::int_sum32`] of a sum that met an integer's float.
    pub(super) fn int_sum(&self, v: Val) -> bool {
        let mut int = false;
        matches!(self.alu_of(v), Some((Alu::Fadd, _))) && self.int_sum32(v, 0, &mut int) && int
    }

    /// The `x` of the lanes `p + q` when they are `(x + d) + -d` or `(d +
    /// x) + -d` ([`walk`]'s cancelling arm), `d` the same lane in both.
    pub(super) fn add_sub_cancel(&self, p: Val, q: Val) -> Option<Val> {
        let (Alu::Fneg, [d, ..]) = self.alu_of(q)? else { return None };
        let (Alu::Fadd, [a, b, _]) = self.alu_of(p)? else { return None };
        if b == d {
            Some(a)
        } else if a == d {
            Some(b)
        } else {
            None
        }
    }

    /// The front-end dword of the int uniform word `v` converts, when `v`
    /// is the `i2f32` of one (a mediump shader's `vec4(ivec)` lane).
    pub(super) fn int_uniform_float(&self, v: Val) -> Option<u16> {
        let (Alu::I2f, [Val::Lane(n, _), ..]) = self.alu_of(v)? else { return None };
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 32, .. } if !self.prec.highp => Some(dword),
            _ => None,
        }
    }

    /// The front-end dwords of the two int uniform words whose sum `v`
    /// converts, in the sum's order, when `v` is the `i2f32` of the `iadd`
    /// of two (a mediump shader's `float(s.b.a + s.c)`).
    pub(super) fn int_sum_float(&self, v: Val) -> Option<(u16, u16)> {
        let (Alu::I2f, [s, ..]) = self.alu_of(v)? else { return None };
        let (Alu::Iadd, [x, y, _]) = self.alu_of(s)? else { return None };
        let word = |v: Val| match v {
            Val::Lane(n, _) => match self.nir.nodes[n as usize] {
                NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 32, .. } if !self.prec.highp => Some(dword),
                _ => None,
            },
            _ => None,
        };
        Some((word(x)?, word(y)?))
    }

    /// `v` is an fp32 operation of a mediump shader on a float uniform Mesa
    /// keeps fp32 and constants (the walk's highp arm over
    /// [`Fs::narrowed_uniform`]): `ffma(u, a, b)` (the late fusion of
    /// `fadd(fmul(u, a), b)`), `fmul(u, a)` or `fadd(u, a)`, with the
    /// uniform's front-end dword and the constants.
    pub(super) fn wide32(&self, v: Val) -> Option<(Alu, u16, [u32; 2])> {
        if self.prec.highp {
            return None;
        }
        let word = |v: Val| match v {
            Val::Lane(n, _) => match self.nir.nodes[n as usize] {
                NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 32, .. } => Some(dword),
                _ => None,
            },
            _ => None,
        };
        let bits32 = |v: Val| matches!(v, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 32);
        if !bits32(v) {
            return None;
        }
        match self.alu_of(v)? {
            (Alu::Fadd, [m, Val::Const(b), _]) if bits32(m) => match self.alu_of(m)? {
                (Alu::Fmul, [u, Val::Const(a), _]) if self.used_once(m) => Some((Alu::Ffma, word(u)?, [a, b])),
                _ => Some((Alu::Fadd, word(m)?, [b, 0])),
            },
            (op @ (Alu::Fadd | Alu::Fmul), [u, Val::Const(a), _]) => Some((op, word(u)?, [a, 0])),
            _ => None,
        }
    }

    /// The 32-bit uniform lane `v` narrows, when `v` is the `f2f16` of a
    /// float uniform Mesa keeps fp32 in a mediump shader (the
    /// `LoadUniform` arm's `wide` read, `FsPrecision::fp32_uniforms`).
    pub(super) fn narrowed_uniform(&self, v: Val) -> Option<Val> {
        let Val::Lane(n, _) = v else { return None };
        let NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src } = self.nir.nodes[n as usize] else {
            return None;
        };
        let Val::Lane(u, _) = src[0] else { return None };
        matches!(self.nir.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. })
            .then_some(src[0])
            .filter(|_| !self.prec.highp)
    }

    /// `v` is an fp32 value of a mediump shader: an integer's conversion
    /// or arithmetic on one ([`Fs::int_lane`], the walk's fp32 arm).
    pub(super) fn fp32_lane(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        matches!(
            self.nir.nodes[n as usize],
            NirNode {
                kind: Kind::Alu(Alu::I2f | Alu::U2f | Alu::Ftrunc | Alu::Fmul | Alu::Fadd | Alu::Ffma),
                bits: 32,
                ..
            }
        ) && !self.prec.highp
    }

    /// `v` is a lane of an fp16 operation, or of a phi of fp16 values (the
    /// join of an `if` Mesa keeps in a mediump shader, [`kept16`]).
    pub(super) fn is_f16(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(op), bits: 16, .. } => !op.is_int(),
            NirNode { kind: Kind::Phi, bits: 16, .. } => true,
            _ => false,
        }
    }

    /// An fp16 lane where a highp value is read: lower_precision's
    /// up-conversion at the edge of the lowered tree (`f162f`,
    /// lower_precision.cpp:693-694; NIR's `f2f32`, `F16_TO_F32 rd, rs.hN`
    /// of the lane's half, bifrost_compile.c:3073). Any other lane is
    /// itself.
    pub(super) fn widen(&mut self, v: Val, at: usize) -> Result<Val, MaliError> {
        if !self.is_f16(v) {
            return Ok(v);
        }
        /* fp16 products of texels read at fp32 other than by a highp
         * output's store ([`Fs::widen_store`]): no reference */
        self.mixed |= self.texel16_product(v, 0);
        self.widen_store(v, at)
    }

    /// `v` is fp16 arithmetic on the texels of an fp16 look-up of a highp
    /// shader ([`Fs::alu16`]; mixed_44_hdrsample's `* 0.25`).
    pub(super) fn texel16_product(&self, v: Val, depth: u8) -> bool {
        let Val::Lane(n, _) = v else { return false };
        if !self.prec.highp {
            return false;
        }
        let nd = self.nir.nodes[n as usize];
        let Kind::Alu(op) = nd.kind else { return false };
        nd.bits == 16
            && depth < 8
            && nd.src[..op.arity()].iter().any(|&s| self.texel16(s) || self.texel16_product(s, depth + 1))
    }

    /// `v` is one fp16 texel by a constant, an operation of one lane
    /// ([`Fs::alu16`]'s `t.a * 0.5`, gm2_texswz_2).
    pub(super) fn lone_texel_product(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        let nd = self.nir.nodes[n as usize];
        nd.kind == Kind::Alu(Alu::Fmul)
            && nd.bits == 16
            && nd.width == 1
            && matches!((self.texel16(nd.src[0]), nd.src[1]), (true, Val::Const(_)))
    }

    /// `v` is a lane of a sum of two fp16 look-ups' texels taken in pairs
    /// (`FADD.v2f16 r0, r0^, r2^` of each result's words: gm2_texcoord_4,
    /// `texture2D(s0, v.xy) + texture2D(s1, v.zw)` to a mediump colour).
    pub(super) fn texel_pair_sum(&self, v: Val) -> bool {
        let Val::Lane(n, _) = v else { return false };
        let nd = self.nir.nodes[n as usize];
        let pair = |s: Val| match s {
            Val::Lane(p, 0) => matches!(self.nir.nodes[p as usize],
                NirNode { kind: Kind::Alu(Alu::Vec2), bits: 16, width: 2, src: [x, y, _] }
                    if self.texel16(x) && self.texel16(y)),
            _ => false,
        };
        nd.kind == Kind::Alu(Alu::Fadd) && nd.bits == 16 && nd.width == 2 && pair(nd.src[0]) && pair(nd.src[1])
    }

    /// [`Fs::widen`] at the store of a highp output: lower_precision's
    /// `f162f` where the lowered tree meets the assignment
    /// (mixed_44_hdrsample's four `F16_TO_F32` ahead of `BLEND.v4.f32`).
    pub(super) fn widen_store(&mut self, v: Val, at: usize) -> Result<Val, MaliError> {
        if !self.is_f16(v) {
            return Ok(v);
        }
        let first = self.nir.n;
        let r = self.nir.alu(Alu::F2f32, v, Val::Undef, Val::Undef)?;
        for id in first..self.nir.n {
            self.origin[id] = at as u16;
        }
        Ok(r)
    }

    /// [`Fs::widen`] of an fp16 lane or an fp16 uniform's (`F16_TO_F32
    /// u2.w0.h0`, a 2D array look-up's layer, intbig_case42.expect.json).
    pub(super) fn widen_any(&mut self, v: Val, at: usize) -> Result<Val, MaliError> {
        let uniform = matches!(v, Val::Lane(n, _)
            if matches!(self.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
        if !uniform {
            return self.widen(v, at);
        }
        let first = self.nir.n;
        let r = self.nir.alu(Alu::F2f32, v, Val::Undef, Val::Undef)?;
        for id in first..self.nir.n {
            self.origin[id] = at as u16;
        }
        Ok(r)
    }

    /// An fp16 node of a highp shader: `op` over `src` at `width` lanes
    /// (2: a vector of two halves, `nir_opt_vectorize`'s `vec2` of 16-bit
    /// lanes), CSE'd (`nir_opt_cse`), made by IR instruction `at`.
    pub(super) fn node16(&mut self, op: Alu, src: [Val; 3], width: u8, at: usize) -> Result<Val, MaliError> {
        let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width };
        if let Some(i) = self.cse_node(&nd) {
            return Ok(Val::Lane(i as u16, 0));
        }
        let id = self.nir.push_node(nd)?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }

    /// The narrowing (`f2f16`) of the fp32 value `v` a mediump variable
    /// takes, made by IR instruction `at` (the store). Of an integer's
    /// conversion it stands right after the conversion: GLSL's `f2fmp(i2f32
    /// (a))` is one `i2fmp` (nir_opt_algebraic.py:1322) that lowers to
    /// `i2f16`, then to the two instructions in place (deqp_intval_opfs_
    /// mul_ivec4_highp: `S32_TO_F32 r1` then `FADD.f32 r1.h0` for each lane
    /// in turn, not the four conversions then the four narrowings).
    pub(super) fn narrow_stored(&mut self, v: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        let Some((Alu::I2f | Alu::U2f, _)) = self.alu_of(v) else {
            return self.node16(Alu::F2f16, [v, u, u], 1, at);
        };
        let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, u, u], bits: 16, width: 1 };
        if let Some(i) = self.nir.nodes[..self.nir.n].iter().position(|x| *x == nd) {
            return Ok(Val::Lane(i as u16, 0));
        }
        let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
        let after = self.nir.order[..self.nir.len].iter().position(|&x| x == n).map(|p| p + 1);
        let id = match after {
            Some(k) => {
                let id = self.nir.insert_before(k, nd)?;
                self.nir.block[id as usize] = self.nir.block[n as usize];
                self.origin[id as usize] = self.origin[n as usize];
                id
            }
            None => {
                let id = self.nir.push_node(nd)?;
                self.origin[id as usize] = at as u16;
                id
            }
        };
        Ok(Val::Lane(id, 0))
    }

    /// The fp32 value of a mediump local's fp16 value `v` that an fp32
    /// operation reads: lower_precision's `f162f` of the assignment
    /// (`atemp = f162f(f2fmp(a) + 0.5)`; a mediump reader's `f2fmp` of it
    /// folds back to `v`), so the `f2f32` comes right after `v` in the
    /// order, CSE'd (deqp_intval_reslib_int_vs: `F16_TO_F32 r0, r0^.h0`
    /// right after the `FADD.v2f16` of `atemp`, before the `S32_TO_F32` of
    /// the compare that reads it). A `v` the order does not hold has no
    /// reference: refused.
    pub(super) fn widen_local(&mut self, v: Val) -> Result<Val, MaliError> {
        let u = Val::Undef;
        let nd = NirNode { kind: Kind::Alu(Alu::F2f32), src: [v, u, u], bits: 32, width: 1 };
        if let Some(i) = self.nir.nodes[..self.nir.n].iter().position(|x| *x == nd) {
            return Ok(Val::Lane(i as u16, 0));
        }
        let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
        let Some(k) = self.nir.order[..self.nir.len].iter().position(|&x| x == n) else {
            return Err(MaliError::IntValue);
        };
        let id = self.nir.insert_before(k + 1, nd)?;
        self.nir.block[id as usize] = self.nir.block[n as usize];
        self.origin[id as usize] = self.origin[n as usize];
        Ok(Val::Lane(id, 0))
    }

    /// The two halves `x` and `y` as one fp16 vector: the vector they are
    /// lanes 0 and 1 of, or their `vec2` (`MKVEC.v2i16 x.h0, y.h0`,
    /// prec_82.expect.json).
    pub(super) fn vec16(&mut self, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
        self.vec16_of(x, y, false, at)
    }

    /// [`Fs::vec16`], taking two texels of an fp16 look-up as a pair when
    /// `texels` (an fp16 product's operand, [`Fs::alu16`]).
    pub(super) fn vec16_of(&mut self, x: Val, y: Val, texels: bool, at: usize) -> Result<Val, MaliError> {
        if let (Val::Lane(n, 0), Val::Lane(m, 1)) = (x, y) {
            if n == m && self.nir.nodes[n as usize].width == 2 {
                return Ok(Val::Lane(n, 0));
            }
        }
        /* two texels of an fp16 look-up, lanes 2k and 2k + 1: the halves of
         * its result's word k, read whole (the `vec2` copy-propagated,
         * [`select_highp`]; mixed_44_hdrsample's `FMA.v2f16 r0, r0^, ..`) */
        let texels = texels
            && matches!((x, y), (Val::Lane(n, c), Val::Lane(m, d))
            if n == m && c % 2 == 0 && d == c + 1 && self.texel16(x));
        /* a lane and a constant half (`vec2(x, 0.0)`, `MKVEC.v2i16 x.h0, #0`
         * as `U16_TO_U32`; `vec2(0.0, x)`, `MKVEC.v2i16 0x0.h0, x.h0`;
         * `vec2(x, 1.0)`: deqp_intval_opfs_add_int_mediump and
         * opfs_sub_assign_ivec2_lowp's colour lanes beside the constant
         * lanes of `vec4(0.0, 0.0, 0.0, 1.0)`, the constant an fp16 half
         * already, [`Fs::alu16`]) */
        let lane_const = matches!((x, y), (Val::Lane(..), Val::Const(_)) | (Val::Const(_), Val::Lane(..)))
            && (self.is_f16(x) || self.is_f16(y));
        if !texels && !lane_const && (!self.is_f16(x) || !self.is_f16(y)) {
            return Err(MaliError::FragCoordMediump);
        }
        self.node16(Alu::Vec2, [x, y, Val::Undef], 2, at)
    }

    /// Two fp16 lanes `x`, `y` as one 16-bit value of two lanes, read
    /// whole ([`walk_kept_loop`]'s paired phis): the two lanes of one such
    /// value in order are it; two lanes of one varying are its conversion
    /// of two (`V2F32_TO_V2F16`, as [`convert_inputs16`] makes it); others
    /// a `vec2` (`MKVEC.v2i16`).
    pub(super) fn pair16(&mut self, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
        if let (Val::Lane(a, 0), Val::Lane(b, 1)) = (x, y) {
            if a == b && self.nir.nodes[a as usize].bits == 16 && self.nir.nodes[a as usize].width == 2 {
                return Ok(x);
            }
        }
        if let (Val::Lane(a, i), Val::Lane(b, j)) = (x, y) {
            if a == b && j == i + 1 && i % 2 == 0 && matches!(self.nir.nodes[a as usize].kind, Kind::Input { .. }) {
                let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [x, y, Val::Undef], bits: 16, width: 2 };
                let id = match self.nir.nodes[..self.nir.n].iter().position(|z| *z == nd) {
                    Some(id) => id as u16,
                    None => {
                        let id = self.nir.push_node(nd)?;
                        self.origin[id as usize] = at as u16;
                        id
                    }
                };
                return Ok(Val::Lane(id, 0));
            }
        }
        let id =
            self.nir.push_node(NirNode { kind: Kind::Alu(Alu::Vec2), src: [x, y, Val::Undef], bits: 16, width: 2 })?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }

    /// A highp shader's IR operation `a` that lower_precision computes at
    /// fp16 (lower_precision.cpp:295-312: every operand is mediump, the
    /// ES 1.00 gl_FragCoord read itself (builtin_variables.cpp:1333-1335)
    /// or an fp16 result of such an operation, or a constant, which takes
    /// the precision of the others; docs/notes/mali-fragcoord-mediump.md
    /// 3). The read is narrowed where the operation reads it
    /// ([`Fs::frag_coord16`]); a constant is converted to fp16 by
    /// `_mesa_float_to_half`, round to nearest even (lower_precision.cpp:
    /// 739-746). `fc` says which sources are the read. The forms the
    /// references draw: one lane's compare (fbload_predif_fs_coord,
    /// fbload_predlive_fs_coord: `FCMP_OR.v2f16.lt.m1 r0^.h00, u3.w0` of
    /// `x < 32.0`) and `floor`, `fract` of the position's x and y
    /// (prec_82: `FROUND.v2f16.rtn` and `FADD.v2f16` of the two halves,
    /// whose `vec2` the late `f2f32(op(f2fmp(a)))` rule, nir_opt_algebraic.py:
    /// 4173-4174, does not see through). Another has no reference.
    pub(super) fn alu16(
        &mut self,
        a: AluOp,
        s: [[Val; 4]; 3],
        fc: [bool; 3],
        w: usize,
        at: usize,
    ) -> Result<[Val; 4], MaliError> {
        let mut x = [[Val::Undef; 4]; 3];
        for k in 0..ir_arity(a) {
            for i in 0..w {
                x[k][i] = match s[k][i] {
                    Val::Const(b) => Val::Const(u32::from(f16_rtne(b).ok_or(MaliError::Fp16Inexact)?)),
                    v if fc[k] => {
                        let [x32, y32, ..] = self.frag_coord(at)?;
                        let [x16, y16, ..] = self.frag_coord16(at)?;
                        if v == x32 {
                            x16
                        } else if v == y32 {
                            y16
                        } else {
                            return Err(MaliError::FragCoordMediump);
                        }
                    }
                    v => v,
                };
            }
        }
        /* the width is the front end's (a built-in records its call's,
         * lower.rs `Sink`), and a swizzle of a narrower value pads it with
         * its last lane: a lane whose operands are the lane before's is the
         * same scalar operation, one node (`nir_opt_cse` after
         * `nir_lower_alu_width`) */
        let same = |i: usize| (0..ir_arity(a)).all(|k| x[k][i] == x[k][i - 1]);
        let d = (1..w).find(|&i| same(i)).unwrap_or(w);
        /* a vector whose lanes merely coincide (dEQP's `vec4(x, 0.0, 0.0,
         * 1.0) * 0.1`: lanes y and z) is the vector it is, split in pairs
         * below */
        let d = if (d..w).any(|i| !same(i)) { w } else { d };
        let (lanes, w) = (w, d);
        let u = Val::Undef;
        let mut out = [u; 4];
        match a {
            /* against a constant, which lower_precision made a 16-bit one:
             * the late `flt(f2fmp(a), f2fmp(b))` -> `flt(a, b)`
             * (nir_opt_algebraic.py:4185-4186) takes a compare of two
             * narrowed values back to fp32, a form no reference draws */
            AluOp::Flt | AluOp::Fle | AluOp::Feq
                if w == 1 && matches!(x[0][0], Val::Const(_)) != matches!(x[1][0], Val::Const(_)) =>
            {
                let (p, q) = (x[0][0], x[1][0]);
                out[0] = match a {
                    AluOp::Flt => self.node16(Alu::Fcmp(Cmpf::Lt), [p, q, u], 1, at)?,
                    AluOp::Fle => self.node16(Alu::Fcmp(Cmpf::Ge), [q, p, u], 1, at)?,
                    _ => self.node16(Alu::Fcmp(Cmpf::Eq), [p, q, u], 1, at)?,
                };
            }
            /* two lanes, one vector operation of halves; `lower_ffract`
             * (nir_opt_algebraic.py:546) is `fadd(a, fneg(ffloor(a)))`, the
             * `ffloor` CSE'd with `floor()`'s. A constant operand has no
             * reference */
            AluOp::Ffloor | AluOp::Ffract | AluOp::Fneg if w == 2 => {
                let v = self.vec16(x[0][0], x[0][1], at)?;
                let r = match a {
                    AluOp::Ffloor => self.node16(Alu::Ffloor, [v, u, u], 2, at)?,
                    AluOp::Fneg => self.node16(Alu::Fneg, [v, u, u], 2, at)?,
                    _ => {
                        let fl = self.node16(Alu::Ffloor, [v, u, u], 2, at)?;
                        let ng = self.node16(Alu::Fneg, [fl, u, u], 2, at)?;
                        self.node16(Alu::Fadd, [v, ng, u], 2, at)?
                    }
                };
                let Val::Lane(n, _) = r else { return Err(MaliError::Defect(Defect::IrIndex)) };
                out[0] = Val::Lane(n, 0);
                out[1] = Val::Lane(n, 1);
            }
            /* a sum or product of one lane at a time of a narrowed
             * integer's float against fp16 lanes, fp16 uniforms or
             * constants (dEQP's `isOk(out0, ref_out0, 0.05)` of
             * conversions.*_fragment, `a - b` of `float(in0)` and the
             * uniform's lanes, a lane count the pairs above do not take):
             * each lane its own one-lane operation, as the walk makes
             * them, which the route of converted lanes pairs
             * ([`vectorize16`]: deqp_fcfp16_int_to_float's `FADD.v2f16
             * r0, r0^.h00, u2.w0.neg.h00`, int_to_vec3's pair of lanes x
             * and y beside lane z). Their constants are fp32 bits, as the
             * walk's are */
            AluOp::Fmul | AluOp::Fadd if self.int_lanes16(&x, w) => {
                let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
                let f32_of = |v: Val| match v {
                    Val::Const(h) => Val::Const(super::super::select::f16_bits(h as u16)),
                    v => v,
                };
                for i in 0..w {
                    let Val::Lane(n, _) = self.node16(op, [f32_of(x[0][i]), f32_of(x[1][i]), u], 1, at)? else {
                        return Err(MaliError::Defect(Defect::IrIndex));
                    };
                    out[i] = Val::Lane(n, 0);
                }
            }
            /* a product or sum of the lanes in pairs, each one vector
             * operation of halves (`nir_lower_alu_width` with
             * `bi_vectorize_filter`'s width two): `FMA.v2f16 x, c, -0.0`,
             * `FADD.v2f16 x, c`, the constant one fp16 in both halves
             * (mixed_44_hdrsample's `* 0.25`, `0x34000000.h11`; case 218's
             * `(b + 0.5) / 4.0` of the island's vector, `FADD_IMM.v2f16 r1,
             * r0, #0x38003800`), or a sum of two vectors. A pair whose lanes
             * are a value and a constant is the `vec2` of the two
             * ([`Fs::vec16_of`]); a pair of constants folds, each step
             * rounded to fp16 (`nir_opt_constant_folding` of the `vec2` of
             * constants: deqp_intval_opfs_add_int_mediump's `vec4(float(res),
             * 0.0, 0.0, 1.0) * 0.1 + 0.5`, lanes z and w the constants 0x3800
             * and 0x38cd). Two different constants against a pair are their
             * `vec2`, one FAU word of the two halves (deqp_fs16const_
             * texture_fragment_88's `FADD_IMM.v2f16 r0, r0^, #0x42004000`,
             * scalar_conversion_fragment_40's `u4.w1 = 0xb800ba00`). A
             * product of two pairs or an odd lane count has no reference */
            AluOp::Fmul | AluOp::Fadd if w % 2 == 0 => {
                /* the constant side second (both commute) */
                if matches!(x[0][0], Val::Const(_)) && !matches!(x[1][0], Val::Const(_)) {
                    x.swap(0, 1);
                }
                let konst = |v: Val| matches!(v, Val::Const(_));
                let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
                for k in (0..w).step_by(2) {
                    let (p, q) = (x[0][k], x[0][k + 1]);
                    let (c, d) = (x[1][k], x[1][k + 1]);
                    if konst(p) && konst(q) && konst(c) && konst(d) {
                        out[k] = Val::Const(fold16(a, p, c)?);
                        out[k + 1] = Val::Const(fold16(a, q, d)?);
                        continue;
                    }
                    let own = |v: Val| self.texel16(v) || self.narrowed(v);
                    let ok = |v: Val| own(v) || konst(v) || self.is_f16(v);
                    /* lanes of one-lane fp16 products of varying lanes
                     * (`b * a` of a mediump varying, negated by a
                     * subtraction) against constants or the island's pair:
                     * each lane its own one-lane operation, as the walk
                     * makes them, which the route of converted lanes pairs
                     * ([`int_colour16_inputs`], [`vectorize16`]: the
                     * two constants one word; the fused `FMA.v2f16 r0,
                     * r0^.neg, u3.w0, u3.w1` and `FMA.v2f16 r1, r1^, u4.w1,
                     * r2^.neg` of deqp_fs16const_scalar_conversion_
                     * fragment_40). Their constants are fp32 bits, as the
                     * walk's are */
                    let varying16 = |v: Val| {
                        let v = match self.alu_of(v) {
                            Some((Alu::Fneg, [x, ..])) => x,
                            _ => v,
                        };
                        matches!(v, Val::Lane(n, _) if matches!(self.nir.nodes[n as usize],
                            NirNode { kind: Kind::Alu(Alu::Fmul | Alu::Fadd), bits: 16, width: 1, src }
                                if src[..2].iter().any(|&s| self.input_lane(s).is_some())))
                    };
                    let side = |v: Val| own(v) || konst(v);
                    if varying16(p) && varying16(q) && side(c) && side(d) {
                        for (i, (y, z)) in [(p, c), (q, d)].into_iter().enumerate() {
                            let f32_of = |v: Val| match v {
                                Val::Const(h) => Val::Const(super::super::select::f16_bits(h as u16)),
                                v => v,
                            };
                            let Val::Lane(n, _) = self.node16(op, [f32_of(y), f32_of(z), u], 1, at)? else {
                                return Err(MaliError::Defect(Defect::IrIndex));
                            };
                            out[k + i] = Val::Lane(n, 0);
                        }
                        continue;
                    }
                    if !(own(p) || own(q)) || !ok(p) || !ok(q) {
                        return Err(MaliError::FragCoordMediump);
                    }
                    let v = self.vec16_of(p, q, true, at)?;
                    let kk = match (c, d) {
                        (Val::Const(a), Val::Const(b)) if a == b => Val::Const(a),
                        (Val::Const(_), Val::Const(_)) => self.node16(Alu::Vec2, [c, d, u], 2, at)?,
                        (Val::Const(_), _) | (_, Val::Const(_)) => return Err(MaliError::FragCoordMediump),
                        /* a second look-up's texels are its words too
                         * (gm2_texcoord_4) */
                        _ if a == AluOp::Fadd => self.vec16_of(c, d, true, at)?,
                        _ => return Err(MaliError::FragCoordMediump),
                    };
                    let Val::Lane(n, _) = self.node16(op, [v, kk, u], 2, at)? else {
                        return Err(MaliError::Defect(Defect::IrIndex));
                    };
                    out[k] = Val::Lane(n, 0);
                    out[k + 1] = Val::Lane(n, 1);
                }
            }
            /* one lane of fp16 arithmetic on the island's narrowed value in a
             * mediump shader (glmark2's `d = fract(3.0 * d)` after `float d =
             * fract(FragCoord.x * FragCoord.y * 0.0001)` of the highp copy):
             * an operation of one lane, its sources in the order written
             * (gm2_cf_call_fs.expect.json: `FMA.v2f16 r0, u3.w1, r0^.h00,
             * 0x0.neg`, the constant 3.0h in both halves of a FAU word;
             * `ffract` as `lower_ffract`'s `fadd(a, fneg(ffloor(a)))`,
             * `FROUND.v2f16.rtn r1, r0.h00`, `FADD.v2f16 r0, r0^.h00,
             * r1^.neg.h00`) */
            AluOp::Fmul | AluOp::Fadd if w == 1 && self.lone16(x[0][0], x[1][0]) => {
                let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
                out[0] = self.node16(op, [x[0][0], x[1][0], u], 1, at)?;
            }
            AluOp::Ffloor | AluOp::Ffract | AluOp::Fneg if w == 1 && self.lone16(x[0][0], Val::Undef) => {
                let v = x[0][0];
                out[0] = match a {
                    AluOp::Ffloor => self.node16(Alu::Ffloor, [v, u, u], 1, at)?,
                    AluOp::Fneg => self.node16(Alu::Fneg, [v, u, u], 1, at)?,
                    _ => {
                        let fl = self.node16(Alu::Ffloor, [v, u, u], 1, at)?;
                        let ng = self.node16(Alu::Fneg, [fl, u, u], 1, at)?;
                        self.node16(Alu::Fadd, [v, ng, u], 1, at)?
                    }
                };
            }
            /* `sqrt` and `inversesqrt` of one lane of the island's fp16
             * arithmetic (glmark2 function fs 849c's `fract(sqrt(d))`):
             * `lower_fsqrt`'s `frcp(frsq(a))`, `FRSQ.f16 r0, r0^.h00` then
             * `FRCP.f16 r0, r0^.h00` (gm2_mploop_3.expect.json;
             * docs/notes/mali-fragcoord-fp16-ops.md) */
            AluOp::Fsqrt | AluOp::Frsq if w == 1 && self.lone16(x[0][0], Val::Undef) => {
                let r = self.node16(Alu::Frsq, [x[0][0], u, u], 1, at)?;
                out[0] = if a == AluOp::Fsqrt { self.node16(Alu::Frcp, [r, u, u], 1, at)? } else { r };
            }
            /* one texel by a constant, an operation of one lane (gm2_texswz_2's
             * `t.a * 0.5`: `FMA.v2f16 r0, r0^.h00, 0x38000000.h11, 0x0.neg`
             * of the texel the write mask packs alone) */
            AluOp::Fmul if w == 1 => {
                if matches!(x[0][0], Val::Const(_)) {
                    x.swap(0, 1);
                }
                if !self.texel16(x[0][0]) || !matches!(x[1][0], Val::Const(_)) {
                    return Err(MaliError::FragCoordMediump);
                }
                out[0] = self.node16(Alu::Fmul, [x[0][0], x[1][0], u], 1, at)?;
            }
            /* `exp` of the lanes of fp16 vector arithmetic (random.exponential
             * .fragment.15's `exp(a)` of `vec4(int(c), .., int(b), ..)`): the
             * `fmul` by log2(e) is fp16 pairs already; each lane's `fexp2` is
             * its own widen, `FEXP.f32` and narrow, as a lone lane's
             * ([`Fs::node`] of `Fexp2`, `transc_rows`) */
            AluOp::Fexp2 if w > 1 && (0..w).all(|i| self.is_f16(x[0][i])) => {
                for i in 0..w {
                    out[i] = self.node(Alu::Fexp2, [x[0][i], u, u], at)?;
                }
            }
            _ => return Err(MaliError::FragCoordMediump),
        }
        for i in w..lanes {
            out[i] = out[w - 1];
        }
        Ok(out)
    }

    /// The operands `x` of an [`Fs::alu16`] operation of `w` lanes are one
    /// lane each of a narrowed integer's float (`f2f16(i2f32(a))`,
    /// [`Fs::narrow_stored`]), of a one-lane fp16 operation, of an fp16
    /// uniform, or constants, at least one lane the narrowed float.
    pub(super) fn int_lanes16(&self, x: &[[Val; 4]; 3], w: usize) -> bool {
        let int16 = |v: Val| {
            matches!(v, Val::Lane(n, 0) if matches!(self.nir.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src } if self.int_float(src[0])))
        };
        let lane16 = |v: Val| match v {
            Val::Const(_) => true,
            Val::Lane(n, 0) => {
                matches!(self.nir.nodes[n as usize],
                NirNode { kind: Kind::Alu(op), bits: 16, width: 1, .. } if !op.is_int())
                    || matches!(self.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })
            }
            _ => false,
        };
        let other = |v: Val| !int16(v) && !matches!(v, Val::Const(_));
        !self.prec.highp
            && x[..2].iter().any(|l| l[..w].iter().any(|&v| int16(v)))
            && x[..2].iter().any(|l| l[..w].iter().any(|&v| other(v)))
            && x[..2].iter().all(|l| l[..w].iter().all(|&v| lane16(v)))
    }

    /// Mark a highp operand of the other width: gl_PointCoord is mediump,
    /// and so is a lowp sampler's texel read straight from the look-up (one
    /// stored to a highp local is fp32, [`Fs::look_up`]); a uniform of the
    /// other precision is marked at the compile (mod.rs, from its
    /// declaration).
    pub(super) fn mark_mixed(&mut self, v: Val) {
        let Val::Lane(n, _) = v else { return };
        self.mixed |= match self.nir.nodes[n as usize].kind {
            Kind::Input { loc, .. } => loc == POINT_COORD,
            Kind::Tex => self.nir.nodes[n as usize].bits == 16,
            _ => false,
        };
    }

    /// `v` is a product or a negated one (`is_fmul`, nir_search_helpers.h).
    pub(super) fn is_fmul(&self, v: Val) -> bool {
        match self.alu_of(v) {
            Some((Alu::Fmul, _)) => true,
            Some((Alu::Fneg, [inner, ..])) => self.is_fmul(inner),
            _ => false,
        }
    }

    /// `v` is never negative nor -0.0 (nir_range_analysis.c's `fp_class`,
    /// for the shapes atan2 makes): a constant without the sign bit, an
    /// `fabs`, a clamp from 0.0 (`fsat`, `fclamp_pos`), a product or a
    /// select of two such values, a reciprocal of one.
    pub(super) fn not_negative(&self, v: Val) -> bool {
        match (v, self.alu_of(v)) {
            (Val::Const(c), _) => c & 0x8000_0000 == 0 && f32::from_bits(c) >= 0.0,
            (_, Some((Alu::Fabs | Alu::Fclamp(clamp::ZERO_ONE | clamp::ZERO_INF), ..))) => true,
            (_, Some((Alu::Fmul, [p, q, _]))) => self.not_negative(p) && self.not_negative(q),
            (_, Some((Alu::Bcsel, [_, p, q]))) => self.not_negative(p) && self.not_negative(q),
            (_, Some((Alu::Frcp, [p, ..]))) => self.not_negative(p),
            _ => false,
        }
    }

    /// The pixel position's 16-bit lane `v` is the centre of: `v` is
    /// `fadd(u2f32(p), b)`, `p` a lane of [`Kind::PixelCoord`] and `b` a
    /// constant in (0, 1) ([`Fs::frag_coord`]'s x).
    pub(super) fn pixel_lane(&self, v: Val) -> Option<Val> {
        let (Alu::Fadd, [s, Val::Const(b), _]) = self.alu_of(v)? else { return None };
        let (Alu::U2f32, [p, ..]) = self.alu_of(s)? else { return None };
        let Val::Lane(n, _) = p else { return None };
        let half = f32::from_bits(b);
        (self.nir.nodes[n as usize].kind == Kind::PixelCoord && half > 0.0 && half < 1.0).then_some(p)
    }

    /// The sum `fadd(x, y)` (IR sources `srcs`) as nir_opt_algebraic.py:2419
    /// takes it: one operand a front-end `ffma(c0, x0, fmul(c1, y1))` read
    /// once, the other `c` no product; `(c0, x0, c1, y1, c)`.
    pub(super) fn mat_sum(
        &self,
        m: &Module<'_>,
        srcs: &[ir::Src; 3],
        x: Val,
        y: Val,
    ) -> Option<(Val, Val, Val, Val, Val)> {
        [(0, x, y), (1, y, x)].into_iter().find_map(|(k, t, c)| {
            let (Alu::Ffma, [c0, x0, acc]) = self.alu_of(t)? else { return None };
            let (Alu::Fmul, [c1, y1, _]) = self.alu_of(acc)? else { return None };
            let konst = [c0, x0, c1, y1].iter().any(|v| matches!(v, Val::Const(_)));
            (ir_uses(m, srcs[k].val) == 1 && !konst && !self.is_fmul(c) && !matches!(c, Val::Const(_)))
                .then_some((c0, x0, c1, y1, c))
        })
    }

    /// `v` is a select of constants, or of such selects `depth` deep at
    /// most: a run-time index's read tree over constant elements (glsl.rs
    /// `ilt_trees`, case 80's `arr[i]`).
    pub(super) fn const_select(&self, v: Val, depth: u8) -> bool {
        match (v, self.alu_of(v)) {
            (Val::Const(_), _) => true,
            (_, Some((Alu::Bcsel, [_, p, q]))) if depth > 0 => {
                self.const_select(p, depth - 1) && self.const_select(q, depth - 1)
            }
            _ => false,
        }
    }

    /// [`Fs::const_select`] `v` times the constant `k`: the selects' tree
    /// over the products of its constants (nir_opt_algebraic.py:1032,
    /// `op(bcsel(a, #b, #c), #d)` to `bcsel(a, op(b, d), op(c, d))`, from
    /// the innermost select out).
    pub(super) fn scaled_select(&mut self, v: Val, k: u32, at: usize) -> Result<Val, MaliError> {
        match (v, self.alu_of(v)) {
            (Val::Const(c), _) => Ok(Val::Const((f32::from_bits(c) * f32::from_bits(k)).to_bits())),
            (_, Some((Alu::Bcsel, [c, p, q]))) => {
                let p = self.scaled_select(p, k, at)?;
                let q = self.scaled_select(q, k, at)?;
                self.op32(Alu::Bcsel, [c, p, q], at)
            }
            _ => Err(MaliError::Defect(Defect::IrIndex)),
        }
    }

    /// `v` is `fneg(b2f(c))`.
    pub(super) fn is_neg_b2f(&self, v: Val) -> bool {
        matches!(self.alu_of(v), Some((Alu::Fneg, [inner, ..])) if matches!(self.alu_of(inner), Some((Alu::B2f, _))))
    }
}
