// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! What an instruction reads (nir.c) and the shapes of control flow a
//! pass accepts.

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- what an instruction reads (nir.c) ----

    /// `nir_ssa_alu_instr_src_components` (nir.c:3277-3284): the lanes an
    /// ALU instruction reads of source `n`.
    pub fn ssa_alu_instr_src_components(&self, alu: InstrId, n: u32) -> u32 {
        let Kind::Alu { op, .. } = self.instr(alu).kind else { return 0 };
        match op.info().input_sizes[n as usize] {
            0 => self.def(self.instr(alu).def).comps as u32,
            size => size as u32,
        }
    }

    /// `nir_alu_instr_src_read_mask` (nir.c:3264-3275): the components of
    /// source `n`'s def that the used lanes read.
    pub fn alu_instr_src_read_mask(&self, alu: InstrId, n: u32) -> u32 {
        let swz = self.src(self.instr_src(alu, n)).swizzle;
        (0..self.ssa_alu_instr_src_components(alu, n) as usize).fold(0, |m, c| m | 1 << swz[c])
    }

    /// `nir_src_components_read` (nir.c:1837-1857) of an instruction's
    /// source: an ALU source's read mask, a store's write mask for the
    /// stored value (`get_store_value`, :1825-1835), else every component.
    pub fn src_components_read(&self, s: SrcId) -> u32 {
        let Parent::Instr(user) = self.src_parent(s) else { return 1 };
        let d = self.src_def(s);
        let full = (1u32 << self.def(d).comps) - 1;
        match self.instr(user).kind {
            Kind::Alu { .. } => {
                let n = self.instr_srcs(user).position(|x| x == s).unwrap_or(0) as u32;
                self.alu_instr_src_read_mask(user, n)
            }
            Kind::Intrinsic { op, .. } => match self.index(user, NirIndex::WriteMask) {
                Some(wrmask) => {
                    let value = if op == NirIntrinsic::StoreDeref { 1 } else { 0 };
                    if d == self.src_def(self.instr_src(user, value)) {
                        wrmask as u32
                    } else {
                        full
                    }
                }
                None => full,
            },
            _ => full,
        }
    }

    /// `nir_def_components_read` (nir.c:1859-1872): the components of `d`
    /// any use reads; an `if` reads the first.
    pub fn def_components_read(&self, d: DefId) -> u32 {
        let full = (1u32 << self.def(d).comps) - 1;
        let mut mask = 0;
        for s in self.foreach_use_including_if(d) {
            mask |= if self.src_is_if(s) { 1 } else { self.src_components_read(s) };
            if mask == full {
                return mask;
            }
        }
        mask
    }

    /// `nir_instr_free_and_dce` (nir.c:1412-1500): remove `i`, then every
    /// instruction whose defs that leaves unused (an intrinsic without
    /// `CAN_ELIMINATE` stays). Mesa removes them from a worklist; the order
    /// of the removals changes nothing a later pass reads, since removing a
    /// use does not reorder the others.
    pub fn instr_free_and_dce(&mut self, i: InstrId) {
        self.instr_remove(i);
        let n = self.instr_num_srcs(i);
        for k in 0..n {
            let d = self.src_def(self.instr_src(i, k));
            /* A def read twice is visited once. */
            if (0..k).any(|m| self.src_def(self.instr_src(i, m)) == d) {
                continue;
            }
            let di = self.def_instr(d);
            if !self.def_is_unused(d) {
                continue;
            }
            if let Kind::Intrinsic { op, .. } = self.instr(di).kind {
                if op.info().flags & intrinsics::flags::CAN_ELIMINATE == 0 {
                    continue;
                }
            }
            self.instr_free_and_dce(di);
        }
    }

    /// The impl's one block: a pass ported on step 1's shape
    /// (docs/notes/mali-shader-nir.md, section 2.3) refuses more blocks by
    /// name until it walks control flow (milestone M4).
    pub fn one_block(&self, pass: &'static str) -> Result<BlockId, PassError> {
        let body = self.imp.body;
        match self.cf(body.first).kind {
            CfKind::Block(b) if body.first == body.last => Ok(b),
            _ => Err(PassError::Refused { pass, shape: "control flow (more than one block)" }),
        }
    }

    /// The control flow `pan_nir_lower_vs_outputs` gives a vertex shader
    /// until its IDVS variants drop it (pan_nir_lower_vs_outputs.c:
    /// 316-340): the body's nodes are blocks and `if`s whose then and
    /// else lists are one block each, no loop, no `if` inside another.
    /// A pass ported on this shape walks the blocks in program order and
    /// takes dominance from [`Shader::flat_block_dominates`]; any other
    /// control flow is refused by name until milestone M4.
    pub fn flat_ifs(&self, pass: &'static str) -> Result<(), PassError> {
        let mut c = self.imp.body.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(_) => {}
                CfKind::If { then_list, else_list, .. } => {
                    for l in [then_list, else_list] {
                        if l.first != l.last || !matches!(self.cf(l.first).kind, CfKind::Block(_)) {
                            return Err(PassError::Refused { pass, shape: "an if with control flow inside" });
                        }
                    }
                }
                CfKind::Loop { .. } => return Err(PassError::Refused { pass, shape: "a loop" }),
            }
            c = self.cf(c).next;
        }
        Ok(())
    }

    /// `nir_block_dominates` on the shape of [`Shader::flat_ifs`], the
    /// block indices valid ([`Shader::index_blocks`]): a block dominates
    /// itself, and a block of the function body every block after it; a
    /// block inside an `if` dominates no other.
    pub fn flat_block_dominates(&self, a: BlockId, b: BlockId) -> bool {
        a == b || (self.cf(self.block(a).cf).parent.is_none() && self.block(a).index < self.block(b).index)
    }

    /// `nir_src_get_block` (nir.c:1653-1662): an instruction source's
    /// block, a phi source's predecessor, or for an `if` condition the
    /// block before the `if`.
    pub fn src_block(&self, s: SrcId) -> BlockId {
        match self.src(s).parent {
            Parent::Instr(i) if matches!(self.instr(i).kind, Kind::Phi) => self.src(s).pred,
            Parent::Instr(i) => self.instr(i).block,
            Parent::If(c) => match self.cf(self.cf(c).prev).kind {
                CfKind::Block(p) => p,
                _ => BlockId::NONE,
            },
        }
    }

    /// `nir_block_get_following_if`: the `if` right after a block.
    pub fn block_following_if(&self, b: BlockId) -> CfId {
        let next = self.cf(self.block(b).cf).next;
        if !next.is_none() && matches!(self.cf(next).kind, CfKind::If { .. }) {
            next
        } else {
            CfId::NONE
        }
    }

    /// Whether a block is inside an `if` (not in the function body).
    pub fn block_in_if(&self, b: BlockId) -> bool {
        !self.cf(self.block(b).cf).parent.is_none()
    }
}
