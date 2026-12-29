// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Shader::compact`]: the shader's tables and names moved down to a mark
//! of its arena, everything else above the mark given back
//! (docs/notes/mali-shader-nir.md, "The scratch arena").
//!
//! The arena is a bump allocator: what a pass allocates for its own work
//! (worklists, maps, copies of the module) stays allocated after the pass,
//! and a table of the shader that grows moves, leaving its old buffer
//! behind. The shader is the only thing that lives from one pass to the
//! next, so at a pass's end everything above the mark taken at its start
//! is either the shader's or dead.

use super::super::*;
use crate::shaderc::online::arena::Kept;
use crate::shaderc::online::ir::UniformDecl;

/// The shader's tables, ids 0 to 10 of the blocks; the names follow.
const TABLES: u32 = 11;

impl<'r, 'a> Shader<'r, 'a> {
    /// Keep only the shader above `mark` (an earlier `arena.used()` or
    /// [`Shader::compact_mark`]): its
    /// tables that lie above it move down to it, each at its length (its
    /// capacity's slack goes back too), with the names of its variables
    /// and structure types that were allocated above it; everything else
    /// above `mark` is given back. A table below `mark` stays as it is.
    ///
    /// # Safety
    /// Nothing allocated in the shader's arena at or above `mark` is read or
    /// written again but through this shader: no slice, name or table of
    /// another owner, and no other shader's table, lies above `mark`.
    pub unsafe fn compact(&mut self, mark: usize) -> Result<(), MaliError> {
        let a = self.arena;
        if a.used() <= mark {
            return Ok(());
        }
        a.forget_free_from(mark);
        let list = a.alloc_filled(self.kept_len(), Kept::default()).map_err(|_| MaliError::OutOfScratch)?;
        let mut n = 0usize;
        self.list_kept(mark, 0, &mut |k| {
            list[n] = k;
            n += 1;
        });
        // SAFETY: the caller's contract: above `mark` only the blocks listed
        // are alive (and the list, allocated after forget_free_from at the
        // top or below `mark`); every block is inside the handed-out bytes.
        let end = unsafe { a.pack_above(mark, &mut list[..n]) };
        // SAFETY: the blocks are this shader's, listed from id 0 and moved
        // by pack_above with `mark`; nothing was allocated since. Nothing
        // refers to the list any more, and above `end` all is dead (the
        // caller's contract; the blocks were packed below it).
        unsafe {
            self.take_moved(mark, 0, &list[..n]);
            a.give_back(list);
            a.reset_to(end);
        }
        self.packed = (mark, end, self.tables_sig());
        Ok(())
    }

    /// The most blocks [`Shader::list_kept`] lists.
    pub(super) fn kept_len(&self) -> usize {
        TABLES as usize + self.vars.len() + self.structs.len()
    }

    /// The shader's tables and its names above `mark` as
    /// [`Arena::pack_above`] takes them, with ids from `base`: the tables,
    /// then the variables' names, then the structure types'.
    ///
    /// [`Arena::pack_above`]: crate::shaderc::online::arena::Arena::pack_above
    pub(super) fn list_kept(&self, mark: usize, base: u32, put: &mut dyn FnMut(Kept)) {
        let a = self.arena;
        let tables = [
            self.defs.block(a, base),
            self.instrs.block(a, base + 1),
            self.srcs.block(a, base + 2),
            self.blocks.block(a, base + 3),
            self.cfs.block(a, base + 4),
            self.preds.block(a, base + 5),
            self.consts.block(a, base + 6),
            self.texs.block(a, base + 7),
            self.vars.block(a, base + 8),
            self.structs.block(a, base + 9),
            self.ixs.block(a, base + 10),
        ];
        tables.into_iter().flatten().for_each(&mut *put);
        let vars = self.vars.as_slice().iter().map(|v| v.name);
        let structs = self.structs.as_slice().iter().map(|e| {
            let (StructEntry::Struct { name, .. } | StructEntry::Field { name, .. }) = e;
            *name
        });
        for (i, name) in vars.chain(structs).enumerate() {
            if let Some(k) = kept_name(a, mark, name, base + TABLES + i as u32) {
                put(k);
            }
        }
    }

