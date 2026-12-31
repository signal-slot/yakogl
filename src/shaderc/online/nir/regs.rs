// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2016 Intel Corporation
// SPDX-FileCopyrightText: 2023 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_from_ssa.c (nir_lower_phis_to_regs_block,
//    nir_lower_ssa_defs_to_regs_block)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_reg_intrinsics_to_ssa.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_phi_builder.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h (nir_decl_reg, nir_load_reg, nir_store_reg)
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_from_ssa.c,
//    nir_phi_builder.c, nir_deref.c)
// Upstream-Copyright: Copyright 2014 Intel Corporation and Copyright 2023 Valve Corporation
//    (nir_lower_reg_intrinsics_to_ssa.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Registers within one pass: the loop passes (`nir_opt_loop`,
//! `nir_opt_if`'s loop peeling, `nir_opt_loop_unroll`) lower the phis of
//! the blocks they move to `decl_reg` / `load_reg` / `store_reg`
//! intrinsics, edit the control flow, then build SSA again with
//! `nir_lower_reg_intrinsics_to_ssa_impl`, which places the phis the new
//! control flow needs (`nir_phi_builder`). No register outlives the pass,
//! so the printer never sees one.

use super::super::MaliError;
use super::{
    intrinsics::NirIntrinsic, metadata, BlockId, Cursor, DefId, InstrId, Kind, NirIndex, Parent, PassError, Shader,
    SrcId,
};
use crate::shaderc::online::arena::AVec;

type R<T> = Result<T, PassError>;

fn oos<E>(_: E) -> MaliError {
    MaliError::OutOfScratch
}

