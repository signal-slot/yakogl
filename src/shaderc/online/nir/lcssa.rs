// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Thomas Helland
// SPDX-FileCopyrightText: 2019 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_to_lcssa.c
// Upstream-Copyright: Copyright (C) 2015 Thomas Helland and Copyright (C) 2019 Valve Corporation
//    (nir_to_lcssa.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_convert_loop_to_lcssa`: every def of a loop used after it is read
//! there through a phi at the block after the loop (a "loop-closed" phi),
//! so the loop passes can move or copy the loop. A deref is rematerialized
//! in the blocks that use it instead, and a constant moves before the loop.

use super::{BlockId, CfId, CfKind, Cursor, DefId, InstrId, Kind, Parent, PassError, Shader, SrcId};
use crate::shaderc::online::arena::AVec;

type R<T> = Result<T, PassError>;

/// The blocks around a loop, by index (`setup_loop_state`).
#[derive(Clone, Copy)]
struct Around {
    before_block: BlockId,
    before: u32,
    after_block: BlockId,
    after: u32,
}

impl<'a> Shader<'_, 'a> {
    /// The blocks inside a cf node, in program order
    /// (`nir_foreach_block_in_cf_node`).
    pub fn blocks_in_cf_node(&self, c: CfId) -> R<AVec<'a, BlockId>> {
        let mut out = AVec::new();
        let last = self.cf_tree_last(c);
        let mut b = self.cf_tree_first(c);
        loop {
            out.push(self.arena, b).map_err(|_| super::super::MaliError::OutOfScratch)?;
            if b == last {
                break;
            }
            b = self.block_cf_tree_next(b);
        }
        Ok(out)
    }

    /// `is_use_inside_loop` (nir_to_lcssa.c:73-87) and
    /// `is_if_use_inside_loop` (:57-71), by block index.
    fn use_inside_loop(&self, u: SrcId, a: Around) -> bool {
        let block = match self.src_parent(u) {
            Parent::If(c) => self.cf_tree_last(self.cf(c).prev),
            Parent::Instr(i) => self.instr(i).block,
        };
        let n = self.block(block).index;
        n > a.before && n < a.after
    }

    /// `convert_loop_exit_for_ssa` (:198-292) with `skip_invariants` off.
    fn convert_loop_exit_for_ssa(&mut self, d: DefId, a: Around) -> R<()> {
        let is_after_phi = |sh: &Self, u: SrcId| match sh.src_parent(u) {
            Parent::Instr(i) => matches!(sh.instr(i).kind, Kind::Phi) && sh.instr(i).block == a.after_block,
            Parent::If(_) => false,
        };
        let all_inside = self.foreach_use_including_if(d).all(|u| is_after_phi(self, u) || self.use_inside_loop(u, a));
        if all_inside {
            return Ok(());
        }
        let i = self.def_instr(d);
        match self.instr(i).kind {
            Kind::Deref(_) => {
                self.rematerialize_deref_in_use_blocks(i)?;
                return Ok(());
            }
            Kind::LoadConst { .. } => {
                /* the constant goes before the loop */
                self.instr_move(Cursor::AfterBlock(a.before_block), i)?;
                return Ok(());
            }
            _ => {}
        }
        let (comps, bits) = (self.def(d).comps, self.def(d).bits);
        let phi = self.phi_create(comps, bits)?;
        let n = self.block_preds(a.after_block).len();
        for k in 0..n {
            let pred = self.block_preds(a.after_block)[k];
            self.phi_add_src(phi, pred, d)?;
        }
        self.instr_insert(Cursor::BeforeBlock(a.after_block), phi)?;
        let dest = self.instr(phi).def;
        let mut u = self.first_use(d);
        while !u.is_none() {
            let next = self.next_use(u);
            if !is_after_phi(self, u) && !self.use_inside_loop(u, a) {
                self.src_rewrite(u, dest);
            }
            u = next;
        }
        Ok(())
    }

    /// `convert_block_to_lcssa` (:302-322): the block's instructions from
    /// the last, going on from where a moved or removed one was.
    fn convert_block_to_lcssa(&mut self, block: BlockId, a: Around) -> R<()> {
        let mut i = self.block_last_instr(block);
        while !i.is_none() {
            let next = self.instr_next(i);
            let d = self.instr(i).def;
            if !d.is_none() {
                self.convert_loop_exit_for_ssa(d, a)?;
            }
            let if_removed: InstrId = if next.is_none() { self.block_last_instr(block) } else { self.instr_prev(next) };
            i = if if_removed != i { if_removed } else { self.instr_prev(i) };
        }
        Ok(())
    }

    /// `nir_convert_loop_to_lcssa` (:381-399).
    pub fn convert_loop_to_lcssa(&mut self, lp: CfId) -> R<()> {
        self.imp.valid_metadata &= !super::metadata::BLOCK_INDEX;
        self.index_blocks();
        let before = self.cf_tree_last(self.cf(lp).prev);
        let CfKind::Block(after_block) = self.cf(self.cf(lp).next).kind else { unreachable!("a block after a loop") };
        let a = Around {
            before_block: before,
            before: self.block(before).index,
            after_block,
            after: self.block(after_block).index,
        };
        let blocks = self.blocks_in_cf_node(lp)?;
        for k in (0..blocks.len()).rev() {
            self.convert_block_to_lcssa(blocks[k], a)?;
        }
        Ok(())
    }
}
