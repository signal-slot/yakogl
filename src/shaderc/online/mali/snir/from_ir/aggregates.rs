// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Arrays and structures of the source (#25304, after item G of the plan
//! in #11251): the locals of several slots, the array varyings, and the
//! run-time index into them.
//!
//! The front end gives each element and leaf of a local array or
//! structure a local of its own under the declaration's name (lower.rs
//! `alloc_var`), and records the declaration's type
//! ([`ir::Module::aggregates`]). An array varying is one declaration per
//! element (`v`, `v[1]`, ...), which a vertex shader writes through such
//! locals too (lower.rs `shadow_outputs`). GLSL keeps one variable of the
//! array or structure type, and so does glsl_to_nir: an element is
//! `deref_array` of it, a member `deref_struct` ([`Holder`], [`Slot`]).
//!
//! - A read or a write of a slot at constant indices (`a[1]`, `s.f`,
//!   `s[1].b[2]`) is GLSL's dereference chain: glsl_to_nir evaluates an
//!   `ir_dereference_array`'s index before its array (glsl_to_nir.cpp
//!   :2916-2929), so the indices' `const_temp`s are read from the last one
//!   to the first, then come `deref_var` and the chain, member by member
//!   (:2878-2913 for a member). A write is an assignment: its left-hand
//!   side's chain made first (:1918-1919), as for any variable
//!   ([`Tx::slot_store`]).
//! - A read at a run-time index (`a[i]`, `s[i].f`), which the front end
//!   makes a read of every element and a select among them (lower.rs
//!   `select_among`, [`ir::Origin::Index`]), is the one dereference at
//!   that index: the index evaluated where glsl_to_nir evaluates it, its
//!   read made there ([`index_reads`], [`Tx::index_read`]).
//! - The index's read is no graft site: GLSL's tree grafting moves a
//!   right-hand side into an expression's operand, a swizzle's, a call's
//!   argument, an if's condition or an assignment's right-hand side, never
//!   into an array's index (opt_tree_grafting.cpp:178-300), and it grafts
//!   no array or structure variable written in part (`whole_variable_
//!   written`, :348-350).
//!
//! What the IR does not say is refused by name: an index that is no
//! variable's read, a select among values that are not the elements of
//! one array at one place of the chain, a write at a run-time index
//! (the front end's `store_among`; GLSL's left-hand side comes before its
//! right-hand side, which the IR computes first), a structure (built in
//! the next step), a 16-bit local other than an array of floats.

use super::vars::float_type;
/* the parent's imports and items, as the other files of the translation */
use super::*;
use crate::shaderc::online::ir::{self, Aggregate, IoDecl, LocalId};

/// What holds a slot: a local array or structure of the source (its first
/// local and its type, an entry of [`Module::aggregates`]), or an array
/// varying (the stage's input or output declaration of element 0 and the
/// length).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Holder {
    Local { first: u32, ty: u16 },
    Input { k: u16, len: u16 },
    Output { k: u16, len: u16 },
}

/// Slot `k` of a holder: a leaf of a local's type in the order the front
/// end gives the slots (each element's slots in turn, each field's in
/// declaration order, one per column of a matrix), or element `k` of an
/// array varying.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Slot {
    pub(super) holder: Holder,
    pub(super) k: u16,
}

/// One link of a dereference chain.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// An array element, or a matrix column.
    Elem(u16),
    /// A structure's field.
    Field(u8),
}

/// The chain from a holder's variable to one of its slots.
#[derive(Clone, Copy, Debug)]
struct Path {
    steps: [Step; 8],
    n: usize,
}

/// The deepest type the walks follow (lower.rs bounds a structure's
/// nesting at 16).
const MAX_DEPTH: u32 = 16;

/// The slots a value of type `ty` (an entry of `m.aggregates`) takes.
fn slots(m: &Module<'_>, ty: u16, depth: u32) -> Option<u32> {
    if depth > MAX_DEPTH {
        return None;
    }
    match *m.aggregates.get(usize::from(ty))? {
        Aggregate::Leaf { cols, .. } => Some(u32::from(cols.max(1))),
        Aggregate::Array { len, elem } => Some(u32::from(len) * slots(m, elem, depth + 1)?),
        Aggregate::Struct { fields, .. } => {
            let mut n = 0;
            for f in 0..usize::from(fields) {
                let Aggregate::Field { ty: t, .. } = *m.aggregates.get(usize::from(ty) + 1 + f)? else { return None };
                n += slots(m, t, depth + 1)?;
            }
            Some(n)
        }
        Aggregate::Decl { .. } | Aggregate::Field { .. } => None,
    }
}