impl<'a> Shader<'_, 'a> {
    /// `nir_after_block_before_jump` (nir.h:4617-4626).
    pub fn after_block_before_jump(&self, b: BlockId) -> Cursor {
        let l = self.block_last_instr(b);
        if !l.is_none() && matches!(self.instr(l).kind, Kind::Jump { .. }) {
            Cursor::BeforeInstr(l)
        } else {
            Cursor::AfterBlock(b)
        }
    }

    /// `nir_before_block_after_phis` (nir.h:4607-4615).
    pub fn before_block_after_phis(&self, b: BlockId) -> Cursor {
        let mut last_phi = InstrId::NONE;
        let mut i = self.block_first_instr(b);
        while !i.is_none() && matches!(self.instr(i).kind, Kind::Phi) {
            last_phi = i;
            i = self.instr_next(i);
        }
        if last_phi.is_none() {
            Cursor::BeforeBlock(b)
        } else {
            Cursor::AfterInstr(last_phi)
        }
    }

    /// `nir_after_phis` (nir.h:4675-4683).
    pub fn after_phis(&self, b: BlockId) -> Cursor {
        for i in self.block_instrs(b) {
            if !matches!(self.instr(i).kind, Kind::Phi) {
                return Cursor::BeforeInstr(i);
            }
        }
        Cursor::AfterBlock(b)
    }

    /// `nir_after_instr_and_phis` (nir.h:4685-4692).
    pub fn after_instr_and_phis(&self, i: InstrId) -> Cursor {
        if matches!(self.instr(i).kind, Kind::Phi) {
            self.after_phis(self.instr(i).block)
        } else {
            Cursor::AfterInstr(i)
        }
    }

    /// `nir_phi_get_src_from_block` (nir.h:3013-3023): the source of `phi`
    /// from `pred` (Mesa asserts there is one).
    pub fn phi_get_src_from_block(&self, phi: InstrId, pred: BlockId) -> Option<SrcId> {
        self.instr_srcs(phi).find(|&s| self.src_pred(s) == pred)
    }

    /// `nir_before_src` (nir.h:4628-4655): an `if` condition after the
    /// block before the `if`, a phi source at the end of its predecessor
    /// (before a jump), else before the reader.
    pub fn before_src(&self, s: SrcId) -> Cursor {
        match self.src_parent(s) {
            Parent::If(_) => Cursor::AfterBlock(self.src_block(s)),
            Parent::Instr(i) if matches!(self.instr(i).kind, Kind::Phi) => {
                self.after_block_before_jump(self.src_pred(s))
            }
            Parent::Instr(i) => Cursor::BeforeInstr(i),
        }
    }

    /// The block a def's instruction is in (`nir_def_block`).
    pub fn def_block(&self, d: DefId) -> BlockId {
        self.instr(self.def_instr(d)).block
    }

    /// `nir_decl_reg` (nir_builder.h:2140-2156) of `num_array_elems` 0,
    /// divergent, at the top of the impl (`nir_builder_instr_insert_at_top`).
    pub fn decl_reg(&mut self, comps: u8, bits: u8) -> R<DefId> {
        let i = self.intrinsic_create(NirIntrinsic::DeclReg, 0, &[], Some((1, 32)))?;
        self.set_index(i, NirIndex::NumComponents, comps as i32);
        self.set_index(i, NirIndex::NumArrayElems, 0);
        self.set_index(i, NirIndex::BitSize, bits as i32);
        self.set_index(i, NirIndex::Divergent, 1);
        let top = self.before_impl();
        self.instr_insert(top, i)?;
        Ok(self.instr(i).def)
    }

    /// The components and bit size a `decl_reg` declares.
    fn reg_shape(&self, reg: DefId) -> (u8, u8) {
        let decl = self.def_instr(reg);
        let comps = self.index(decl, NirIndex::NumComponents).unwrap_or(0) as u8;
        let bits = self.index(decl, NirIndex::BitSize).unwrap_or(0) as u8;
        (comps, bits)
    }

    /// `nir_load_reg` (nir_builder.h:2158-2170) at `at`.
    pub fn load_reg(&mut self, at: Cursor, reg: DefId) -> R<DefId> {
        let (comps, bits) = self.reg_shape(reg);
        let i = self.intrinsic_create(NirIntrinsic::LoadReg, comps, &[reg], Some((comps, bits)))?;
        self.instr_insert(at, i)?;
        Ok(self.instr(i).def)
    }

    /// `nir_store_reg` (nir_builder.h:2172-2184) at `at`: every component
    /// written (`nir_build_store_reg`'s default write mask).
    pub fn store_reg(&mut self, at: Cursor, value: DefId, reg: DefId) -> R<()> {
        let comps = self.def(value).comps;
        let i = self.intrinsic_create(NirIntrinsic::StoreReg, comps, &[value, reg], None)?;
        self.set_index(i, NirIndex::WriteMask, (1i32 << comps) - 1);
        self.instr_insert(at, i)?;
        Ok(())
    }

    fn is_reg_intrinsic(&self, i: InstrId, op: NirIntrinsic) -> bool {
        matches!(self.instr(i).kind, Kind::Intrinsic { op: o, .. } if o == op)
    }

    /// `nir_rewrite_uses_to_load_reg` (nir_from_ssa.c:458-489): each use
    /// of `old` reads a `load_reg` made before it, or the `load_reg` of
    /// the same register right before it.
    pub fn rewrite_uses_to_load_reg(&mut self, old: DefId, reg: DefId) -> R<()> {
        let mut u = self.first_use(old);
        while !u.is_none() {
            let next = self.next_use(u);
            let at = self.before_src(u);
            let mut load = DefId::NONE;
            if let Cursor::BeforeInstr(c) = at {
                let prev = self.instr_prev(c);
                if !prev.is_none()
                    && self.is_reg_intrinsic(prev, NirIntrinsic::LoadReg)
                    && self.src_def(self.instr_src(prev, 0)) == reg
                    && self.index(prev, NirIndex::Base) == Some(0)
                {
                    load = self.instr(prev).def;
                }
            }
            if load.is_none() {
                load = self.load_reg(at, reg)?;
            }
            self.src_rewrite(u, load);
            u = next;
        }
        Ok(())
    }

    /// `place_phi_read` (nir_from_ssa.c:1001-1031): the `store_reg` goes
    /// up the predecessors while each has this block as its one successor.
    fn place_phi_read(&mut self, reg: DefId, def: DefId, block: BlockId, visited: &mut AVec<'a, BlockId>) -> R<()> {
        if !visited.as_slice().contains(&block) {
            let preds = self.block_preds(block);
            let all_single = preds.iter().all(|&p| self.block(p).succ[0].is_none() || self.block(p).succ[1].is_none());
            if all_single {
                visited.push(self.arena, block).map_err(oos)?;
                let n = self.block_preds(block).len();
                for k in 0..n {
                    let pred = self.block_preds(block)[k];
                    self.place_phi_read(reg, def, pred, visited)?;
                }
                return Ok(());
            }
        }
        let at = self.after_block_before_jump(block);
        self.store_reg(at, def, reg)
    }

    /// `nir_lower_phis_to_regs_block` (nir_from_ssa.c:1074-1110) with
    /// `place_writes_in_imm_preds` false: each phi becomes a register, a
    /// `load_reg` after it takes its uses, each source is stored as high up
    /// its predecessors as `place_phi_read` goes.
    pub fn lower_phis_to_regs_block(&mut self, block: BlockId) -> R<bool> {
        let mut progress = false;
        let mut phi = self.block_first_instr(block);
        while !phi.is_none() && matches!(self.instr(phi).kind, Kind::Phi) {
            let next = self.instr_next(phi);
            let pdef = self.instr(phi).def;
            let (comps, bits) = (self.def(pdef).comps, self.def(pdef).bits);
            let reg = self.decl_reg(comps, bits)?;
            let load = self.load_reg(Cursor::AfterInstr(phi), reg)?;
            self.def_rewrite_uses(pdef, load);
            let mut s = self.instr_srcs(phi).next();
            while let Some(src) = s {
                let (def, pred) = (self.src_def(src), self.src_pred(src));
                let mut visited = AVec::new();
                visited.push(self.arena, self.def_block(def)).map_err(oos)?;
                self.place_phi_read(reg, def, pred, &mut visited)?;
                visited.release(self.arena);
                s = self.instr_srcs_after(src);
            }
            self.instr_remove(phi);
            progress = true;
            phi = next;
        }
        Ok(progress)
    }

    /// `ssa_def_is_local_to_block` (nir_from_ssa.c:1124-1138).
    fn def_is_local_to_block(&self, d: DefId) -> bool {
        let block = self.def_block(d);
        self.foreach_use_including_if(d).all(|u| match self.src_parent(u) {
            Parent::If(_) => false,
            Parent::Instr(i) => self.instr(i).block == block && !matches!(self.instr(i).kind, Kind::Phi),
        })
    }

    /// `nir_lower_ssa_defs_to_regs_block` (nir_from_ssa.c:1155-1201): every
    /// def of the block used outside it (or by an `if` or a phi) goes
    /// through a register; an undef becomes a read of a register never
    /// written, a constant is stored after itself.
    pub fn lower_ssa_defs_to_regs_block(&mut self, block: BlockId) -> R<bool> {
        let num_ssa = self.imp.ssa_alloc;
        let mut progress = false;
        let mut i = self.block_first_instr(block);
        while !i.is_none() {
            let next = self.instr_next(i);
            let d = self.instr(i).def;
            match self.instr(i).kind {
                Kind::Undef => {
                    let (comps, bits) = (self.def(d).comps, self.def(d).bits);
                    let reg = self.decl_reg(comps, bits)?;
                    self.rewrite_uses_to_load_reg(d, reg)?;
                }
                Kind::LoadConst { .. } => {
                    let (comps, bits) = (self.def(d).comps, self.def(d).bits);
                    let reg = self.decl_reg(comps, bits)?;
                    self.rewrite_uses_to_load_reg(d, reg)?;
                    self.store_reg(Cursor::AfterInstr(i), d, reg)?;
                }
                Kind::Intrinsic { op: NirIntrinsic::LoadReg, .. }
                    if self.def(self.src_def(self.instr_src(i, 0))).index >= num_ssa => {}
                _ if d.is_none() || self.def_is_local_to_block(d) => {}
                _ => {
                    /* def_replace_with_reg (:490-510) */
                    let (comps, bits) = (self.def(d).comps, self.def(d).bits);
                    let reg = self.decl_reg(comps, bits)?;
                    self.rewrite_uses_to_load_reg(d, reg)?;
                    let at = if matches!(self.instr(i).kind, Kind::Phi) {
                        self.before_block_after_phis(block)
                    } else {
                        Cursor::AfterInstr(i)
                    };
                    self.store_reg(at, d, reg)?;
                    progress = true;
                }
            }
            i = next;
        }
        Ok(progress)
    }

    /// `nir_lower_reg_intrinsics_to_ssa_impl`
    /// (nir_lower_reg_intrinsics_to_ssa.c:120-175): every register goes
    /// back to SSA through the phi builder; false when there is none.
    pub fn lower_reg_intrinsics_to_ssa(&mut self) -> R<bool> {
        let mut any = false;
        let mut b = self.start_block();
        'find: while !b.is_none() {
            for i in self.block_instrs(b) {
                if self.is_reg_intrinsic(i, NirIntrinsic::DeclReg) {
                    any = true;
                    break 'find;
                }
            }
            b = self.block_cf_tree_next(b);
        }
        if !any {
            return Ok(false);
        }
        self.calc_dominance();
        self.index_ssa_defs();
        let mut pb = PhiBuilder::new(self)?;
        let values = self.arena.alloc_filled(self.imp.ssa_alloc as usize, u32::MAX).map_err(oos)?;
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block_first_instr(b);
            while !i.is_none() {
                let next = self.instr_next(i);
                let Kind::Intrinsic { op, .. } = self.instr(i).kind else {
                    i = next;
                    continue;
                };
                match op {
                    NirIntrinsic::DeclReg => {
                        /* setup_reg (:39-62) */
                        let reg = self.instr(i).def;
                        if self.def_is_unused(reg) {
                            self.instr_remove(i);
                        } else {
                            let (comps, bits) = self.reg_shape(reg);
                            let defs = self.arena.alloc_filled(pb.num_blocks, false).map_err(oos)?;
                            for u in self.foreach_use(reg) {
                                let Parent::Instr(s) = self.src_parent(u) else { continue };
                                if self.is_reg_intrinsic(s, NirIntrinsic::StoreReg) {
                                    defs[self.block(self.instr(s).block).index as usize] = true;
                                }
                            }
                            values[self.def(reg).index as usize] = pb.add_value(self, comps, bits, defs)?;
                        }
                    }
                    NirIntrinsic::LoadReg => {
                        /* rewrite_load (:64-80) */
                        let reg = self.src_def(self.instr_src(i, 0));
                        let v = values[self.def(reg).index as usize];
                        if v != u32::MAX {
                            let block = self.instr(i).block;
                            let def = pb.get_block_def(self, v, block)?;
                            let ld = self.instr(i).def;
                            self.def_rewrite_uses(ld, def);
                            self.instr_remove(i);
                            if self.def_is_unused(reg) {
                                self.instr_remove(self.def_instr(reg));
                            }
                        }
                    }
                    NirIntrinsic::StoreReg => {
                        /* rewrite_store (:82-118); the write mask is always
                         * full here */
                        let value = self.src_def(self.instr_src(i, 0));
                        let reg = self.src_def(self.instr_src(i, 1));
                        let v = values[self.def(reg).index as usize];
                        if v != u32::MAX {
                            let (comps, _) = self.reg_shape(reg);
                            if self.index(i, NirIndex::WriteMask) != Some((1i32 << comps) - 1) {
                                return Err(PassError::Refused {
                                    pass: "nir_lower_reg_intrinsics_to_ssa",
                                    shape: "a register store with a partial write mask",
                                });
                            }
                            let block = self.instr(i).block;
                            pb.set(self, v, block, Slot::Def(value))?;
                            self.instr_remove(i);
                            if self.def_is_unused(reg) {
                                self.instr_remove(self.def_instr(reg));
                            }
                        }
                    }
                    _ => {}
                }
                i = next;
            }
            b = self.block_cf_tree_next(b);
        }
        pb.finish(self)?;
        self.progress(true, metadata::CONTROL_FLOW);
        Ok(true)
    }
}

