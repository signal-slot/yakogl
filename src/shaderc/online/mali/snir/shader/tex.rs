// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Texture instructions: creating one and editing its sources
//! (`nir_tex_instr_add_src`, `nir_tex_instr_remove_src`).

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    /// `nir_tex_instr_create` with its sources.
    pub fn tex_create(
        &mut self,
        tex: Tex,
        srcs: &[(TexSrcType, DefId)],
        comps: u8,
        bits: u8,
    ) -> Result<InstrId, MaliError> {
        let n = self.texs.len() as u32;
        self.texs.push(self.arena, tex).map_err(oos)?;
        let i = self.instr_create(Kind::Tex(n))?;
        for &(t, d) in srcs {
            let s = self.src_append(i, d, IDENTITY)?;
            self.srcs[s.ix()].tex_src_type = t;
        }
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_tex_instr_src_index`: the number of the texture instruction
    /// `i`'s source of type `t`.
    pub fn tex_src_index(&self, i: InstrId, t: TexSrcType) -> Option<u32> {
        self.instr_srcs(i).position(|s| self.src(s).tex_src_type == t).map(|n| n as u32)
    }

    /// `nir_instr_move_src` (nir.c:1704-1714) from source `from` to `to`
    /// of the same instruction: both leave their use lists, `to` takes the
    /// def and the type and joins the tail of the def's list. The use
    /// lists of an instruction outside a block stay empty.
    fn tex_move_src(&mut self, i: InstrId, to: SrcId, from: SrcId) {
        for s in [to, from] {
            if self.src(s).linked {
                self.use_unlink(s);
            }
        }
        let f = self.srcs[from.ix()];
        let t = &mut self.srcs[to.ix()];
        t.def = f.def;
        t.tex_src_type = f.tex_src_type;
        t.parent = Parent::Instr(i);
        if self.instr(i).linked {
            self.use_link(to);
        }
    }

    /// `nir_tex_instr_remove_src` (nir.c:1007-1021): source `n` leaves its
    /// use list and the later sources move down one place, each to the
    /// tail of its def's list.
    pub fn tex_remove_src(&mut self, i: InstrId, n: u32) {
        let count = self.instr(i).num_srcs;
        debug_assert!(n < count && matches!(self.instr(i).kind, Kind::Tex(_)));
        let first = self.instr(i).first_src.0;
        let gone = SrcId(first + n);
        if self.src(gone).linked {
            self.use_unlink(gone);
        }
        for k in n + 1..count {
            self.tex_move_src(i, SrcId(first + k - 1), SrcId(first + k));
        }
        let ins = &mut self.instrs[i.ix()];
        ins.num_srcs -= 1;
        if ins.num_srcs == 0 {
            ins.first_src = SrcId::NONE;
            ins.last_src = SrcId::NONE;
        } else {
            let last = SrcId(first + ins.num_srcs - 1);
            ins.last_src = last;
            self.srcs[last.ix()].next_src = SrcId::NONE;
        }
    }

    /// `nir_steal_tex_src` (nir.h:2878-2888): the def of the source of type
    /// `t`, which is removed ([`Shader::tex_remove_src`]).
    pub fn tex_steal_src(&mut self, i: InstrId, t: TexSrcType) -> Option<DefId> {
        let n = self.tex_src_index(i, t)?;
        let d = self.src_def(self.instr_src(i, n));
        self.tex_remove_src(i, n);
        Some(d)
    }

    /// `nir_tex_instr_add_src` (nir.c:985-1005): the sources move to a new
    /// array (each to the tail of its def's use list, in order), then the
    /// new source of type `t` reading `d` is added at the end.
    pub fn tex_add_src(&mut self, i: InstrId, t: TexSrcType, d: DefId) -> Result<(), MaliError> {
        debug_assert!(matches!(self.instr(i).kind, Kind::Tex(_)));
        /* the old sources are consecutive (`instr_src`) */
        let (first, count) = (self.instr(i).first_src.0, self.instr(i).num_srcs);
        let ins = &mut self.instrs[i.ix()];
        ins.first_src = SrcId::NONE;
        ins.last_src = SrcId::NONE;
        ins.num_srcs = 0;
        for k in 0..count {
            let s = SrcId(first + k);
            let new = self.src_append(i, self.src(s).def, IDENTITY)?;
            self.tex_move_src(i, new, s);
        }
        let s = self.src_append(i, d, IDENTITY)?;
        self.srcs[s.ix()].tex_src_type = t;
        if self.instr(i).linked {
            self.use_link(s);
        }
        Ok(())
    }

    /// The sources of the texture instruction `i` leave their use lists
    /// and the instruction has none (`nir_instr_clear_src` of each, then
    /// `num_srcs = 0`, as pan_nir_lower_tex.c:34-66 does): (type, def) of
    /// each, in order, into `out`; their count.
    pub fn tex_clear_srcs(&mut self, i: InstrId, out: &mut [(TexSrcType, DefId)]) -> Result<usize, MaliError> {
        let n = self.instr(i).num_srcs as usize;
        if n > out.len() {
            return Err({ std::eprintln!("CFTRACE OutOfScratch {}:{}", file!(), line!()); MaliError::OutOfScratch });
        }
        let first = self.instr(i).first_src.0;
        for (k, o) in out.iter_mut().enumerate().take(n) {
            let s = SrcId(first + k as u32);
            if self.src(s).linked {
                self.use_unlink(s);
            }
            *o = (self.src(s).tex_src_type, self.src(s).def);
        }
        let ins = &mut self.instrs[i.ix()];
        ins.first_src = SrcId::NONE;
        ins.last_src = SrcId::NONE;
        ins.num_srcs = 0;
        Ok(n)
    }
}