/// The chain from a variable of type `ty` to its slot `k`, and the leaf's
/// type entry.
fn path(m: &Module<'_>, ty: u16, k: u16) -> Option<(Path, u16)> {
    let mut p = Path { steps: [Step::Elem(0); 8], n: 0 };
    let push = |p: &mut Path, s: Step| -> Option<()> {
        *p.steps.get_mut(p.n)? = s;
        p.n += 1;
        Some(())
    };
    let (mut ty, mut k) = (ty, u32::from(k));
    for depth in 0..MAX_DEPTH {
        match *m.aggregates.get(usize::from(ty))? {
            Aggregate::Leaf { cols, .. } => {
                if cols > 1 {
                    push(&mut p, Step::Elem(k as u16))?;
                } else if k != 0 {
                    return None;
                }
                return Some((p, ty));
            }
            Aggregate::Array { elem, .. } => {
                let s = slots(m, elem, depth)?;
                push(&mut p, Step::Elem((k / s) as u16))?;
                k %= s;
                ty = elem;
            }
            Aggregate::Struct { fields, .. } => {
                let mut found = None;
                for f in 0..usize::from(fields) {
                    let Aggregate::Field { ty: t, .. } = *m.aggregates.get(usize::from(ty) + 1 + f)? else {
                        return None;
                    };
                    let s = slots(m, t, depth)?;
                    if k < s {
                        found = Some((f as u8, t));
                        break;
                    }
                    k -= s;
                }
                let (f, t) = found?;
                push(&mut p, Step::Field(f))?;
                ty = t;
            }
            Aggregate::Decl { .. } | Aggregate::Field { .. } => return None,
        }
    }
    None
}

/// Whether the type `ty` holds a structure.
fn holds_struct(m: &Module<'_>, ty: u16) -> bool {
    match m.aggregates.get(usize::from(ty)) {
        Some(Aggregate::Struct { .. }) => true,
        Some(&Aggregate::Array { elem, .. }) => holds_struct(m, elem),
        _ => false,
    }
}

/// The array varying `decls[k]` (a stage's inputs or outputs) is an
/// element of: (the declaration of element 0, the element, the length).
/// The front end declares element `j > 0` as `name[j]` (lower.rs
/// `declare_io`); a matrix's columns are named alike and are not taken
/// (locals.rs `matrix_io`).
fn io_element(decls: &[IoDecl<'_>], k: usize) -> Option<(usize, u16, u16)> {
    let d = decls.get(k)?;
    let (_, _, cols) = float_type(d.gl_type)?;
    if d.kind != IoKind::Varying || cols > 1 {
        return None;
    }
    let base = d.name.split('[').next()?;
    let of = |e: &IoDecl<'_>| {
        e.kind == IoKind::Varying && (e.name == base || e.name.strip_prefix(base).is_some_and(|r| r.starts_with('[')))
    };
    let first = decls.iter().position(|e| e.kind == IoKind::Varying && e.name == base)?;
    let len = decls.iter().filter(|e| of(e)).count();
    if len < 2 {
        return None;
    }
    let j = if d.name == base { 0 } else { d.name[base.len() + 1..].strip_suffix(']')?.parse::<u16>().ok()? };
    let at = decls[first].location.checked_add(j as u8)?;
    (d.location == at && j < len as u16).then_some((first, j, len as u16))
}

/// The slot local `l` is: of a local array or structure of the source, or
/// an element of an array output the front end holds in locals of its
/// name (lower.rs `shadow_outputs`).
pub(super) fn local_slot(m: &Module<'_>, l: usize) -> Option<Slot> {
    let d = m.locals.get(l)?;
    if d.name.is_empty() {
        return None;
    }
    for x in m.aggregates {
        let Aggregate::Decl { first, ty } = *x else { continue };
        let first = first.0 as usize;
        let n = slots(m, ty, 0)? as usize;
        if (first..first + n).contains(&l) && m.locals.get(first).is_some_and(|e| core::ptr::eq(e.name, d.name)) {
            return Some(Slot { holder: Holder::Local { first: first as u32, ty }, k: (l - first) as u16 });
        }
    }
    /* an array output read back or written in part */
    let k = m.outputs.iter().position(|o| o.name == d.name)?;
    let (o, _, len) = io_element(m.outputs, k)?;
    let first = m.locals.iter().position(|e| e.name == d.name)?;
    let j = l.checked_sub(first)?;
    let run = m.locals.get(first..first + usize::from(len))?;
    if j >= usize::from(len) || run.iter().any(|e| e.name != d.name || e.ty != d.ty) {
        return None;
    }
    Some(Slot { holder: Holder::Output { k: o as u16, len }, k: j as u16 })
}

