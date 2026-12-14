// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: discards, inputs, uniform lanes and gl_FragCoord.

use super::*;

impl<'s> Fs<'s> {
    /// `if (c) discard;` with no else, IR instruction `at` the discard: the
    /// `demote_if(c)` GLSL's front end makes of it (`nir_discard_if` under
    /// `discard_is_demote`, glsl_to_nir.cpp:812-825, bifrost_compile.h:151),
    /// a [`Kind::Discard`] node in the current block, which the selection
    /// makes `DISCARD.b32 c` and the BIR passes fuse with the compare into
    /// one `DISCARD.f32` (opt.rs; measured: every discard reference,
    /// tools/mali/testdata/fvgtest_discard2.expect.json's `DISCARD.f32.lt
    /// r0, u4.w0`). The condition is a float compare's mask: an integer
    /// compare's is lowered to `DISCARD.f32 mask, 0 .ne`, a constant's to
    /// `demote`'s `DISCARD.f32 0, 0 .eq`, forms no reference draws
    /// ([`MaliError::DiscardForm`]).
    pub(super) fn discard(&mut self, c: Val, at: usize) -> Result<(), MaliError> {
        /* a condition that is the constant `true` (an unconditional
         * `discard;`, or `if (i > 0) discard;` in an unrolled loop's
         * second pass, deqp_ctrlflow_disc_function_static_loop_always):
         * `demote`, a [`Kind::Discard`] of the constant, which a mediump
         * shader's selection makes `DISCARD.f32.eq 0x0, 0x0` ([`select`]).
         * A highp shader's has no reference */
        if c == Val::Const(0) && !self.prec.highp {
            /* the constant `false` (the same loop's first pass): nothing */
            return Ok(());
        }
        if c == Val::Const(u32::MAX) && !self.prec.highp {
            if self.discards as usize >= MAX_DISCARDS {
                return Err(MaliError::BlockTableFull);
            }
            let nd = NirNode { kind: Kind::Discard, src: [c, Val::Undef, Val::Undef], bits: 32, width: 1 };
            let id = self.nir.push_node(nd)?;
            self.origin[id as usize] = at as u16;
            self.discards += 1;
            return Ok(());
        }
        let Val::Lane(cn, _) = c else { return Err(MaliError::DiscardForm) };
        /* a mediump shader's integer compare of an int uniform's word and
         * a constant (`if (ui_one > 0) discard;`): its 32-bit mask, which
         * no fusion takes: `ICMP_OR.s32.lt.m1 r0, 0x0, u2.w0, 0x0`, then
         * `DISCARD.f32.ne r0^, 0x0` (`bi_lower_opt_instructions`;
         * deqp_ctrlflow_disc_basic_uniform). [`select`] takes these
         * operands alone */
        let nd = self.nir.nodes[cn as usize];
        /* a kept loop's `iand` of a 32-bit compare's mask and a 16-bit
         * one's widened ([`kept_nested_discard`]): `DISCARD.f32.ne mask,
         * 0x0` of the `LSHIFT_AND.i32` (deqp_discard_dynloop_dynamic) */
        let kept_and = self.kept.is_some() && nd.kind == Kind::Alu(Alu::Iand) && nd.bits == 32 && nd.width == 1;
        if !self.prec.highp && kept_and {
            if self.discards as usize >= MAX_DISCARDS {
                return Err(MaliError::BlockTableFull);
            }
            let nd = NirNode { kind: Kind::Discard, src: [c, Val::Undef, Val::Undef], bits: 32, width: 1 };
            let id = self.nir.push_node(nd)?;
            self.origin[id as usize] = at as u16;
            self.discards += 1;
            return Ok(());
        }
        if !self.prec.highp && matches!(nd.kind, Kind::Alu(Alu::Icmp(_))) && nd.bits == 32 && nd.width == 1 {
            /* in a kept loop the compare may read the loop's 32-bit
             * values (its counter's phi, `if (i > 0) discard;`): the
             * mask is selected in the loop's block ([`select_highp`];
             * deqp_discard_dynloop_always: `ICMP_OR.s32.lt.m1 r1, 0x0,
             * r0, 0x0`, `DISCARD.f32.ne r1^, 0x0`) */
            let kept = self.kept.is_some();
            let word32 = |v: Val| matches!(v, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 32);
            let operand = |v: Val| matches!(v, Val::Const(_)) || self.int_word(v) || (kept && word32(v));
            if !operand(nd.src[0]) || !operand(nd.src[1]) {
                return Err(MaliError::DiscardForm);
            }
            if self.discards as usize >= MAX_DISCARDS {
                return Err(MaliError::BlockTableFull);
            }
            let nd = NirNode { kind: Kind::Discard, src: [c, Val::Undef, Val::Undef], bits: 32, width: 1 };
            let id = self.nir.push_node(nd)?;
            self.origin[id as usize] = at as u16;
            self.discards += 1;
            return Ok(());
        }
        if !matches!(self.nir.nodes[cn as usize].kind, Kind::Alu(Alu::Fcmp(_))) {
            return Err(MaliError::DiscardForm);
        }
        /* a mediump shader's compare is 16-bit (`pan_nir_lower_bool_to_bitsize`
         * gives the mask its sources' size), `FCMP.v2f16` of one lane,
         * which the fusion makes `DISCARD.f32` of the halves
         * (alu_branchlane.expect.json: `DISCARD.f32.lt 0x38000000.h1,
         * u2.w0.h1`) */
        if self.nir.nodes[cn as usize].bits != if self.prec.highp { 32 } else { 16 } {
            return Err(MaliError::DiscardForm);
        }
        /* two varying lanes, of one varying or two (`v.y < v.x`, `v.x <
         * w.x`): ours narrows each and compares the halves (10 words);
         * Mesa compares the fp32 lanes, `DISCARD.f32.lt r1^, r0^` (8
         * words, tools/mali/testdata/discard16_two_lanes*). Not
         * transcribed: refused */
        let s = self.nir.nodes[cn as usize].src;
        if !self.prec.highp && self.input_lane(s[0]).is_some() && self.input_lane(s[1]).is_some() {
            return Err(MaliError::FsOperandForm);
        }
        if self.discards as usize >= MAX_DISCARDS {
            return Err(MaliError::BlockTableFull);
        }
        let nd = NirNode { kind: Kind::Discard, src: [c, Val::Undef, Val::Undef], bits: 32, width: 1 };
        let id = self.nir.push_node(nd)?;
        self.origin[id as usize] = at as u16;
        self.discards += 1;
        Ok(())
    }

