// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! [`Nir`]: blocks, dominance and dead control flow.

use super::*;

impl<'s> Nir<'s> {
    /// A new block dominated by `dom` (entered from it alone, or through
    /// an `if` it ends with); its index, after every block so far.
    pub(in super::super) fn new_block(&mut self, dom: u8) -> Result<u8, MaliError> {
        if self.nblocks as usize >= MAX_BLOCKS {
            return Err(MaliError::BlockTableFull);
        }
        let b = self.nblocks;
        self.dom[b as usize] = dom;
        self.nblocks += 1;
        Ok(b)
    }

    /// Adds the `if` `region` to the table, as the region closed after
    /// every one so far (its [`IfRegion::seq`] is set here). A table that is full refuses:
    /// asked here, where the entry is taken, since an `if` closes after
    /// the ones nested in it, which take theirs while it is walked.
    pub(in super::super) fn push_if(&mut self, region: IfRegion) -> Result<(), MaliError> {
        let slot = self.ifs.get_mut(self.nifs).ok_or(MaliError::BlockTableFull)?;
        *slot = IfRegion { seq: self.nseq, ..region };
        self.nseq += 1;
        self.nifs += 1;
        Ok(())
    }

    /// Block `a` dominates block `b`: it is `b` or on `b`'s dominator chain.
    pub fn dominates(&self, a: u8, b: u8) -> bool {
        let mut x = b;
        loop {
            if x == a {
                return true;
            }
            if x == 0 {
                return false;
            }
            x = self.dom[x as usize];
        }
    }

    /// The nearest block dominating both `a` and `b`.
    pub fn lca(&self, a: u8, b: u8) -> u8 {
        let mut x = a;
        while !self.dominates(x, b) {
            x = self.dom[x as usize];
        }
        x
    }

    /// The `if` regions still standing.
    pub fn live_ifs(&self) -> impl Iterator<Item = &IfRegion> + '_ {
        self.ifs[..self.nifs].iter().filter(|r| r.live)
    }

    /// Block `b` is inside region `r`: one of its sides' blocks.
    pub(super) fn inside(&self, r: &IfRegion, b: u8) -> bool {
        let mut x = b;
        loop {
            if x == r.then_first || x == r.else_first {
                return true;
            }
            if x == 0 || x == r.before {
                return false;
            }
            x = self.dom[x as usize];
        }
    }

    /// Block `from`'s nodes, dominator references and region references
    /// become block `into`'s (the blocks merge, `stitch_blocks`).
    pub(super) fn merge_block(&mut self, from: u8, into: u8) {
        for k in 0..self.n {
            if self.block[k] == from {
                self.block[k] = into;
            }
        }
        for d in self.dom.iter_mut() {
            if *d == from {
                *d = into;
            }
        }
        for r in self.ifs[..self.nifs].iter_mut() {
            for b in
                [&mut r.before, &mut r.then_first, &mut r.then_last, &mut r.else_first, &mut r.else_last, &mut r.after]
            {
                if *b == from {
                    *b = into;
                }
            }
        }
        for r in self.loops[..self.nloops].iter_mut() {
            for b in [&mut r.pre, &mut r.header, &mut r.latch, &mut r.exit] {
                if *b == from {
                    *b = into;
                }
            }
        }
    }

    /// Region `r`'s blocks hold a jump out of it: its then side ends in a
    /// `break`, or a side holds an `if` whose does. NIR keeps such an `if`
    /// (`nir_opt_dead_cf` keeps a block that ends in a jump; the jump is no
    /// instruction `nir_opt_peephole_select` may move, :255).
    pub(super) fn jumps(&self, r: &IfRegion) -> bool {
        r.brk.is_some() || self.live_ifs().any(|x| x.brk.is_some() && self.inside(r, x.before))
    }

    /// The `demote_if` nodes of the program, in order (nir_fs.rs).
    pub fn discards(&self) -> impl Iterator<Item = u16> + '_ {
        self.order[..self.len].iter().copied().filter(|&id| self.nodes[id as usize].kind == Kind::Discard)
    }

    /// `nir_opt_dead_cf` for an `if` whose sides hold no live node and whose
    /// phis are all dead (after [`dce`]): the region goes, its blocks
    /// become the block before it. The condition's nodes are then dead
    /// too (the next [`dce`]).
    pub fn dead_cf(&mut self) {
        for i in 0..self.nifs {
            let r = self.ifs[i];
            if !r.live || self.jumps(&r) {
                continue;
            }
            let dead = (0..self.len).all(|k| {
                let id = self.order[k];
                let b = self.block[id as usize];
                !(self.inside(&r, b) || b == r.after && self.nodes[id as usize].kind == Kind::Phi)
            });
            if !dead {
                continue;
            }
            self.ifs[i].live = false;
            for b in [r.then_first, r.then_last, r.else_first, r.else_last, r.after] {
                if b != r.before {
                    self.merge_block(b, r.before);
                }
            }
        }
    }
}