/// The output declaration of element `j` of the array output `k`.
pub(super) fn output_element(m: &Module<'_>, s: Slot) -> Option<IoSlot> {
    let Holder::Output { k, .. } = s.holder else { return None };
    let d = m.outputs.get(usize::from(k))?;
    let at = d.location.checked_add(s.k as u8)?;
    m.outputs.iter().find(|o| o.kind == IoKind::Varying && o.location == at).map(|o| o.slot())
}

/// The slot the load `op` reads: of a local ([`local_slot`]) or of an
/// array input.
fn load_slot(m: &Module<'_>, op: Op) -> Option<Slot> {
    match op {
        Op::LoadLocal { local, index: None, .. } => local_slot(m, local.0 as usize),
        Op::LoadInput { slot: slot @ IoSlot::Varying(_), .. } if m.stage == SHC_STAGE_FRAGMENT => {
            let k = m.inputs.iter().position(|d| d.slot() == slot)?;
            let (first, j, len) = io_element(m.inputs, k)?;
            Some(Slot { holder: Holder::Input { k: first as u16, len }, k: j })
        }
        _ => None,
    }
}

/// The chain from the holder's variable to slot `s`.
fn slot_path(m: &Module<'_>, s: Slot) -> Option<Path> {
    match s.holder {
        Holder::Local { ty, .. } => Some(path(m, ty, s.k)?.0),
        Holder::Input { len, .. } | Holder::Output { len, .. } => {
            let mut p = Path { steps: [Step::Elem(0); 8], n: 1 };
            p.steps[0] = Step::Elem(s.k);
            (s.k < len).then_some(p)
        }
    }
}

/// The length of the array at place `at` of the chains of holder `h`
/// whose path is `p` up to there.
fn array_len_at(m: &Module<'_>, h: Holder, p: &Path, at: usize) -> Option<u16> {
    let mut ty = match h {
        Holder::Local { ty, .. } => ty,
        Holder::Input { len, .. } | Holder::Output { len, .. } => return (at == 0).then_some(len),
    };
    for (i, step) in p.steps[..p.n].iter().enumerate() {
        match (*m.aggregates.get(usize::from(ty))?, *step) {
            (Aggregate::Array { len, elem }, Step::Elem(_)) => {
                if i == at {
                    return Some(len);
                }
                ty = elem;
            }
            (Aggregate::Leaf { cols, .. }, Step::Elem(_)) => return (i == at).then_some(u16::from(cols)),
            (Aggregate::Struct { .. }, Step::Field(f)) => {
                let Aggregate::Field { ty: t, .. } = *m.aggregates.get(usize::from(ty) + 1 + usize::from(f))? else {
                    return None;
                };
                ty = t;
            }
            _ => return None,
        }
    }
    None
}

const DYN_SHAPE: &str =
    "a select of a run-time index that is not the elements of one array at one place of a chain (not built)";

/// A run-time index's select (lower.rs `select_among`, [`Origin::Index`]):
/// its index, its elements in order and its values.
struct Select {
    index: Src,
    els: [Src; MAX_ELEMENTS],
    n: usize,
    /// The `Bcsel`s and the `Ieq`s.
    sels: [ValueId; MAX_ELEMENTS],
    eqs: [ValueId; MAX_ELEMENTS],
}

/// The most elements a run-time index chooses among (lower.rs
/// `MAX_ARRAY_SLOTS`).
const MAX_ELEMENTS: usize = 64;

/// The select whose last `Bcsel` is `root`: `bcsel(ieq(i, 0), e0,
/// bcsel(ieq(i, 1), e1, ... e[n-1]))`.
fn select(m: &Module<'_>, root: ValueId) -> Result<Select, PassError> {
    let bad = || shape(DYN_SHAPE);
    let mut s = Select {
        index: Src::id(root),
        els: [Src::id(root); MAX_ELEMENTS],
        n: 0,
        sels: [root; MAX_ELEMENTS],
        eqs: [root; MAX_ELEMENTS],
    };
    let mut at = root;
    loop {
        let Some(&Op::Alu(AluOp::Bcsel, [c, e, rest])) = m.def(at) else { return Err(bad()) };
        if m.origin_of(at) != Some(Origin::Index) || s.n + 1 >= MAX_ELEMENTS {
            return Err(bad());
        }
        let Some(&Op::Alu(AluOp::Ieq, [i, k, _])) = m.def(c.val) else { return Err(bad()) };
        let Some(&Op::ConstI32(kv)) = m.def(k.val) else { return Err(bad()) };
        if kv[k.swizzle[0] as usize & 3] != s.n as i32
            || (s.n > 0 && (i.val != s.index.val || i.swizzle[0] != s.index.swizzle[0]))
        {
            return Err(bad());
        }
        s.index = i;
        s.sels[s.n] = at;
        s.eqs[s.n] = c.val;
        s.els[s.n] = e;
        s.n += 1;
        if m.origin_of(rest.val) == Some(Origin::Index) && matches!(m.def(rest.val), Some(Op::Alu(AluOp::Bcsel, _))) {
            at = rest.val;
            continue;
        }
        s.els[s.n] = rest;
        s.n += 1;
        return Ok(s);
    }
}