    /// Local `l`'s first reference, if this is it ([`Fs::rank`]).
    pub(super) fn rank_local(&mut self, l: usize) -> Result<(), MaliError> {
        let r = self.rank.get_mut(l).ok_or(MaliError::Defect(Defect::IrIndex))?;
        if *r == u32::MAX {
            *r = self.next_rank;
            self.next_rank += 1;
        }
        Ok(())
    }

    /// The sources a node reads through (an operation's, a phi's).
    pub(super) fn srcs_of(&self, v: Val) -> Option<(usize, [Val; 3])> {
        let Val::Lane(n, _) = v else { return None };
        let nd = self.nir.nodes[n as usize];
        match nd.kind {
            /* the conversion of two lanes ([`Fs::pair16`]) reads both */
            Kind::Alu(Alu::F2f16) if nd.width == 2 => Some((2, nd.src)),
            Kind::Alu(op) => Some((op.arity(), nd.src)),
            Kind::Phi => Some((2, nd.src)),
            Kind::Discard => Some((1, nd.src)),
            /* a computed coordinate's lanes ([`TexCoord::Computed`], a
             * cube's three; the other forms leave them undefined) */
            Kind::Tex => Some((3, nd.src)),
            _ => None,
        }
    }

    /// The input node of varying location `loc` (or gl_PointCoord, or
    /// gl_FragCoord.z).
    pub(super) fn input(&mut self, loc: u8, at: usize) -> Result<u16, MaliError> {
        if let Some(n) = *self.input_slot(loc)? {
            return Ok(n);
        }
        let n = self.nir.push_node(NirNode {
            kind: Kind::Input { loc, comps: 4 },
            src: [Val::Undef; 3],
            bits: 32,
            width: 1,
        })?;
        self.origin[n as usize] = at as u16;
        *self.input_slot(loc)? = Some(n);
        Ok(n)
    }

