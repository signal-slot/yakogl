// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_control_flow.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir_control_flow.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Moving and removing control flow (nir_control_flow.c): extracting,
//! reinserting and deleting a list of nodes.

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- moving control flow (nir_control_flow.c) ----

    /// `exec_node_remove` of a cf node: its list loses it.
    fn cf_unlink(&mut self, c: CfId) {
        let (prev, next) = (self.cf(c).prev, self.cf(c).next);
        if prev.is_none() || next.is_none() {
            /* one lookup: the list is found by its first node */
            let list = self.cf_list_of(c);
            if prev.is_none() {
                list.first = next;
            }
            if next.is_none() {
                list.last = prev;
            }
        }
        if !prev.is_none() {
            self.cfs[prev.ix()].next = next;
        }
        if !next.is_none() {
            self.cfs[next.ix()].prev = prev;
        }
        let n = &mut self.cfs[c.ix()];
        n.prev = CfId::NONE;
        n.next = CfId::NONE;
    }

    /// `stitch_blocks` (nir_control_flow.c:567-601): `after` goes, its
    /// instructions to the end of `before`, its successors to `before`
    /// (an `after` behind a jump must be empty and only leaves its
    /// successors). Returns the cursor between the two.
    fn stitch_blocks(&mut self, before: BlockId, after: BlockId) -> Result<Cursor, MaliError> {
        if self.block_ends_in_jump(before) {
            if !self.block(after).first.is_none() {
                return Err({ std::eprintln!("CFTRACE ControlFlow {}:{}", file!(), line!()); MaliError::ControlFlow });
            }
            for s in self.block(after).succ {
                if !s.is_none() {
                    self.remove_phi_src(s, after);
                }
            }
            self.unlink_block_successors(after);
            self.cf_unlink(self.block(after).cf);
            return Ok(Cursor::AfterBlock(before));
        }
        let last_before = self.block(before).last;
        self.move_successors(after, before)?;
        let mut i = self.block(after).first;
        while !i.is_none() {
            let n = self.instr(i).next;
            self.instr_append_to(before, i);
            i = n;
        }
        self.blocks[after.ix()].first = InstrId::NONE;
        self.blocks[after.ix()].last = InstrId::NONE;
        self.cf_unlink(self.block(after).cf);
        Ok(if last_before.is_none() { Cursor::BeforeBlock(before) } else { Cursor::AfterInstr(last_before) })
    }

    /// `nir_cf_extract` (nir_control_flow.c:697-757): the nodes between the
    /// two cursors leave the tree (their parent unset, the list returned;
    /// their blocks keep their links to each other), and the blocks around
    /// them are stitched. Returns the list and the cursor where it was.
    pub fn cf_extract(&mut self, begin: Cursor, end: Cursor) -> Result<(CfList, Cursor), MaliError> {
        let empty = CfList { first: CfId::NONE, last: CfId::NONE };
        if self.cursors_equal(begin, end) {
            return Ok((empty, begin));
        }
        let (block_before, mut block_begin) = self.split_block_cursor(begin)?;
        let end = match end {
            Cursor::AfterBlock(b) if b == block_before => Cursor::AfterBlock(block_begin),
            e => e,
        };
        let (block_end, block_after) = self.split_block_cursor(end)?;
        if block_begin == block_after {
            block_begin = block_end;
        }
        self.imp.valid_metadata = metadata::NONE;
        let (first, last) = (self.block(block_begin).cf, self.block(block_end).cf);
        let (mut c, mut prev) = (first, CfId::NONE);
        loop {
            let next = self.cf(c).next;
            self.cf_unlink(c);
            self.cfs[c.ix()].parent = CfId::NONE;
            if !prev.is_none() {
                self.cfs[prev.ix()].next = c;
                self.cfs[c.ix()].prev = prev;
            }
            if c == last {
                break;
            }
            prev = c;
            c = next;
        }
        let at = self.stitch_blocks(block_before, block_after)?;
        Ok((CfList { first, last }, at))
    }

    /// `nir_cf_reinsert` (nir_control_flow.c:814-841) of a list from
    /// [`Shader::cf_extract`] of this impl: its nodes go between the two
    /// halves of the block split at the cursor, and its first and last
    /// blocks are stitched to them. Returns the cursor at the end of the
    /// inserted code.
    pub fn cf_reinsert(&mut self, list: CfList, cursor: Cursor) -> Result<Cursor, MaliError> {
        if list.first.is_none() {
            return Ok(cursor);
        }
        let (before, after) = self.split_block_cursor(cursor)?;
        let parent = self.cf(self.block(before).cf).parent;
        let ac = self.block(after).cf;
        let mut c = list.first;
        while !c.is_none() {
            let next = self.cf(c).next;
            self.cfs[c.ix()].next = CfId::NONE;
            self.cfs[c.ix()].prev = CfId::NONE;
            self.cf_insert_before(ac, c);
            self.cfs[c.ix()].parent = parent;
            c = next;
        }
        let CfKind::Block(first) = self.cf(self.cf(self.block(before).cf).next).kind else {
            return Err({ std::eprintln!("CFTRACE ControlFlow {}:{}", file!(), line!()); MaliError::ControlFlow });
        };
        self.stitch_blocks(before, first)?;
        let CfKind::Block(last) = self.cf(self.cf(ac).prev).kind else {
            return Err({ std::eprintln!("CFTRACE ControlFlow {}:{}", file!(), line!()); MaliError::ControlFlow });
        };
        self.stitch_blocks(last, after)
    }

    /// `nir_cf_delete` (nir_control_flow.c:843-849) with `cleanup_cf_node`
    /// (:642-695): the instructions of an extracted list go; a def they
    /// leave used takes an `undef` made at the top of the impl
    /// (`replace_ssa_def_uses`, :628-640: one per def, used or not), an
    /// `if` condition leaves its def's uses, a jump its successors
    /// (`unlink_jump`, without the successors it has without a jump).
    pub fn cf_delete(&mut self, list: CfList) -> Result<(), MaliError> {
        let mut c = list.first;
        while !c.is_none() {
            let next = self.cf(c).next;
            self.cleanup_cf_node(c)?;
            c = next;
        }
        Ok(())
    }

    fn cleanup_cf_node(&mut self, c: CfId) -> Result<(), MaliError> {
        match self.cf(c).kind {
            CfKind::Block(b) => {
                let mut i = self.block(b).first;
                while !i.is_none() {
                    let next = self.instr(i).next;
                    if let Kind::Jump { .. } = self.instr(i).kind {
                        for s in self.block(b).succ {
                            if !s.is_none() {
                                self.remove_phi_src(s, b);
                            }
                        }
                        self.unlink_block_successors(b);
                    } else {
                        let d = self.instr(i).def;
                        if !d.is_none() {
                            let (comps, bits) = (self.def(d).comps, self.def(d).bits);
                            let u = self.undef_create(comps, bits)?;
                            let at = self.before_cf_list(self.imp.body);
                            self.instr_insert(at, u)?;
                            let ud = self.instr(u).def;
                            self.def_rewrite_uses(d, ud);
                        }
                        self.instr_remove(i);
                    }
                    i = next;
                }
            }
            CfKind::If { cond, then_list, else_list, .. } => {
                for l in [then_list, else_list] {
                    let mut k = l.first;
                    while !k.is_none() {
                        let next = self.cf(k).next;
                        self.cleanup_cf_node(k)?;
                        k = next;
                    }
                }
                if self.srcs[cond.ix()].linked {
                    self.use_unlink(cond);
                }
            }
            CfKind::Loop { body, cont, .. } => {
                for l in [body, cont] {
                    let mut k = l.first;
                    while !k.is_none() {
                        let next = self.cf(k).next;
                        self.cleanup_cf_node(k)?;
                        k = next;
                    }
                }
            }
        }
        Ok(())
    }

    /// `nir_cf_node_remove` (nir_control_flow.h:167-174): extract the node
    /// and delete it.
    pub fn cf_node_remove(&mut self, c: CfId) -> Result<(), MaliError> {
        let (begin, end) = (self.before_cf_node(c), self.after_cf_node(c));
        let (list, _) = self.cf_extract(begin, end)?;
        self.cf_delete(list)
    }
}