/// The holder, the place of the run-time index in the chain, and slot of
/// element 0, of a select's elements: each a whole read of one slot of
/// one holder ([`elements`]).
fn select_elements(m: &Module<'_>, s: &Select) -> Result<(Slot, usize), PassError> {
    let bad = || shape(DYN_SHAPE);
    let w = usize::from(width(m, s.els[0].val));
    let mut slots_ = [None; MAX_ELEMENTS];
    for (j, e) in s.els[..s.n].iter().enumerate() {
        let op = *m.def(e.val).ok_or_else(bad)?;
        let whole = (0..w).all(|c| usize::from(e.swizzle[c]) == c) && usize::from(width(m, e.val)) == w;
        slots_[j] = load_slot(m, op).filter(|_| whole);
    }
    elements(m, &slots_[..s.n])
}

/// The slot of element 0 and the place of the run-time index in the
/// chain of the slots `slots`, one per element in order: of one holder,
/// the chains alike but at that place, where element `j` is `j` and the
/// array is as long as the list.
fn elements(m: &Module<'_>, slots_: &[Option<Slot>]) -> Result<(Slot, usize), PassError> {
    let bad = || shape(DYN_SHAPE);
    let s0 = slots_.first().copied().flatten().ok_or_else(bad)?;
    let p0 = slot_path(m, s0).ok_or_else(bad)?;
    let mut at = None;
    for (j, x) in slots_.iter().enumerate().skip(1) {
        let x = x.ok_or_else(bad)?;
        let p = slot_path(m, x).ok_or_else(bad)?;
        if x.holder != s0.holder || p.n != p0.n {
            return Err(bad());
        }
        for i in 0..p.n {
            if p.steps[i] == p0.steps[i] {
                continue;
            }
            match (p.steps[i], p0.steps[i]) {
                (Step::Elem(e), Step::Elem(0)) if usize::from(e) == j && at.is_none_or(|a| a == i) => at = Some(i),
                _ => return Err(bad()),
            }
        }
    }
    let at = at.ok_or_else(bad)?;
    if p0.steps[at] != Step::Elem(0) || array_len_at(m, s0.holder, &p0, at) != Some(slots_.len() as u16) {
        return Err(bad());
    }
    Ok((s0, at))
}

/// A write at a run-time index (lower.rs `store_among`,
/// [`Origin::IndexStore`]): its index, its value, and per element in
/// order the store, its select, compare and read of the old value.
struct Write {
    index: Src,
    value: Src,
    n: usize,
    stores: [ValueId; MAX_ELEMENTS],
    parts: [[ValueId; 3]; MAX_ELEMENTS],
}

/// The write whose first store is `first`: the stores from `first` on,
/// each `store(slot_k, bcsel(ieq(i, k), v, load(slot_k)))`, `k` from 0.
fn write(m: &Module<'_>, first: ValueId) -> Result<Write, PassError> {
    let bad = || shape(DYN_SHAPE);
    let nodes = m.nodes_of(m.body);
    let at = nodes.iter().position(|n| matches!(*n, Node::Instr(x) if x.0 == first.0)).ok_or_else(bad)?;
    let mut w = Write {
        index: Src::id(first),
        value: Src::id(first),
        n: 0,
        stores: [first; MAX_ELEMENTS],
        parts: [[first; 3]; MAX_ELEMENTS],
    };
    for node in &nodes[at..] {
        let Node::Instr(id) = *node else { break };
        let Some(&Op::StoreLocal { local, index: None, src, .. }) = m.instr(id) else { continue };
        let Some(&Op::Alu(AluOp::Bcsel, [c, v, old])) = m.def(src.val) else { break };
        if m.origin_of(src.val) != Some(Origin::IndexStore) || src.swizzle != [0, 1, 2, 3] {
            break;
        }
        let Some(&Op::Alu(AluOp::Ieq, [i, k, _])) = m.def(c.val) else { return Err(bad()) };
        let Some(&Op::ConstI32(kv)) = m.def(k.val) else { return Err(bad()) };
        if kv[k.swizzle[0] as usize & 3] != w.n as i32 {
            break;
        }
        let same_old = matches!(m.def(old.val), Some(&Op::LoadLocal { local: l, index: None, .. }) if l == local);
        if w.n == MAX_ELEMENTS
            || !same_old
            || (w.n > 0 && (i.val != w.index.val || i.swizzle[0] != w.index.swizzle[0] || v != w.value))
        {
            return Err(bad());
        }
        w.index = i;
        w.value = v;
        w.stores[w.n] = ValueId(id.0);
        w.parts[w.n] = [src.val, c.val, old.val];
        w.n += 1;
    }
    if w.n < 2 {
        return Err(bad());
    }
    Ok(w)
}