    pub(super) fn input_slot(&mut self, loc: u8) -> Result<&mut Option<u16>, MaliError> {
        match loc {
            POINT_COORD => Ok(&mut self.pcoord),
            FRAG_Z => Ok(&mut self.fz),
            _ => self.inputs.get_mut(loc as usize).ok_or(MaliError::VaryingLocation),
        }
    }

    /// The node of uniform dword `d` (one fp16 lane, or an int uniform's
    /// 32-bit word: Mesa's fp16 lowering is of floats, uniidx_i's `fidx` is
    /// read whole, `LSHIFT_OR.i32 r2, u2.w0, ..`).
    pub(super) fn uniform_lane(&mut self, d: u16, bits: u8, at: usize) -> Result<Val, MaliError> {
        let nd = NirNode { kind: Kind::Uniform { dword: d, comps: 1 }, src: [Val::Undef; 3], bits, width: 1 };
        if let Some(i) = self.nir.nodes[..self.nir.n].iter().position(|x| *x == nd) {
            return Ok(Val::Lane(i as u16, 0));
        }
        let id = self.nir.push_node(nd)?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }

    /// gl_FragCoord's four lanes in a highp shader, built once (IR
    /// instruction `at`, its first read) as Mesa 26.2.1's NIR has them on
    /// v10. `st_nir_lower_wpos_ytransform` (st_glsl_to_nir.cpp:395-435)
    /// rewrites the read first: panfrost's caps are an upper-left origin
    /// and integer centres (pan_screen.c:809-816), so
    /// `nir_lower_wpos_ytransform` inverts y and adds 0.5 to both
    /// (nir_lower_wpos_ytransform.c:159-204, `emit_wpos_adjustment`
    /// :60-118): `x + 0.5` and `ffma(y + 0.5, T.x, T.y)`, `T` the
    /// `gl_FbWposYTransform` state uniform ([`FB_WPOS_Y_TRANSFORM`]). Then
    /// `nir_lower_frag_coord_to_pixel_coord` (bifrost_nir.c:904-910,
    /// nir_lower_frag_coord_to_pixel_coord.c:20-24) makes the read
    /// `vec4(u2f32(load_pixel_coord), z, w)`: the 16-bit vec2 the hardware
    /// preloads (r59, [`Kind::PixelCoord`]), each lane a scalar `u2f32` of a
    /// 16-bit source after `nir_lower_alu_width` (bifrost_nir.c:176-179).
    /// Measured: fvg_fill_gradient_nodiscard_noscissor.expect.json's
    /// `U16_TO_F32` x2, `FADD_IMM` x2, `FMA.f32 r6, r6^, u9.w0, u9.w1`. z and
    /// w are [`Kind::FragCoordZw`], refused where the colour reads them
    /// ([`layout`]).
    pub(super) fn frag_coord(&mut self, at: usize) -> Result<[Val; 4], MaliError> {
        let (xy, zw) = match (self.frag_xy, self.frag_zw) {
            (Some(xy), Some(zw)) => (xy, zw),
            _ => {
                let first = self.nir.n;
                let u = Val::Undef;
                let px = self.nir.push_node(NirNode { kind: Kind::PixelCoord, src: [u; 3], bits: 16, width: 2 })?;
                let x = self.nir.alu(Alu::U2f32, Val::Lane(px, 0), u, u)?;
                let y = self.nir.alu(Alu::U2f32, Val::Lane(px, 1), u, u)?;
                let x = self.nir.alu(Alu::Fadd, x, Val::Const(F32_HALF), u)?;
                let y = self.nir.alu(Alu::Fadd, y, Val::Const(F32_HALF), u)?;
                let t = self.nir.load(Kind::Uniform { dword: FB_WPOS_Y_TRANSFORM, comps: 2 })?;
                let y = self.nir.alu(Alu::Ffma, y, Val::Lane(t, 0), Val::Lane(t, 1))?;
                let zw = self.nir.push_node(NirNode { kind: Kind::FragCoordZw, src: [u; 3], bits: 32, width: 1 })?;
                for id in first..self.nir.n {
                    self.origin[id] = at as u16;
                }
                self.frag_xy = Some([x, y]);
                self.frag_zw = Some(zw);
                ([x, y], zw)
            }
        };
        Ok([xy[0], xy[1], Val::Lane(zw, 0), Val::Lane(zw, 1)])
    }

