// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2016 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_copy_prop_vars.c,
// nir.c (nir_scalar_chase_movs) and nir_builder.c (nir_vec_scalars) (MIT;
// holders from those files' headers).
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. See NOTICE.
//! `nir_opt_copy_prop_vars`: a load of a variable whose value is known
//! from an earlier store or load in the same stretch of code takes that
//! value; a store of the value the variable already holds is removed.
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
//! A `copy_deref` and an entry whose value is a deref (a copy's source)
//! are refused by name until the copies of `nir_opt_find_array_copies` are
//! ported. Of the other intrinsics Mesa's walk names, an ES 2 shader has
//! none, and no access is volatile.

use super::super::MaliError;
use super::deref::{self, cmp};
use super::nir_builder::channel;
use super::{
    metadata, mode, op_is_vec, op_vec, AluSrc, Builder, CfId, CfKind, CfList, Cursor, DefId, InstrId, Kind, NirIndex,
    NirIntrinsic, NirOp, PassError, Shader, Stage, VarId,
};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_opt_copy_prop_vars";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oos(_: crate::shaderc::online::arena::ArenaError) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// `struct value` (:85-94): per component the def and its channel, `NONE`
/// for a component not known.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Value {
    def: [DefId; 4],
    comp: [u8; 4],
}

const NO_VALUE: Value = Value { def: [DefId::NONE; 4], comp: [0; 4] };

/// `value_set_ssa_components` (:96-105).
fn ssa_components(def: DefId, n: u8) -> Value {
    let mut v = NO_VALUE;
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

/// `struct copies`: the entries of every variable, see the module doc.
struct Copies<'a> {
    e: AVec<'a, Entry>,
}

impl<'a> Copies<'a> {
    fn clone_in(&self, sh: &Shader<'_, 'a>) -> R<Copies<'a>> {
        let mut e = AVec::new();
        e.extend_from_slice(sh.arena, self.e.as_slice()).map_err(oos)?;
        Ok(Copies { e })
    }

    /// `copy_entry_remove` (:428-446) of entry `k` from its variable's
    /// array: the variable's last entry takes its place. `tracked` (the
    /// `relocated_entry`) follows the entry it names.
    fn remove(&mut self, k: usize, tracked: &mut Option<usize>) {
        let var = self.e[k].var;
        let last = (k..self.e.len()).rev().find(|&j| self.e[j].var == var).expect("the entry itself");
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
    }

    /// `copy_entry_create` (:406-421): at the end of the variable's array.
    fn create(&mut self, sh: &Shader<'_, 'a>, dst: InstrId) -> R<usize> {
        let var = deref::deref(sh, dst).var;
        self.e.push(sh.arena, Entry { var, dst, src: NO_VALUE }).map_err(oos)?;
        Ok(self.e.len() - 1)
    }
}

struct State {
    progress: bool,
}

/// `nir_scalar_chase_movs` (nir.c:3152-3168).
fn chase_movs(sh: &Shader, mut def: DefId, mut comp: u8) -> (DefId, u8) {
    loop {
        let i = sh.def_instr(def);
        let Kind::Alu { op, .. } = sh.instr(i).kind else { break };
        if op == NirOp::Mov {
            let s = sh.instr_src(i, 0);
            comp = sh.src(s).swizzle[comp as usize];
            def = sh.src_def(s);
        } else if op_is_vec(op) {
            let s = sh.instr_src(i, comp as u32);
            comp = sh.src(s).swizzle[0];
            def = sh.src_def(s);
        } else {
            break;
        }
    }
    (def, comp)
}

/// `value_equals_store_src` (:131-148).
fn value_equals_store_src(sh: &Shader, value: &Value, store: InstrId, num_components: u8) -> u32 {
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
    deref::deref(sh, d).deref_type == super::DerefType::Array
        && deref::is_vector(deref::deref(sh, deref::parent(sh, d)).ty)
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
fn lookup_entry_and_kill_aliases(sh: &Shader, copies: &mut Copies, d: InstrId, remove_entry: bool) -> R<Option<usize>> {
    let var = deref::deref(sh, d).var;
    let mut entry: Option<usize> = None;
    let mut k = copies.e.len();
    while k > 0 {
        k -= 1;
        if copies.e[k].var != var {
            continue;
        }
        let comp = deref::compare(sh, PASS, copies.e[k].dst, d)?;
        if comp & cmp::EQUAL != 0 {
            if remove_entry {
                copies.remove(k, &mut None);
            } else {
                entry = Some(k);
            }
        } else if comp & cmp::MAY_ALIAS != 0 {
            copies.remove(k, &mut entry);
        }
        /* an entry whose value is a deref is refused when it is made, so
         * no source can alias the write (:520-525, :594-617) */
    }
    Ok(entry)
}

/// `get_entry_and_kill_aliases` (:638-651).
fn get_entry_and_kill_aliases<'a>(sh: &Shader<'_, 'a>, copies: &mut Copies<'a>, d: InstrId) -> R<usize> {
    match lookup_entry_and_kill_aliases(sh, copies, d, false)? {
        Some(k) => Ok(k),
        None => copies.create(sh, d),
    }
}