/// What a value holds for a block (`nir_phi_builder_value::ht`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    /// No entry: look at the immediate dominator.
    Absent,
    /// `NEEDS_PHI`: a phi is made when the def is asked for.
    NeedsPhi,
    Def(DefId),
}

/// A [`Slot`] as [`PhiBuilder::slots`] holds it, four bytes: a def's
/// index, or one of the two values no def has.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Packed(u32);

impl Packed {
    const ABSENT: Packed = Packed(DefId::NONE.0);
    const NEEDS_PHI: Packed = Packed(DefId::NONE.0 - 1);

    fn of(s: Slot) -> Packed {
        match s {
            Slot::Absent => Packed::ABSENT,
            Slot::NeedsPhi => Packed::NEEDS_PHI,
            Slot::Def(d) => {
                debug_assert!(d.0 < Packed::NEEDS_PHI.0, "a def index the slot table holds");
                Packed(d.0)
            }
        }
    }

    fn slot(self) -> Slot {
        match self {
            Packed::ABSENT => Slot::Absent,
            Packed::NEEDS_PHI => Slot::NeedsPhi,
            Packed(d) => Slot::Def(DefId(d)),
        }
    }
}

/// A `nir_phi_builder_value`: its size.
#[derive(Clone, Copy)]
struct Value {
    comps: u8,
    bits: u8,
}