    /// The shader after [`Arena::pack_above`] moved the blocks
    /// [`Shader::list_kept`] listed from `base`, among those of `list`.
    ///
    /// # Safety
    /// `list` was moved by `pack_above` with the mark `mark`, and nothing
    /// has been allocated since.
    ///
    /// [`Arena::pack_above`]: crate::shaderc::online::arena::Arena::pack_above
    pub(super) unsafe fn take_moved(&mut self, mark: usize, base: u32, list: &[Kept]) {
        let a = self.arena;
        let end = base + self.kept_len() as u32;
        let own = || list.iter().filter(|k| (base..end).contains(&k.id));
        for k in own() {
            // SAFETY: each block is the table's that `list_kept` listed, the
            // caller's contract.
            unsafe {
                match k.id - base {
                    0 => self.defs.relocated(a, mark, k),
                    1 => self.instrs.relocated(a, mark, k),
                    2 => self.srcs.relocated(a, mark, k),
                    3 => self.blocks.relocated(a, mark, k),
                    4 => self.cfs.relocated(a, mark, k),
                    5 => self.preds.relocated(a, mark, k),
                    6 => self.consts.relocated(a, mark, k),
                    7 => self.texs.relocated(a, mark, k),
                    8 => self.vars.relocated(a, mark, k),
                    9 => self.structs.relocated(a, mark, k),
                    10 => self.ixs.relocated(a, mark, k),
                    _ => {}
                }
            }
        }
        /* the names, now that the tables are at their places */
        let vars = self.vars.len();
        for k in own().filter(|k| k.id - base >= TABLES) {
            let id = (k.id - base - TABLES) as usize;
            // SAFETY: the block is a name's that `list_kept` listed.
            let name = unsafe { moved_name(a, k) };
            if id < vars {
                self.vars[id].name = name;
            } else {
                match &mut self.structs[id - vars] {
                    StructEntry::Struct { name: n, .. } | StructEntry::Field { name: n, .. } => *n = name,
                }
            }
        }
    }

    /// A copy of the shader at the top of its arena, with the same ids; its
    /// instruction table at the arena's far end when no other holds it
    /// ([`Shader::instrs_to_far_end`]). The names are the original's:
    /// `nir_shader_clone` before a compile that changes the shader
    /// (pan_shader.c:105).
    pub fn duplicate(&self) -> Result<Self, MaliError> {
        let a = self.arena;
        let from = a.used();
        let mut instrs = AVec::new();
        instrs.to_far_end(a).map_err(oos)?;
        instrs.extend_from_slice(a, self.instrs.as_slice()).map_err(oos)?;
        let mut sh = Shader {
            arena: a,
            stage: self.stage,
            imp: self.imp,
            flrp_lowered: self.flrp_lowered,
            scratch_size: self.scratch_size,
            lowered_for: self.lowered_for,
            link_opts_run: self.link_opts_run,
            sysvals: self.sysvals,
            defs: table_copy(a, &self.defs)?,
            instrs,
            srcs: table_copy(a, &self.srcs)?,
            blocks: table_copy(a, &self.blocks)?,
            cfs: table_copy(a, &self.cfs)?,
            preds: table_copy(a, &self.preds)?,
            consts: table_copy(a, &self.consts)?,
            ixs: table_copy(a, &self.ixs)?,
            texs: table_copy(a, &self.texs)?,
            vars: table_copy(a, &self.vars)?,
            structs: table_copy(a, &self.structs)?,
            packed: (0, 0, 0),
            freed: self.freed,
        };
        sh.packed = (from, a.used(), sh.tables_sig());
        Ok(sh)
    }