/// The slot of element 0 and the place of the index of a write.
fn write_elements(m: &Module<'_>, w: &Write) -> Result<(Slot, usize), PassError> {
    let mut slots_ = [None; MAX_ELEMENTS];
    for (j, s) in w.stores[..w.n].iter().enumerate() {
        let Some(&Op::StoreLocal { local, .. }) = m.def(*s) else { return Err(shape(DYN_SHAPE)) };
        slots_[j] = local_slot(m, local.0 as usize);
    }
    elements(m, &slots_[..w.n])
}

/// The writes at a run-time index ([`write`]): each element's old read,
/// compare and select is [`Chain::Inner`], and so is each store but the
/// first, which makes the whole write ([`Tx::slot_store`]); the index's
/// read is [`Chain::Index`] of that store, the value read once.
fn index_writes(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let Op::StoreLocal { src, .. } = m.instrs[i] else { continue };
        if m.origin_of(src.val) != Some(Origin::IndexStore) || chain[i] != Chain::No {
            continue;
        }
        let w = write(m, ValueId(i as u32))?;
        write_elements(m, &w)?;
        let one = |x: ValueId| uses.get(x.0 as usize) == Some(&1);
        if w.parts[..w.n].iter().any(|p| p.iter().any(|&x| !one(x) || chain[x.0 as usize] != Chain::No)) {
            return Err(shape("a write at a run-time index whose values are read for something else too"));
        }
        let x = w.index.val.0 as usize;
        if !matches!(
            m.def(w.index.val),
            Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
        ) {
            return Err(shape("a run-time index that is no variable's read (an expression: not built)"));
        }
        if uses.get(x) != Some(&(w.n as u16))
            || chain[x] != Chain::No
            || m.origin_of(w.index.val) != Some(Origin::Plain)
        {
            return Err(shape("a run-time index whose read is read for something else too"));
        }
        let y = w.value.val.0 as usize;
        if !int_bool::is_konst(m, w.value.val) {
            if uses.get(y).is_none_or(|&u| usize::from(u) < w.n) {
                return Err(shape("a write at a run-time index whose value is read for something else too"));
            }
            uses[y] -= (w.n - 1) as u16;
        }
        for (k, p) in w.parts[..w.n].iter().enumerate() {
            for x in p {
                chain[x.0 as usize] = Chain::Inner;
            }
            if k > 0 {
                chain[w.stores[k].0 as usize] = Chain::Inner;
            }
        }
        chain[x] = Chain::Index(i as u32);
        uses[x] = 1;
    }
    Ok(())
}

/// The run-time indices into arrays (the selects the front end makes,
/// [`Origin::Index`]): each element's read, compare and inner select is
/// [`Chain::Inner`] (not made); the index's read is [`Chain::Index`] of the
/// select's last `Bcsel`, made where glsl_to_nir evaluates it
/// ([`Tx::index_read`]), and read once. Refused: what [`select`] and
/// [`select_elements`] do not take, an index that is no variable's read
/// or that something else reads too.
pub(super) fn index_reads(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    index_writes(m, uses, chain)?;
    /* the spare element reads ([`spare_element_read`]): not made */
    for i in 0..m.instrs.len() {
        if uses[i] == 0 && spare_element_read(m, i) {
            chain[i] = Chain::Inner;
        }
    }
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        if m.origin_of(v) != Some(Origin::Index) || !matches!(m.instrs[i], Op::Alu(AluOp::Bcsel, _)) {
            continue;
        }
        /* the last Bcsel of its select: no other select's rest */
        let inner = m.instrs.iter().enumerate().any(|(k, op)| {
            matches!(*op, Op::Alu(AluOp::Bcsel, [_, _, r]) if r.val == v && m.origin_of(ValueId(k as u32)) == Some(Origin::Index))
        });
        if inner {
            continue;
        }
        let s = select(m, v)?;
        select_elements(m, &s)?;
        let one = |x: ValueId| uses.get(x.0 as usize) == Some(&1);
        if s.els[..s.n].iter().any(|e| !one(e.val) || chain[e.val.0 as usize] != Chain::No)
            || s.eqs[..s.n - 1].iter().any(|&e| !one(e))
            || s.sels[1..s.n - 1].iter().any(|&b| !one(b))
        {
            return Err(shape("a run-time index's select whose values are read for something else too"));
        }
        let x = s.index.val.0 as usize;
        if !matches!(
            m.def(s.index.val),
            Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
        ) {
            return Err(shape("a run-time index that is no variable's read (an expression: not built)"));
        }
        if uses.get(x) != Some(&((s.n - 1) as u16))
            || chain[x] != Chain::No
            || m.origin_of(s.index.val) != Some(Origin::Plain)
        {
            return Err(shape("a run-time index whose read is read for something else too"));
        }
        for e in &s.els[..s.n] {
            chain[e.val.0 as usize] = Chain::Inner;
        }
        for k in 0..s.n - 1 {
            chain[s.eqs[k].0 as usize] = Chain::Inner;
            if k > 0 {
                chain[s.sels[k].0 as usize] = Chain::Inner;
            }
        }
        chain[x] = Chain::Index(v.0);
        uses[x] = 1;
    }
    Ok(())
}

