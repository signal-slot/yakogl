// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_dominance.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c, nir_dominance.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Dominance (nir_dominance.c).

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- dominance (nir_dominance.c) ----

    /// `nir_calc_dominance_impl` (nir_dominance.c:169-200): the immediate
    /// dominator of every block (Cooper, Harvey and Kennedy's iteration,
    /// `calc_dominance` :72-90 with `intersect` :54-70) and the pre- and
    /// post-order indices of the dominance tree (`calc_dfs_indices`
    /// :155-167), the children in block order (`calc_dom_children`). The
    /// block indices are made first. Computed on every call: the core's
    /// edits do not all keep `valid_metadata` up to date. The frontiers are
    /// not made (no pass here reads them yet).
    pub fn calc_dominance(&mut self) {
        self.imp.valid_metadata &= !metadata::BLOCK_INDEX;
        self.index_blocks();
        let start = self.start_block();
        let mut b = start;
        while !b.is_none() {
            let m = &mut self.blocks[b.ix()];
            m.idom = if b == start { b } else { BlockId::NONE };
            m.dom_pre = u32::MAX;
            m.dom_post = 0;
            b = self.block_cf_tree_next(b);
        }
        let mut progress = true;
        while progress {
            progress = false;
            let mut b = self.block_cf_tree_next(start);
            while !b.is_none() {
                let mut new_idom = BlockId::NONE;
                for k in 0..self.block(b).num_preds {
                    let pred = self.preds[(self.block(b).preds_at + k) as usize];
                    if self.block(pred).idom.is_none() {
                        continue;
                    }
                    new_idom = if new_idom.is_none() { pred } else { self.dom_intersect(pred, new_idom) };
                }
                if self.block(b).idom != new_idom {
                    self.blocks[b.ix()].idom = new_idom;
                    progress = true;
                }
                b = self.block_cf_tree_next(b);
            }
        }
        self.blocks[start.ix()].idom = BlockId::NONE;
        /* `calc_dom_children`: each block's children as a list held in the
         * two indices the walk below writes, of which it reads the links
         * first: a parent's `dom_pre` is its last child, a child's
         * `dom_post` the child before it ([`Shader::dom_dfs`]) */
        let mut b = self.block_cf_tree_next(start);
        while !b.is_none() {
            let parent = self.block(b).idom;
            if !parent.is_none() {
                self.blocks[b.ix()].dom_post = self.block(parent).dom_pre;
                self.blocks[parent.ix()].dom_pre = b.0;
            }
            b = self.block_cf_tree_next(b);
        }
        let mut index = 1;
        self.dom_dfs(start, &mut index);
        self.imp.valid_metadata |= metadata::DOMINANCE;
    }

    /// `intersect` (nir_dominance.c:54-70): the blocks are indexed in
    /// reverse post-order, so the walk goes to the lower index.
    fn dom_intersect(&self, mut b1: BlockId, mut b2: BlockId) -> BlockId {
        while b1 != b2 {
            while self.block(b1).index > self.block(b2).index {
                b1 = self.block(b1).idom;
            }
            while self.block(b2).index > self.block(b1).index {
                b2 = self.block(b2).idom;
            }
        }
        b1
    }

    /// `calc_dfs_indices` (nir_dominance.c:155-167), the children in the
    /// order `calc_dom_children` gives them (block order): the list
    /// [`Shader::calc_dominance`] made from the last child back, turned
    /// round first.
    fn dom_dfs(&mut self, b: BlockId, index: &mut u32) {
        let mut last = BlockId(self.block(b).dom_pre);
        let mut c = BlockId::NONE;
        while !last.is_none() {
            let before = BlockId(core::mem::replace(&mut self.blocks[last.ix()].dom_post, c.0));
            c = last;
            last = before;
        }
        self.blocks[b.ix()].dom_pre = *index;
        *index += 1;
        while !c.is_none() {
            let next = BlockId(self.block(c).dom_post);
            self.dom_dfs(c, index);
            c = next;
        }
        self.blocks[b.ix()].dom_post = *index;
        *index += 1;
    }

    /// `nir_block_dominates` (nir_dominance.c:222-235), after
    /// [`Shader::calc_dominance`]: an unreachable block is dominated by
    /// none and dominates none.
    pub fn block_dominates(&self, parent: BlockId, child: BlockId) -> bool {
        let (p, c) = (self.block(parent), self.block(child));
        c.dom_pre >= p.dom_pre && c.dom_post <= p.dom_post
    }

    /// `nir_block_is_reachable` (nir.h:3518-3523), after
    /// [`Shader::calc_dominance`]: the dominance walk reached the block.
    pub fn block_is_reachable(&self, b: BlockId) -> bool {
        self.block(b).dom_post != 0
    }

    /// `nir_dominance_lca` (nir_dominance_lca.c:153-176), after
    /// [`Shader::calc_dominance`]: the closest block that dominates both;
    /// an unreachable or `NONE` block gives the other one when that is
    /// reachable, else `NONE`. Mesa answers with a range-minimum table;
    /// the least common ancestor is one block, so the port climbs the
    /// immediate dominators.
    pub fn dominance_lca(&self, b1: BlockId, b2: BlockId) -> BlockId {
        let reachable = |b: BlockId| !b.is_none() && self.block_is_reachable(b);
        if !reachable(b1) {
            return if reachable(b2) { b2 } else { BlockId::NONE };
        }
        if !reachable(b2) {
            return b1;
        }
        let mut a = b1;
        while !self.block_dominates(a, b2) {
            a = self.block(a).idom;
        }
        a
    }

    /// `nir_loop_has_back_edge` (nir.c:4029-4039): the header has a
    /// predecessor other than the block before the loop.
    pub fn loop_has_back_edge(&self, lp: CfId) -> bool {
        let CfKind::Loop { body, .. } = self.cf(lp).kind else { return false };
        let header = self.cf_tree_first(body.first);
        let CfKind::Block(preheader) = self.cf(self.cf(lp).prev).kind else { return true };
        let preds = self.block_preds(header);
        let has_preheader = preds.contains(&preheader);
        preds.len() - has_preheader as usize > 0
    }

    /// `nir_block_is_unreachable` (nir_dominance.c:237-247), after
    /// [`Shader::calc_dominance`].
    pub fn block_is_unreachable(&self, b: BlockId) -> bool {
        self.block(b).index > 0 && self.block(b).idom.is_none()
    }
}