    /// Drop the entries nothing reaches from the instruction, def and source
    /// tables, and number the rest again in their order: `true` when it did.
    ///
    /// The tables only grow: `nir_instr_remove` takes an instruction out of
    /// its block's list and leaves its entry, its def's and its sources'
    /// where they are, and a pass that replaces an instruction adds new
    /// entries. After the first optimisation rounds a few entries in a
    /// hundred are alive on a shader of many inlined calls (dEQP's
    /// uniform_api.random.21), and every pass sizes its own tables from
    /// the tables' lengths.
    ///
    /// Alive: an instruction in a block's list, its def, its sources, its
    /// const-index slots when it is an intrinsic, and a
    /// source in a def's use list (an `if`'s condition). The entries keep
    /// their order, so whatever a pass reads in table order it reads as
    /// before; `nir_def::index` and `nir_instr::index` are not touched.
    /// Nothing is changed, and the answer is `false`, when fewer than half
    /// of the instructions are dead ([`Shader::sweep_dead`] has no such
    /// floor), when an entry that stays names one that goes (no pass
    /// leaves the tables so; the sweep does not guess), or when the arena
    /// has no room for the sweep's three maps (the compile goes on with
    /// the tables as they are).
    ///
    /// Every `InstrId`, `DefId` and `SrcId` held outside the shader is
    /// stale after it: call it between passes, where none is.
    /// [`Shader::compact`] then gives the tables' room back.
    pub fn sweep(&mut self) -> bool {
        let live = self.instrs.as_slice().iter().filter(|i| i.linked).count();
        live * 2 <= self.instrs.len() && self.sweep_dead()
    }

    /// [`Shader::sweep`] however few entries are dead.
    pub fn sweep_dead(&mut self) -> bool {
        const DEAD: u32 = u32::MAX;
        /* the free lists name entries by the numbers the sweep changes */
        self.forget_discarded();
        let a = self.arena;
        let Ok(imap) = a.alloc_filled(self.instrs.len(), DEAD) else { return false };
        let Ok(dmap) = a.alloc_filled(self.defs.len(), DEAD) else {
            // SAFETY: the latest allocation, which nothing refers to.
            unsafe { a.give_back(imap) };
            return false;
        };
        let swept = match a.alloc_filled(self.srcs.len(), DEAD) {
            Ok(smap) => {
                let swept = self.sweep_with(imap, dmap, smap);
                // SAFETY: as the two below.
                unsafe { a.give_back(smap) };
                swept
            }
            Err(_) => false,
        };
        // SAFETY: the maps are the latest allocations, given back in
        // reverse order, and nothing refers to them any more.
        unsafe {
            a.give_back(dmap);
            a.give_back(imap);
        }
        if swept {
            self.instrs.fit_far(a);
        }
        swept
    }

