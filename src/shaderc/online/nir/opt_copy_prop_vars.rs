// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2016 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_copy_prop_vars.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c (nir_vec_scalars)
// Upstream-Copyright: Copyright (C) 2009, 2014, 2016, 2018 Intel Corporation
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h, nir_builder.c)
// Upstream-Copyright: Copyright (C) 2021 Google (nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_copy_prop_vars`: a load of a variable whose value is known
//! from an earlier store, copy or load in the same stretch of code takes
//! that value (or reads the copy's source instead); a store or copy of
//! the value the variable already holds is removed.
//!
//! The walk is Mesa's (`copy_prop_vars_cf_node`, :1474-1560): the function
//! body in order, each `if` branch on a copy of the entries known before
//! it, then the entries a write inside the `if` may touch dropped
//! (`invalidate_copies_for_cf_node`, :964-998, with the writes
//! `gather_vars_written`, :150-345, collected before the walk). A loop is
//! walked as Mesa walks it: the entries a write inside may touch dropped
//! first, then the body on a copy of the rest.
//!
//! Mesa keeps the entries in one array per variable, removing by moving
//! the last entry into the gap (`copy_entry_remove`, :428-446). Here all
//! entries are in one array with their variable, and a variable's entries
//! in it keep the order they would have in that variable's array: a
//! removal moves the variable's last entry into the gap. Every deref of an
//! ES 2 shader chases back to a variable, so the array of derefs that do
//! not (`copies->arr`) stays empty; no variable is an SSBO or shared.
//!
//! Mesa clones the entries for each branch and loop body and frees the
//! clone after it. In the scratch arena nothing is freed on its own, so
//! here a branch works on the one array and records how to undo each
//! change ([`Undo`]); at its end the changes are undone, the latest first,
//! which gives back the array as it was, order included
//! ([`Copies::end_branch`]). What is held is then the changes of the
//! branches open at once, not every known entry per branch. Mesa
//! drops the writes of an `if` or loop in its hash table's order; here
//! they go in program order.
//!
//! Of the other intrinsics Mesa's walk names, an ES 2 shader has none, and
//! no access is volatile. A store of some components over an entry whose
//! value is a copy's source (Mesa then reads its union as SSA defs) is
//! refused by name.

use super::super::MaliError;
use super::deref::{self, cmp, Path};
use super::nir_builder::{channel, scalar_chase_movs as chase_movs};
use super::{
    metadata, mode, op_vec, AluSrc, Builder, CfId, CfKind, CfList, Cursor, DefId, DerefType, InstrId, Kind, NirIndex,
    NirIntrinsic, PassError, Shader, Stage, VarId,
};
use crate::shaderc::online::arena::{AVec, Arena};

const PASS: &str = "nir_opt_copy_prop_vars";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oos(_: crate::shaderc::online::arena::ArenaError) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// `struct value` (:85-94): an SSA value, per component the def and its
/// channel (`NONE` for a component not known), or a deref (a copy's
/// source).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Value {
    is_ssa: bool,
    def: [DefId; 4],
    comp: [u8; 4],
    deref: InstrId,
}

const NO_VALUE: Value = Value { is_ssa: false, def: [DefId::NONE; 4], comp: [0; 4], deref: InstrId::NONE };

/// `value_set_ssa_components` (:96-105).
fn ssa_components(def: DefId, n: u8) -> Value {
    let mut v = NO_VALUE;
    v.is_ssa = true;
    for i in 0..n as usize {
        v.def[i] = def;
        v.comp[i] = i as u8;
    }
    v
}

/// `struct copy_entry` (:107-111) with the variable its dst chases to.
#[derive(Clone, Copy)]
struct Entry {
    var: VarId,
    dst: InstrId,
    src: Value,
}

/// How to undo one change of the entries made inside a branch.
#[derive(Clone, Copy)]
enum Undo {
    /// An entry was added at the end of the array.
    Create,
    /// Entry `k` (`was`) was removed: the entry at `last` took its place
    /// (`k` itself when it was its variable's last) and those after `last`
    /// moved down one.
    Remove { k: u32, last: u32, was: Entry },
    /// The value of entry `k` (`was`) was changed.
    Set { k: u32, was: Value },
}

/// `struct copies`: the entries of every variable, see the module doc.
/// Every change goes through [`Copies::create`], [`Copies::remove`] and
/// [`Copies::set_value`], which record it while a branch is open.
struct Copies<'a> {
    e: AVec<'a, Entry>,
    /// The changes made inside the open branches, in order.
    undo: AVec<'a, Undo>,
    /// The branches and loop bodies open: outside them nothing is undone.
    open: u32,
}

