// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_control_flow.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c, nir_control_flow.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Control-flow editing (nir_control_flow.c): `if`s and loops, splitting
//! blocks, successors and predecessors, jumps.

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    /// `nir_block_ends_in_jump`.
    pub(super) fn block_ends_in_jump(&self, b: BlockId) -> bool {
        let last = self.block(b).last;
        !last.is_none() && matches!(self.instr(last).kind, Kind::Jump { .. })
    }

    // ---- control-flow editing (nir_control_flow.c) ----

    /// `nir_if_create` (nir.c:756-776) with its condition (`nif->condition
    /// = nir_src_for_ssa(condition)`): an empty block in each list; the
    /// condition joins its def's use list when the `if` is inserted
    /// (`update_if_uses`).
    pub fn if_create(&mut self, condition: DefId) -> Result<CfId, MaliError> {
        let nif = CfId(self.cfs.len() as u32);
        let s = SrcId(self.srcs.len() as u32);
        self.srcs
            .push(
                self.arena,
                Src {
                    def: condition,
                    parent: Parent::If(nif),
                    prev_use: SrcId::NONE,
                    next_use: SrcId::NONE,
                    linked: false,
                    next_src: SrcId::NONE,
                    swizzle: IDENTITY,
                    pred: BlockId::NONE,
                    tex_src_type: TexSrcType::None,
                },
            )
            .map_err(oos)?;
        let empty = CfList { first: CfId::NONE, last: CfId::NONE };
        self.cfs
            .push(
                self.arena,
                Cf {
                    kind: CfKind::If { cond: s, then_list: empty, else_list: empty, control: 0 },
                    parent: CfId::NONE,
                    prev: CfId::NONE,
                    next: CfId::NONE,
                },
            )
            .map_err(oos)?;
        let then_block = self.block_create(nif)?;
        let else_block = self.block_create(nif)?;
        let (tc, ec) = (self.block(then_block).cf, self.block(else_block).cf);
        if let CfKind::If { ref mut then_list, ref mut else_list, .. } = self.cfs[nif.ix()].kind {
            *then_list = CfList { first: tc, last: tc };
            *else_list = CfList { first: ec, last: ec };
        }
        Ok(nif)
    }

    /// The list that holds `c`: the impl body, an `if` side or a loop part.
    pub(super) fn cf_list_of(&mut self, c: CfId) -> &mut CfList {
        let parent = self.cf(c).parent;
        if parent.is_none() {
            return &mut self.imp.body;
        }
        let mut first = c;
        while !self.cf(first).prev.is_none() {
            first = self.cf(first).prev;
        }
        match self.cfs[parent.ix()].kind {
            CfKind::If { ref mut then_list, ref mut else_list, .. } => {
                if then_list.first == first {
                    then_list
                } else {
                    else_list
                }
            }
            CfKind::Loop { ref mut body, ref mut cont, .. } => {
                if body.first == first {
                    body
                } else {
                    cont
                }
            }
            CfKind::Block(_) => unreachable!("a block is no parent"),
        }
    }

    /// `exec_node_insert_after(&before->node, &node->node)` in the cf tree,
    /// with `node`'s parent set to `before`'s.
    fn cf_insert_after(&mut self, before: CfId, node: CfId) {
        let next = self.cf(before).next;
        let parent = self.cf(before).parent;
        let n = &mut self.cfs[node.ix()];
        n.parent = parent;
        n.prev = before;
        n.next = next;
        self.cfs[before.ix()].next = node;
        if next.is_none() {
            self.cf_list_of(before).last = node;
        } else {
            self.cfs[next.ix()].prev = node;
        }
    }

    /// `exec_node_insert_node_before(&after->node, &node->node)`.
    pub(super) fn cf_insert_before(&mut self, after: CfId, node: CfId) {
        let prev = self.cf(after).prev;
        let parent = self.cf(after).parent;
        let n = &mut self.cfs[node.ix()];
        n.parent = parent;
        n.prev = prev;
        n.next = after;
        if prev.is_none() {
            /* The list's first node becomes `node`; find the list by
             * `after`, which is still linked as its first. */
            self.cf_list_of(after).first = node;
        } else {
            self.cfs[prev.ix()].next = node;
        }
        self.cfs[after.ix()].prev = node;
    }

    /// `link_blocks` (nir_control_flow.c:49-59).
    fn link_blocks(&mut self, pred: BlockId, succ1: BlockId, succ2: BlockId) -> Result<(), MaliError> {
        self.blocks[pred.ix()].succ = [succ1, succ2];
        if !succ1.is_none() {
            self.block_add_pred(succ1, pred)?;
        }
        if !succ2.is_none() {
            self.block_add_pred(succ2, pred)?;
        }
        Ok(())
    }

    /// `unlink_blocks` (:61-73).
    fn unlink_blocks(&mut self, pred: BlockId, succ: BlockId) {
        let p = &mut self.blocks[pred.ix()];
        if p.succ[0] == succ {
            p.succ[0] = p.succ[1];
            p.succ[1] = BlockId::NONE;
        } else {
            p.succ[1] = BlockId::NONE;
        }
        self.block_remove_pred(succ, pred);
    }

    /// `unlink_block_successors` (:75-82).
    pub(super) fn unlink_block_successors(&mut self, b: BlockId) {
        let [s0, s1] = self.block(b).succ;
        if !s1.is_none() {
            self.unlink_blocks(b, s1);
        }
        if !s0.is_none() {
            self.unlink_blocks(b, s0);
        }
    }

    /// `rewrite_phi_preds` (:200-211): in each phi of `b`, the first source
    /// from `old_pred` now comes from `new_pred`.
    fn rewrite_phi_preds(&mut self, b: BlockId, old_pred: BlockId, new_pred: BlockId) {
        let mut phi = self.block(b).first;
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let mut s = self.instr(phi).first_src;
            while !s.is_none() {
                if self.src(s).pred == old_pred {
                    self.srcs[s.ix()].pred = new_pred;
                    break;
                }
                s = self.src(s).next_src;
            }
            phi = self.instr(phi).next;
        }
    }

    /// `remove_phi_src` (:452-464): every source from `pred` leaves the
    /// phis of `b` (its use list, then the phi's list).
    pub(super) fn remove_phi_src(&mut self, b: BlockId, pred: BlockId) {
        let mut phi = self.block(b).first;
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let (mut prev, mut s) = (SrcId::NONE, self.instr(phi).first_src);
            while !s.is_none() {
                let next = self.src(s).next_src;
                if self.src(s).pred != pred {
                    prev = s;
                    s = next;
                    continue;
                }
                if self.src(s).linked {
                    self.use_unlink(s);
                }
                if prev.is_none() {
                    self.instrs[phi.ix()].first_src = next;
                } else {
                    self.srcs[prev.ix()].next_src = next;
                }
                if next.is_none() {
                    self.instrs[phi.ix()].last_src = prev;
                }
                self.instrs[phi.ix()].num_srcs -= 1;
                s = next;
            }
            phi = self.instr(phi).next;
        }
    }

    /// `move_successors` (:233-251): `source`'s successors become `dest`'s,
    /// their phis' sources from `source` now from `dest`.
    pub(super) fn move_successors(&mut self, source: BlockId, dest: BlockId) -> Result<(), MaliError> {
        let [s1, s2] = self.block(source).succ;
        for s in [s1, s2] {
            if !s.is_none() {
                self.unlink_blocks(source, s);
                self.rewrite_phi_preds(s, source, dest);
            }
        }
        self.unlink_block_successors(dest);
        self.link_blocks(dest, s1, s2)
    }

    /// `split_block_end` (:307-324) of a block that does not end in a jump:
    /// a new block after it takes its successors (`move_successors`). A
    /// block that ends in a jump would take the successors it has without
    /// one (`block_add_normal_succs`, :253-305), which is not ported: it is
    /// refused.
    fn split_block_end(&mut self, b: BlockId) -> Result<BlockId, MaliError> {
        if self.block_ends_in_jump(b) {
            return Err(MaliError::ControlFlow);
        }
        let parent = self.cf(self.block(b).cf).parent;
        let new = self.block_create(parent)?;
        let (bc, nc) = (self.block(b).cf, self.block(new).cf);
        self.cf_insert_after(bc, nc);
        self.move_successors(b, new)?;
        Ok(new)
    }

    /// `split_block_beginning` (:179-198): a new empty block before `b`
    /// takes its predecessors (`replace_pred_succs`, :147-171) and its
    /// phis, which keep their sources.
    fn split_block_beginning(&mut self, b: BlockId) -> Result<BlockId, MaliError> {
        let parent = self.cf(self.block(b).cf).parent;
        let new = self.block_create(parent)?;
        let (bc, nc) = (self.block(b).cf, self.block(new).cf);
        self.cf_insert_before(bc, nc);
        let n = self.block(b).num_preds;
        for k in 0..n {
            let pred = self.preds[(self.block(b).preds_at + k) as usize];
            let p = &mut self.blocks[pred.ix()];
            if p.succ[0] == b {
                p.succ[0] = new;
            } else {
                p.succ[1] = new;
            }
            self.block_add_pred(new, pred)?;
        }
        self.blocks[b.ix()].num_preds = 0;
        /* nir_foreach_phi_safe: exec_node_remove, then
         * exec_list_push_tail on the new block */
        loop {
            let phi = self.block(b).first;
            if phi.is_none() || !matches!(self.instr(phi).kind, Kind::Phi) {
                break;
            }
            let next = self.instr(phi).next;
            self.blocks[b.ix()].first = next;
            if next.is_none() {
                self.blocks[b.ix()].last = InstrId::NONE;
            } else {
                self.instrs[next.ix()].prev = InstrId::NONE;
            }
            let last = self.block(new).last;
            {
                let c = &mut self.instrs[phi.ix()];
                c.block = new;
                c.prev = last;
                c.next = InstrId::NONE;
            }
            if last.is_none() {
                self.blocks[new.ix()].first = phi;
            } else {
                self.instrs[last.ix()].next = phi;
            }
            self.blocks[new.ix()].last = phi;
        }
        Ok(new)
    }

    /// `split_block_before_instr` (:326-343): the instructions before
    /// `i` move to a new block in front.
    fn split_block_before_instr(&mut self, i: InstrId) -> Result<BlockId, MaliError> {
        if matches!(self.instr(i).kind, Kind::Phi) {
            return Err(MaliError::ControlFlow);
        }
        let block = self.instr(i).block;
        let new = self.split_block_beginning(block)?;
        let mut cur = self.block(block).first;
        while cur != i {
            let next = self.instr(cur).next;
            /* exec_node_remove, then exec_list_push_tail on the new block */
            self.blocks[block.ix()].first = next;
            self.instrs[next.ix()].prev = InstrId::NONE;
            let last = self.block(new).last;
            {
                let c = &mut self.instrs[cur.ix()];
                c.block = new;
                c.prev = last;
                c.next = InstrId::NONE;
            }
            if last.is_none() {
                self.blocks[new.ix()].first = cur;
            } else {
                self.instrs[last.ix()].next = cur;
            }
            self.blocks[new.ix()].last = cur;
            cur = next;
        }
        Ok(new)
    }

    /// `split_block_cursor` (:351-397).
    pub(super) fn split_block_cursor(&mut self, cursor: Cursor) -> Result<(BlockId, BlockId), MaliError> {
        Ok(match cursor {
            Cursor::BeforeBlock(b) => (self.split_block_beginning(b)?, b),
            Cursor::AfterBlock(b) => (b, self.split_block_end(b)?),
            Cursor::BeforeInstr(i) => {
                let after = self.instr(i).block;
                (self.split_block_before_instr(i)?, after)
            }
            Cursor::AfterInstr(i) => {
                let block = self.instr(i).block;
                let next = self.instr_next(i);
                if next.is_none() {
                    (block, self.split_block_end(block)?)
                } else {
                    (self.split_block_before_instr(next)?, block)
                }
            }
        })
    }

    /// `nir_cf_node_insert` (:603-627) of an `if` made by
    /// [`Shader::if_create`] or a loop made by [`Shader::loop_create`]:
    /// split the block at the cursor, link an `if`'s condition
    /// (`update_if_uses`, :546-557), put the node between the two halves
    /// and link the blocks (`insert_non_block`, :399-408, with
    /// `link_block_to_non_block` :112-145 and `link_non_block_to_block`
    /// :84-110: the block before enters the `if`'s two sides or the loop's
    /// header; the `if`'s sides that do not end in a jump enter the block
    /// after; a loop links nothing to the block after, its `break`s do).
    /// Inserting a block is not ported and refused.
    pub fn cf_node_insert(&mut self, cursor: Cursor, node: CfId) -> Result<(), MaliError> {
        let is_if = match self.cf(node).kind {
            CfKind::If { .. } => true,
            CfKind::Loop { .. } => false,
            CfKind::Block(_) => return Err(MaliError::ControlFlow),
        };
        let (before, after) = self.split_block_cursor(cursor)?;
        if let CfKind::If { cond, .. } = self.cf(node).kind {
            self.use_link(cond);
        }
        let bc = self.block(before).cf;
        self.cf_insert_after(bc, node);
        if is_if {
            let ib = self.if_blocks(node);
            if !self.block_ends_in_jump(before) {
                self.unlink_block_successors(before);
                self.link_blocks(before, ib.first_then, ib.first_else)?;
            }
            for last in [ib.last_then, ib.last_else] {
                if !self.block_ends_in_jump(last) {
                    self.unlink_block_successors(last);
                    self.link_blocks(last, after, BlockId::NONE)?;
                }
            }
        } else if !self.block_ends_in_jump(before) {
            let header = self.cf_tree_first(node);
            self.unlink_block_successors(before);
            self.link_blocks(before, header, BlockId::NONE)?;
        }
        Ok(())
    }

    /// `exec_node_remove` then `exec_list_push_tail` into `b` (with
    /// `instr->block = b`): the instruction goes to the end of another
    /// block, its sources unchanged in their use lists.
    pub fn instr_push_tail(&mut self, b: BlockId, i: InstrId) {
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
        self.instr_append_to(b, i);
    }

    /// Moves an instruction already out of its block's list to the end of
    /// `b`, its sources unchanged.
    pub(super) fn instr_append_to(&mut self, b: BlockId, i: InstrId) {
        let last = self.block(b).last;
        {
            let ins = &mut self.instrs[i.ix()];
            ins.block = b;
            ins.prev = last;
            ins.next = InstrId::NONE;
        }
        if last.is_none() {
            self.blocks[b.ix()].first = i;
        } else {
            self.instrs[last.ix()].next = i;
        }
        self.blocks[b.ix()].last = i;
    }

    /// `nir_loop_create` (nir.c:778-799): a loop of one empty body block
    /// that is its own successor and predecessor, no continue construct;
    /// assumed divergent until proven otherwise.
    pub fn loop_create(&mut self) -> Result<CfId, MaliError> {
        let lp = CfId(self.cfs.len() as u32);
        let empty = CfList { first: CfId::NONE, last: CfId::NONE };
        self.cfs
            .push(
                self.arena,
                Cf {
                    kind: CfKind::Loop {
                        body: empty,
                        cont: empty,
                        control: 0,
                        divergent_continue: true,
                        divergent_break: true,
                        do_while: false,
                        partially_unrolled: false,
                    },
                    parent: CfId::NONE,
                    prev: CfId::NONE,
                    next: CfId::NONE,
                },
            )
            .map_err(oos)?;
        let body = self.block_create(lp)?;
        let bc = self.block(body).cf;
        if let CfKind::Loop { body: ref mut l, .. } = self.cfs[lp.ix()].kind {
            *l = CfList { first: bc, last: bc };
        }
        self.blocks[body.ix()].succ[0] = body;
        self.block_add_pred(body, body)?;
        Ok(lp)
    }

    /// `nir_loop_add_continue_construct` (nir_control_flow.c:420-435) of
    /// the loop `lp` whose body ends in a jump, after the body is built:
    /// its continue list, one empty block, which glsl_to_nir fills
    /// (glsl_to_nir.cpp:796-797). Such a block has no predecessor (no
    /// `continue` reaches it, no block falls into it), and
    /// [`Shader::loop_delete_continue_construct`] deletes it before any
    /// pass reads the CFG (nir_lower_continue_constructs.c:280-282), so its
    /// edge to the header (`link_blocks(cont, header)`, and the header's
    /// predecessor from it) is not made.
    pub fn loop_add_continue_construct(&mut self, lp: CfId) -> Result<BlockId, MaliError> {
        let CfKind::Loop { cont, .. } = self.cf(lp).kind else { return Err(MaliError::ControlFlow) };
        if !cont.first.is_none() {
            return Err(MaliError::ControlFlow);
        }
        let b = self.block_create(lp)?;
        let bc = self.block(b).cf;
        if let CfKind::Loop { cont: ref mut l, .. } = self.cfs[lp.ix()].kind {
            *l = CfList { first: bc, last: bc };
        }
        Ok(b)
    }

    /// The continue construct of [`Shader::loop_add_continue_construct`]
    /// deleted: `nir_cf_list_extract` and `nir_cf_delete` of its list (an
    /// `undef` at the top of the impl for each def of its instructions,
    /// [`Shader::cf_delete`]), then `nir_loop_remove_continue_construct`
    /// (nir_control_flow.c:438-450).
    pub fn loop_delete_continue_construct(&mut self, lp: CfId) -> Result<(), MaliError> {
        let CfKind::Loop { cont, .. } = self.cf(lp).kind else { return Err(MaliError::ControlFlow) };
        self.cf_delete(cont)?;
        if let CfKind::Loop { cont: ref mut l, .. } = self.cfs[lp.ix()].kind {
            *l = CfList { first: CfId::NONE, last: CfId::NONE };
        }
        self.imp.valid_metadata = metadata::NONE;
        Ok(())
    }

    /// `nearest_loop` (:410-418): the innermost loop around `c`.
    fn nearest_loop(&self, mut c: CfId) -> Option<CfId> {
        while !c.is_none() {
            if let CfKind::Loop { .. } = self.cf(c).kind {
                return Some(c);
            }
            c = self.cf(c).parent;
        }
        None
    }

    /// `nir_handle_add_jump` (:467-517), after a jump became block `b`'s
    /// last instruction: `b` leaves its successors (and their phis), then
    /// enters the jump's target: the end block for a `return`, `halt` or
    /// `abort`, the block after the innermost loop for a `break`. A
    /// `continue` enters the loop's continue construct, which the core does
    /// not make (`nir_loop_add_continue_construct`), and a `goto` its
    /// target, which the core does not set: both are refused.
    pub(super) fn handle_add_jump(&mut self, b: BlockId) -> Result<(), MaliError> {
        let Kind::Jump { kind, .. } = self.instr(self.block(b).last).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let target = match kind {
            JumpKind::Return | JumpKind::Halt | JumpKind::Abort => self.imp.end_block,
            JumpKind::Break => {
                let lp = self.nearest_loop(self.block(b).cf).ok_or(MaliError::ControlFlow)?;
                match self.cf(self.cf(lp).next).kind {
                    CfKind::Block(after) => after,
                    _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
                }
            }
            JumpKind::Continue | JumpKind::Goto | JumpKind::GotoIf => return Err(MaliError::ControlFlow),
        };
        for s in self.block(b).succ {
            if !s.is_none() {
                self.remove_phi_src(s, b);
            }
        }
        self.unlink_block_successors(b);
        self.metadata_preserve(metadata::NONE);
        self.link_blocks(b, target, BlockId::NONE)
    }

    /// `nir_handle_remove_jump` (nir_control_flow.c:519-538): the block
    /// leaves its successors (and their phis) and takes the ones it has
    /// without a jump. Out of scratch, the undef phi sources of
    /// `block_add_normal_succs` are not made; that cannot happen in a pass
    /// whose scratch held the jump.
    pub(super) fn handle_remove_jump(&mut self, b: BlockId) {
        for s in self.block(b).succ {
            if !s.is_none() {
                self.remove_phi_src(s, b);
            }
        }
        self.unlink_block_successors(b);
        let _ = self.block_add_normal_succs(b);
        self.metadata_preserve(metadata::NONE);
    }

    /// `block_add_normal_succs` (nir_control_flow.c:253-305): the
    /// successors of a block that does not end in a jump, with undef phi
    /// sources for it there (`nir_insert_phi_undef`, :212-225).
    fn block_add_normal_succs(&mut self, b: BlockId) -> Result<(), MaliError> {
        let c = self.block(b).cf;
        let next = self.cf(c).next;
        let parent = self.cf(c).parent;
        if next.is_none() {
            if parent.is_none() {
                let end = self.imp.end_block;
                return self.link_blocks(b, end, BlockId::NONE);
            }
            let target = match self.cf(parent).kind {
                CfKind::If { .. } => match self.cf(self.cf(parent).next).kind {
                    CfKind::Block(n) => n,
                    _ => return Err(MaliError::ControlFlow),
                },
                CfKind::Loop { body, .. } => self.cf_tree_first(body.first),
                CfKind::Block(_) => return Err(MaliError::ControlFlow),
            };
            self.link_blocks(b, target, BlockId::NONE)?;
            return self.insert_phi_undef(target, b);
        }
        match self.cf(next).kind {
            CfKind::If { .. } => {
                let ib = self.if_blocks(next);
                self.link_blocks(b, ib.first_then, ib.first_else)?;
                self.insert_phi_undef(ib.first_then, b)?;
                self.insert_phi_undef(ib.first_else, b)
            }
            CfKind::Loop { .. } => {
                let first = self.cf_tree_first(next);
                self.link_blocks(b, first, BlockId::NONE)?;
                self.insert_phi_undef(first, b)
            }
            CfKind::Block(_) => Ok(()),
        }
    }

    /// `nir_insert_phi_undef` (nir_control_flow.c:212-225): each phi of
    /// `b` reads an undef (made at the top of the impl) from `pred`.
    fn insert_phi_undef(&mut self, b: BlockId, pred: BlockId) -> Result<(), MaliError> {
        let mut phi = self.block(b).first;
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let (comps, bits) = (self.def(self.instr(phi).def).comps, self.def(self.instr(phi).def).bits);
            let u = self.undef_create(comps, bits)?;
            let at = self.before_cf_list(self.imp.body);
            self.instr_insert(at, u)?;
            let ud = self.instr(u).def;
            self.phi_add_src(phi, pred, ud)?;
            phi = self.instr(phi).next;
        }
        Ok(())
    }
}