    /// [`Shader::sweep`] with its three maps (old entry to new, `u32::MAX`
    /// for one that goes), each of its table's length and all `u32::MAX`.
    fn sweep_with(&mut self, imap: &mut [u32], dmap: &mut [u32], smap: &mut [u32]) -> bool {
        const DEAD: u32 = u32::MAX;
        /* what stays, marked 0 */
        for (i, ins) in self.instrs.as_slice().iter().enumerate() {
            if !ins.linked {
                continue;
            }
            imap[i] = 0;
            if !ins.def.is_none() {
                match dmap.get_mut(ins.def.ix()) {
                    Some(d) => *d = 0,
                    None => return false,
                }
            }
            let (mut s, mut left) = (ins.first_src, smap.len());
            while !s.is_none() {
                /* a list that does not end is no list */
                if left == 0 || s.ix() >= smap.len() {
                    return false;
                }
                left -= 1;
                smap[s.ix()] = 0;
                s = self.srcs[s.ix()].next_src;
            }
        }
        for (s, src) in self.srcs.as_slice().iter().enumerate() {
            if src.linked() {
                smap[s] = 0;
            }
        }
        /* every entry that stays names entries that stay */
        let ok_i = |x: InstrId| x.is_none() || imap.get(x.ix()) == Some(&0);
        let ok_d = |x: DefId| x.is_none() || dmap.get(x.ix()) == Some(&0);
        let ok_s = |x: SrcId| x.is_none() || smap.get(x.ix()) == Some(&0);
        for (i, ins) in self.instrs.as_slice().iter().enumerate() {
            if imap[i] == DEAD {
                continue;
            }
            let own_def = ins.def.is_none() || self.defs[ins.def.ix()].instr.ix() == i;
            if !(ok_i(ins.prev) && ok_i(ins.next) && ok_s(ins.first_src) && own_def) {
                return false;
            }
        }
        for (d, def) in self.defs.as_slice().iter().enumerate() {
            if dmap[d] != DEAD && !(ok_s(def.first_use) && ok_s(def.last_use) && ok_i(def.instr)) {
                return false;
            }
        }
        for (s, src) in self.srcs.as_slice().iter().enumerate() {
            if smap[s] == DEAD {
                continue;
            }
            let parent = match src.parent() {
                Parent::Instr(i) => ok_i(i) && !i.is_none(),
                Parent::If(_) => true,
            };
            if !(ok_d(src.def) && ok_s(src.prev_use) && ok_s(src.next_use) && ok_s(src.next_src) && parent) {
                return false;
            }
        }
        if !self.blocks.as_slice().iter().all(|b| ok_i(b.first) && ok_i(b.last)) {
            return false;
        }
        /* the intrinsics' const-index slots move down with their
         * instructions when they lie in the pool in the instructions'
         * order, as `intrinsic_create` and the clone leave them; else the
         * pool stays as it is */
        let mut end = 0usize;
        let mut pack_ixs = true;
        for (i, ins) in self.instrs.as_slice().iter().enumerate() {
            if let (true, Kind::Intrinsic { op, const_index, .. }) = (imap[i] != DEAD, ins.kind) {
                let at = const_index.0 as usize;
                pack_ixs &= at >= end;
                end = at + op.info().num_index_slots as usize;
            }
        }
        pack_ixs &= end <= self.ixs.len();
        let mut ixs_kept = 0usize;
        /* the new numbers, in the tables' order */
        fn number(map: &mut [u32]) -> usize {
            let mut n = 0u32;
            for m in map.iter_mut().filter(|m| **m != u32::MAX) {
                *m = n;
                n += 1;
            }
            n as usize
        }
        let (ni, nd, ns) = (number(imap), number(dmap), number(smap));
        let to_i = |x: InstrId| if x.is_none() { x } else { InstrId(imap[x.ix()]) };
        let to_d = |x: DefId| if x.is_none() { x } else { DefId(dmap[x.ix()]) };
        /* a source that goes is named by nothing that stays but the
         * condition of an `if` that is gone itself */
        let to_s = |x: SrcId| match smap.get(x.ix()) {
            Some(&m) if !x.is_none() => SrcId(m),
            _ => SrcId::NONE,
        };
        /* each entry moves down or stays, so the tables are rewritten in
         * place from their starts */
        for i in 0..imap.len() {
            if imap[i] == DEAD {
                continue;
            }
            let mut ins = self.instrs[i];
            ins.prev = to_i(ins.prev);
            ins.next = to_i(ins.next);
            ins.first_src = to_s(ins.first_src);
            ins.def = to_d(ins.def);
            if let (true, Kind::Intrinsic { op, const_index, .. }) = (pack_ixs, &mut ins.kind) {
                let (at, n) = (const_index.0 as usize, op.info().num_index_slots as usize);
                self.ixs.as_mut_slice().copy_within(at..at + n, ixs_kept);
                *const_index = ConstIx(ixs_kept as u32);
                ixs_kept += n;
            }
            self.instrs[imap[i] as usize] = ins;
        }
        for d in 0..dmap.len() {
            if dmap[d] == DEAD {
                continue;
            }
            let mut def = self.defs[d];
            def.instr = to_i(def.instr);
            def.first_use = to_s(def.first_use);
            def.last_use = to_s(def.last_use);
            self.defs[dmap[d] as usize] = def;
        }
        for s in 0..smap.len() {
            if smap[s] == DEAD {
                continue;
            }
            let mut src = self.srcs[s];
            src.def = to_d(src.def);
            src.prev_use = to_s(src.prev_use);
            src.next_use = to_s(src.next_use);
            src.next_src = to_s(src.next_src);
            if let Parent::Instr(i) = src.parent() {
                /* an index below the old one: it fits as that did */
                let set = src.set_parent(Parent::Instr(to_i(i)));
                debug_assert!(set);
            }
            self.srcs[smap[s] as usize] = src;
        }
        for b in self.blocks.as_mut_slice() {
            b.first = to_i(b.first);
            b.last = to_i(b.last);
        }
        for c in self.cfs.as_mut_slice() {
            if let CfKind::If { cond, .. } = &mut c.kind {
                *cond = to_s(*cond);
            }
        }
        self.instrs.truncate(ni);
        self.defs.truncate(nd);
        self.srcs.truncate(ns);
        if pack_ixs {
            self.ixs.truncate(ixs_kept);
        }
        true
    }

