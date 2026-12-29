// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_control_flow.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c, nir_control_flow.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Inserting, removing and moving instructions, and the metadata a pass
//! keeps (`nir_progress`).

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- insertion and removal ----

    /// `nir_instr_insert` (nir.c:1265-1310): link the sources in source
    /// order at their defs' tails, number the def, then put the
    /// instruction in the block's list. A jump goes only into an empty
    /// block or after its block's last instruction, and then links the
    /// block to its target (`nir_handle_add_jump`); nothing goes after a
    /// jump. Mesa asserts these; here they are refused
    /// ([`MaliError::ControlFlow`]).
    pub fn instr_insert(&mut self, cursor: Cursor, i: InstrId) -> Result<(), MaliError> {
        if self.instr(i).linked {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        }
        let jump = matches!(self.instr(i).kind, Kind::Jump { .. });
        let is_jump = |sh: &Self, k: InstrId| !k.is_none() && matches!(sh.instr(k).kind, Kind::Jump { .. });
        let legal = match cursor {
            Cursor::BeforeBlock(b) => !jump || self.block(b).first.is_none(),
            Cursor::AfterBlock(b) => !is_jump(self, self.block(b).last),
            Cursor::BeforeInstr(_) => !jump,
            Cursor::AfterInstr(c) => !is_jump(self, c) && (!jump || self.instr(c).next.is_none()),
        };
        if !legal {
            return Err(MaliError::ControlFlow);
        }
        let block = match cursor {
            Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) => b,
            Cursor::BeforeInstr(c) | Cursor::AfterInstr(c) => self.instr(c).block,
        };
        self.instrs[i.ix()].block = block;
        self.add_defs_uses(i);
        let (prev, next) = match cursor {
            Cursor::BeforeBlock(b) => (InstrId::NONE, self.block(b).first),
            Cursor::AfterBlock(b) => (self.block(b).last, InstrId::NONE),
            Cursor::BeforeInstr(c) => (self.instr(c).prev, c),
            Cursor::AfterInstr(c) => (c, self.instr(c).next),
        };
        {
            let ins = &mut self.instrs[i.ix()];
            ins.prev = prev;
            ins.next = next;
            ins.linked = true;
        }
        if prev.is_none() {
            self.blocks[block.ix()].first = i;
        } else {
            self.instrs[prev.ix()].next = i;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = i;
        } else {
            self.instrs[next.ix()].prev = i;
        }
        if jump {
            self.handle_add_jump(block)?;
        }
        self.imp.valid_metadata &= !metadata::INSTR_INDEX;
        Ok(())
    }

    /// `add_defs_uses` (nir.c:1258-1262).
    fn add_defs_uses(&mut self, i: InstrId) {
        let mut s = self.instr(i).first_src;
        while !s.is_none() {
            /* `i` is the parent already (`src_append`) */
            debug_assert!(self.srcs[s.ix()].parent() == Parent::Instr(i));
            self.use_link(s);
            s = self.srcs[s.ix()].next_src;
        }
        let d = self.instr(i).def;
        if !d.is_none() && self.def(d).index == u32::MAX {
            self.defs[d.ix()].index = self.imp.ssa_alloc;
            self.imp.ssa_alloc += 1;
            self.imp.valid_metadata &= !metadata::LIVE_DEFS;
        }
    }

    /// `nir_instr_remove` (nir.c:1363-1376): unlink the sources and take
    /// the instruction out of its block's list. Its def keeps its index
    /// and its uses (the caller rewrites them first, as in Mesa). A jump's
    /// block takes the successors it has without one
    /// (`nir_handle_remove_jump`, nir_control_flow.c:532-538).
    pub fn instr_remove(&mut self, i: InstrId) {
        debug_assert!(self.instr(i).linked);
        if !self.instr(i).linked {
            return;
        }
        let mut s = self.instr(i).first_src;
        while !s.is_none() {
            if self.srcs[s.ix()].linked() {
                self.use_unlink(s);
            }
            s = self.srcs[s.ix()].next_src;
        }
        let Instr { block, prev, next, .. } = *self.instr(i);
        if prev.is_none() {
            self.blocks[block.ix()].first = next;
        } else {
            self.instrs[prev.ix()].next = next;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = prev;
        } else {
            self.instrs[next.ix()].prev = prev;
        }
        let ins = &mut self.instrs[i.ix()];
        ins.prev = InstrId::NONE;
        ins.next = InstrId::NONE;
        ins.linked = false;
        if matches!(self.instr(i).kind, Kind::Jump { .. }) {
            self.handle_remove_jump(block);
        }
    }

    /// `nir_instr_move` (nir.c:1312-1342): remove and insert again, so the
    /// sources go to their lists' tails; false when the cursor is already
    /// at the instruction.
    pub fn instr_move(&mut self, cursor: Cursor, i: InstrId) -> Result<bool, MaliError> {
        let same = match cursor {
            Cursor::BeforeInstr(c) => c == i || self.instr_prev(c) == i,
            Cursor::AfterInstr(c) => c == i || self.instr_next(c) == i,
            Cursor::BeforeBlock(b) => self.instr(i).block == b && self.instr_prev(i).is_none(),
            Cursor::AfterBlock(b) => self.instr(i).block == b && self.instr_next(i).is_none(),
        };
        if same {
            return Ok(false);
        }
        self.instr_remove(i);
        self.instr_insert(cursor, i)?;
        Ok(true)
    }

    /// `exec_node_remove` and `exec_node_insert_node_before` (or
    /// `exec_list_push_tail`) on the instruction list alone: the
    /// instruction moves within its block and its sources stay where they
    /// are in their use lists. `nir_opt_move` moves this way
    /// (nir_opt_move.c:96-114), not by `nir_instr_move`. The cursor is
    /// before an instruction or after the block, in the same block.
    pub fn exec_node_move(&mut self, cursor: Cursor, i: InstrId) -> Result<(), MaliError> {
        let block = self.instr(i).block;
        let (prev, next) = match cursor {
            Cursor::BeforeInstr(c) if self.instr(c).block == block && c != i => (self.instr(c).prev, c),
            Cursor::AfterBlock(b) if b == block => (self.block(b).last, InstrId::NONE),
            _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
        };
        if prev == i {
            return Ok(());
        }
        let Instr { prev: old_prev, next: old_next, .. } = *self.instr(i);
        if old_prev.is_none() {
            self.blocks[block.ix()].first = old_next;
        } else {
            self.instrs[old_prev.ix()].next = old_next;
        }
        if old_next.is_none() {
            self.blocks[block.ix()].last = old_prev;
        } else {
            self.instrs[old_next.ix()].prev = old_prev;
        }
        /* The neighbours again, now that `i` is out of the list. */
        let (prev, next) = match cursor {
            Cursor::BeforeInstr(c) => (self.instr(c).prev, c),
            _ => (self.block(block).last, next),
        };
        self.instrs[i.ix()].prev = prev;
        self.instrs[i.ix()].next = next;
        if prev.is_none() {
            self.blocks[block.ix()].first = i;
        } else {
            self.instrs[prev.ix()].next = i;
        }
        if next.is_none() {
            self.blocks[block.ix()].last = i;
        } else {
            self.instrs[next.ix()].prev = i;
        }
        Ok(())
    }

    // ---- blocks ----

    /// `nir_metadata_preserve` (what `nir_progress(true, impl, preserved)`
    /// does): keep only the `preserved` metadata.
    pub fn metadata_preserve(&mut self, preserved: u32) {
        self.imp.valid_metadata &= preserved;
    }

    /// `nir_progress` (nir_metadata.c:72-96): on progress keep only the
    /// `preserved` metadata, else keep all; returns `progress`.
    pub fn progress(&mut self, progress: bool, preserved: u32) -> bool {
        if progress {
            self.metadata_preserve(preserved);
        }
        progress
    }
}