/// `value_set_from_value` (:675-698) of an SSA value.
fn value_set_from_value(value: &mut Value, from: &Value, base_index: usize, write_mask: u32) {
    for i in 0..4 {
        if write_mask & (1 << i) != 0 {
            value.def[base_index + i] = from.def[i];
            value.comp[base_index + i] = from.comp[i];
        }
    }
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

/// `load_element_from_ssa_entry_value` (:700-735).
fn load_element_from_ssa_entry_value(
    sh: &mut Shader,
    entry: &Entry,
    intrin: InstrId,
    index: usize,
) -> R<Option<Value>> {
    if entry.src.def[index].is_none() {
        return Ok(None);
    }
    let at = instr_remove_cursor(sh, intrin);
    let def = channel(&mut Builder::at(sh, at), entry.src.def[index], entry.src.comp[index])?;
    Ok(Some(ssa_components(def, 1)))
}

/// `load_from_ssa_entry_value` (:737-833): the value, or `None` when the
/// load stays as it is. The load is removed unless the vector built reads
/// it.
fn load_from_ssa_entry_value(sh: &mut Shader, entry: &Entry, intrin: InstrId, src: InstrId) -> R<Option<Value>> {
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
    if all_same {
        if value.def[0].is_none() {
            return refuse("a load of a component never stored");
        }
        sh.instr_remove(intrin);
        return Ok(Some(value));
    }
    let load_def = sh.instr(intrin).def;
    if available != (1 << n) - 1 && available & sh.def_components_read(load_def) == 0 {
        return Ok(None);
    }
    let mut keep_intrin = false;
    let mut defs = [DefId::NONE; 4];
    let mut comps = [0u8; 4];
    for i in 0..n {
        if !value.def[i].is_none() {
            defs[i] = value.def[i];
            comps[i] = value.comp[i];
        } else {
            /* re-use a channel of the load */
            keep_intrin = true;
            defs[i] = load_def;
            comps[i] = i as u8;
        }
    }
    let vec = vec_scalars(&mut Builder::at(sh, Cursor::AfterInstr(intrin)), &defs[..n], &comps[..n])?;
    if !keep_intrin {
        sh.instr_remove(intrin);
    }
    Ok(Some(ssa_components(vec, n as u8)))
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
    let loaded = match src_entry {
        Some((k, _)) => {
            let e = copies.e[k];
            load_from_ssa_entry_value(sh, &e, intrin, src)?
        }
        None => None,
    };
    let value = match loaded {
        Some(v) => {
            if sh.instr(intrin).linked {
                /* the load stays inside the vector built */
                sh.def_rewrite_uses_after(load_def, v.def[0]);
            } else {
                sh.def_rewrite_uses(load_def, v.def[0]);
            }
            st.progress = true;
            v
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
        None => copies.create(sh, vec_src)?,
    };
    value_set_from_value(&mut copies.e[k].src, &value, vec_index, (1u32 << num_components) - 1);
    Ok(())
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
    let k = get_entry_and_kill_aliases(sh, copies, vec_dst)?;
    value_set_from_value(&mut copies.e[k].src, &value, vec_index, wrmask);
    Ok(())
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
                NirIntrinsic::CopyDeref => return refuse("a copy_deref"),
                _ => {}
            }
        }
        i = next;
    }
    Ok(())
}

/// `gather_vars_written` (:150-345) of every `if`: the derefs its blocks
/// store to, in program order, as (the `if`, the deref).
fn gather_vars_written<'a>(
    sh: &Shader<'_, 'a>,
    list: CfList,
    ifs: &[CfId],
    out: &mut AVec<'a, (CfId, InstrId)>,
) -> R<()> {
    let mut c = list.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(b) => {
                for i in sh.block_instrs(b) {
                    if let Kind::Intrinsic { op: NirIntrinsic::StoreDeref | NirIntrinsic::CopyDeref, .. } =
                        sh.instr(i).kind
                    {
                        let d = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                        for &f in ifs {
                            out.push(sh.arena, (f, d)).map_err(oos)?;
                        }
                    }
                }
            }
            CfKind::If { then_list, else_list, .. } => {
                let mut inner = [CfId::NONE; 16];
                if ifs.len() >= inner.len() {
                    return refuse("control flow nested more than 15 deep");
                }
                inner[..ifs.len()].copy_from_slice(ifs);
                inner[ifs.len()] = c;
                let inner = &inner[..ifs.len() + 1];
                gather_vars_written(sh, then_list, inner, out)?;
                gather_vars_written(sh, else_list, inner, out)?;
            }
            CfKind::Loop { body, cont, .. } => {
                if !cont.first.is_none() {
                    return refuse("a loop with a continue construct");
                }
                let mut inner = [CfId::NONE; 16];
                if ifs.len() >= inner.len() {
                    return refuse("control flow nested more than 15 deep");
                }
                inner[..ifs.len()].copy_from_slice(ifs);
                inner[ifs.len()] = c;
                gather_vars_written(sh, body, &inner[..ifs.len() + 1], out)?;
            }
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// `invalidate_copies_for_cf_node` (:964-998): the entries the writes
/// inside `cf` may touch go. No ES 2 instruction sets `written->modes`.
fn invalidate_copies_for_cf_node(sh: &Shader, copies: &mut Copies, cf: CfId, written: &[(CfId, InstrId)]) -> R<()> {
    for &(f, d) in written {
        if f == cf {
            lookup_entry_and_kill_aliases(sh, copies, d, true)?;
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
                    let mut branch = copies.clone_in(sh)?;
                    copy_prop_vars_list(sh, st, &mut branch, l, written)?;
                }
                invalidate_copies_for_cf_node(sh, copies, c, written)?;
            }
            CfKind::Loop { body, .. } => {
                /* before the copy: the body may run more than once */
                invalidate_copies_for_cf_node(sh, copies, c, written)?;
                let mut inner = copies.clone_in(sh)?;
                copy_prop_vars_list(sh, st, &mut inner, body, written)?;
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
    gather_vars_written(sh, body, &[], &mut written)?;
    let mut st = State { progress: false };
    let mut copies = Copies { e: AVec::new() };
    copy_prop_vars_list(sh, &mut st, &mut copies, body, written.as_slice())?;
    Ok(sh.progress(st.progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::opt_copy_prop_vars;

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
