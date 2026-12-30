// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2021 Google
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom and Copyright (C) 2021 Google (nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Creating instructions, defs, sources, blocks and variables (nir.c's
//! `nir_*_create`), before an instruction is inserted.

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- creation (instructions not yet inserted) ----

    pub(super) fn block_create(&mut self, parent: CfId) -> Result<BlockId, MaliError> {
        let b = BlockId(self.blocks.len() as u32);
        let cf = CfId(self.cfs.len() as u32);
        self.cfs
            .push(self.arena, Cf { kind: CfKind::Block(b), parent, prev: CfId::NONE, next: CfId::NONE })
            .map_err(oos)?;
        self.blocks
            .push(
                self.arena,
                Block {
                    cf,
                    first: InstrId::NONE,
                    last: InstrId::NONE,
                    succ: [BlockId::NONE; 2],
                    preds_at: 0,
                    num_preds: 0,
                    preds_cap: 0,
                    idom: BlockId::NONE,
                    index: 0,
                    divergent: false,
                    dom_pre: u32::MAX,
                    dom_post: 0,
                },
            )
            .map_err(oos)?;
        Ok(b)
    }

    /// `nir_block_add_pred` (nir.h:3507): append to the array, growing it
    /// by a copy at the pool's end when full.
    pub fn block_add_pred(&mut self, b: BlockId, pred: BlockId) -> Result<(), MaliError> {
        let bl = self.blocks[b.ix()];
        if bl.num_preds == bl.preds_cap {
            let cap = (bl.preds_cap * 2).max(2);
            let at = self.preds.len() as u32;
            for k in 0..cap {
                let v = if k < bl.num_preds { self.preds[(bl.preds_at + k) as usize] } else { BlockId::NONE };
                self.preds.push(self.arena, v).map_err(oos)?;
            }
            let m = &mut self.blocks[b.ix()];
            m.preds_at = at;
            m.preds_cap = cap;
        }
        let m = self.blocks[b.ix()];
        self.preds[(m.preds_at + m.num_preds) as usize] = pred;
        self.blocks[b.ix()].num_preds += 1;
        Ok(())
    }

    /// `nir_block_remove_pred` (nir.h:3513): `util_dynarray_delete_unordered`,
    /// the first equal entry takes the last one's place.
    pub fn block_remove_pred(&mut self, b: BlockId, pred: BlockId) {
        let bl = self.blocks[b.ix()];
        for k in 0..bl.num_preds {
            if self.preds[(bl.preds_at + k) as usize] == pred {
                let last = self.preds[(bl.preds_at + bl.num_preds - 1) as usize];
                self.preds[(bl.preds_at + k) as usize] = last;
                self.blocks[b.ix()].num_preds -= 1;
                return;
            }
        }
    }

    pub(in super::super) fn def_create(&mut self, instr: InstrId, comps: u8, bits: u8) -> Result<DefId, MaliError> {
        /* nir_def_init on an instruction not in a block: index UINT_MAX
         * until the insertion numbers it. Divergent is the safe default. */
        let def = Def {
            instr,
            index: u32::MAX,
            comps,
            bits,
            divergent: true,
            loop_invariant: false,
            first_use: SrcId::NONE,
            last_use: SrcId::NONE,
        };
        let d = self.freed.def;
        if !d.is_none() {
            /* a discarded def's entry (instr_discard) */
            self.freed.def = DefId(self.defs[d.ix()].instr.0);
            self.defs[d.ix()] = def;
            return Ok(d);
        }
        let d = DefId(self.defs.len() as u32);
        self.defs.push(self.arena, def).map_err(oos)?;
        Ok(d)
    }

    pub(in super::super) fn instr_create(&mut self, kind: Kind) -> Result<InstrId, MaliError> {
        let instr = Instr {
            block: BlockId::NONE,
            prev: InstrId::NONE,
            next: InstrId::NONE,
            linked: false,
            pass_flags: 0,
            num_srcs: 0,
            index: 0,
            kind,
            first_src: SrcId::NONE,
            def: DefId::NONE,
        };
        let i = self.freed.instr;
        if !i.is_none() {
            /* a discarded instruction's entry (instr_discard) */
            self.freed.instr = self.instrs[i.ix()].next;
            self.instrs[i.ix()] = instr;
            return Ok(i);
        }
        let i = InstrId(self.instrs.len() as u32);
        self.instrs.push(self.arena, instr).map_err(oos)?;
        Ok(i)
    }

    /// Give the entries of `i`, removed for good, to the creations that
    /// follow: its instruction, its def and its sources take the next
    /// ones' places instead of new entries at the tables' ends. Mesa frees
    /// such an instruction (`nir_instr_free`, nir.c), so its memory serves
    /// the next ones; here the tables then grow only by what a pass makes
    /// more than it removes. The caller's instruction is out of its block
    /// (`instr_remove`), its def has no use, and nothing holds `i`, its def
    /// or its sources again. The entries' order in the tables is then
    /// other than the order of creation, which a pass that reads its own
    /// creations in table order (nir_opt_load_store_vectorize) must not
    /// meet: [`Shader::forget_discarded`] ends the reuse at the end of the
    /// discarding pass.
    pub(in super::super) fn instr_discard(&mut self, i: InstrId) {
        let ins = self.instrs[i.ix()];
        debug_assert!(!ins.linked, "a discarded instruction is removed first");
        if !ins.def.is_none() {
            debug_assert!(self.defs[ins.def.ix()].first_use.is_none(), "a discarded def has no use");
            self.defs[ins.def.ix()].instr = InstrId(self.freed.def.0);
            self.freed.def = ins.def;
        }
        if matches!(ins.kind, Kind::Phi) {
            /* a phi's sources are a list: each is a single entry */
            let mut s = ins.first_src;
            while !s.is_none() {
                let next = self.srcs[s.ix()].next_src;
                self.free_src_single(s);
                s = next;
            }
        } else {
            /* the others' are one run (`instr_src`): pairs, then a single */
            let (first, n) = (ins.first_src.0, u32::from(ins.num_srcs));
            let mut k = 0;
            while k + 2 <= n {
                self.srcs[(first + k) as usize].next_src = self.freed.pair;
                self.freed.pair = SrcId(first + k);
                k += 2;
            }
            if k < n {
                self.free_src_single(SrcId(first + k));
            }
        }
        let e = &mut self.instrs[i.ix()];
        e.first_src = SrcId::NONE;
        e.def = DefId::NONE;
        e.num_srcs = 0;
        e.next = self.freed.instr;
        self.freed.instr = i;
    }

    fn free_src_single(&mut self, s: SrcId) {
        self.srcs[s.ix()].next_src = self.freed.src;
        self.freed.src = s;
    }

    /// The entries the next `n` sources of the new non-phi instruction `i`
    /// take: a discarded single for one, a discarded pair for two (a pair
    /// for one when no single is left, its second entry then a single);
    /// none, so the sources go to the table's end, for more, as an
    /// instruction's sources are one run (`instr_src`).
    fn src_run(&mut self, i: InstrId, n: usize) {
        self.freed.run = (i, SrcId::NONE, 0);
        let take = if n == 1 && !self.freed.src.is_none() {
            let s = self.freed.src;
            self.freed.src = self.srcs[s.ix()].next_src;
            s
        } else if (n == 1 || n == 2) && !self.freed.pair.is_none() {
            let s = self.freed.pair;
            self.freed.pair = self.srcs[s.ix()].next_src;
            if n == 1 {
                self.free_src_single(SrcId(s.0 + 1));
            }
            s
        } else {
            return;
        };
        self.freed.run = (i, take, n as u16);
    }

    /// A piece of the translation starts at the variables made from now
    /// on ([`lower_vars_to_ssa::lower_closed`] ends it).
    pub(in super::super) fn piece_open(&mut self) {
        self.piece.lo = self.next_var_number();
        self.piece.derefs = 0;
    }

    /// A translation opens: from now on every variable has a creation
    /// number ([`Numbers`]), until [`Shader::vars_to_creation_order`]. The
    /// variables the shader has already take the first ones, in the
    /// table's order.
    pub(in super::super) fn number_vars(&mut self) -> Result<(), MaliError> {
        if self.numbers.open {
            return Ok(());
        }
        let n = self.vars.len() as u32;
        for k in 0..n {
            self.numbers.of.push(self.arena, k).map_err(oos)?;
        }
        self.numbers.open = true;
        self.numbers.next = n;
        Ok(())
    }

    /// The creation number of the variable `v`: its place among the
    /// variables by when each was made. Outside a translation that is the
    /// variable's place in the table.
    pub(in super::super) fn var_number(&self, v: VarId) -> u32 {
        if self.numbers.open {
            self.numbers.of[v.ix()]
        } else {
            v.0
        }
    }

    /// The creation number the next variable takes: above every variable's
    /// made so far, and not above any made later.
    pub(in super::super) fn next_var_number(&self) -> u32 {
        if self.numbers.open {
            self.numbers.next
        } else {
            self.vars.len() as u32
        }
    }

    /// The translation is over: the variables are put in the order they
    /// were made in, which is the order of Mesa's lists and what every
    /// pass and the printer read the table as, and the creation numbers
    /// are dropped, so no pass carries them. Every `deref_var` and every
    /// intrinsic's `name` follows its variable.
    ///
    /// Every `VarId` held outside the shader is stale after it: the caller
    /// (from_ir/mod.rs `translate_into`) calls it when none of the walk's
    /// tables is read again. A table already in the order, which is every
    /// table while each variable takes the table's next entry, is not
    /// touched and nothing is allocated for it.
    pub(in super::super) fn vars_to_creation_order(&mut self) -> Result<(), MaliError> {
        if !self.numbers.open {
            return Ok(());
        }
        let Numbers { mut of, .. } = core::mem::replace(&mut self.numbers, Numbers::closed());
        /* the places without a variable (lower_vars_to_ssa.rs
         * `give_slots`), whose entries are above every number: they come
         * last, and leave the table below */
        let live = of.iter().filter(|&&x| x < lower_vars_to_ssa::FREE_SLOT).count();
        /* a piece left open (a call whose end the walk did not meet) has
         * no numbers to compare with any more */
        self.piece.lo = u32::MAX;
        let n = self.vars.len();
        debug_assert!(of.len() == n, "every variable has a number");
        let mut last = None;
        let in_order = of.iter().all(|&x| last.replace(x).is_none_or(|l| l < x));
        if !in_order {
            const DONE: u32 = u32::MAX;
            let a = self.arena;
            /* the variables' places by number, then each one's new place */
            let by = a.alloc_filled(n, 0u32).map_err(oos)?;
            for (k, s) in by.iter_mut().enumerate() {
                *s = k as u32;
            }
            by.sort_unstable_by_key(|&s| of[s as usize]);
            for (to, &s) in by.iter().enumerate() {
                of[s as usize] = to as u32;
            }
            /* `vars[to]` is the variable that lay at `by[to]`: each cycle
             * of that in place */
            for start in 0..n {
                if by[start] == DONE || by[start] as usize == start {
                    continue;
                }
                let first = self.vars[start];
                let mut at = start;
                loop {
                    let from = by[at] as usize;
                    by[at] = DONE;
                    if from == start {
                        self.vars[at] = first;
                        break;
                    }
                    self.vars[at] = self.vars[from];
                    at = from;
                }
            }
            for ins in self.instrs.as_mut_slice() {
                if let Kind::Deref(Deref { var: v, .. }) | Kind::Intrinsic { name: v, .. } = &mut ins.kind {
                    if let Some(&to) = of.get(v.ix()) {
                        *v = VarId(to);
                    }
                }
            }
            // SAFETY: the latest allocation, which nothing refers to.
            unsafe { a.give_back(by) };
        }
        self.vars.truncate(live);
        of.release(self.arena);
        Ok(())
    }

    /// Whether a `deref_var` was made of a variable that a piece of the
    /// translation had lowered already, whose stores are gone: the shader
    /// is not the source's then. The translation is made again without
    /// pieces (from_ir/mod.rs); it is never a refusal.
    pub(in super::super) fn reopened(&self) -> bool {
        self.piece.reopened
    }

    /// End the reuse of [`Shader::instr_discard`]: the entries still free
    /// stay dead ones, which the next [`Shader::sweep`] drops.
    pub(in super::super) fn forget_discarded(&mut self) {
        self.freed = Freed::NONE;
    }

    /// Append a source to `parent`'s source list (not to a use list). A
    /// defect for a swizzle channel of 16 or more.
    pub(in super::super) fn src_append(
        &mut self,
        parent: InstrId,
        def: DefId,
        swizzle: [u8; 16],
    ) -> Result<SrcId, MaliError> {
        /* more parents or sources than the packed forms count is more than
         * the arena holds */
        let mut cell = SrcCell::new(def, Parent::Instr(parent)).ok_or(MaliError::OutOfScratch)?;
        if !cell.set_swizzle(swizzle) {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        }
        let count = self.instrs[parent.ix()].num_srcs.checked_add(1).ok_or(MaliError::OutOfScratch)?;
        /* a discarded source's entry (instr_discard): a phi's next source
         * takes any single one, another instruction's the run src_run set
         * for it */
        let (run_for, at, left) = self.freed.run;
        let s = if matches!(self.instrs[parent.ix()].kind, Kind::Phi) && !self.freed.src.is_none() {
            let s = self.freed.src;
            self.freed.src = self.srcs[s.ix()].next_src;
            s
        } else if run_for == parent && left > 0 {
            self.freed.run = (run_for, SrcId(at.0 + 1), left - 1);
            at
        } else {
            self.srcs.push(self.arena, cell).map_err(oos)?;
            let s = SrcId(self.srcs.len() as u32 - 1);
            self.src_link_last(parent, s, count);
            return Ok(s);
        };
        self.srcs[s.ix()] = cell;
        self.src_link_last(parent, s, count);
        Ok(s)
    }

    /// Source `s` at the end of `parent`'s source list, which then has
    /// `count` sources.
    fn src_link_last(&mut self, parent: InstrId, s: SrcId, count: u16) {
        let mut last = self.instrs[parent.ix()].first_src;
        if last.is_none() {
            self.instrs[parent.ix()].first_src = s;
        } else {
            while !self.srcs[last.ix()].next_src.is_none() {
                last = self.srcs[last.ix()].next_src;
            }
            self.srcs[last.ix()].next_src = s;
        }
        self.instrs[parent.ix()].num_srcs = count;
    }

    /// `nir_alu_instr_create` with its sources and def. A swizzle channel
    /// that reads past its source's components becomes the last one, as
    /// `nir_builder_alu_instr_finish_and_insert` does with the identity
    /// channels past them (nir_builder.c:112-120); a channel the caller
    /// set inside the source is kept (`nir_mov_alu` and `nir_vec_scalars`
    /// clamp nothing, so `mov %9.xyxx` of a vec2 stays `.xyxx`).
    ///
    /// An opcode outside [`REACHABLE`] is refused: the algebraic tables
    /// keep only the items built of reachable opcodes, so an instruction of
    /// another one could miss a rule Mesa applies (the note's section 3.3,
    /// rule 2).
    pub fn alu_create(&mut self, op: NirOp, srcs: &[AluSrc], comps: u8, bits: u8) -> Result<InstrId, MaliError> {
        if !op.is_reachable() {
            return Err(MaliError::Arithmetic);
        }
        let i = self.instr_create(Kind::Alu { op, fp_math_ctrl: 0, nsw: false, nuw: false })?;
        if !self.freed.src.is_none() || !self.freed.pair.is_none() {
            self.src_run(i, srcs.len());
        }
        for s in srcs {
            let n = self.def(s.def).comps;
            let mut swz = s.swizzle;
            for c in swz.iter_mut().skip(n as usize) {
                if *c >= n {
                    *c = n - 1;
                }
            }
            self.src_append(i, s.def, swz)?;
        }
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_load_const_instr_create` with its values (masked to `bits`).
    pub fn load_const_create(&mut self, bits: u8, values: &[u64]) -> Result<InstrId, MaliError> {
        let first = self.const_values_create(values)?;
        let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
        self.consts.run_mut(first as usize, values.len()).iter_mut().for_each(|v| *v &= mask);
        let i = self.instr_create(Kind::LoadConst { first })?;
        let d = self.def_create(i, values.len() as u8, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// The values of a new load_const at the end of their pool, in one of
    /// its chunks ([`CONST_CHUNK_SHIFT`]): the first one's place
    /// (`Kind::LoadConst::first`).
    pub(in super::super) fn const_values_create(&mut self, values: &[u64]) -> Result<u32, MaliError> {
        let at = self.consts.push_run(self.arena, values.len(), 0, 0).map_err(oos)?;
        self.consts.run_mut(at, values.len()).copy_from_slice(values);
        u32::try_from(at).map_err(|_| MaliError::OutOfScratch)
    }

    /// `nir_undef_instr_create`.
    pub fn undef_create(&mut self, comps: u8, bits: u8) -> Result<InstrId, MaliError> {
        let i = self.instr_create(Kind::Undef)?;
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_intrinsic_instr_create` with its sources; the def is made when
    /// the intrinsic has one (`dest`: components and bit size).
    pub fn intrinsic_create(
        &mut self,
        op: NirIntrinsic,
        num_components: u8,
        srcs: &[DefId],
        dest: Option<(u8, u8)>,
    ) -> Result<InstrId, MaliError> {
        let const_index = self.const_indices_create(op, &[])?;
        let i = self.instr_create(Kind::Intrinsic { op, num_components, const_index, name: VarId::NONE })?;
        for &s in srcs {
            self.src_append(i, s, IDENTITY)?;
        }
        if let Some((comps, bits)) = dest {
            let d = self.def_create(i, comps, bits)?;
            self.instrs[i.ix()].def = d;
        }
        Ok(i)
    }

    /// The `const_index` slots of a new intrinsic `op` at the end of the
    /// pool ([`ConstIx`]): `from`'s values (another intrinsic's of the
    /// same opcode), zero where it has none.
    pub(in super::super) fn const_indices_create(
        &mut self,
        op: NirIntrinsic,
        from: &[i32],
    ) -> Result<ConstIx, MaliError> {
        let n = op.info().num_index_slots as usize;
        let at = self.ixs.push_run(self.arena, n, 0, 0).map_err(oos)?;
        for (slot, &v) in self.ixs.run_mut(at, n).iter_mut().zip(from) {
            *slot = v;
        }
        Ok(ConstIx(u32::try_from(at).map_err(|_| MaliError::OutOfScratch)?))
    }

    /// `nir_intrinsic_set_<idx>`; false when the intrinsic has no such
    /// index.
    pub fn set_index(&mut self, i: InstrId, idx: NirIndex, v: i32) -> bool {
        if let Kind::Intrinsic { op, .. } = self.instrs[i.ix()].kind {
            if let Some(slot) = op.slot(idx) {
                self.const_indices_mut(i)[slot] = v;
                return true;
            }
        }
        false
    }

    /// `intrin->name = var->name`, as `nir_lower_io` sets it.
    pub fn set_intrinsic_name(&mut self, i: InstrId, var: VarId) {
        if let Kind::Intrinsic { ref mut name, .. } = self.instrs[i.ix()].kind {
            *name = var;
        }
    }

    /// `nir_intrinsic_set_io_semantics`.
    pub fn set_io_semantics(&mut self, i: InstrId, io: IoSemantics) -> bool {
        if let Kind::Intrinsic { op, .. } = self.instrs[i.ix()].kind {
            if let Some(slot) = op.slot(NirIndex::IoSemantics) {
                self.const_indices_mut(i)[slot..slot + 2].copy_from_slice(&io.pack());
                return true;
            }
        }
        false
    }

    /// The value of `idx` on an intrinsic, `None` when it has none.
    pub fn index(&self, i: InstrId, idx: NirIndex) -> Option<i32> {
        match self.instr(i).kind {
            Kind::Intrinsic { op, .. } => op.slot(idx).map(|s| self.const_indices(i)[s]),
            _ => None,
        }
    }

    pub fn io_semantics(&self, i: InstrId) -> Option<IoSemantics> {
        match self.instr(i).kind {
            Kind::Intrinsic { op, .. } => {
                let ci = self.const_indices(i);
                op.slot(NirIndex::IoSemantics).map(|s| IoSemantics::unpack([ci[s], ci[s + 1]]))
            }
            _ => None,
        }
    }

    /// `nir_phi_instr_create`: no sources yet.
    pub fn phi_create(&mut self, comps: u8, bits: u8) -> Result<InstrId, MaliError> {
        let i = self.instr_create(Kind::Phi)?;
        let d = self.def_create(i, comps, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_phi_instr_add_src` (nir.c:1052): append to the phi's list. On a
    /// phi already in a block the use is linked too, which is what Mesa's
    /// callers do next (nir_control_flow.c:222-223).
    pub fn phi_add_src(&mut self, phi: InstrId, pred: BlockId, def: DefId) -> Result<SrcId, MaliError> {
        let s = self.src_append(phi, def, IDENTITY)?;
        self.set_src_pred(s, pred)?;
        if self.instr(phi).linked {
            self.use_link(s);
        }
        Ok(s)
    }

    /// `nir_deref_instr_create` of a variable.
    pub fn deref_var_create(&mut self, var: VarId) -> Result<InstrId, MaliError> {
        let v = *self.var(var);
        /* the translation's pieces (lower_vars_to_ssa.rs `lower_closed`):
         * the derefs of the open piece's variables are counted, and a
         * variable a piece lowered is not named again */
        if self.piece.lo != u32::MAX && self.var_number(var) >= self.piece.lo {
            self.piece.derefs += 1;
        }
        if v.mode == mode::FUNCTION_TEMP && v.driver_location == lower_vars_to_ssa::CLOSED {
            self.piece.reopened = true;
        }
        /* nor is a place that has no variable (`give_slots`) */
        if self.var_slot_free(var) {
            self.piece.reopened = true;
        }
        let i = self.instr_create(Kind::Deref(Deref { deref_type: DerefType::Var, modes: v.mode, var, ty: v.ty }))?;
        /* nir_build_deref_var: the pointer's size is the shader's (32 for
         * function temporaries in GL), one component. */
        let d = self.def_create(i, 1, 32)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_deref_instr_create` of an array element: the parent, then the
    /// index (`nir_foreach_src` order). The element type is the parent's
    /// without the array; of a matrix, its column; of a vector, its scalar
    /// (`glsl_get_array_element`, glsl_types.c:3475-3482).
    pub fn deref_array_create(&mut self, parent: DefId, index: DefId) -> Result<InstrId, MaliError> {
        let pi = self.def_instr(parent);
        let Kind::Deref(p) = self.instr(pi).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let ty = match p.ty {
            /* a structure has no elements */
            Type { base: BaseType::Struct(_), array: 0, unsized_array: false, .. } => {
                return Err(MaliError::Defect(super::Defect::IrIndex))
            }
            Type { array: 0, unsized_array: false, cols: 2.., .. } => Type::vec(p.ty.base, p.ty.vec),
            Type { array: 0, unsized_array: false, .. } => Type::vec(p.ty.base, 1),
            _ => p.ty.without_array(),
        };
        let i =
            self.instr_create(Kind::Deref(Deref { deref_type: DerefType::Array, modes: p.modes, var: p.var, ty }))?;
        self.src_append(i, parent, IDENTITY)?;
        self.src_append(i, index, IDENTITY)?;
        let bits = self.def(parent).bits;
        let d = self.def_create(i, 1, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_deref_instr_create` of a structure member
    /// (`nir_build_deref_struct`, nir_builder.h:1827-1847): the parent its
    /// one source, the type the field's (`glsl_get_struct_field`).
    pub fn deref_struct_create(&mut self, parent: DefId, index: u32) -> Result<InstrId, MaliError> {
        let pi = self.def_instr(parent);
        let Kind::Deref(p) = self.instr(pi).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let BaseType::Struct(s) = p.ty.base else { return Err(MaliError::Defect(super::Defect::IrIndex)) };
        if !p.ty.is_struct() {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        }
        let Some((_, ty)) = self.struct_field(s, index) else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let i = self.instr_create(Kind::Deref(Deref {
            deref_type: DerefType::Struct(index),
            modes: p.modes,
            var: p.var,
            ty,
        }))?;
        self.src_append(i, parent, IDENTITY)?;
        let bits = self.def(parent).bits;
        let d = self.def_create(i, 1, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_deref_instr_create` of an array wildcard
    /// (`nir_build_deref_array_wildcard`, nir_builder.h:1806-1825): the
    /// parent its one source, the element type [`Shader::deref_array_create`]
    /// gives.
    pub fn deref_array_wildcard_create(&mut self, parent: DefId) -> Result<InstrId, MaliError> {
        let pi = self.def_instr(parent);
        let Kind::Deref(p) = self.instr(pi).kind else {
            return Err(MaliError::Defect(super::Defect::IrIndex));
        };
        let ty = match p.ty {
            /* a structure has no elements */
            Type { base: BaseType::Struct(_), array: 0, unsized_array: false, .. } => {
                return Err(MaliError::Defect(super::Defect::IrIndex))
            }
            Type { array: 0, unsized_array: false, cols: 2.., .. } => Type::vec(p.ty.base, p.ty.vec),
            Type { array: 0, unsized_array: false, .. } => return Err(MaliError::Defect(super::Defect::IrIndex)),
            _ => p.ty.without_array(),
        };
        let i = self.instr_create(Kind::Deref(Deref {
            deref_type: DerefType::ArrayWildcard,
            modes: p.modes,
            var: p.var,
            ty,
        }))?;
        self.src_append(i, parent, IDENTITY)?;
        let bits = self.def(parent).bits;
        let d = self.def_create(i, 1, bits)?;
        self.instrs[i.ix()].def = d;
        Ok(i)
    }

    /// `nir_jump_instr_create`; [`Shader::instr_insert`] links its block
    /// to the target (`nir_handle_add_jump`).
    pub fn jump_create(&mut self, kind: JumpKind) -> Result<InstrId, MaliError> {
        self.instr_create(Kind::Jump { kind, target: BlockId::NONE, else_target: BlockId::NONE })
    }

    /// `nir_variable_create` (a shader variable, or with `FUNCTION_TEMP`
    /// `nir_local_variable_create`): added at the end of its list.
    pub fn var_create(&mut self, var: Var<'a>) -> Result<VarId, MaliError> {
        /* a function temporary of a translation takes the lowest place a
         * lowered variable gave away (lower_vars_to_ssa.rs `give_slots`) */
        if let Some(v) = self.var_in_free_slot(&var) {
            return Ok(v);
        }
        let v = VarId(self.vars.len() as u32);
        if self.numbers.open {
            /* first, so that a number without its variable is the last
             * entry if the table cannot grow */
            self.numbers.of.truncate(v.ix());
            self.numbers.of.push(self.arena, self.numbers.next).map_err(oos)?;
        }
        self.vars.push(self.arena, var).map_err(oos)?;
        if self.numbers.open {
            self.numbers.next += 1;
        }
        Ok(v)
    }
}