/// Whether instruction `i` is a read of an element of an array input
/// that nothing reads: for `v[k]` at a constant `k` the front end reads
/// every element and takes the `k`-th (lower.rs, `var[k]` of a fragment
/// shader's array varying); GLSL dereferences the one element. Not made
/// ([`Tx::instr`] makes no read nothing reads, unread.rs lets it be).
pub(super) fn spare_element_read(m: &Module<'_>, i: usize) -> bool {
    m.instrs.get(i).copied().and_then(|op| load_slot(m, op)).is_some_and(|s| matches!(s.holder, Holder::Input { .. }))
}

/// A guard the stages this file lets in meet, of the precision work (M3,
/// #25302), not of arrays: a store to a 16-bit local of a read of a
/// mediump or lowp input through a swizzle (`mediump vec3 c =
/// vec3(v_coords)`) that the front end records highp (a bare read). The
/// read is lowerable, so lower_precision converts it under the swizzle
/// (`f2fmp` of the deref, lower_precision.cpp:729-731, then the `mov` at
/// 16 bits); the translation converts the stored value after the
/// swizzle, in a store and in a grafted read alike (assign.rs `store_to`,
/// precision.rs `graft_read`). A read the front end records mediump is
/// converted under its swizzle (precision.rs `narrow_read`).
pub(super) fn half_input_swizzle(m: &Module<'_>) -> Result<(), PassError> {
    for op in m.instrs {
        let Op::StoreLocal { local, src, write_mask, .. } = *op else { continue };
        if m.local_prec_of(local) != crate::shaderc::online::ir::Prec::Medium {
            continue;
        }
        let Some(&Op::LoadInput { slot, comps }) = m.def(src.val) else { continue };
        if m.prec_of(src.val) == crate::shaderc::online::ir::Prec::Medium {
            continue;
        }
        let half = m
            .inputs
            .iter()
            .any(|d| d.slot() == slot && matches!(d.precision, ir::GlslPrecision::Medium | ir::GlslPrecision::Low));
        /* the lanes read, packed in the order written: a swizzle that
         * narrows or reorders the read is a `mov` of it */
        let n = m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps);
        let mut k = 0;
        let mut identity = true;
        for c in (0..usize::from(n)).filter(|&c| write_mask >> c & 1 != 0) {
            identity &= usize::from(src.swizzle[c]) == k;
            k += 1;
        }
        let identity = identity && k == usize::from(comps);
        if half && !identity {
            return Err(shape(
                "a read of a mediump or lowp input through a swizzle stored to a 16-bit local (lower_precision \
                 converts the read under the swizzle; not built)",
            ));
        }
    }
    Ok(())
}