impl<'a> Copies<'a> {
    fn new() -> Copies<'a> {
        Copies { e: AVec::new(), undo: AVec::new(), open: 0 }
    }

    fn record(&mut self, a: &Arena<'a>, u: Undo) -> R<()> {
        if self.open > 0 {
            self.undo.push(a, u).map_err(oos)?;
        }
        Ok(())
    }

    /// The start of a branch, where Mesa clones the entries. The result is
    /// for [`Copies::end_branch`].
    fn begin_branch(&mut self) -> usize {
        self.open += 1;
        self.undo.len()
    }

    /// The end of the branch that began at `mark`: the entries, their
    /// order and their values are again what they were there.
    fn end_branch(&mut self, a: &Arena<'a>, mark: usize) -> R<()> {
        while self.undo.len() > mark {
            match self.undo.pop() {
                Some(Undo::Create) => {
                    self.e.pop();
                }
                Some(Undo::Remove { k, last, was }) => {
                    let (k, last) = (k as usize, last as usize);
                    let moved = if k == last { was } else { self.e[k] };
                    let n = self.e.len();
                    /* room for the entry at `last`; the array held it before,
                     * so this takes nothing from the arena */
                    self.e.push(a, moved).map_err(oos)?;
                    self.e.as_mut_slice().copy_within(last..n, last + 1);
                    self.e[last] = moved;
                    self.e[k] = was;
                }
                Some(Undo::Set { k, was }) => self.e[k as usize].src = was,
                None => break,
            }
        }
        self.open -= 1;
        Ok(())
    }

    /// `copy_entry_remove` (:428-446) of entry `k` from its variable's
    /// array: the variable's last entry takes its place. `tracked` (the
    /// `relocated_entry`) follows the entry it names.
    fn remove(&mut self, a: &Arena<'a>, k: usize, tracked: &mut Option<usize>) -> R<()> {
        let was = self.e[k];
        let last = (k..self.e.len()).rev().find(|&j| self.e[j].var == was.var).expect("the entry itself");
        self.record(a, Undo::Remove { k: k as u32, last: last as u32, was })?;
        if *tracked == Some(last) {
            *tracked = Some(k);
        }
        self.e[k] = self.e[last];
        let s = self.e.as_mut_slice();
        s.copy_within(last + 1.., last);
        self.e.pop();
        if let Some(t) = tracked {
            if *t > last {
                *t -= 1;
            }
        }
        Ok(())
    }

    /// `copy_entry_create` (:406-421): at the end of the variable's array.
    /// `var` is the variable `dst` chases to.
    fn create(&mut self, a: &Arena<'a>, var: VarId, dst: InstrId) -> R<usize> {
        self.record(a, Undo::Create)?;
        self.e.push(a, Entry { var, dst, src: NO_VALUE }).map_err(oos)?;
        Ok(self.e.len() - 1)
    }

    /// [`value_set_from_value`] on the value of entry `k`.
    fn set_value(&mut self, a: &Arena<'a>, k: usize, from: &Value, base_index: usize, write_mask: u32) -> R<()> {
        self.record(a, Undo::Set { k: k as u32, was: self.e[k].src })?;
        value_set_from_value(&mut self.e[k].src, from, base_index, write_mask)
    }
}

struct State {
    progress: bool,
    has_non_ssa_src_entries: bool,
}

/// `value_equals_store_src` (:131-148). For a deref value Mesa reads the
/// union's pointers as defs, which equal no def: no component.
fn value_equals_store_src(sh: &Shader, value: &Value, store: InstrId, num_components: u8) -> u32 {
    if !value.is_ssa {
        return 0;
    }
    let write_mask = sh.index(store, NirIndex::WriteMask).unwrap_or(0) as u32;
    let src = sh.src_def(sh.instr_src(store, 1));
    let mut equals = 0;
    for i in 0..num_components as usize {
        let (d, c) = chase_movs(sh, src, i as u8);
        if write_mask & (1 << i) != 0 && value.def[i] == d && value.comp[i] == c {
            equals |= 1 << i;
        }
    }
    equals
}

/// `is_array_deref_of_vector` (:448-455).
fn is_array_deref_of_vector(sh: &Shader, d: InstrId) -> bool {
    deref::deref(sh, d).deref_type == DerefType::Array && deref::is_vector(deref::deref(sh, deref::parent(sh, d)).ty)
}

/// `lookup_entry_for_deref` (:457-480): the entry, and whether it is equal.
fn lookup_entry_for_deref(sh: &Shader, copies: &Copies, d: InstrId, allowed: u32) -> R<Option<(usize, bool)>> {
    let var = deref::deref(sh, d).var;
    let mut found = None;
    for k in 0..copies.e.len() {
        if copies.e[k].var != var {
            continue;
        }
        let result = deref::compare(sh, PASS, copies.e[k].dst, d)?;
        if result & allowed != 0 {
            if result & cmp::EQUAL != 0 {
                return Ok(Some((k, true)));
            }
            found = Some((k, false));
        }
    }
    Ok(found)
}