/// What a value holds for a block, an entry of [`PhiBuilder::slots`]:
/// the value, the block's index, the slot. `value` is `u32::MAX` in an
/// entry not taken.
#[derive(Clone, Copy)]
struct Entry {
    value: u32,
    block: u32,
    slot: Packed,
}

impl Entry {
    const FREE: Entry = Entry { value: u32::MAX, block: 0, slot: Packed::ABSENT };
}

/// `struct nir_phi_builder` (nir_phi_builder.c:28-45), the blocks by
/// `nir_block::index` after [`Shader::calc_dominance`].
pub(super) struct PhiBuilder<'a> {
    num_blocks: usize,
    /// `dom_frontier` of each block (calc_dom_frontier, nir_dominance.c:
    /// 93-108), as a flat list of (block index, frontier block).
    frontier: AVec<'a, (u32, BlockId)>,
    values: AVec<'a, Value>,
    /// The blocks each value has an entry for, as Mesa's values keep a
    /// hash table of their blocks (nir_phi_builder.c:62-64), one table for
    /// all the values here: open addressing over a power of two of
    /// entries, at most half of them taken. A slot per value per block
    /// instead was the pass's whole cost on a shader of many variables and
    /// many blocks, most of them read in the block that stores them
    /// (dEQP's uniform_api.random.21: the inlined compare functions'
    /// parameters). An entry is a block that defines the value (a def
    /// set, a phi needed or made, an undef), not a block a read walked
    /// through ([`PhiBuilder::get_block_def`]), and a caller that knows
    /// how many there will be sizes it once
    /// ([`PhiBuilder::reserve_entries`]).
    slots: &'a mut [Entry],
    taken: usize,
    /// The work lists of [`PhiBuilder::add_value`], one flag per block.
    queued: &'a mut [bool],
    /// The phis made and not yet placed, with their value, oldest first
    /// (each value's `phis` list; a value's list only grows while that
    /// value is asked for).
    phis: AVec<'a, (u32, InstrId)>,
}

