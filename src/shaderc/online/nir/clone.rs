// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Red Hat
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_clone.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.c (nir_rematerialize_deref_in_use_blocks)
// Upstream-Copyright: Copyright (C) 2015 Red Hat (nir_clone.c)
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_from_ssa.c,
//    nir_phi_builder.c, nir_deref.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Copies of instructions and of control-flow lists: `nir_instr_clone`,
//! `nir_cf_list_clone_and_reinsert` with its remap table, and the deref
//! rematerialization the loop passes call (`nir_rematerialize_deref_in_use_blocks`).
//!
//! Mesa clones a list into a free-standing list and then reinserts it at a
//! cursor ([`Shader::cf_reinsert`], which stitches its first and last
//! blocks to the blocks around the cursor). This port builds the copy at
//! the cursor directly: the instructions are made and inserted in the same
//! order, the `if` conditions and the sources linked at the same moments,
//! and the phi sources fixed up last in Mesa's order (`fixup_phi_srcs`:
//! the newest first), so the use lists and the control flow come out as
//! Mesa's. A block of the source list maps to the block its copy's
//! instructions end up in (Mesa's first copied block is stitched into the
//! block before the cursor, which takes its place as a predecessor). An
//! `if` or a loop inserted after it splits that block, and which half
//! keeps the id depends on the cursor, so the block is mapped again then
//! ([`Shader::map_block_before`]): a copied loop's phis read from it.

use super::super::MaliError;
use super::{BlockId, CfId, CfKind, CfList, Cursor, DefId, InstrId, Kind, Parent, PassError, Shader, SrcId};
use crate::shaderc::online::arena::AVec;

type R<T> = Result<T, PassError>;

fn oos<E>(_: E) -> MaliError {
    MaliError::OutOfScratch
}

/// The remap table of a clone (`clone_state::remap_table`): the copy of
/// each def and block cloned so far, kept across calls that share it.
pub struct Remap<'a> {
    defs: AVec<'a, DefId>,
    blocks: AVec<'a, BlockId>,
}

impl<'a> Remap<'a> {
    pub fn new() -> Remap<'a> {
        Remap { defs: AVec::new(), blocks: AVec::new() }
    }

    /// `remap_local` of a def: its copy, or itself (`allow_remap_fallback`).
    pub fn def(&self, d: DefId) -> DefId {
        match self.defs.as_slice().get(d.ix()) {
            Some(&n) if !n.is_none() => n,
            _ => d,
        }
    }

    /// `remap_local` of a block.
    pub fn block(&self, b: BlockId) -> BlockId {
        match self.blocks.as_slice().get(b.ix()) {
            Some(&n) if !n.is_none() => n,
            _ => b,
        }
    }

    fn add_def(&mut self, sh: &Shader<'_, 'a>, new: DefId, old: DefId) -> R<()> {
        while self.defs.len() <= old.ix() {
            self.defs.push(sh.arena, DefId::NONE).map_err(oos)?;
        }
        self.defs.as_mut_slice()[old.ix()] = new;
        Ok(())
    }

    fn add_block(&mut self, sh: &Shader<'_, 'a>, new: BlockId, old: BlockId) -> R<()> {
        while self.blocks.len() <= old.ix() {
            self.blocks.push(sh.arena, BlockId::NONE).map_err(oos)?;
        }
        self.blocks.as_mut_slice()[old.ix()] = new;
        Ok(())
    }
}

impl Default for Remap<'_> {
    fn default() -> Self {
        Remap::new()
    }
}