/// `lookup_entry_and_kill_aliases` (:534-622) on a variable's deref:
/// Mesa's fast path for variables other than SSBOs and shared ones. With
/// `remove_entry` the equal entry goes too (`kill_aliases`); otherwise it
/// is returned.
fn lookup_entry_and_kill_aliases<'a>(
    sh: &Shader<'_, 'a>,
    st: &State,
    copies: &mut Copies<'a>,
    d: InstrId,
    remove_entry: bool,
) -> R<Option<usize>> {
    let var = deref::deref(sh, d).var;
    let mut entry: Option<usize> = None;
    /* lookup_entry_and_kill_aliases_copy_array (:504-532) */
    let mut k = copies.e.len();
    while k > 0 {
        k -= 1;
        if copies.e[k].var != var {
            continue;
        }
        let comp = deref::compare(sh, PASS, copies.e[k].dst, d)?;
        if comp & cmp::EQUAL != 0 {
            if remove_entry {
                copies.remove(sh.arena, k, &mut None)?;
            } else {
                entry = Some(k);
            }
        } else {
            /* the dst may alias the write, or (a copy's entry) its source */
            let src_alias = !copies.e[k].src.is_ssa
                && comp & cmp::MAY_ALIAS == 0
                && deref::compare(sh, PASS, copies.e[k].src.deref, d)? & cmp::MAY_ALIAS != 0;
            if comp & cmp::MAY_ALIAS != 0 || src_alias {
                copies.remove(sh.arena, k, &mut entry)?;
            }
        }
    }
    /* the other variables of the mode: their sources (:594-617) */
    if st.has_non_ssa_src_entries {
        let m = sh.var(var).mode;
        let mut k = copies.e.len();
        while k > 0 {
            k -= 1;
            let e = copies.e[k];
            if e.var == var || sh.var(e.var).mode != m || e.src.is_ssa {
                continue;
            }
            if deref::compare(sh, PASS, e.src.deref, d)? & cmp::MAY_ALIAS != 0 {
                copies.remove(sh.arena, k, &mut entry)?;
            }
        }
    }
    Ok(entry)
}

/// `get_entry_and_kill_aliases` (:638-651).
fn get_entry_and_kill_aliases<'a>(sh: &Shader<'_, 'a>, st: &State, copies: &mut Copies<'a>, d: InstrId) -> R<usize> {
    match lookup_entry_and_kill_aliases(sh, st, copies, d, false)? {
        Some(k) => Ok(k),
        None => copies.create(sh.arena, deref::deref(sh, d).var, d),
    }
}

/// `value_set_from_value` (:675-698).
fn value_set_from_value(value: &mut Value, from: &Value, base_index: usize, write_mask: u32) -> R<()> {
    if from.is_ssa {
        /* the union's deref and path overlay def[0] and def[1] */
        if !value.is_ssa && !value.deref.is_none() && (write_mask << base_index) & 0x3 != 0x3 {
            return refuse("a store of some components over a copy's entry");
        }
        value.is_ssa = true;
        for i in 0..4 {
            if write_mask & (1 << i) != 0 {
                value.def[base_index + i] = from.def[i];
                value.comp[base_index + i] = from.comp[i];
            }
        }
    } else {
        /* a deref value always writes everything */
        value.is_ssa = false;
        value.deref = from.deref;
    }
    Ok(())
}

/// `nir_vec_scalars` (nir_builder.c:403-425).
fn vec_scalars(b: &mut Builder, defs: &[DefId], comps: &[u8]) -> R<DefId> {
    let n = defs.len();
    let op = op_vec(n as u32).ok_or(PassError::Mali(MaliError::Arithmetic))?;
    let mut srcs = [AluSrc::from(defs[0]); 4];
    for k in 0..n {
        srcs[k] = AluSrc::swz(defs[k], &[comps[k]]);
    }
    Ok(b.alu_comps(op, n as u8, &srcs[..n])?)
}

/// The cursor `nir_instr_remove` returns (nir.h:4806-4818), and the
/// removal.
fn instr_remove_cursor(sh: &mut Shader, i: InstrId) -> Cursor {
    let prev = sh.instr_prev(i);
    let at = if prev.is_none() { Cursor::BeforeBlock(sh.instr(i).block) } else { Cursor::AfterInstr(prev) };
    sh.instr_remove(i);
    at
}

