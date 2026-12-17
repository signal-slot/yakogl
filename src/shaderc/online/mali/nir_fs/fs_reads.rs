// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: texture look-ups, size queries and uniform-block reads.

use super::*;

impl<'s> Fs<'s> {
    /// A mediump operation's operand: one Mesa computes at fp32 (a highp
    /// varying's lane) makes the shader mixed.
    pub(super) fn fp16_operand(&mut self, v: Val) -> Val {
        let generic = |loc: u8| (loc as usize) < MAX_VARYINGS;
        if self.input_lane(v).is_some_and(|(loc, _)| generic(loc) && self.prec.other >> (loc & 31) & 1 != 0) {
            self.mixed = true;
        }
        /* so does a value of a highp varying's island ([`Fs::hp32`]) that
         * no mediump variable took */
        if self.hp32_float(v) {
            self.mixed = true;
        }
        v
    }

    /// The location of the matrix varying whose column location `loc` is
    /// ([`Fs::mat_col`]), `loc` itself for any other varying.
    pub(super) fn mat_base(&self, loc: u8) -> u8 {
        let mut b = loc;
        while b > 0 && b < 32 && self.mat_col >> b & 1 != 0 {
            b -= 1;
        }
        b
    }

    /// Lane `v` is a lane of a generic varying's fp32 load.
    pub(super) fn varying_lane(&self, v: Val) -> bool {
        self.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)
    }

    /// The input a lane is (location, component), if it is one.
    pub(super) fn input_lane(&self, v: Val) -> Option<(u8, u8)> {
        match v {
            Val::Lane(n, c) => match self.nir.nodes[n as usize].kind {
                Kind::Input { loc, .. } if self.nir.nodes[n as usize].bits == 32 => Some((loc, c)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The texture look-ups the shader makes.
    pub fn look_ups(&self) -> &[TexLookup] {
        &self.look_ups[..self.nlook]
    }

    /// The look-ups the colour reads ([`layout`]), with their place in
    /// [`Fs::look_ups`].
    pub fn live_look_ups(&self) -> impl Iterator<Item = (usize, &TexLookup)> + '_ {
        self.look_ups().iter().enumerate().filter(|(_, t)| t.live())
    }

    /// `v` is a texel of an fp16 look-up (`TEX_SINGLE ... .16`).
    pub(super) fn texel16(&self, v: Val) -> bool {
        self.texel(v).is_some_and(|(j, _)| self.tex_f16(j))
    }

    /// Look-up node `n` is taken at fp32 (a highp value reads it): refused
    /// when an fp16 operation already reads its halves ([`Fs::alu16`]),
    /// which would then read words of the other width (no reference).
    pub(super) fn tex32(&mut self, n: u16) -> Result<(), MaliError> {
        let read16 = self.nir.nodes[..self.nir.n].iter().any(|x| {
            x.bits == 16
                && matches!(x.kind, Kind::Alu(_))
                && x.src.iter().any(|v| matches!(v, Val::Lane(m, _) if *m == n))
        });
        if read16 && self.nir.nodes[n as usize].bits == 16 {
            return Err({ std::eprintln!("CFTRACE MixedPrecision {}:{}", file!(), line!()); MaliError::MixedPrecision });
        }
        self.nir.nodes[n as usize].bits = 32;
        Ok(())
    }

    /// The look-up whose node is `n`, if one's is.
    pub(super) fn look_up_of(&self, n: u16) -> Option<usize> {
        self.look_ups().iter().position(|t| t.node == n)
    }

    /// The texel a lane is, if it is one: its look-up's place in
    /// [`Fs::look_ups`] and the lane.
    pub(super) fn texel(&self, v: Val) -> Option<(usize, u8)> {
        match v {
            Val::Lane(n, c) => self.look_up_of(n).map(|j| (j, c)),
            _ => None,
        }
    }

    /// Look-up `j`'s result is fp16 words (`TEX_SINGLE ... .16`).
    pub(super) fn tex_f16(&self, j: usize) -> bool {
        self.nir.nodes[self.look_ups[j].node as usize].bits == 16
    }

    /// A look-up the walk met (past [`MAX_LOOK_UPS`]: no reference draws
    /// so many).
    pub(super) fn push_look_up(&mut self, t: TexLookup) -> Result<(), MaliError> {
        let slot = self.look_ups.get_mut(self.nlook).ok_or(MaliError::TexCount)?;
        *slot = t;
        self.nlook += 1;
        Ok(())
    }

    /// `textureSize(s, 0)` of a 2D, 2D array or 3D texture at IR
    /// instruction `at`, as `va_lower_tex_query` lowers `txs` on v10
    /// (`pan_nir_load_va_tex_size`, pan_nir.h:105-140): the descriptor's
    /// first eight bytes loaded through the table handle ([`Kind::TexDesc`]
    /// at byte 0), then `if (!is_null)` on its first half, the then side
    /// `u2u32` of the width and height halves (`extract_u16` of the second
    /// word) and, for a 3D texture or an array, of the depth or layer count
    /// loaded at byte 28 or 24 (that load sunk to just before its `u2u32`,
    /// `nir_opt_sink` of `load_ssbo`), each plus one; the else side
    /// nothing; a phi per lane with the constant 0 (texmore_46.stderr's
    /// `%15`-`%24`, texmore_48.stderr's `%8`-`%15`). The `if` is built on
    /// `inot(ieq)` ([`nir::IfRegion::inot`]): bifrost's peephole flattens it
    /// to `bcsel(ieq, 0, size)` when its then side holds no load (the 2D
    /// texture of texmore_46, case 42's array whose layer count is not
    /// read: `CSEL.u32.eq`), and keeps its branch when it does (the array
    /// of texmore_46, the volume of texmore_48). The compare stands after
    /// the side's nodes in the order: where `nir_move_comparisons` leaves
    /// it, before its first select, once flattened; a kept `if` tests it at
    /// its block's end. A cube's size has no reference.
    pub(super) fn tex_size(
        &mut self,
        sampler: u8,
        dim: ir::TexDim,
        at: usize,
        out: &mut [Val; 4],
    ) -> Result<(), MaliError> {
        let u = Val::Undef;
        if self.nir.nifs >= nir::MAX_IFS {
            return Err({ std::eprintln!("CFTRACE BlockTableFull {}:{}", file!(), line!()); MaliError::BlockTableFull });
        }
        if self.nsizes >= MAX_SIZE_QUERIES {
            return Err({ std::eprintln!("CFTRACE TexCount {}:{}", file!(), line!()); MaliError::TexCount });
        }
        let extra = match dim {
            ir::TexDim::D2 => None,
            ir::TexDim::D3 => Some(7 * 4),
            ir::TexDim::D2Array => Some(6 * 4),
            ir::TexDim::Cube => return Err({ std::eprintln!("CFTRACE TexKind {}:{}", file!(), line!()); MaliError::TexKind }),
        };
        let first = self.nir.n;
        let before = self.nir.cur;
        let d = NirNode { kind: Kind::TexDesc { sampler, byte: 0 }, src: [u; 3], bits: 32, width: 2 };
        let d = self.nir.push_node(d)?;
        let then_first = self.nir.new_block(before)?;
        self.nir.cur = then_first;
        let w = self.int32(Alu::Extract16(0), [Val::Lane(d, 1), u, u], at)?;
        let h = self.int32(Alu::Extract16(1), [Val::Lane(d, 1), u, u], at)?;
        let e = match extra {
            Some(byte) => {
                let l = NirNode { kind: Kind::TexDesc { sampler, byte }, src: [u; 3], bits: 16, width: 1 };
                let l = self.nir.push_node(l)?;
                self.int32(Alu::U2u32, [Val::Lane(l, 0), u, u], at)?
            }
            None => u,
        };
        let w = self.int32(Alu::Iadd, [w, Val::Const(1), u], at)?;
        let h = self.int32(Alu::Iadd, [h, Val::Const(1), u], at)?;
        let e = match e {
            Val::Undef => u,
            e => self.int32(Alu::Iadd, [e, Val::Const(1), u], at)?,
        };
        let then_last = self.nir.cur;
        let else_first = self.nir.new_block(before)?;
        self.nir.cur = before;
        let cond = NirNode {
            kind: Kind::Alu(Alu::Icmp(Cmpf::Ne)),
            src: [Val::Lane(d, 0), Val::Const(0), u],
            bits: 16,
            width: 1,
        };
        let cond = Val::Lane(self.nir.push_node(cond)?, 0);
        let after = self.nir.new_block(before)?;
        self.nir.cur = after;
        let mut outs = [u; 3];
        for (o, v) in outs.iter_mut().zip([w, h, e]) {
            if v != Val::Undef {
                *o = self.phi(v, Val::Const(0), at)?;
            }
        }
        for id in first..self.nir.n {
            self.origin[id] = at as u16;
        }
        let seq = self.nir.nseq;
        self.nir.nseq += 1;
        self.nir.ifs[self.nir.nifs] = nir::IfRegion {
            cond,
            before,
            then_first,
            then_last,
            else_first,
            else_last: else_first,
            after,
            live: true,
            guard: false,
            brk: None,
            seq,
            single: false,
            inot: true,
        };
        self.nir.nifs += 1;
        self.sizes[self.nsizes] = SizeQuery { sampler, node: d, out: outs, index: 0, live: false };
        self.nsizes += 1;
        out[..3].copy_from_slice(&outs);
        Ok(())
    }

    /// The size query whose first-eight-bytes node is `n`, if one's is.
    pub(super) fn size_of(&self, n: u16) -> Option<usize> {
        self.sizes[..self.nsizes].iter().position(|q| q.node == n)
    }

    /// The sampler bindings the program reads, each with its descriptor
    /// index ([`layout`] numbers them: a live look-up's or size query's
    /// sampler, by binding), in index order.
    pub fn bound_samplers(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        let looks = self.live_look_ups().map(|(_, t)| (t.index, t.sampler));
        let sizes = self.sizes[..self.nsizes].iter().filter(|q| q.live).map(|q| (q.index, q.sampler));
        looks.chain(sizes)
    }

    /// The descriptor index of `sampler` ([`Fs::bound_samplers`]).
    pub(super) fn sampler_index(&self, sampler: u8) -> Result<u8, MaliError> {
        self.bound_samplers().find(|&(_, s)| s == sampler).map(|(i, _)| i).ok_or(MaliError::TexKind)
    }

    /// The component of the run-time indexed vec4 element a lane is, if it
    /// is one.
    pub(super) fn ubo_lane(&self, v: Val) -> Option<u8> {
        match v {
            Val::Lane(n, c) if self.nubo == 1 && n == self.ubo_idx[0] && self.ubo_comps(n) == 4 => Some(c),
            _ => None,
        }
    }

    /// The run-time indexed read of a float array a lane is, if it is one:
    /// its place in [`Fs::ubo_idx`].
    pub(super) fn ubo_read(&self, v: Val) -> Option<u8> {
        match v {
            Val::Lane(n, 0) if self.ubo_comps(n) == 1 => {
                self.ubo_idx[..self.nubo].iter().position(|&t| t == n).map(|k| k as u8)
            }
            _ => None,
        }
    }

    /// Word `h` of a vec2, vec3 or vec4 array read `k` that a shader reads
    /// more than once ([`Leaf::UboWord`]), if lanes `a` and `b` are its two
    /// lanes in order, or `a` alone a vec3's z (`b` None).
    pub(super) fn ubo_word(&self, a: Val, b: Option<Val>) -> Option<(u8, u8)> {
        let Val::Lane(n, c) = a else { return None };
        let comps = self.ubo_comps(n);
        if comps < 2 || c % 2 != 0 || (self.nubo == 1 && comps == 4) {
            return None;
        }
        let k = self.ubo_idx[..self.nubo].iter().position(|&t| t == n)? as u8;
        match b {
            Some(b) if b == Val::Lane(n, c + 1) => Some((k, c / 2)),
            None if c + 1 == comps => Some((k, c / 2)),
            _ => None,
        }
    }

    /// Lane `v` is fadds of a vec3 array's z lanes ([`Fs::ubo_word`]) alone.
    pub(super) fn ubo_word_tree(&self, v: Val) -> bool {
        match self.alu_of(v) {
            Some((Alu::Fadd, s)) => s[..2].iter().all(|&x| self.ubo_word_tree(x)),
            Some(_) => false,
            None => self.ubo_word(v, None).is_some(),
        }
    }

    pub(super) fn ubo_comps(&self, n: u16) -> u8 {
        match self.nir.nodes[n as usize].kind {
            Kind::UniformIdx { comps, .. } => comps,
            _ => 0,
        }
    }

    /// The fp16 uniform dword a lane is, if it is one (an int uniform's
    /// 32-bit word is none: it indexes, it is no colour).
    pub(super) fn uniform_dword(&self, v: Val) -> Option<u16> {
        match v {
            Val::Lane(n, _) => match self.nir.nodes[n as usize] {
                NirNode { kind: Kind::Uniform { dword, .. }, bits: 16, .. } => Some(dword),
                _ => None,
            },
            _ => None,
        }
    }

    /// `v` is a 32-bit uniform word of a mediump shader (an int or bool
    /// uniform, read as its word).
    pub(super) fn int_word(&self, v: Val) -> bool {
        matches!(v, Val::Lane(n, _) if matches!(
            self.nir.nodes[n as usize],
            NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }
        ))
    }

    /// `v` is the `f2fmp` of a 32-bit uniform word in a mediump shader (the
    /// walk's read of a float uniform Mesa keeps fp32): its front-end dword.
    pub(super) fn wide_uniform(&self, v: Val) -> Option<u16> {
        let (Alu::F2f16, [Val::Lane(n, _), ..]) = self.alu_of(v)? else { return None };
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 32, .. } => Some(dword),
            _ => None,
        }
    }
}
