// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2015 Red Hat
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_clone.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2015, 2018 Red Hat (nir_clone.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Numbering defs and blocks, and the use-list order of a clone.

use super::super::*;
use crate::shaderc::online::arena::{AVec, Arena};

/// The numbers a pass gives instructions while it runs (Mesa's
/// `nir_instr::index`), by [`InstrId`]: a table in the shader's arena, which
/// the pass gives back at its end. An instruction without a number, one made
/// after the table included, reads 0.
pub(in super::super) struct InstrNumbers<'a>(AVec<'a, u32>);

impl<'a> InstrNumbers<'a> {
    /// A table for the instructions `sh` has now, all 0.
    pub(in super::super) fn new(sh: &Shader<'_, 'a>) -> Result<InstrNumbers<'a>, MaliError> {
        let n = sh.instrs.len();
        let mut t = AVec::with_capacity(sh.arena, n).map_err(oos)?;
        for _ in 0..n {
            t.push(sh.arena, 0).map_err(oos)?;
        }
        Ok(InstrNumbers(t))
    }

    pub(in super::super) fn get(&self, i: InstrId) -> u32 {
        self.0.as_slice().get(i.ix()).copied().unwrap_or(0)
    }

    /// Number `i`, an instruction made before the table.
    pub(in super::super) fn set(&mut self, i: InstrId, n: u32) {
        self.0.as_mut_slice()[i.ix()] = n;
    }

    /// Give the table back to `a`, the arena of its shader.
    pub(in super::super) fn release(self, a: &Arena<'a>) {
        self.0.release(a);
    }
}

impl<'r, 'a> Shader<'r, 'a> {
    /// `nir_index_ssa_defs` (nir.c:2205-2219): number the defs top to
    /// bottom. `nir_print_shader` calls it before printing (nir_print.c:
    /// 3173-3178), so every NIR Mesa prints is numbered this way.
    pub fn index_ssa_defs(&mut self) {
        let mut index = 0;
        self.imp.valid_metadata &= !metadata::LIVE_DEFS;
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block(b).first;
            while !i.is_none() {
                let d = self.instr(i).def;
                if !d.is_none() {
                    self.defs[d.ix()].index = index;
                    index += 1;
                }
                i = self.instr(i).next;
            }
            b = self.block_cf_tree_next(b);
        }
        self.imp.ssa_alloc = index;
    }

    /// The use lists `nir_shader_clone` (nir_clone.c) gives the copy: it
    /// clones the control-flow tree in order, inserting each instruction
    /// (its sources linked at their defs' tails, nir.c:1265-1310) and each
    /// `if` (its condition linked) before the nodes inside it, and the phi
    /// sources last (`fixup_phi_srcs`). So every list is in program order,
    /// whatever edits made the original's. Mesa compiles from a clone
    /// twice on panfrost (pan_shader.c:105, bifrost_compile.c:4379-4380);
    /// a pass that walks a use list sees this order there.
    pub fn clone_uses_order(&mut self) {
        let body = self.imp.body;
        let mut phis = AVec::new();
        self.relink_cf_list(body, &mut phis);
        for k in 0..phis.len() {
            let s = phis[k];
            self.use_unlink(s);
            self.use_link(s);
        }
    }

    fn relink_cf_list(&mut self, list: CfList, phis: &mut AVec<'a, SrcId>) {
        let mut c = list.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(b) => {
                    let mut i = self.block(b).first;
                    while !i.is_none() {
                        let is_phi = matches!(self.instr(i).kind, Kind::Phi);
                        let mut s = self.instr(i).first_src;
                        while !s.is_none() {
                            if self.srcs[s.ix()].linked() {
                                if is_phi {
                                    /* an arena push fails only out of scratch; the
                                     * phi source then keeps its place */
                                    let _ = phis.push(self.arena, s);
                                } else {
                                    self.use_unlink(s);
                                    self.use_link(s);
                                }
                            }
                            s = self.srcs[s.ix()].next_src;
                        }
                        i = self.instr(i).next;
                    }
                }
                CfKind::If { cond, then_list, else_list, .. } => {
                    self.use_unlink(cond);
                    self.use_link(cond);
                    self.relink_cf_list(then_list, phis);
                    self.relink_cf_list(else_list, phis);
                }
                CfKind::Loop { body, cont, .. } => {
                    self.relink_cf_list(body, phis);
                    self.relink_cf_list(cont, phis);
                }
            }
            c = self.cf(c).next;
        }
    }

    /// `nir_index_blocks` (nir.c:2176-2190): blocks in program order, the
    /// end block last.
    pub fn index_blocks(&mut self) {
        if self.imp.valid_metadata & metadata::BLOCK_INDEX != 0 {
            return;
        }
        let mut index = 0;
        self.index_cf_list(self.imp.body, &mut index);
        let end = self.imp.end_block;
        self.blocks[end.ix()].index = index;
        self.imp.valid_metadata |= metadata::BLOCK_INDEX;
    }

    fn index_cf_list(&mut self, l: CfList, index: &mut u32) {
        let mut c = l.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(b) => {
                    self.blocks[b.ix()].index = *index;
                    *index += 1;
                }
                CfKind::If { then_list, else_list, .. } => {
                    self.index_cf_list(then_list, index);
                    self.index_cf_list(else_list, index);
                }
                CfKind::Loop { body, cont, .. } => {
                    self.index_cf_list(body, index);
                    self.index_cf_list(cont, index);
                }
            }
            c = self.cf(c).next;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::*;

    /// An instruction made while a pass's numbers are in use reads 0, as
    /// one without a number does, and the table goes back whole.
    #[test]
    fn an_instruction_made_after_the_table_reads_0() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let (a, b) = (sh.instr_create(Kind::Undef).unwrap(), sh.instr_create(Kind::Undef).unwrap());
        let held = arena.used();
        let mut num = InstrNumbers::new(&sh).unwrap();
        num.set(b, 7);
        let late = sh.instr_create(Kind::Undef).unwrap();
        assert_eq!([a, b, late].map(|i| num.get(i)), [0, 7, 0]);
        num.release(&arena);
        assert_eq!(arena.used(), held);
    }
}