/// What a load from an entry gives: the value and where the builder's
/// cursor is after it (`b->cursor`), or `None` when the instruction stays
/// as it is.
type Loaded = Option<(Value, Cursor)>;

/// `load_element_from_ssa_entry_value` (:700-735).
fn load_element_from_ssa_entry_value(sh: &mut Shader, entry: &Entry, intrin: InstrId, index: usize) -> R<Loaded> {
    if entry.src.def[index].is_none() {
        return Ok(None);
    }
    let at = instr_remove_cursor(sh, intrin);
    let mut b = Builder::at(sh, at);
    let def = channel(&mut b, entry.src.def[index], entry.src.comp[index])?;
    Ok(Some((ssa_components(def, 1), b.cursor)))
}

/// `load_from_ssa_entry_value` (:737-833) for a load or a copy
/// (`intrin`). The instruction is removed unless the vector built reads
/// it.
fn load_from_ssa_entry_value(sh: &mut Shader, entry: &Entry, intrin: InstrId, src: InstrId) -> R<Loaded> {
    if is_array_deref_of_vector(sh, src) {
        if let Some(index) = deref::const_index(sh, src) {
            return load_element_from_ssa_entry_value(sh, entry, intrin, index as usize);
        }
        /* An SSA copy_entry for the vector won't help indirect load. */
        if deref::is_vector(deref::deref(sh, entry.dst).ty) {
            return Ok(None);
        }
    }
    let value = entry.src;
    let n = deref::vector_elements(deref::deref(sh, entry.dst).ty) as usize;
    let mut available = 0u32;
    let mut all_same = true;
    for i in 0..n {
        if !value.def[i].is_none() {
            available |= 1 << i;
        }
        if value.def[i] != value.def[0] || value.comp[i] != i as u8 {
            all_same = false;
        }
    }
    let is_load = matches!(sh.instr(intrin).kind, Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. });
    if all_same {
        if value.def[0].is_none() {
            return refuse("a load of a component never stored");
        }
        let at = instr_remove_cursor(sh, intrin);
        return Ok(Some((value, at)));
    }
    if available != (1 << n) - 1 && is_load && available & sh.def_components_read(sh.instr(intrin).def) == 0 {
        return Ok(None);
    }
    let mut b = Builder::at(sh, Cursor::AfterInstr(intrin));
    let mut load_def = if is_load { b.sh.instr(intrin).def } else { DefId::NONE };
    let mut keep_intrin = false;
    let mut defs = [DefId::NONE; 4];
    let mut comps = [0u8; 4];
    for i in 0..n {
        if !value.def[i].is_none() {
            defs[i] = value.def[i];
            comps[i] = value.comp[i];
        } else {
            /* re-use a channel of the load */
            if load_def.is_none() {
                load_def = deref::build_load(&mut b, entry.dst)?;
            }
            if b.sh.def_instr(load_def) == intrin {
                keep_intrin = true;
            }
            defs[i] = load_def;
            comps[i] = i as u8;
        }
    }
    let vec = vec_scalars(&mut b, &defs[..n], &comps[..n])?;
    let at = b.cursor;
    if !keep_intrin {
        sh.instr_remove(intrin);
    }
    Ok(Some((ssa_components(vec, n as u8), at)))
}

/// `specialize_wildcards` (:835-885): `d` (the entry's source) with its
/// wildcards from `specific` (the load's deref), guided by `guide` (the
/// entry's dst).
fn specialize_wildcards(b: &mut Builder, d: &Path, guide: &Path, specific: &Path) -> Result<InstrId, MaliError> {
    let mut k = 1;
    let mut ret_tail = d.p[0];
    while k < d.n {
        if deref::deref(b.sh, d.p[k]).deref_type == DerefType::ArrayWildcard {
            break;
        }
        ret_tail = d.p[k];
        k += 1;
    }
    let (mut g, mut s) = (1, 1);
    while k < d.n {
        if deref::deref(b.sh, d.p[k]).deref_type == DerefType::ArrayWildcard {
            while g < guide.n && deref::deref(b.sh, guide.p[g]).deref_type != DerefType::ArrayWildcard {
                g += 1;
                s += 1;
            }
            ret_tail = deref::build_follower(b, ret_tail, specific.p[s])?;
            g += 1;
            s += 1;
        } else {
            ret_tail = deref::build_follower(b, ret_tail, d.p[k])?;
        }
        k += 1;
    }
    Ok(ret_tail)
}

