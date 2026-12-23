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

/// The shader's tables, ids 0 to 9 of the blocks; the names follow.
const TABLES: u32 = 10;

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
        let names = self.vars.len() + self.structs.len();
        let list = a.alloc_filled(TABLES as usize + names, Kept::default()).map_err(|_| MaliError::OutOfScratch)?;
        let mut n = 0usize;
        {
            let mut put = |k: Option<Kept>| {
                if let Some(k) = k {
                    list[n] = k;
                    n += 1;
                }
            };
            put(self.defs.block(a, 0));
            put(self.instrs.block(a, 1));
            put(self.srcs.block(a, 2));
            put(self.blocks.block(a, 3));
            put(self.cfs.block(a, 4));
            put(self.preds.block(a, 5));
            put(self.consts.block(a, 6));
            put(self.texs.block(a, 7));
            put(self.vars.block(a, 8));
            put(self.structs.block(a, 9));
            let name = |s: &str, id: usize| {
                let at = a.offset_above(mark, s.as_ptr()).filter(|_| !s.is_empty())?;
                Some(Kept { at, bytes: s.len(), reserved: s.len(), room: s.len(), to: at, id: id as u32 })
            };
            let base = TABLES as usize;
            for (i, v) in self.vars.as_slice().iter().enumerate() {
                put(name(v.name, base + i));
            }
            let base = base + self.vars.len();
            for (i, e) in self.structs.as_slice().iter().enumerate() {
                let (StructEntry::Struct { name: s, .. } | StructEntry::Field { name: s, .. }) = e;
                put(name(s, base + i));
            }
        }
        // SAFETY: the caller's contract: above `mark` only the blocks listed
        // are alive (and the list, allocated after forget_free_from at the
        // top or below `mark`); every block is inside the handed-out bytes.
        let end = unsafe { a.pack_above(mark, &mut list[..n]) };
        let vars = TABLES as usize + self.vars.len();
        for k in &list[..n] {
            // SAFETY: each block is the table's that `block` listed, moved
            // by pack_above with `mark`; nothing was allocated since.
            unsafe {
                match k.id {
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
                    _ => {}
                }
            }
        }
        /* the names, now that the tables are at their places */
        for k in &list[..n] {
            let id = k.id as usize;
            if id < TABLES as usize {
                continue;
            }
            // SAFETY: the name's bytes were moved to `to` unchanged (UTF-8
            // still), inside the bytes the arena keeps for the shader.
            let moved = |len: usize| unsafe {
                core::str::from_utf8_unchecked(core::slice::from_raw_parts(a.at(k.to) as *const u8, len))
            };
            if id < vars {
                let v = &mut self.vars[id - TABLES as usize];
                v.name = moved(v.name.len());
            } else {
                match &mut self.structs[id - vars] {
                    StructEntry::Struct { name, .. } | StructEntry::Field { name, .. } => *name = moved(name.len()),
                }
            }
        }
        // SAFETY: nothing refers to the list any more, and above `end` all
        // is dead (the caller's contract; the blocks were packed below it).
        unsafe {
            a.give_back(list);
            a.reset_to(end);
        }
        self.packed = (mark, end, self.tables_sig());
        Ok(())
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
    /// (it is the translation's largest table, 80 bytes an instruction).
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
        ];
        raw.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &(p, c)| {
            let h = (h ^ p as u64).wrapping_mul(0x0000_0100_0000_01b3);
            (h ^ c as u64).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }
}
