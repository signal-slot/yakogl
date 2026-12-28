// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_inline_helpers.h
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Walking the shader: an instruction's sources, the instruction list of a
//! block, cursors (nir.h) and the blocks of the control-flow tree.

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- the instruction list ----

    /// `nir_foreach_src` order: the instruction's sources.
    pub fn instr_srcs(&self, i: InstrId) -> SrcIter<'_, 'r, 'a> {
        SrcIter { sh: self, next: self.instr(i).first_src }
    }

    /// The source after `s` of the same instruction (`nir_foreach_src`
    /// order), for a walk that edits the sources it passes.
    pub fn instr_srcs_after(&self, s: SrcId) -> Option<SrcId> {
        let n = self.srcs[s.ix()].next_src;
        (!n.is_none()).then_some(n)
    }

    pub fn instr_num_srcs(&self, i: InstrId) -> u32 {
        self.instr(i).num_srcs as u32
    }

    /// Source `n` of an ALU, intrinsic, deref or texture instruction (their
    /// sources are made together, so they are consecutive).
    pub fn instr_src(&self, i: InstrId, n: u32) -> SrcId {
        debug_assert!(n < self.instr(i).num_srcs as u32 && !matches!(self.instr(i).kind, Kind::Phi));
        SrcId(self.instr(i).first_src.0 + n)
    }

    /// `nir_instr_next`.
    pub fn instr_next(&self, i: InstrId) -> InstrId {
        self.instr(i).next
    }

    /// `nir_instr_prev`.
    pub fn instr_prev(&self, i: InstrId) -> InstrId {
        self.instr(i).prev
    }

    pub fn block_first_instr(&self, b: BlockId) -> InstrId {
        self.block(b).first
    }

    pub fn block_last_instr(&self, b: BlockId) -> InstrId {
        self.block(b).last
    }

    /// `nir_foreach_instr`.
    pub fn block_instrs(&self, b: BlockId) -> InstrIter<'_, 'r, 'a> {
        InstrIter { sh: self, next: self.block(b).first }
    }

    /// The impl's start block, the first node of its body.
    pub fn start_block(&self) -> BlockId {
        match self.cf(self.imp.body.first).kind {
            CfKind::Block(b) => b,
            _ => BlockId::NONE,
        }
    }

    // ---- cursors (nir.h) ----

    /// `nir_before_cf_node`.
    pub fn before_cf_node(&self, c: CfId) -> Cursor {
        match self.cf(c).kind {
            CfKind::Block(b) => Cursor::BeforeBlock(b),
            _ => match self.cf(self.cf(c).prev).kind {
                CfKind::Block(b) => Cursor::AfterBlock(b),
                _ => unreachable!("a non-block cf node follows a block"),
            },
        }
    }

    /// `nir_after_cf_node`.
    pub fn after_cf_node(&self, c: CfId) -> Cursor {
        match self.cf(c).kind {
            CfKind::Block(b) => Cursor::AfterBlock(b),
            _ => match self.cf(self.cf(c).next).kind {
                CfKind::Block(b) => Cursor::BeforeBlock(b),
                _ => unreachable!("a non-block cf node is followed by a block"),
            },
        }
    }

    /// `nir_before_cf_list`.
    pub fn before_cf_list(&self, l: CfList) -> Cursor {
        self.before_cf_node(l.first)
    }

    /// `nir_after_cf_list`.
    pub fn after_cf_list(&self, l: CfList) -> Cursor {
        self.after_cf_node(l.last)
    }

    /// `nir_before_impl`.
    pub fn before_impl(&self) -> Cursor {
        self.before_cf_list(self.imp.body)
    }

    /// `nir_after_impl`.
    pub fn after_impl(&self) -> Cursor {
        self.after_cf_list(self.imp.body)
    }

    /// `reduce_cursor` (nir.c:1176-1218): after rather than before, and the
    /// block rather than its first or last instruction.
    fn reduce_cursor(&self, c: Cursor) -> Cursor {
        match c {
            Cursor::BeforeBlock(b) if self.block(b).first.is_none() => Cursor::AfterBlock(b),
            Cursor::BeforeBlock(_) | Cursor::AfterBlock(_) => c,
            Cursor::BeforeInstr(i) => match self.instr_prev(i) {
                p if p.is_none() => self.reduce_cursor(Cursor::BeforeBlock(self.instr(i).block)),
                p => self.reduce_cursor(Cursor::AfterInstr(p)),
            },
            Cursor::AfterInstr(i) if self.instr_next(i).is_none() => Cursor::AfterBlock(self.instr(i).block),
            Cursor::AfterInstr(_) => c,
        }
    }

    /// `nir_cursors_equal` (nir.c:1220-1228).
    pub fn cursors_equal(&self, a: Cursor, b: Cursor) -> bool {
        self.reduce_cursor(a) == self.reduce_cursor(b)
    }

    /// `nir_cf_node_cf_tree_first`: the first block in a cf node.
    pub fn cf_tree_first(&self, c: CfId) -> BlockId {
        match self.cf(c).kind {
            CfKind::Block(b) => b,
            CfKind::If { then_list, .. } => self.cf_tree_first(then_list.first),
            CfKind::Loop { body, .. } => self.cf_tree_first(body.first),
        }
    }

    /// `nir_cf_node_cf_tree_last`: the last block in a cf node.
    pub fn cf_tree_last(&self, c: CfId) -> BlockId {
        match self.cf(c).kind {
            CfKind::Block(b) => b,
            CfKind::If { else_list, .. } => self.cf_tree_last(else_list.last),
            CfKind::Loop { body, cont, .. } => {
                self.cf_tree_last(if cont.last.is_none() { body.last } else { cont.last })
            }
        }
    }

    /// `nir_block_cf_tree_next` (nir.c:1948-1992): the next block in
    /// program order (`nir_foreach_block`), `NONE` after the last one; the
    /// end block is not in the walk.
    pub fn block_cf_tree_next(&self, b: BlockId) -> BlockId {
        let c = self.block(b).cf;
        let next = self.cf(c).next;
        if !next.is_none() {
            return self.cf_tree_first(next);
        }
        let parent = self.cf(c).parent;
        if parent.is_none() {
            return BlockId::NONE;
        }
        if b == self.cf_tree_last(parent) {
            return match self.cf(self.cf(parent).next).kind {
                CfKind::Block(n) => n,
                _ => BlockId::NONE,
            };
        }
        match self.cf(parent).kind {
            CfKind::If { else_list, .. } => self.cf_tree_first(else_list.first),
            CfKind::Loop { cont, .. } => self.cf_tree_first(cont.first),
            CfKind::Block(_) => BlockId::NONE,
        }
    }

    /// `nir_if_first_then_block` and the like: the blocks at the ends of
    /// an `if`'s two lists.
    pub fn if_blocks(&self, nif: CfId) -> IfBlocks {
        let CfKind::If { then_list, else_list, .. } = self.cf(nif).kind else {
            return IfBlocks {
                first_then: BlockId::NONE,
                last_then: BlockId::NONE,
                first_else: BlockId::NONE,
                last_else: BlockId::NONE,
            };
        };
        IfBlocks {
            first_then: self.cf_tree_first(then_list.first),
            last_then: self.cf_tree_last(then_list.last),
            first_else: self.cf_tree_first(else_list.first),
            last_else: self.cf_tree_last(else_list.last),
        }
    }
}