/// `load_from_deref_entry_value` (:887-948): the instruction removed, the
/// deref it reads from built.
fn load_from_deref_entry_value(sh: &mut Shader, entry: &Entry, intrin: InstrId, src: InstrId) -> R<Loaded> {
    let mut value = entry.src;
    let at = instr_remove_cursor(sh, intrin);
    let entry_dst_path = deref::path(sh, PASS, entry.dst)?;
    let src_path = deref::path(sh, PASS, src)?;
    let mut need_to_specialize_wildcards = false;
    let mut k = 1;
    while k < entry_dst_path.n && k < src_path.n {
        if deref::deref(sh, src_path.p[k]).deref_type == DerefType::Array
            && deref::deref(sh, entry_dst_path.p[k]).deref_type == DerefType::ArrayWildcard
        {
            need_to_specialize_wildcards = true;
        }
        k += 1;
    }
    if k < entry_dst_path.n {
        return refuse("an entry longer than the deref it is read for");
    }
    let mut b = Builder::at(sh, at);
    if need_to_specialize_wildcards {
        let entry_src_path = deref::path(b.sh, PASS, entry.src.deref)?;
        value.deref = specialize_wildcards(&mut b, &entry_src_path, &entry_dst_path, &src_path)?;
    }
    /* a longer source extends the entry's deref */
    while k < src_path.n {
        value.deref = deref::build_follower(&mut b, value.deref, src_path.p[k])?;
        k += 1;
    }
    Ok(Some((value, b.cursor)))
}

/// `try_load_from_entry` (:950-962).
fn try_load_from_entry(sh: &mut Shader, entry: Option<&Entry>, intrin: InstrId, src: InstrId) -> R<Loaded> {
    let Some(entry) = entry else { return Ok(None) };
    if entry.src.is_ssa {
        load_from_ssa_entry_value(sh, entry, intrin, src)
    } else {
        load_from_deref_entry_value(sh, entry, intrin, src)
    }
}

/// The `load_deref` case of `copy_prop_vars_block` (:1132-1243).
fn load_deref<'a>(sh: &mut Shader<'_, 'a>, st: &mut State, copies: &mut Copies<'a>, intrin: InstrId) -> R<()> {
    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 0)))?;
    /* nir_var_read_only_modes & ~nir_var_vec_indexable_modes */
    if deref::mode_must_be(sh, src, mode::SHADER_IN | mode::UNIFORM) {
        return Ok(());
    }
    let Kind::Intrinsic { num_components, .. } = sh.instr(intrin).kind else { return Ok(()) };
    let mut vec_index = 0usize;
    let mut vec_src = src;
    if is_array_deref_of_vector(sh, src) {
        if let Some(k) = deref::const_index(sh, src) {
            vec_src = deref::parent(sh, src);
            let vec_comps = deref::vector_elements(deref::deref(sh, vec_src).ty) as u64;
            if k >= vec_comps {
                /* Loading from an invalid index yields an undef */
                let bits = sh.def(sh.instr(intrin).def).bits;
                let at = instr_remove_cursor(sh, intrin);
                let u = Builder::at(sh, at).undef(1, bits)?;
                let old = sh.instr(intrin).def;
                sh.def_rewrite_uses(old, u);
                st.progress = true;
                return Ok(());
            }
            vec_index = k as usize;
        }
    }
    let src_entry = lookup_entry_for_deref(sh, copies, src, cmp::A_CONTAINS_B)?;
    let load_def = sh.instr(intrin).def;
    let e = src_entry.map(|(k, _)| copies.e[k]);
    let value = match try_load_from_entry(sh, e.as_ref(), intrin, src)? {
        Some((v, at)) => {
            st.progress = true;
            if v.is_ssa {
                if sh.instr(intrin).linked {
                    /* the load stays inside the vector built */
                    sh.def_rewrite_uses_after(load_def, v.def[0]);
                } else {
                    sh.def_rewrite_uses(load_def, v.def[0]);
                }
                v
            } else {
                /* a load of the copy's source instead */
                let s = sh.instr_src(intrin, 0);
                let d = sh.instr(v.deref).def;
                sh.src_rewrite(s, d);
                sh.instr_insert(at, intrin)?;
                ssa_components(load_def, num_components)
            }
        }
        None => ssa_components(load_def, num_components),
    };
    /* Store the value back for the next load: an exact match. */
    let mut entry = src_entry.filter(|&(_, equal)| equal).map(|(k, _)| k);
    if src != vec_src {
        entry = lookup_entry_for_deref(sh, copies, vec_src, cmp::EQUAL)?.map(|(k, _)| k);
    }
    let k = match entry {
        Some(k) => k,
        None => copies.create(sh.arena, deref::deref(sh, vec_src).var, vec_src)?,
    };
    copies.set_value(sh.arena, k, &value, vec_index, (1u32 << num_components) - 1)
}

