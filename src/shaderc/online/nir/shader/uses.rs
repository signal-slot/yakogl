// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Use lists: linking a source into its def's list, walking it, and
//! rewriting sources and uses (`nir_src_rewrite`, `nir_def_rewrite_uses`).

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    // ---- use lists ----

    /// `list_addtail(&src->use_link, &src->ssa->uses)`.
    pub(in super::super) fn use_link(&mut self, s: SrcId) {
        let src = &mut self.srcs[s.ix()];
        let def = &mut self.defs[src.def.ix()];
        let last = def.last_use;
        src.prev_use = last;
        src.next_use = SrcId::NONE;
        src.set_linked(true);
        def.last_use = s;
        if last.is_none() {
            def.first_use = s;
        } else {
            self.srcs[last.ix()].next_use = s;
        }
    }

    /// `list_del(&src->use_link)`.
    pub(super) fn use_unlink(&mut self, s: SrcId) {
        let src = &mut self.srcs[s.ix()];
        let (d, prev, next) = (src.def, src.prev_use, src.next_use);
        src.prev_use = SrcId::NONE;
        src.next_use = SrcId::NONE;
        src.set_linked(false);
        if prev.is_none() || next.is_none() {
            let def = &mut self.defs[d.ix()];
            if prev.is_none() {
                def.first_use = next;
            }
            if next.is_none() {
                def.last_use = prev;
            }
        }
        if !prev.is_none() {
            self.srcs[prev.ix()].next_use = next;
        }
        if !next.is_none() {
            self.srcs[next.ix()].prev_use = prev;
        }
    }

    /// The first use in `d`'s list, `NONE` when it has none; with
    /// [`Shader::next_use`] this is the `_safe` walk (save the next before
    /// changing the current one).
    pub fn first_use(&self, d: DefId) -> SrcId {
        self.def(d).first_use
    }

    pub fn next_use(&self, s: SrcId) -> SrcId {
        self.srcs[s.ix()].next_use
    }

    /// `nir_foreach_use_including_if`: every use, in list order.
    pub fn foreach_use_including_if(&self, d: DefId) -> UseIter<'_, 'r, 'a> {
        UseIter { sh: self, next: self.def(d).first_use, filter: UseFilter::All }
    }

    /// `nir_foreach_use`: the instruction uses, in list order.
    pub fn foreach_use(&self, d: DefId) -> UseIter<'_, 'r, 'a> {
        UseIter { sh: self, next: self.def(d).first_use, filter: UseFilter::Instr }
    }

    /// `nir_foreach_if_use`: the `if` uses, in list order.
    pub fn foreach_if_use(&self, d: DefId) -> UseIter<'_, 'r, 'a> {
        UseIter { sh: self, next: self.def(d).first_use, filter: UseFilter::If }
    }

    /// `nir_def_is_unused` (nir.h:4966).
    pub fn def_is_unused(&self, d: DefId) -> bool {
        self.def(d).first_use.is_none()
    }

    /// `nir_src_rewrite` (nir.h:4873-4880): unlink, then append at the tail
    /// of the new def's list. A source of an instruction not in a block is
    /// in no list and only changes its def (Mesa's passes assign
    /// `nir_src_for_ssa` there).
    pub fn src_rewrite(&mut self, s: SrcId, new: DefId) {
        if !self.srcs[s.ix()].linked() {
            self.srcs[s.ix()].def = new;
            return;
        }
        self.use_unlink(s);
        self.srcs[s.ix()].def = new;
        self.use_link(s);
    }

    /// `nir_def_rewrite_uses` (nir.c:1739-1745): every use of `old`, `if`
    /// uses included, in list order (the `_safe` walk).
    pub fn def_rewrite_uses(&mut self, old: DefId, new: DefId) {
        /* Mesa asserts; the walk would not end. */
        debug_assert!(old != new);
        if old == new {
            return;
        }
        let mut s = self.first_use(old);
        while !s.is_none() {
            let next = self.next_use(s);
            self.src_rewrite(s, new);
            s = next;
        }
    }

    /// `nir_def_rewrite_uses_after` (nir.h:4936): after the instruction
    /// that defines `new`.
    pub fn def_rewrite_uses_after(&mut self, old: DefId, new: DefId) {
        let after = self.def_instr(new);
        self.def_rewrite_uses_after_instr(old, new, after);
    }

    /// `nir_def_rewrite_uses_after_instr` (nir.c:1802-1823): the uses not
    /// between `old`'s instruction and `after_me` (inclusive of
    /// `after_me`); `if` uses always.
    pub fn def_rewrite_uses_after_instr(&mut self, old: DefId, new: DefId, after_me: InstrId) {
        if old == new {
            return;
        }
        let start = self.def_instr(old);
        let mut s = self.first_use(old);
        while !s.is_none() {
            let next = self.next_use(s);
            if let Parent::Instr(user) = self.src(s).parent {
                if self.is_instr_between(start, after_me, user) {
                    s = next;
                    continue;
                }
            }
            self.src_rewrite(s, new);
            s = next;
        }
    }

    /// `is_instr_between` (nir.c:1770-1789): `between` is in (start, end],
    /// searched backwards from `end`.
    fn is_instr_between(&self, start: InstrId, end: InstrId, between: InstrId) -> bool {
        if self.instr(between).block != self.instr(start).block {
            return false;
        }
        let mut end = end;
        while start != end {
            if between == end {
                return true;
            }
            end = self.instr_prev(end);
            debug_assert!(!end.is_none());
        }
        false
    }
}