    /// gl_FragCoord's lanes in a mediump shader of ES 1.00, where the
    /// built-in is mediump (builtin_variables.cpp:1333-1335): x and y are
    /// built at fp32 as in a highp shader ([`Fs::frag_coord`]), each then
    /// narrowed by its own `f2f16` (the `f2fmp` lower_precision puts on the
    /// fp32 read, `FADD.f32 r0.h0, r0^, 0x0.neg`), and the two halves are
    /// one word by `MKVEC.v2i16` where an operation reads them as a pair
    /// (prec_84.expect.json; docs/notes/mali-fragcoord-mediump.md 3). z and
    /// w stay [`Kind::FragCoordZw`]'s.
    pub(super) fn frag_coord16(&mut self, at: usize) -> Result<[Val; 4], MaliError> {
        let [x, y, z, w] = self.frag_coord(at)?;
        let xy = match self.frag16 {
            Some(xy) => xy,
            None => {
                let mut xy = [Val::Undef; 2];
                for (o, v) in xy.iter_mut().zip([x, y]) {
                    let nd =
                        NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, Val::Undef, Val::Undef], bits: 16, width: 1 };
                    let n = self.nir.push_node(nd)?;
                    self.origin[n as usize] = at as u16;
                    *o = Val::Lane(n, 0);
                }
                self.frag16 = Some(xy);
                xy
            }
        };
        /* z is the special varying's fp32 lane ([`FRAG_Z`]), read as a
         * varying's lane is: narrowed by its own conversion where the
         * colour reads it (deqp_misc_fragcoord_xyz: `LD_VAR_SPECIAL.f32 ..
         * index:0x3`, then `FADD.f32 r2.h0, r2^, 0x0.neg`); w stays
         * refused */
        let _ = z;
        let z = Val::Lane(self.input(FRAG_Z, at)?, 0);
        Ok([xy[0], xy[1], z, w])
    }

    /// The lane of the narrowed position `v` is ([`Fs::frag_coord16`]): 0
    /// for x, 1 for y.
    pub(super) fn frag16_lane(&self, v: Val) -> Option<u8> {
        self.frag16?.iter().position(|&l| l == v).map(|k| k as u8)
    }

    /// One lane of an fp32 operation of a highp shader: the vertex stage's
    /// folding, rules and CSE ([`Nir::alu`]) over operands that are fp32 (a
    /// varying of the shader's width, a constant, an fp32 result).
    pub(super) fn op32(&mut self, op: Alu, s: [Val; 3], at: usize) -> Result<Val, MaliError> {
        let mut s = s;
        /* a texel read with a highp value (not a constant, which takes the
         * texel's precision): GLSL's lower_precision leaves the look-up
         * whose result such an expression takes at fp32, as one stored to
         * a highp local (femtovg's filter_image, `texture2D(tex, ..) *
         * gaussian_coeff.x`: `TEX_SINGLE .. .32.2d` in
         * fvg_filter_image.expect.json; hdrsample's `texture(..) * 0.25`
         * stays fp16, mixprec_hdrsample.expect.json) */
        let arity = op.arity();
        let highp = |f: &Self, v: Val| matches!(v, Val::Lane(..)) && f.texel(v).is_none() && !f.is_f16(v);
        if s[..arity].iter().any(|&v| highp(self, v)) {
            for &v in &s[..arity] {
                if let Some((j, _)) = self.texel(v) {
                    self.tex32(self.look_ups[j].node)?;
                }
            }
        }
        for v in s.iter_mut().take(op.arity()) {
            if *v == Val::Undef {
                return Err(MaliError::ColourForm);
            }
            self.mark_mixed(*v);
            *v = self.widen(*v, at)?;
        }
        let first = self.nir.n;
        let r = self.nir.alu(op, s[0], s[1], s[2])?;
        for id in first..self.nir.n {
            self.origin[id] = at as u16;
        }
        Ok(r)
    }
}