    /// The mark to take before a pass whose end [`Shader::compact`]s: where
    /// the last compact packed the shader when it is still there at the
    /// top of the arena, else `arena.used()`. Still there: nothing was
    /// allocated after it (that would have moved the bump pointer) and no
    /// table moved since (so no buffer of the region was given back for
    /// another owner to take; the free blocks above its start were
    /// forgotten then). The region is then the shader's alone, and packing
    /// from its start also takes back the buffers a table leaves there when
    /// it grows during the pass.
    pub fn compact_mark(&self) -> usize {
        let used = self.arena.used();
        let (from, to, sig) = self.packed;
        if to == used && from < used && sig == self.tables_sig() {
            from
        } else {
            used
        }
    }

    /// Keep the instruction table at the end of the shader's arena
    /// ([`AVec::to_far_end`]) until [`Shader::instrs_from_far_end`]: there
    /// it grows in place, while the translation and the passes allocate
    /// after it, instead of leaving each old buffer behind when it doubles
    /// (it is the translation's largest table, 56 bytes an instruction).
    /// `false` when another vector of the arena
    /// holds the far end. [`Shader::compact`] packs the other tables and
    /// leaves this one where it is.
    ///
    /// [`AVec::to_far_end`]: crate::shaderc::online::arena::AVec::to_far_end
    pub fn instrs_to_far_end(&mut self) -> Result<bool, MaliError> {
        self.instrs.to_far_end(self.arena).map_err(|_| MaliError::OutOfScratch)
    }

    /// Give the far end back (a no-op when the instruction table is not
    /// there): the table moves to the top of the arena, so call it after a
    /// [`Shader::compact`], when little lies below.
    pub fn instrs_from_far_end(&mut self) -> Result<(), MaliError> {
        self.instrs.from_far_end(self.arena).map_err(|_| MaliError::OutOfScratch)
    }

    /// Drop the instruction table, and the far end with it when it holds
    /// it, without copying it: for a shader nothing reads again (the
    /// product before its back end, snir/product.rs `run`).
    pub fn drop_instrs(&mut self) {
        core::mem::take(&mut self.instrs).release(self.arena);
    }

    /// The places and capacities of the shader's tables, hashed: equal
    /// while no table has moved or grown. The far-end table
    /// ([`Shader::instrs_to_far_end`]) grows where it is and gives no
    /// buffer back, so its growth does not count.
    fn tables_sig(&self) -> u64 {
        let far = |v: (usize, usize), is_far: bool| if is_far { (0, 0) } else { v };
        let raw = [
            self.defs.raw(),
            far(self.instrs.raw(), self.instrs.is_far(self.arena)),
            self.srcs.raw(),
            self.blocks.raw(),
            self.cfs.raw(),
            self.preds.raw(),
            self.consts.raw(),
            self.texs.raw(),
            self.vars.raw(),
            self.structs.raw(),
            self.ixs.raw(),
        ];
        raw.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &(p, c)| {
            let h = (h ^ p as u64).wrapping_mul(0x0000_0100_0000_01b3);
            (h ^ c as u64).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }
}

/// A copy of a shader's table, its length and a quarter as [`AVec::block`]
/// packs it.
fn table_copy<'a, T: Copy>(a: &Arena<'a>, v: &AVec<'a, T>) -> Result<AVec<'a, T>, MaliError> {
    let mut t = AVec::with_capacity(a, v.len() + v.len() / 4).map_err(oos)?;
    t.extend_from_slice(a, v.as_slice()).map_err(oos)?;
    Ok(t)
}

/// The name `s` as a block of `id` when it lies above `mark`.
fn kept_name(a: &Arena<'_>, mark: usize, s: &str, id: u32) -> Option<Kept> {
    let at = a.offset_above(mark, s.as_ptr()).filter(|_| !s.is_empty())?;
    Some(Kept { at, bytes: s.len(), reserved: s.len(), room: s.len(), to: at, id })
}

/// The name [`kept_name`] listed as `k`, where it is now.
///
/// # Safety
/// `Arena::pack_above` moved `k`, and nothing has been allocated since.
unsafe fn moved_name<'a>(a: &Arena<'a>, k: &Kept) -> &'a str {
    // SAFETY: the name's bytes were moved to `to` unchanged (UTF-8 still),
    // inside the bytes the arena keeps for the name's owner.
    unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(a.at(k.to) as *const u8, k.bytes)) }
}