/// The locals of several slots that GLSL removes or keeps otherwise than
/// the IR: a holder no instruction reads is dead code
/// (`do_dead_code_unlinked`, opt_dead_code.cpp:167), and a structure is
/// built in the next step.
pub(super) fn holders(m: &Module<'_>) -> Result<(), PassError> {
    for x in m.aggregates {
        let Aggregate::Decl { first, ty } = *x else { continue };
        if holds_struct(m, ty) {
            return Err(shape("a structure local (not built yet)"));
        }
        let n = slots(m, ty, 0).ok_or(shape("a local of several slots of a type the record does not describe"))?;
        let of = |l: LocalId| (first.0..first.0 + n).contains(&l.0);
        /* `a = b`, `float a[2] = float[2](..)` (ES 3.00): GLSL's copy of
         * the whole array */
        let whole = m.instrs.iter().enumerate().any(|(i, op)| {
            matches!(*op, Op::StoreLocal { local, .. } if of(local))
                && matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Whole { .. }))
        });
        if whole {
            return Err(shape("an array assigned whole (ES 3.00: not built)"));
        }
        if !m.instrs.iter().any(|op| matches!(*op, Op::LoadLocal { local, .. } if of(local))) {
            return Err(shape("an array local never read (GLSL's dead code removes its assignments)"));
        }
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The NIR type of the entry `ty`; `half` for an array of floats
    /// `lower_variables_visitor` stores at 16 bits (lower_precision.cpp
    /// :1023-1060).
    fn aggregate_type(&mut self, ty: u16, half: bool, depth: u32) -> Result<Type, PassError> {
        let m = self.m;
        let bad = || shape("a local of several slots of a type the record does not describe");
        if depth > MAX_DEPTH {
            return Err(bad());
        }
        match *m.aggregates.get(usize::from(ty)).ok_or_else(bad)? {
            Aggregate::Leaf { ty: t, cols, .. } => {
                let base = match t.scalar {
                    ScalarType::F32 if half => BaseType::Float16,
                    ScalarType::F32 => BaseType::Float,
                    ScalarType::I32 => BaseType::Int,
                    ScalarType::Bool => BaseType::Bool,
                    ScalarType::U32 => return Err(shape("a uint local (ES 3.00)")),
                };
                if half && (base != BaseType::Float16 || cols > 1) {
                    return Err(shape("a 16-bit local of several slots other than an array of floats (not built)"));
                }
                Ok(Type { base, vec: t.comps, cols: cols.max(1), unsized_array: false, array: 0 })
            }
            Aggregate::Array { len, elem } => {
                let e = self.aggregate_type(elem, half, depth + 1)?;
                if e.array != 0 {
                    return Err(shape("an array of arrays (ES 3.10)"));
                }
                Ok(Type { array: u32::from(len), ..e })
            }
            Aggregate::Struct { .. } | Aggregate::Decl { .. } | Aggregate::Field { .. } => {
                Err(shape("a structure local (not built yet)"))
            }
        }
    }

    /// The variable of a holder: a local's function temporary of its
    /// type, named as the declaration, of the declaration's qualifier
    /// (glsl_to_nir.cpp:468), an array varying's variable of the array's
    /// type at its first element's place.
    fn holder_var(&mut self, h: Holder) -> Result<VarId, PassError> {
        let m = self.m;
        match h {
            Holder::Local { first, ty } => {
                let first = first as usize;
                if let Some(&v) = self.locals.get(first).filter(|v| !v.is_none()) {
                    return Ok(v);
                }
                let id = LocalId(first as u32);
                let half = self.local_bits(id) == 16;
                let nty = self.aggregate_type(ty, half, 0)?;
                let word = m.local_word_of(id).ok_or(shape("no record of the locals' precision qualifiers"))?;
                /* a bool has no precision (ast_to_hir.cpp `select_gles_precision`) */
                let precision = if nty.base == BaseType::Bool { 0 } else { word as u8 };
                if half && !matches!(word, ir::GlslPrecision::Medium | ir::GlslPrecision::Low) {
                    return Err(shape("a 16-bit local of no mediump or lowp qualifier"));
                }
                let var = self.b.sh.var_create(Var {
                    mode: mode::FUNCTION_TEMP,
                    ty: nty,
                    precision,
                    location: -1,
                    location_frac: 0,
                    interpolation: 0,
                    driver_location: 0,
                    name: m.locals[first].name,
                })?;
                self.locals[first] = var;
                Ok(var)
            }
            Holder::Input { k, len } => {
                let k = usize::from(k);
                if !self.inputs[k].is_none() {
                    return Ok(self.inputs[k]);
                }
                let d = m.inputs[k];
                let (comps, _, _) = float_type(d.gl_type).ok_or(shape("an input of a type other than float"))?;
                let location = self.varying_location(k)?;
                let precision = super::io_precision::of(&d)?;
                self.inputs[k] = self.var(mode::SHADER_IN, comps, 1, u32::from(len), precision, location, d.name)?;
                Ok(self.inputs[k])
            }
            Holder::Output { k, len } => {
                let k = usize::from(k);
                if !self.outputs[k].is_none() {
                    return Ok(self.outputs[k]);
                }
                let d = m.outputs[k];
                let (comps, _, _) = float_type(d.gl_type).ok_or(shape("an output of a type other than float"))?;
                let location = self.varying_location(k)?;
                let precision = super::io_precision::of(&d)?;
                self.outputs[k] = self.var(mode::SHADER_OUT, comps, 1, u32::from(len), precision, location, d.name)?;
                Ok(self.outputs[k])
            }
        }
    }

    /// The dereference of slot `s`: the indices of its chain from the last
    /// to the first (glsl_to_nir.cpp:2916-2929 evaluates an array's index
    /// before the array), each an `ir_constant`'s `const_temp` read
    /// ([`Tx::index`]) but at the place `dynamic` names, whose index is the
    /// read made there ([`Tx::dynamic_index`]); then `deref_var` and the
    /// chain.
    fn slot_deref(&mut self, s: Slot, dynamic: Option<(usize, ValueId, Src)>) -> Result<DefId, PassError> {
        let p = slot_path(self.m, s).ok_or(shape(DYN_SHAPE))?;
        let mut index = [DefId::NONE; 8];
        for i in (0..p.n).rev() {
            let Step::Elem(e) = p.steps[i] else { continue };
            index[i] = match dynamic {
                Some((at, root, x)) if at == i => self.dynamic_index(root, x)?,
                _ => self.index(u32::from(e))?,
            };
        }
        let var = self.holder_var(s.holder)?;
        let mut d = self.b.deref_var(var)?;
        for i in 0..p.n {
            let x = match p.steps[i] {
                Step::Elem(_) => self.b.sh.deref_array_create(d, index[i])?,
                Step::Field(f) => self.b.sh.deref_struct_create(d, u32::from(f))?,
            };
            self.b.insert(x)?;
            d = self.b.sh.instr(x).def;
        }
        Ok(d)
    }

    /// The run-time index `x` of the select whose last `Bcsel` is `root`:
    /// its read made here ([`Chain::Index`]), one lane of it.
    fn dynamic_index(&mut self, root: ValueId, x: Src) -> Result<DefId, PassError> {
        let i = x.val.0 as usize;
        if self.chain[i] != Chain::Index(root.0) {
            return Err(shape(DYN_SHAPE));
        }
        self.chain[i] = Chain::No;
        self.instr(x.val)?;
        let s = self.src(Src { val: x.val, swizzle: [x.swizzle[0]; 4] }, 1)?;
        if self.b.sh.def(s.def).comps == 1 {
            return Ok(s.def);
        }
        self.swizzle(s, 1)
    }

    /// The vector or scalar the deref `d` is of.
    fn deref_comps(&self, d: DefId) -> u8 {
        match self.b.sh.instr(self.b.sh.def_instr(d)).kind {
            Kind::Deref(x) => x.ty.vec.max(1),
            _ => 4,
        }
    }

    /// A read of a slot at constant indices (`load` `op`): its chain, then
    /// `load_deref`. `None` for a read of anything else.
    pub(super) fn slot_load(&mut self, op: Op) -> Result<Option<Val>, PassError> {
        let Some(s) = load_slot(self.m, op) else { return Ok(None) };
        let d = self.slot_deref(s, None)?;
        let comps = self.deref_comps(d);
        let def = self.load_deref(d, comps)?;
        Ok(Some(Val { def, swz: [0, 1, 2, 3] }))
    }

    /// A store to a slot at constant indices (the store `v`): an
    /// assignment whose left-hand side is the slot's chain, made first
    /// (glsl_to_nir.cpp:1918-1919). False for a store to anything else.
    pub(super) fn slot_store(&mut self, v: ValueId) -> Result<bool, PassError> {
        let m = self.m;
        let Some(&Op::StoreLocal { local, index: None, src, write_mask }) = m.def(v) else { return Ok(false) };
        let Some(s) = local_slot(m, local.0 as usize) else { return Ok(false) };
        /* a write at a run-time index, made whole by its first store */
        if m.origin_of(src.val) == Some(Origin::IndexStore) {
            if self.chain[v.0 as usize] == Chain::Inner {
                return Ok(true);
            }
            let w = write(m, v)?;
            let (s0, at) = write_elements(m, &w)?;
            let start = self.statement_start();
            let (deref, _) = self.at(start, |t| t.slot_deref(s0, Some((at, v, w.index))))?;
            let comps = self.deref_comps(deref);
            let want = self.deref_bits(deref);
            self.store_to(None, deref, want, comps, w.value, write_mask & ((1 << comps) - 1), true)?;
            return Ok(true);
        }
        let at = self.statement_start();
        let (deref, _) = self.at(at, |t| t.slot_deref(s, None))?;
        let comps = self.deref_comps(deref);
        let want = self.deref_bits(deref);
        /* a slot of the source's variable: a masked store is a store
         * through a swizzled left-hand side */
        self.store_to(Some(v), deref, want, comps, src, write_mask & ((1 << comps) - 1), true)?;
        Ok(true)
    }

    /// The read at a run-time index whose select's last `Bcsel` is `root`
    /// ([`index_reads`]): the element's chain with the index's read made
    /// at its place among the indices, then `load_deref`.
    pub(super) fn index_read(&mut self, root: ValueId) -> Result<Val, PassError> {
        let s = select(self.m, root)?;
        let (s0, at) = select_elements(self.m, &s)?;
        let mark = self.mark(self.b.cursor);
        let d = self.slot_deref(s0, Some((at, root, s.index)))?;
        let comps = self.deref_comps(d);
        let def = self.load_deref(d, comps)?;
        let def = self.narrow_read(root, def)?;
        self.first[root.0 as usize] = self.made_since(mark);
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }
}