impl<'a> Shader<'_, 'a> {
    /// `clone_instr` (nir_clone.c:509-546) of anything but a phi: a new
    /// instruction with the same fields, its sources the remapped defs (not
    /// linked until it is inserted), its def a new one of the same size.
    /// A jump's targets are set again when it is inserted.
    pub fn instr_clone(&mut self, i: InstrId, remap: Option<&mut Remap<'a>>) -> R<InstrId> {
        let kind = match self.instr(i).kind {
            Kind::Phi => return Err(MaliError::Defect(super::super::Defect::IrIndex).into()),
            Kind::LoadConst { .. } => {
                let vals = self.arena.alloc_copy(self.const_values(i)).map_err(oos)?;
                let first = self.consts.len() as u32;
                for &v in vals.iter() {
                    self.consts.push(self.arena, v).map_err(oos)?;
                }
                Kind::LoadConst { first }
            }
            Kind::Tex(n) => {
                let t = *self.tex(n);
                let m = self.texs.len() as u32;
                self.texs.push(self.arena, t).map_err(oos)?;
                Kind::Tex(m)
            }
            Kind::Jump { kind, .. } => Kind::Jump { kind, target: BlockId::NONE, else_target: BlockId::NONE },
            /* the clone's own slots, with the values */
            Kind::Intrinsic { op, num_components, name, .. } => {
                let vals = self.arena.alloc_copy(self.const_indices(i)).map_err(oos)?;
                let const_index = self.const_indices_create(op, vals)?;
                Kind::Intrinsic { op, num_components, const_index, name }
            }
            k => k,
        };
        let n = self.instr_create(kind)?;
        let mut s = self.instr(i).first_src;
        while !s.is_none() {
            let src = self.src(s);
            let def = match &remap {
                Some(r) => r.def(src.def),
                None => src.def,
            };
            let ns = self.src_append(n, def, src.swizzle)?;
            self.set_src_tex_type(ns, src.tex_src_type)?;
            s = src.next_src;
        }
        let d = self.instr(i).def;
        if !d.is_none() {
            let (comps, bits) = (self.def(d).comps, self.def(d).bits);
            let nd = self.def_create(n, comps, bits)?;
            self.instrs[n.ix()].def = nd;
            if let Some(r) = remap {
                r.add_def(self, nd, d)?;
            }
        }
        Ok(n)
    }

    /// `nir_cf_list_clone_and_reinsert` (nir_control_flow.h:150-158,
    /// nir_clone.c:561-705) of an extracted list at `cursor`; returns the
    /// cursor after the copy.
    pub fn cf_list_clone_and_reinsert(&mut self, list: CfList, cursor: Cursor, remap: &mut Remap<'a>) -> R<Cursor> {
        Ok(self.cf_list_clone_and_reinsert_last(list, cursor, remap)?.0)
    }

    /// [`Shader::cf_list_clone_and_reinsert`], with the copy of the list's
    /// last `if` or loop (the node before its last block, `NONE` when it
    /// has none), which `nir_opt_loop_unroll` reads off the cloned list.
    pub fn cf_list_clone_and_reinsert_last(
        &mut self,
        list: CfList,
        cursor: Cursor,
        remap: &mut Remap<'a>,
    ) -> R<(Cursor, CfId)> {
        if list.first.is_none() {
            return Ok((cursor, CfId::NONE));
        }
        let mut phi_srcs: AVec<'a, SrcId> = AVec::new();
        let mut last_node = CfId::NONE;
        let end = self.clone_cf_list_at(list, cursor, remap, &mut phi_srcs, &mut last_node)?;
        /* fixup_phi_srcs (:659-673): the stashed sources newest first */
        while let Some(s) = phi_srcs.pop() {
            let (pred, def) = (self.src(s).pred, self.src(s).def);
            self.set_src_pred(s, remap.block(pred))?;
            self.srcs[s.ix()].def = remap.def(def);
            self.use_link(s);
        }
        Ok((end, last_node))
    }

    /// `clone_cf_list` (:634-657) at a cursor.
    fn clone_cf_list_at(
        &mut self,
        list: CfList,
        mut cursor: Cursor,
        remap: &mut Remap<'a>,
        phi_srcs: &mut AVec<'a, SrcId>,
        last_node: &mut CfId,
    ) -> R<Cursor> {
        let mut c = list.first;
        while !c.is_none() {
            match self.cf(c).kind {
                CfKind::Block(b) => cursor = self.clone_block_at(b, cursor, remap, phi_srcs)?,
                CfKind::If { cond, then_list, else_list, control } => {
                    /* clone_if (:597-611) */
                    let nif = self.if_create(remap.def(self.src(cond).def))?;
                    if let CfKind::If { control: ref mut k, .. } = self.cfs[nif.ix()].kind {
                        *k = control;
                    }
                    self.cf_node_insert(cursor, nif)?;
                    self.map_block_before(c, nif, remap)?;
                    let mut inner = CfId::NONE;
                    let ib = self.if_blocks(nif);
                    self.clone_cf_list_at(then_list, Cursor::BeforeBlock(ib.first_then), remap, phi_srcs, &mut inner)?;
                    let ib = self.if_blocks(nif);
                    self.clone_cf_list_at(else_list, Cursor::BeforeBlock(ib.first_else), remap, phi_srcs, &mut inner)?;
                    cursor = self.after_cf_node(nif);
                    *last_node = nif;
                }
                CfKind::Loop { body, cont, control, do_while, partially_unrolled, .. } => {
                    /* clone_loop (:613-632) */
                    if !cont.first.is_none() {
                        return Err(PassError::Refused { pass: "nir_cf_list_clone", shape: "a continue construct" });
                    }
                    let lp = self.loop_create()?;
                    if let CfKind::Loop {
                        control: ref mut k,
                        do_while: ref mut dw,
                        partially_unrolled: ref mut pu,
                        ..
                    } = self.cfs[lp.ix()].kind
                    {
                        *k = control;
                        *dw = do_while;
                        *pu = partially_unrolled;
                    }
                    self.cf_node_insert(cursor, lp)?;
                    self.map_block_before(c, lp, remap)?;
                    let CfKind::Loop { body: nbody, .. } = self.cf(lp).kind else { unreachable!("a loop") };
                    let at = self.before_cf_list(nbody);
                    let mut inner = CfId::NONE;
                    self.clone_cf_list_at(body, at, remap, phi_srcs, &mut inner)?;
                    cursor = self.after_cf_node(lp);
                    *last_node = lp;
                }
            }
            c = self.cf(c).next;
        }
        Ok(cursor)
    }

    /// The block before the source list's node `old` maps to the block
    /// before its copy `new`.
    fn map_block_before(&mut self, old: CfId, new: CfId, remap: &mut Remap<'a>) -> R<()> {
        match (self.cf(self.cf(old).prev).kind, self.cf(self.cf(new).prev).kind) {
            (CfKind::Block(b), CfKind::Block(n)) => remap.add_block(self, n, b),
            _ => Err(MaliError::Defect(super::super::Defect::IrIndex).into()),
        }
    }

    /// `clone_block` (:561-592) at a cursor: the block maps to the block
    /// the cursor is in.
    fn clone_block_at(
        &mut self,
        b: BlockId,
        mut cursor: Cursor,
        remap: &mut Remap<'a>,
        phi_srcs: &mut AVec<'a, SrcId>,
    ) -> R<Cursor> {
        let nblk = match cursor {
            Cursor::BeforeBlock(x) | Cursor::AfterBlock(x) => x,
            Cursor::BeforeInstr(i) | Cursor::AfterInstr(i) => self.instr(i).block,
        };
        remap.add_block(self, nblk, b)?;
        let mut i = self.block(b).first;
        while !i.is_none() {
            if matches!(self.instr(i).kind, Kind::Phi) {
                /* clone_phi (:435-467): inserted first, then its sources
                 * (unlinked, stashed for the fix-up) */
                let d = self.instr(i).def;
                let nphi = self.phi_create(self.def(d).comps, self.def(d).bits)?;
                self.instr_insert(cursor, nphi)?;
                let nd = self.instr(nphi).def;
                remap.add_def(self, nd, d)?;
                let mut s = self.instr(i).first_src;
                while !s.is_none() {
                    let src = self.src(s);
                    let ns = self.src_append(nphi, src.def, src.swizzle)?;
                    self.set_src_pred(ns, src.pred)?;
                    phi_srcs.push(self.arena, ns).map_err(oos)?;
                    s = src.next_src;
                }
                cursor = Cursor::AfterInstr(nphi);
            } else {
                let n = self.instr_clone(i, Some(remap))?;
                self.instr_insert(cursor, n)?;
                cursor = Cursor::AfterInstr(n);
            }
            i = self.instr(i).next;
        }
        Ok(cursor)
    }

    /// `nir_src_get_block` (nir.c:1653-1662): an `if` condition's block
    /// before the `if`, a phi source's predecessor, else the reader's.
    pub fn src_get_block(&self, s: SrcId) -> BlockId {
        match self.src_parent(s) {
            Parent::If(c) => self.cf_tree_last(self.cf(c).prev),
            Parent::Instr(i) if matches!(self.instr(i).kind, Kind::Phi) => self.src(s).pred,
            Parent::Instr(i) => self.instr(i).block,
        }
    }

    /// `nir_deref_instr_remove_if_unused` (nir_deref.c:107-122).
    pub fn deref_instr_remove_if_unused(&mut self, mut d: InstrId) -> bool {
        let mut progress = false;
        loop {
            let def = self.instr(d).def;
            if !self.def_is_unused(def) {
                break;
            }
            self.instr_remove(d);
            progress = true;
            let Kind::Deref(dr) = self.instr(d).kind else { break };
            if dr.deref_type == super::DerefType::Var {
                break;
            }
            let parent = self.src_def(self.instr_src(d, 0));
            d = self.def_instr(parent);
            if !matches!(self.instr(d).kind, Kind::Deref(_)) {
                break;
            }
        }
        progress
    }

    /// `rematerialize_deref_in_block` (nir_deref.c:788-810): a copy of the
    /// deref (and its parents) at the cursor unless it is in `block`.
    fn rematerialize_deref_in_block(&mut self, d: InstrId, block: BlockId, cursor: &mut Cursor) -> R<InstrId> {
        if self.instr(d).block == block {
            return Ok(d);
        }
        let n = self.instr_clone(d, None)?;
        if let Kind::Deref(dr) = self.instr(d).kind {
            if dr.deref_type != super::DerefType::Var {
                let parent = self.def_instr(self.src_def(self.instr_src(d, 0)));
                if matches!(self.instr(parent).kind, Kind::Deref(_)) {
                    let np = self.rematerialize_deref_in_block(parent, block, cursor)?;
                    let pd = self.instr(np).def;
                    let first = self.instr(n).first_src;
                    self.src_rewrite(first, pd);
                }
            }
        }
        self.instr_insert(*cursor, n)?;
        *cursor = Cursor::AfterInstr(n);
        Ok(n)
    }

    /// `nir_rematerialize_deref_in_use_blocks` (nir_deref.c:831-848): each
    /// use outside the deref's block reads a copy made before it.
    pub fn rematerialize_deref_in_use_blocks(&mut self, d: InstrId) -> R<bool> {
        if self.deref_instr_remove_if_unused(d) {
            return Ok(true);
        }
        let mut progress = false;
        let def = self.instr(d).def;
        let mut u = self.first_use(def);
        while !u.is_none() {
            let next = self.next_use(u);
            let block = self.src_get_block(u);
            let mut cursor = self.before_src(u);
            /* rematerialize_deref_src (:812-829) */
            let used = self.def_instr(self.src_def(u));
            let nd = self.rematerialize_deref_in_block(used, block, &mut cursor)?;
            if nd != used {
                let ndef = self.instr(nd).def;
                self.src_rewrite(u, ndef);
                self.deref_instr_remove_if_unused(used);
                progress = true;
            }
            u = next;
        }
        Ok(progress)
    }

    /// `nir_rematerialize_derefs_in_use_blocks_impl` (nir_deref.c:850-
    /// 880): every deref is copied into the blocks that use it.
    pub fn rematerialize_derefs_in_use_blocks_impl(&mut self) -> R<bool> {
        let mut progress = false;
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block_first_instr(b);
            while !i.is_none() {
                let next = self.instr_next(i);
                if matches!(self.instr(i).kind, Kind::Deref(_)) {
                    progress |= self.rematerialize_deref_in_use_blocks(i)?;
                }
                i = next;
            }
            b = self.block_cf_tree_next(b);
        }
        Ok(progress)
    }

    /// The loop a cf node of kind loop is, as its fields.
    pub fn loop_flags_mut(&mut self, lp: CfId) -> Option<(&mut u8, &mut bool, &mut bool)> {
        match self.cfs[lp.ix()].kind {
            CfKind::Loop { ref mut control, ref mut do_while, ref mut partially_unrolled, .. } => {
                Some((control, do_while, partially_unrolled))
            }
            _ => None,
        }
    }
}