/// A module's uniform rows, kept past the module ([`compact_linked`]).
pub type Rows<'a> = AVec<'a, UniformDecl<'a>>;

/// [`Shader::compact`] of a program's linked shaders and its stages'
/// uniform rows at once: they alone stay above `mark`, the front end's
/// modules and every table of the translation and the link go. Where the
/// last shader's tables start when nothing of the others lies above that:
/// it is the arena's top then, for [`Shader::compact_mark`].
///
/// # Safety
/// [`Shader::compact`]'s, for the two shaders and the rows together; the
/// shaders and the rows are of one arena.
pub unsafe fn compact_linked<'a>(
    a: &Arena<'a>,
    shaders: &mut [&mut Shader<'_, 'a>],
    rows: &mut [&mut Rows<'a>],
    mark: usize,
) -> Result<Option<usize>, MaliError> {
    a.forget_free_from(mark);
    let shaders_len = shaders.iter().map(|sh| sh.kept_len()).sum::<usize>();
    let total = shaders_len + rows.iter().map(|r| 1 + r.len()).sum::<usize>();
    let list = a.alloc_filled(total, Kept::default()).map_err(oos)?;
    let mut n = 0usize;
    let mut put = |k: Kept| {
        list[n] = k;
        n += 1;
    };
    let mut base = 0u32;
    for sh in shaders.iter() {
        sh.list_kept(mark, base, &mut put);
        base += sh.kept_len() as u32;
    }
    for r in rows.iter() {
        r.block(a, base).into_iter().for_each(&mut put);
        for (i, u) in r.as_slice().iter().enumerate() {
            kept_name(a, mark, u.name, base + 1 + i as u32).into_iter().for_each(&mut put);
        }
        base += 1 + r.len() as u32;
    }
    // SAFETY: the caller's contract, as in `Shader::compact`.
    let end = unsafe { a.pack_above(mark, &mut list[..n]) };
    let mut base = 0u32;
    for sh in shaders.iter_mut() {
        // SAFETY: the blocks were listed from `base` and just moved.
        unsafe { sh.take_moved(mark, base, &list[..n]) };
        sh.packed = (0, 0, 0);
        base += sh.kept_len() as u32;
    }
    for r in rows.iter_mut() {
        let len = r.len() as u32;
        let own = || list[..n].iter().filter(|k| (base..=base + len).contains(&k.id));
        for k in own().filter(|k| k.id == base) {
            // SAFETY: the rows' block, just moved.
            unsafe { r.relocated(a, mark, k) };
        }
        for k in own().filter(|k| k.id > base) {
            // SAFETY: a row's name, just moved.
            r[(k.id - base - 1) as usize].name = unsafe { moved_name(a, k) };
        }
        base += 1 + len;
    }
    let mut top = None;
    if let Some((last, below)) = shaders.split_last_mut() {
        let id = below.iter().map(|sh| sh.kept_len() as u32).sum::<u32>();
        let tables = list[..n].iter().filter(|k| (id..id + TABLES).contains(&k.id) && k.at >= mark);
        let from = tables.map(|k| k.to).min().unwrap_or(end);
        let own = id..id + last.kept_len() as u32;
        if !list[..n].iter().any(|k| !own.contains(&k.id) && k.to + k.room > from) {
            last.packed = (from, end, last.tables_sig());
            top = Some(from);
        }
    }
    // SAFETY: nothing refers to the list any more, and above `end` all is
    // dead (the caller's contract).
    unsafe {
        a.give_back(list);
        a.reset_to(end);
    }
    Ok(top)
}