/// The `store_deref` case of `copy_prop_vars_block` (:1245-1326).
fn store_deref<'a>(sh: &mut Shader<'_, 'a>, st: &mut State, copies: &mut Copies<'a>, intrin: InstrId) -> R<()> {
    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 0)))?;
    let Kind::Intrinsic { num_components, .. } = sh.instr(intrin).kind else { return Ok(()) };
    let mut vec_index = 0usize;
    let mut vec_dst = dst;
    if is_array_deref_of_vector(sh, dst) {
        if let Some(k) = deref::const_index(sh, dst) {
            vec_dst = deref::parent(sh, dst);
            let vec_comps = deref::vector_elements(deref::deref(sh, vec_dst).ty) as u64;
            if k >= vec_comps {
                /* Storing to an invalid index is a no-op. */
                sh.instr_remove(intrin);
                st.progress = true;
                return Ok(());
            }
            vec_index = k as usize;
        }
    }
    let wrmask = sh.index(intrin, NirIndex::WriteMask).unwrap_or(0) as u32;
    let entry = lookup_entry_for_deref(sh, copies, dst, cmp::EQUAL)?;
    let equals_mask = match entry {
        Some((k, _)) => value_equals_store_src(sh, &copies.e[k].src, intrin, num_components),
        None => 0,
    };
    if equals_mask == wrmask {
        /* the store is redundant */
        sh.instr_remove(intrin);
        st.progress = true;
        return Ok(());
    }
    let fs_output = sh.stage == Stage::Fragment && deref::mode_may_be(sh, dst, mode::SHADER_OUT);
    let remove_mask = equals_mask & wrmask;
    if !fs_output && remove_mask != 0 {
        sh.set_index(intrin, NirIndex::WriteMask, (wrmask & !equals_mask) as i32);
        /* the channels trimmed off become undefs */
        let value = sh.src_def(sh.instr_src(intrin, 1));
        let bits = sh.def(value).bits;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(intrin));
        let undef = b.undef(1, bits)?;
        let mut channels = [DefId::NONE; 4];
        for (i, c) in channels.iter_mut().enumerate().take(num_components as usize) {
            *c = if remove_mask & (1 << i) != 0 { undef } else { channel(&mut b, value, i as u8)? };
        }
        let vec = super::nir_builder::vec(&mut b, &channels[..num_components as usize])?;
        let s = sh.instr_src(intrin, 1);
        sh.src_rewrite(s, vec);
        st.progress = true;
    }
    let value = ssa_components(sh.src_def(sh.instr_src(intrin, 1)), num_components);
    let wrmask = sh.index(intrin, NirIndex::WriteMask).unwrap_or(0) as u32;
    let k = get_entry_and_kill_aliases(sh, st, copies, vec_dst)?;
    copies.set_value(sh.arena, k, &value, vec_index, wrmask)
}

/// The `copy_deref` case of `copy_prop_vars_block` (:1328-1399).
fn copy_deref<'a>(sh: &mut Shader<'_, 'a>, st: &mut State, copies: &mut Copies<'a>, intrin: InstrId) -> R<()> {
    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 0)))?;
    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 1)))?;
    let num_components = deref::vector_elements(deref::deref(sh, dst).ty);
    let full_mask = (1u32 << num_components) - 1;
    if deref::compare(sh, PASS, src, dst)? & cmp::EQUAL != 0 {
        /* a self-copy */
        sh.instr_remove(intrin);
        st.progress = true;
        return Ok(());
    }
    let element_of_vector =
        |sh: &Shader, d: InstrId| is_array_deref_of_vector(sh, d) && deref::const_index(sh, d).is_some();
    if element_of_vector(sh, src) || element_of_vector(sh, dst) {
        lookup_entry_and_kill_aliases(sh, st, copies, dst, true)?;
        return Ok(());
    }
    let src_entry = lookup_entry_for_deref(sh, copies, src, cmp::A_CONTAINS_B)?;
    let e = src_entry.map(|(k, _)| copies.e[k]);
    let value = match try_load_from_entry(sh, e.as_ref(), intrin, src)? {
        Some((v, at)) => {
            /* the copy is removed */
            if v.is_ssa {
                deref::build_store(&mut Builder::at(sh, at), dst, v.def[0], full_mask)?;
            } else {
                if deref::compare(sh, PASS, v.deref, dst)? & cmp::EQUAL != 0 {
                    /* it would be a self-copy: gone */
                    st.progress = true;
                    return Ok(());
                }
                let s = sh.instr_src(intrin, 1);
                let d = sh.instr(v.deref).def;
                sh.src_rewrite(s, d);
                sh.instr_insert(at, intrin)?;
            }
            st.progress = true;
            v
        }
        None => {
            st.has_non_ssa_src_entries = true;
            Value { deref: src, ..NO_VALUE }
        }
    };
    let k = get_entry_and_kill_aliases(sh, st, copies, dst)?;
    copies.set_value(sh.arena, k, &value, 0, full_mask)
}