impl<'a> PhiBuilder<'a> {
    /// `nir_phi_builder_create` (:93-118) with the frontiers it reads.
    pub(super) fn new(sh: &Shader<'_, 'a>) -> R<PhiBuilder<'a>> {
        let end = sh.imp.end_block;
        let num_blocks = sh.block(end).index as usize + 1;
        let start = sh.start_block();
        let mut frontier = AVec::new();
        let mut block = start;
        while !block.is_none() {
            let preds = sh.block_preds(block);
            if preds.len() > 1 {
                for &p in preds {
                    /* Unreachable predecessors are skipped; the start
                     * block's dominator is itself while Mesa computes this. */
                    if p != start && sh.block(p).idom.is_none() {
                        continue;
                    }
                    let mut runner = p;
                    while runner != sh.block(block).idom {
                        frontier.push(sh.arena, (sh.block(runner).index, block)).map_err(oos)?;
                        if runner == start {
                            break;
                        }
                        runner = sh.block(runner).idom;
                    }
                }
            }
            block = sh.block_cf_tree_next(block);
        }
        let queued = sh.arena.alloc_filled(num_blocks, false).map_err(oos)?;
        Ok(PhiBuilder {
            num_blocks,
            frontier,
            values: AVec::new(),
            slots: &mut [],
            taken: 0,
            queued,
            phis: AVec::new(),
        })
    }

    /// `nir_phi_builder_add_value` (:120-176): the blocks of the iterated
    /// dominance frontier of `defs` (the end block excepted) need a phi.
    pub(super) fn add_value(&mut self, sh: &Shader<'_, 'a>, comps: u8, bits: u8, defs: &[bool]) -> R<u32> {
        let v = self.values.len() as u32;
        self.queued.fill(false);
        let mut work: AVec<u32> = AVec::new();
        for (k, &d) in defs.iter().enumerate() {
            if d {
                self.queued[k] = true;
                work.push(sh.arena, k as u32).map_err(oos)?;
            }
        }
        let mut at = 0;
        while at < work.len() {
            let cur = work[at];
            at += 1;
            for k in 0..self.frontier.len() {
                let (from, next) = self.frontier[k];
                if from != cur || next == sh.imp.end_block {
                    continue;
                }
                let n = sh.block(next).index;
                if self.entry(v, n) == Packed::ABSENT {
                    self.set_entry(sh, v, n, Packed::NEEDS_PHI)?;
                    if !self.queued[n as usize] {
                        self.queued[n as usize] = true;
                        work.push(sh.arena, n).map_err(oos)?;
                    }
                }
            }
        }
        work.release(sh.arena);
        self.values.push(sh.arena, Value { comps, bits }).map_err(oos)?;
        Ok(v)
    }

    /// Room for `values` more values at once, so that the value table does
    /// not move while each value's work list is allocated after it.
    pub(super) fn reserve_values(&mut self, sh: &Shader<'_, 'a>, values: usize) -> R<()> {
        self.values.reserve(sh.arena, values).map_err(oos)?;
        Ok(())
    }

    /// `impl->num_blocks`: the size of a value's `defs`.
    pub(super) fn num_blocks(&self) -> usize {
        self.num_blocks
    }

    /// Where the entry of value `v` and block index `b` is in a table of
    /// `len` entries (a power of two), before probing.
    fn home(v: u32, b: u32, len: usize) -> usize {
        let h = v.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA6B);
        (h ^ (h >> 15)) as usize & (len - 1)
    }

    /// What value `v` holds for the block of index `b`.
    fn entry(&self, v: u32, b: u32) -> Packed {
        if self.slots.is_empty() {
            return Packed::ABSENT;
        }
        let mask = self.slots.len() - 1;
        let mut at = Self::home(v, b, self.slots.len());
        loop {
            let e = self.slots[at];
            if e.value == u32::MAX {
                return Packed::ABSENT;
            }
            if e.value == v && e.block == b {
                return e.slot;
            }
            at = (at + 1) & mask;
        }
    }

    /// The entries moved to a table of `len` entries (a power of two that
    /// holds them), the old table given back.
    fn rehash(&mut self, sh: &Shader<'_, 'a>, len: usize) -> R<()> {
        let old = core::mem::replace(&mut self.slots, sh.arena.alloc_filled(len, Entry::FREE).map_err(oos)?);
        for e in old.iter().filter(|e| e.value != u32::MAX) {
            let mut at = Self::home(e.value, e.block, len);
            while self.slots[at].value != u32::MAX {
                at = (at + 1) & (len - 1);
            }
            self.slots[at] = *e;
        }
        // SAFETY: the old table's entries were copied and nothing refers to
        // it any more.
        unsafe { sh.arena.give_back(old) };
        Ok(())
    }

    /// Room for `n` more entries without the table growing, so that a
    /// caller that knows how many blocks will define its values sizes the
    /// table once instead of leaving each doubling's old table behind.
    pub(super) fn reserve_entries(&mut self, sh: &Shader<'_, 'a>, n: usize) -> R<()> {
        let want = (self.taken + n) * 2;
        if want > self.slots.len() {
            self.rehash(sh, want.next_power_of_two().max(64))?;
        }
        Ok(())
    }

    /// Value `v` holds `s` for the block of index `b`.
    fn set_entry(&mut self, sh: &Shader<'_, 'a>, v: u32, b: u32, s: Packed) -> R<()> {
        if (self.taken + 1) * 2 > self.slots.len() {
            self.rehash(sh, (self.slots.len() * 2).max(64))?;
        }
        let mask = self.slots.len() - 1;
        let mut at = Self::home(v, b, self.slots.len());
        loop {
            let e = &mut self.slots[at];
            if e.value == u32::MAX {
                *e = Entry { value: v, block: b, slot: s };
                self.taken += 1;
                return Ok(());
            }
            if e.value == v && e.block == b {
                e.slot = s;
                return Ok(());
            }
            at = (at + 1) & mask;
        }
    }

    fn slot(&self, sh: &Shader, v: u32, b: BlockId) -> Slot {
        self.entry(v, sh.block(b).index).slot()
    }

    /// `nir_phi_builder_value_set_block_def` (:178-188).
    pub(super) fn set(&mut self, sh: &Shader<'_, 'a>, v: u32, b: BlockId, s: Slot) -> R<()> {
        self.set_entry(sh, v, sh.block(b).index, Packed::of(s))
    }

    /// `nir_phi_builder_value_get_block_def` (:190-262): the closest
    /// dominator's def; a phi made (not placed yet) where one is needed,
    /// an undef at the top of the impl where none dominates.
    ///
    /// Mesa's walk also writes the answer into every block it passed
    /// (:252-258), a memo only: the callers set a block's defs while they
    /// visit it and visit a block's dominators before it, so no block the
    /// walk passed gets a def of its own afterwards, and a later walk finds
    /// the same def at the block where this one found it. Only what the
    /// memo also decides is kept: a phi made becomes its block's def, and
    /// an undef is the def of the topmost block walked, so that every later
    /// walk through it reads the same undef. The table then holds the
    /// blocks that define a value instead of every block between a read and
    /// its def (106,022 entries for 4,887 values on dEQP-GLES2
    /// uniform_api.random.3's vertex shader).
    pub(super) fn get_block_def(&mut self, sh: &mut Shader<'_, 'a>, v: u32, block: BlockId) -> R<DefId> {
        let mut dom = block;
        let mut top = block;
        while !dom.is_none() && self.slot(sh, v, dom) == Slot::Absent {
            top = dom;
            dom = sh.block(dom).idom;
        }
        let Value { comps, bits, .. } = self.values[v as usize];
        let def = if dom.is_none() {
            let u = sh.undef_create(comps, bits)?;
            let at = sh.before_impl();
            sh.instr_insert(at, u)?;
            let d = sh.instr(u).def;
            self.set(sh, v, top, Slot::Def(d))?;
            d
        } else {
            match self.slot(sh, v, dom) {
                Slot::NeedsPhi => {
                    let phi = sh.phi_create(comps, bits)?;
                    sh.instr_mut(phi).block = dom;
                    self.phis.push(sh.arena, (v, phi)).map_err(oos)?;
                    let d = sh.instr(phi).def;
                    self.set(sh, v, dom, Slot::Def(d))?;
                    d
                }
                Slot::Def(d) => d,
                Slot::Absent => unreachable!("the walk stops at an entry"),
            }
        };
        Ok(def)
    }

    /// `nir_phi_builder_finish` (:264-301): each value's phis, oldest
    /// first (new ones join the end), take a source per predecessor and go
    /// to the top of their block.
    pub(super) fn finish(&mut self, sh: &mut Shader<'_, 'a>) -> R<()> {
        for v in 0..self.values.len() as u32 {
            let mut at = 0;
            while at < self.phis.len() {
                let (pv, phi) = self.phis[at];
                at += 1;
                if pv != v {
                    continue;
                }
                let block = sh.instr(phi).block;
                let n = sh.block_preds(block).len();
                for k in 0..n {
                    let pred = sh.block_preds(block)[k];
                    let def = self.get_block_def(sh, v, pred)?;
                    sh.phi_add_src(phi, pred, def)?;
                }
                sh.instr_insert(Cursor::BeforeBlock(block), phi)?;
            }
        }
        Ok(())
    }
}