/// `copy_prop_vars_block` (:1008-1450).
fn copy_prop_vars_block<'a>(
    sh: &mut Shader<'_, 'a>,
    st: &mut State,
    copies: &mut Copies<'a>,
    block: super::BlockId,
) -> R<()> {
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        let next = sh.instr_next(i);
        if let Kind::Intrinsic { op, .. } = sh.instr(i).kind {
            match op {
                NirIntrinsic::LoadDeref => load_deref(sh, st, copies, i)?,
                NirIntrinsic::StoreDeref => store_deref(sh, st, copies, i)?,
                NirIntrinsic::CopyDeref => copy_deref(sh, st, copies, i)?,
                _ => {}
            }
        }
        i = next;
    }
    Ok(())
}

/// The `if`s and loops around a list: the innermost, then the chain of
/// those around it.
#[derive(Clone, Copy)]
struct Outer<'o> {
    node: CfId,
    up: Option<&'o Outer<'o>>,
}

/// `gather_vars_written` (:150-345) of every `if` and loop: the derefs its
/// blocks store or copy to, in program order, as (the node, the deref).
/// `outer` is the chain of nodes around `list` (none at the top), as deep
/// as the control flow: Mesa's recursion has no bound either.
fn gather_vars_written<'a>(
    sh: &Shader<'_, 'a>,
    list: CfList,
    outer: Option<&Outer<'_>>,
    out: &mut AVec<'a, (CfId, InstrId)>,
) -> R<()> {
    let mut c = list.first;
    while !c.is_none() {
        let inner_lists: [CfList; 2] = match sh.cf(c).kind {
            CfKind::Block(b) => {
                for i in sh.block_instrs(b) {
                    if let Kind::Intrinsic { op: NirIntrinsic::StoreDeref | NirIntrinsic::CopyDeref, .. } =
                        sh.instr(i).kind
                    {
                        let d = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                        let mut f = outer;
                        while let Some(o) = f {
                            out.push(sh.arena, (o.node, d)).map_err(oos)?;
                            f = o.up;
                        }
                    }
                }
                c = sh.cf(c).next;
                continue;
            }
            CfKind::If { then_list, else_list, .. } => [then_list, else_list],
            CfKind::Loop { body, cont, .. } => {
                if !cont.first.is_none() {
                    return refuse("a loop with a continue construct");
                }
                [body, CfList { first: CfId::NONE, last: CfId::NONE }]
            }
        };
        let inner = Outer { node: c, up: outer };
        for l in inner_lists {
            gather_vars_written(sh, l, Some(&inner), out)?;
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// `invalidate_copies_for_cf_node` (:964-998): the entries the writes
/// inside `cf` may touch go. No ES 2 instruction sets `written->modes`.
fn invalidate_copies_for_cf_node<'a>(
    sh: &Shader<'_, 'a>,
    st: &State,
    copies: &mut Copies<'a>,
    cf: CfId,
    written: &[(CfId, InstrId)],
) -> R<()> {
    for &(f, d) in written {
        if f == cf {
            lookup_entry_and_kill_aliases(sh, st, copies, d, true)?;
        }
    }
    Ok(())
}

/// `copy_prop_vars_cf_node` (:1474-1560) over a list.
fn copy_prop_vars_list<'a>(
    sh: &mut Shader<'_, 'a>,
    st: &mut State,
    copies: &mut Copies<'a>,
    list: CfList,
    written: &[(CfId, InstrId)],
) -> R<()> {
    let mut c = list.first;
    while !c.is_none() {
        let next = sh.cf(c).next;
        match sh.cf(c).kind {
            CfKind::Block(b) => copy_prop_vars_block(sh, st, copies, b)?,
            CfKind::If { then_list, else_list, .. } => {
                for l in [then_list, else_list] {
                    let mark = copies.begin_branch();
                    copy_prop_vars_list(sh, st, copies, l, written)?;
                    copies.end_branch(sh.arena, mark)?;
                }
                invalidate_copies_for_cf_node(sh, st, copies, c, written)?;
            }
            CfKind::Loop { body, .. } => {
                /* before the body, which may run more than once */
                invalidate_copies_for_cf_node(sh, st, copies, c, written)?;
                let mark = copies.begin_branch();
                copy_prop_vars_list(sh, st, copies, body, written)?;
                copies.end_branch(sh.arena, mark)?;
            }
        }
        c = next;
    }
    Ok(())
}

/// `nir_opt_copy_prop_vars` (:1562-1634) on `main`.
pub fn opt_copy_prop_vars(sh: &mut Shader) -> R<bool> {
    let body = sh.imp.body;
    let mut written = AVec::new();
    gather_vars_written(sh, body, None, &mut written)?;
    let mut st = State { progress: false, has_non_ssa_src_entries: false };
    let mut copies = Copies::new();
    copy_prop_vars_list(sh, &mut st, &mut copies, body, written.as_slice())?;
    Ok(sh.progress(st.progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::super::parse::check;
    use super::super::Stage;
    use super::{opt_copy_prop_vars, ssa_components, Copies, Entry, NO_VALUE};
    use super::{Arena, DefId, InstrId, VarId};
    use std::vec::Vec;

    /// Entries' fields, to compare arrays in order.
    type Listed = Vec<(VarId, InstrId, super::Value)>;

    fn listed(c: &Copies) -> Listed {
        c.e.as_slice().iter().map(|&Entry { var, dst, src }| (var, dst, src)).collect()
    }

    /// The end of a branch gives back the entries as a clone taken at its
    /// start has them, order included (which entry a lookup finds first
    /// depends on it): pseudo-random changes in nested branches, a clone
    /// kept beside each.
    #[test]
    fn the_end_of_a_branch_gives_back_the_entries_in_their_order() {
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new(&mut buf);
        let mut c = Copies::new();
        let mut open: Vec<(usize, Listed)> = Vec::new();
        let mut x = 0x2545_f491u32;
        let mut next = |n: usize| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as usize % n
        };
        for step in 0..20_000u32 {
            let n = c.e.len();
            match next(16) {
                0 if open.len() < 12 => open.push((c.begin_branch(), listed(&c))),
                1 | 2 if !open.is_empty() => {
                    let (mark, before) = open.pop().unwrap();
                    c.end_branch(&a, mark).unwrap();
                    assert!(listed(&c) == before, "step {step}: the entries differ from the clone");
                }
                3..=7 if n > 0 => {
                    let k = next(n);
                    let mut tracked = Some(next(n));
                    let named = c.e[tracked.unwrap()].dst;
                    let gone = c.e[k].dst;
                    c.remove(&a, k, &mut tracked).unwrap();
                    if named != gone {
                        assert_eq!(c.e[tracked.unwrap()].dst, named, "step {step}: the tracked entry");
                    }
                }
                8..=10 if n > 0 => {
                    let v = ssa_components(DefId(step), 1 + next(4) as u8);
                    c.set_value(&a, next(n), &v, 0, 0xf).unwrap();
                }
                _ if n < 64 => {
                    let k = c.create(&a, VarId(next(5) as u32), InstrId(step)).unwrap();
                    assert!(c.e[k].src == NO_VALUE);
                }
                _ => {}
            }
        }
        while let Some((mark, before)) = open.pop() {
            c.end_branch(&a, mark).unwrap();
            assert!(listed(&c) == before, "the entries differ from the clone");
        }
        assert!(c.undo.is_empty(), "nothing is left to undo outside the branches");
    }

    /// A load of an output stored before it takes the stored value: the
    /// vertex shader of fsload_dup_swz (`p = a_e.xy; q = p.yx;`), the
    /// nir_opt_copy_prop_vars of `bi_optimize_loop` at create time
    /// (NIR_DEBUG=print_vs).
    #[test]
    fn a_load_after_a_store_takes_its_value() {
        const BEFORE: &str = concat!(
            "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 p (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 q (VARYING_SLOT_VAR1.xy, 0, 0)
decl_function main () (entrypoint)
",
            "
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &p (shader_out highp vec2)
    32     %4 = deref_var &a_e (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32x2   %6 = mov %5.xy
                @store_deref (%3, %6) (wrmask=xy, access=none)
    32     %7 = deref_var &q (shader_out highp vec2)
    32     %8 = deref_var &p (shader_out highp vec2)
    32x2   %9 = @load_deref (%8) (access=none)
    32x2  %10 = mov %9.yx
                @store_deref (%7, %10) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
"
        );
        const AFTER: &str = "
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &p (shader_out highp vec2)
    32     %4 = deref_var &a_e (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32x2   %6 = mov %5.xy
                @store_deref (%3, %6) (wrmask=xy, access=none)
    32     %7 = deref_var &q (shader_out highp vec2)
    32     %8 = deref_var &p (shader_out highp vec2)
    32x2   %9 = mov %6.yx
                @store_deref (%7, %9) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";
        check(Stage::Vertex, BEFORE, Some(AFTER), &mut opt_copy_prop_vars);
    }
}
