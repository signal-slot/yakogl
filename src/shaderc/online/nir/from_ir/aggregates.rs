// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Arrays, structures and matrices of the source (#25304, after item G
//! of the plan in #11251): the locals of several slots, the array
//! varyings, the run-time index into them, and the assignments of a whole
//! structure.
//!
//! The front end gives each element, leaf and column of a local array,
//! structure or matrix a local of its own under the declaration's name
//! (lower.rs `alloc_var`), and records the declaration's type
//! ([`ir::Module::aggregates`]). An array varying or fragment output is one
//! declaration per element (`v`, `v[1]`, ...), written through such locals
//! too (lower.rs `shadow_outputs`). GLSL keeps one variable of the
//! array, structure or matrix type, and so does glsl_to_nir: an element or
//! a column is `deref_array` of it, a member `deref_struct` ([`Holder`],
//! [`Slot`]). A matrix written whole only is locals.rs's.
//!
//! - A read or a write of a slot at constant indices (`a[1]`, `s.f`,
//!   `s[1].b[2]`, `m[1]`) is GLSL's dereference chain: glsl_to_nir
//!   evaluates an `ir_dereference_array`'s index before its array
//!   (glsl_to_nir.cpp:2916-2929), so the indices' `const_temp`s are read
//!   from the last one to the first, then come `deref_var` and the chain,
//!   member by member (:2878-2913 for a member). A write is an assignment:
//!   its left-hand side's chain made first (:1918-1919), as for any
//!   variable ([`Tx::slot_store`]).
//! - A read at a run-time index (`a[i]`, `s[i].f`), which the front end
//!   makes a read of every element and a select among them (lower.rs
//!   `select_among`, [`ir::Origin::Index`]), is the one dereference at
//!   that index: the index evaluated where glsl_to_nir evaluates it, its
//!   read made there ([`index_reads`], [`Tx::index_read`]). A write at a
//!   run-time index (`store_among`, `chain_write`,
//!   [`ir::Origin::IndexStore`]) is one store: its left-hand side with the
//!   index's read first, then the value.
//! - The index's read is no graft site: GLSL's tree grafting moves a
//!   right-hand side into an expression's operand, a swizzle's, a call's
//!   argument, an if's condition or an assignment's right-hand side, never
//!   into an array's index (opt_tree_grafting.cpp:178-300), and it grafts
//!   no array or structure variable written in part (`whole_variable_
//!   written`, :348-350).
//! - An assignment to a whole structure ([`ir::Origin::Whole`]) is a copy
//!   of the right-hand side's dereference, or of a constructor's
//!   `record_ctor` filled field by field before, split and lowered as
//!   `nir_split_var_copies` and `nir_lower_var_copies` do
//!   ([`Tx::whole_store`], [`Tx::split_copy`]).
//!
//! - A structure is never stored at 16 bits (`can_lower_type`,
//!   lower_precision.cpp:153-182): its slots are 32-bit whatever its
//!   members' qualifiers ([`in_structure`], precision.rs `local_bits`). A
//!   read of a mediump or lowp member in a lowered tree is converted
//!   where it is read (`f2fmp`, :728-733), and a lowered tree stored to
//!   one converted back, as any 32-bit variable's.
//! - A constructor of a structure ([`Tx::record_ctor_store`]) assigns its
//!   `record_ctor` field by field after every argument is made
//!   ([`record_ctor_fields`]); an argument that is a structure's
//!   constructor fills a `record_ctor` of its own, copied into the field,
//!   and a structure variable as the argument is copied into the field
//!   ([`ctor_fields`]).
//!
//! What the IR does not say, or what is not built, is refused by name: an
//! index that is no variable's read, a select among values that are not
//! the elements of one array at one place of the chain, an array assigned
//! whole (ES 3.00), a constructor of constants, of a structure nested
//! deeper than one field by constructors, a
//! structure GLSL grafts other than a constructor's (aggregate_select.rs),
//! a 16-bit local other than an array of floats (a mediump matrix is the
//! precision work's).

use super::vars::io_type;
/* the parent's imports and items, as the other files of the translation */
use super::*;
use crate::shaderc::online::ir::{self, Aggregate, IoDecl, LocalId};

/// What holds a slot: a local array or structure of the source (its first
/// local and its type, an entry of [`Module::aggregates`]), or an array or
/// matrix varying (the stage's input or output declaration of its first
/// slot, the array's length, 0 for no array, and the matrix columns of an
/// element, [`io_slot`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Holder {
    Local { first: u32, ty: u16 },
    Input { k: u16, len: u16, cols: u8 },
    Output { k: u16, len: u16, cols: u8 },
}

/// Slot `k` of a holder: a leaf of a local's type in the order the front
/// end gives the slots (each element's slots in turn, each field's in
/// declaration order, one per column of a matrix), or of a varying's in the
/// same order.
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
pub(super) fn slots(m: &Module<'_>, ty: u16, depth: u32) -> Option<u32> {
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
        Aggregate::Decl { .. } | Aggregate::Temporary { .. } | Aggregate::Field { .. } => None,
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
            Aggregate::Decl { .. } | Aggregate::Temporary { .. } | Aggregate::Field { .. } => return None,
        }
    }
    None
}

/// The fields of a structure's compare whose leaves are the locals
/// `leaves` (one operand's, in the order compared): `runs[i]` is (the
/// first leaf, the number of leaves) of the field leaf `i` is of, the
/// fields found as the first link after the chains' common part. A field
/// is a leaf, or a structure of leaves (one more link). None for a deeper
/// nesting, an array or a matrix member, or a leaf that is no slot of a
/// local structure.
pub(super) fn compare_fields(m: &Module<'_>, leaves: &[LocalId], runs: &mut [(usize, usize)]) -> Option<()> {
    let n = leaves.len();
    if n == 0 || n > runs.len() || n > 64 {
        return None;
    }
    /* the copies of a structure uniform's leaves (from_ir/mod.rs
     * `is_uniform_copy_slot`): each member of one structure of members
     * only is a field of its own */
    if leaves.iter().all(|l| super::uniform_copy_of(m, l.0 as usize).is_some()) {
        let flat = |l: &LocalId| {
            super::uniform_copy_of(m, l.0 as usize)
                .is_some_and(|n| n.matches(['.', '[']).count() == 1 && n.contains('.'))
        };
        if !leaves.iter().all(flat) {
            return None;
        }
        for (i, r) in runs[..n].iter_mut().enumerate() {
            *r = (i, 1);
        }
        return Some(());
    }
    let mut paths = [Path { steps: [Step::Elem(0); 8], n: 0 }; 64];
    for (i, &l) in leaves.iter().enumerate() {
        let s = local_slot(m, l.0 as usize)?;
        let Holder::Local { ty, .. } = s.holder else { return None };
        paths[i] = path(m, ty, s.k)?.0;
    }
    let paths = &paths[..n];
    let mut common = paths[0].n;
    for p in &paths[1..] {
        common = common.min((0..p.n.min(common)).find(|&j| p.steps[j] != paths[0].steps[j]).unwrap_or(p.n.min(common)));
    }
    let key = |p: &Path| -> Option<(Step, bool)> {
        let rest = &p.steps[common..p.n];
        if !rest.iter().all(|s| matches!(s, Step::Field(_))) {
            return None;
        }
        match rest.len() {
            1 => Some((rest[0], false)),
            2 => Some((rest[0], true)),
            _ => None,
        }
    };
    let mut i = 0;
    while i < n {
        let (k, nested) = key(&paths[i])?;
        let mut j = i + 1;
        while j < n && key(&paths[j])? == (k, nested) {
            j += 1;
        }
        if !nested && j - i != 1 {
            return None;
        }
        for r in &mut runs[i..j] {
            *r = (i, j - i);
        }
        i = j;
    }
    Some(())
}

/// Whether local `l` is a slot of a local structure, or of an array of
/// structures.
pub(super) fn in_structure(m: &Module<'_>, l: LocalId) -> bool {
    matches!(local_slot(m, l.0 as usize), Some(Slot { holder: Holder::Local { ty, .. }, .. }) if holds_struct(m, ty))
}

/// The precision qualifier of the member (or the element) that slot `l` of
/// a local structure or array holds.
pub(super) fn member_word(m: &Module<'_>, l: LocalId) -> Option<ir::GlslPrecision> {
    let Slot { holder: Holder::Local { ty, .. }, k } = local_slot(m, l.0 as usize)? else { return None };
    match m.aggregates.get(usize::from(path(m, ty, k)?.1)) {
        Some(&Aggregate::Leaf { word, .. }) => Some(word),
        _ => None,
    }
}

/// Whether the type `ty` holds a structure.
pub(super) fn holds_struct(m: &Module<'_>, ty: u16) -> bool {
    match m.aggregates.get(usize::from(ty)) {
        Some(Aggregate::Struct { .. }) => true,
        Some(&Aggregate::Array { elem, .. }) => holds_struct(m, elem),
        _ => false,
    }
}

/// Where the varying or fragment output `decls[k]` (a stage's inputs or
/// outputs) stands in its variable: the declaration of the variable's first slot, the
/// slot (each element's columns in turn), and the variable's type: the
/// array's length (0 for no array) and the columns of its matrices (1 for a
/// scalar or vector). The front end declares slot `j > 0` as `name[j]` at
/// location + `j` (lower.rs `declare_io`).
///
/// Taken: an array varying or fragment output and a matrix varying; a plain matrix's reads and
/// whole stores are locals.rs's (`matrix_io`).
fn io_slot(decls: &[IoDecl<'_>], k: usize) -> Option<(usize, u16, u16, u8)> {
    let d = decls.get(k)?;
    let (_, _, cols, _) = io_type(d)?;
    if !matches!(d.kind, IoKind::Varying | IoKind::Colour) || !(d.array || cols > 1) {
        return None;
    }
    let base = d.name.split('[').next()?;
    let of = |e: &IoDecl<'_>| {
        e.kind == d.kind && (e.name == base || e.name.strip_prefix(base).is_some_and(|r| r.starts_with('[')))
    };
    let first = decls.iter().position(|e| e.kind == d.kind && e.name == base)?;
    let n = decls.iter().filter(|e| of(e)).count();
    let j = d.location.checked_sub(decls[first].location)?;
    let len = if d.array { n / usize::from(cols) } else { 0 };
    (usize::from(j) < n && len.max(1) * usize::from(cols) == n).then_some((first, u16::from(j), len as u16, cols))
}

/// The slot local `l` is: of a local array or structure of the source, or
/// an element of an array output, or a column of a matrix output, the
/// front end holds in locals of its name (lower.rs `shadow_outputs`), or a
/// column of an array of matrices a fragment shader reads, held alike
/// ([`copy_ins`]).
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
    /* an array or matrix output read back or written in part, or an array
     * of matrices among the inputs */
    let held = |decls: &[IoDecl<'_>]| {
        let k = decls.iter().position(|o| o.name == d.name)?;
        io_slot(decls, k)
    };
    let input = held(m.inputs).filter(|x| m.stage == SHC_STAGE_FRAGMENT && x.2 != 0 && x.3 > 1);
    let (o, _, len, cols) = input.or_else(|| held(m.outputs))?;
    let n = usize::from(len.max(1)) * usize::from(cols);
    let first = m.locals.iter().position(|e| e.name == d.name)?;
    let j = l.checked_sub(first)?;
    let run = m.locals.get(first..first + n)?;
    if j >= n || run.iter().any(|e| e.name != d.name || e.ty != d.ty) {
        return None;
    }
    let k = o as u16;
    let holder = if input.is_some() { Holder::Input { k, len, cols } } else { Holder::Output { k, len, cols } };
    Some(Slot { holder, k: j as u16 })
}

/// Mark the front end's copies of the arrays of matrices among a fragment
/// shader's inputs into locals of their names (lower.rs
/// `hold_matrix_array_inputs`: a load of each column and its store, the
/// first statements of `main`) [`Chain::Inner`] and [`Chain::Dead`]: not
/// made, a read of such a local is the input's ([`local_slot`]).
pub(super) fn copy_ins(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) -> Result<(), PassError> {
    let held = |l: usize| local_slot(m, l).filter(|s| matches!(s.holder, Holder::Input { .. }));
    let mut n = 0;
    for pair in m.nodes_of(m.body).as_chunks::<2>().0 {
        let [Node::Instr(a), Node::Instr(b)] = *pair else { break };
        let (Some(&load), Some(&Op::StoreLocal { local, index: None, src, write_mask })) = (m.instr(a), m.instr(b))
        else {
            break;
        };
        let to = held(local.0 as usize);
        let w = usize::from(width(m, src.val));
        let whole = (0..w).all(|c| usize::from(src.swizzle[c]) == c) && write_mask == (1u8 << w) - 1;
        if to.is_none() || !whole || src.val.0 != a.0 || uses.get(a.0 as usize) != Some(&1) || load_slot(m, load) != to
        {
            break;
        }
        chain[a.0 as usize] = Chain::Inner;
        chain[b.0 as usize] = Chain::Dead;
        n += 1;
    }
    if (0..m.locals.len()).filter(|&l| held(l).is_some()).count() != n {
        return Err(shape(
            "an array of matrices among the inputs whose copy at the start of main is not the front end's",
        ));
    }
    Ok(())
}

/// The columns of the matrix whose column 0 is slot `s` of a local
/// array or structure (a matrix element `a[1]`, a matrix member `s.m`),
/// or `None` for a slot that is no matrix's column 0, or of a matrix that
/// is the whole local (a matrix variable's argument is locals.rs's)
/// (matrix_params.rs).
pub(super) fn matrix_slot(m: &Module<'_>, s: Slot) -> Option<u8> {
    let Holder::Local { ty, .. } = s.holder else { return None };
    let (p, leaf) = path(m, ty, s.k)?;
    let Aggregate::Leaf { cols, .. } = *m.aggregates.get(usize::from(leaf))? else { return None };
    (cols > 1 && p.n >= 2 && p.steps[p.n - 1] == Step::Elem(0)).then_some(cols)
}

/// The matrix the local `l` is a column of when that matrix is a member of
/// a structure or an element of an array (`s.m`, `a[1]`): the slot of its
/// column 0, and the column. `None` for a matrix that is the whole local
/// (locals.rs `matrix_local`) and for any other local.
pub(super) fn matrix_member(m: &Module<'_>, l: usize) -> Option<(Slot, super::locals::MatLocal)> {
    let s = local_slot(m, l)?;
    let Holder::Local { ty, .. } = s.holder else { return None };
    let (p, leaf) = path(m, ty, s.k)?;
    let Aggregate::Leaf { cols, .. } = *m.aggregates.get(usize::from(leaf))? else { return None };
    if cols < 2 || p.n < 2 {
        return None;
    }
    let Step::Elem(col) = p.steps[p.n - 1] else { return None };
    let first = Slot { k: s.k.checked_sub(col)?, ..s };
    Some((first, super::locals::MatLocal { base: l.checked_sub(usize::from(col))?, col: col as u8, cols }))
}

/// The element of an array of matrices among a fragment shader's inputs
/// that the load `v` reads a whole column of: the slot of its column 0, the
/// column, and the matrix's columns (matrix.rs).
pub(super) fn input_column(m: &Module<'_>, v: ValueId) -> Option<(Slot, u8, u8)> {
    let s = load_slot(m, *m.def(v)?)?;
    let Holder::Input { cols, .. } = s.holder else { return None };
    let j = s.k % u16::from(cols);
    (cols > 1).then_some((Slot { k: s.k - j, ..s }, j as u8, cols))
}

/// The array varying a fragment shader's input declaration `k` is a slot
/// of (inputs.rs).
pub(super) fn input_array(m: &Module<'_>, k: usize) -> Option<Holder> {
    let (first, _, len, cols) = io_slot(m.inputs, k).filter(|x| x.2 != 0)?;
    Some(Holder::Input { k: first as u16, len, cols })
}

/// The array output the declaration `k` is a slot of (inputs.rs).
pub(super) fn output_array(m: &Module<'_>, k: usize) -> Option<Holder> {
    let (first, _, len, cols) = io_slot(m.outputs, k).filter(|x| x.2 != 0)?;
    Some(Holder::Output { k: first as u16, len, cols })
}

/// The output declaration of the element, or the column, `s` of an array
/// or matrix output.
pub(super) fn output_element(m: &Module<'_>, s: Slot) -> Option<IoSlot> {
    let Holder::Output { k, .. } = s.holder else { return None };
    let d = m.outputs.get(usize::from(k))?;
    let at = d.location.checked_add(s.k as u8)?;
    m.outputs.iter().find(|o| o.kind == d.kind && o.location == at).map(|o| o.slot())
}

/// The slot the load `op` reads: of a local ([`local_slot`]) or of an
/// array input.
fn load_slot(m: &Module<'_>, op: Op) -> Option<Slot> {
    match op {
        Op::LoadLocal { local, index: None, .. } => local_slot(m, local.0 as usize),
        Op::LoadInput { slot: slot @ IoSlot::Varying(_), .. } if m.stage == SHC_STAGE_FRAGMENT => {
            let k = m.inputs.iter().position(|d| d.slot() == slot)?;
            let (first, j, len, cols) = io_slot(m.inputs, k).filter(|x| x.2 != 0)?;
            Some(Slot { holder: Holder::Input { k: first as u16, len, cols }, k: j })
        }
        _ => None,
    }
}

/// The chain from the holder's variable to slot `s`.
fn slot_path(m: &Module<'_>, s: Slot) -> Option<Path> {
    match s.holder {
        Holder::Local { ty, .. } => Some(path(m, ty, s.k)?.0),
        Holder::Input { len, cols, .. } | Holder::Output { len, cols, .. } => {
            let mut p = Path { steps: [Step::Elem(0); 8], n: 0 };
            let (elem, col) = (s.k / u16::from(cols), s.k % u16::from(cols));
            if len != 0 {
                p.steps[p.n] = Step::Elem(elem);
                p.n += 1;
            }
            if cols > 1 {
                p.steps[p.n] = Step::Elem(col);
                p.n += 1;
            }
            (elem < len.max(1)).then_some(p)
        }
    }
}

/// The length of the array at place `at` of the chains of holder `h`
/// whose path is `p` up to there.
fn array_len_at(m: &Module<'_>, h: Holder, p: &Path, at: usize) -> Option<u16> {
    let mut ty = match h {
        Holder::Local { ty, .. } => ty,
        Holder::Input { len, cols, .. } | Holder::Output { len, cols, .. } => {
            return match at {
                0 if len != 0 => Some(len),
                _ if at == usize::from(len != 0) && cols > 1 => Some(u16::from(cols)),
                _ => None,
            }
        }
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
pub(super) struct Select {
    pub(super) index: Src,
    pub(super) els: [Src; MAX_ELEMENTS],
    pub(super) n: usize,
    /// The `Bcsel`s and the `Ieq`s.
    pub(super) sels: [ValueId; MAX_ELEMENTS],
    pub(super) eqs: [ValueId; MAX_ELEMENTS],
}

/// The most elements a run-time index chooses among (lower.rs
/// `MAX_ARRAY_SLOTS`).
const MAX_ELEMENTS: usize = 64;

/// The select whose last `Bcsel` is `root`: `bcsel(ieq(i, 0), e0,
/// bcsel(ieq(i, 1), e1, ... e[n-1]))`.
pub(super) fn select(m: &Module<'_>, root: ValueId) -> Result<Select, PassError> {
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
        /* the rest: the next compare of this index, or the last element,
         * which may be a select of the chain's next index ([`reads`]) */
        let next = match m.def(rest.val) {
            Some(&Op::Alu(AluOp::Bcsel, [c, _, _])) if m.origin_of(rest.val) == Some(Origin::Index) => {
                match m.def(c.val) {
                    Some(&Op::Alu(AluOp::Ieq, [j, k, _])) => {
                        j.val == s.index.val
                            && j.swizzle[0] == s.index.swizzle[0]
                            && matches!(m.def(k.val), Some(&Op::ConstI32(kv)) if kv[k.swizzle[0] as usize & 3] == s.n as i32)
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if next {
            at = rest.val;
            continue;
        }
        s.els[s.n] = rest;
        s.n += 1;
        return Ok(s);
    }
}

/// A select whose elements are one column of every element of a matrix
/// uniform array's variable (`u[i][1]`), or every column of one matrix
/// (`u[i]`, `a[2][i]`): the uniform, the element and the column, `None`
/// for the one at the run-time index, its rows and the base type.
/// glsl_to_nir reads it as `deref_array(deref_array(var, elem), col)`, a
/// matrix that is no array's without the first, and `nir_lower_io` gives
/// that one `load_uniform` at `elem * cols + col` columns
/// (uniform_index.rs).
pub(super) struct UniColumn {
    pub(super) u: usize,
    pub(super) elem: Option<u16>,
    pub(super) col: Option<u8>,
    pub(super) rows: u8,
    pub(super) cols: u8,
    pub(super) base: BaseType,
}

/// [`UniColumn`] of the select `s`, `None` when its elements are not that.
fn uniform_select(m: &Module<'_>, s: &Select) -> Option<UniColumn> {
    let mut found: Option<UniColumn> = None;
    /* which index is the select's: the one that element 1 differs in */
    let place = |e: &Src| match m.def(e.val) {
        Some(&Op::LoadUniform { dword_off, .. }) => super::vars::uniform_at(m, dword_off),
        _ => None,
    };
    let columns = s.n > 1 && place(&s.els[0])?.1.elem == place(&s.els[1])?.1.elem;
    for (k, e) in s.els[..s.n].iter().enumerate() {
        let Some(&Op::LoadUniform { dword_off, comps }) = m.def(e.val) else { return None };
        let (u, at) = super::vars::uniform_at(m, dword_off)?;
        let d = m.uniforms[u];
        let (_, rows, cols, base) = super::vars::uniform_type(d.gl_type)?;
        let (n, j) = if columns {
            (usize::from(cols), usize::from(at.col))
        } else {
            (usize::from(d.array_len), usize::from(at.elem))
        };
        if cols < 2
            || comps != rows
            || n != s.n
            || j != k
            || at.lane != 0
            || d.name.contains('.')
            || d.name.starts_with("gl_")
            || usize::from(width(m, e.val)) != usize::from(rows)
            || (0..usize::from(rows)).any(|c| usize::from(e.swizzle[c]) != c)
        {
            return None;
        }
        let (elem, col) = if columns { (Some(at.elem), None) } else { (None, Some(at.col)) };
        match &found {
            None => found = Some(UniColumn { u, elem, col, rows, cols, base }),
            Some(f) if f.u != u || f.elem != elem || f.col != col => return None,
            _ => {}
        }
    }
    found
}

/// [`UniColumn`] of the run-time index's select whose last `Bcsel` is `v`
/// (a matrix product's column, matrix.rs).
pub(super) fn uniform_column_of(m: &Module<'_>, v: ValueId) -> Option<UniColumn> {
    if m.origin_of(v) != Some(Origin::Index) || !matches!(m.def(v), Some(Op::Alu(AluOp::Bcsel, _))) {
        return None;
    }
    uniform_select(m, &select(m, v).ok()?)
}

/// The most run-time indices one dereference chain takes (`s[i].b[j]`).
const MAX_LEVELS: usize = 4;

/// The values of a read at run-time indices that are not made: the
/// compares, the selects but the last one, the elements.
const MAX_INNER: usize = 4 * MAX_ELEMENTS;

/// A read at one or more run-time indices. GLSL dereferences
/// `s[i].b[j].x` once, each index evaluated once; the front end makes a
/// select over `i` among selects over `j`, one for each element of `s`,
/// all comparing the one read of `j` (lower.rs `select_among`): level 0 is
/// the first index of the chain, the select whose last `Bcsel` is the
/// root.
struct Reads {
    /// Each level's index, the length of its array, and how many compares
    /// read the index.
    index: [Src; MAX_LEVELS],
    len: [usize; MAX_LEVELS],
    eqs: [usize; MAX_LEVELS],
    levels: usize,
    /// The level of the elements' reads.
    leaf_level: Option<usize>,
    /// The elements, in the order of their indices (level 0's first).
    leaves: [Src; MAX_ELEMENTS],
    n: usize,
    /// The compares, and the selects but the root.
    inner: [ValueId; MAX_INNER],
    n_inner: usize,
}

/// [`Reads`] of the select whose last `Bcsel` is `root`.
fn reads(m: &Module<'_>, root: ValueId) -> Result<Reads, PassError> {
    let mut r = Reads {
        index: [Src::id(root); MAX_LEVELS],
        len: [0; MAX_LEVELS],
        eqs: [0; MAX_LEVELS],
        levels: 0,
        leaf_level: None,
        leaves: [Src::id(root); MAX_ELEMENTS],
        n: 0,
        inner: [root; MAX_INNER],
        n_inner: 0,
    };
    gather(m, root, 0, &mut r)?;
    Ok(r)
}

/// The select whose last `Bcsel` is `at`, at level `level` of `r`: its
/// compares and selects, then its elements, each the select of the next
/// level or, all of them, an element's read.
fn gather(m: &Module<'_>, at: ValueId, level: usize, r: &mut Reads) -> Result<(), PassError> {
    let bad = || shape(DYN_SHAPE);
    let s = select(m, at)?;
    if level == r.levels {
        if level == MAX_LEVELS {
            return Err(bad());
        }
        r.levels += 1;
        r.index[level] = s.index;
        r.len[level] = s.n;
    } else if r.index[level].val != s.index.val
        || r.index[level].swizzle[0] != s.index.swizzle[0]
        || r.len[level] != s.n
    {
        return Err(bad());
    }
    r.eqs[level] += s.n - 1;
    for k in 0..s.n - 1 {
        for (x, own) in [(s.eqs[k], true), (s.sels[k], level > 0 || k > 0)] {
            if !own {
                continue;
            }
            if r.n_inner == MAX_INNER {
                return Err(bad());
            }
            r.inner[r.n_inner] = x;
            r.n_inner += 1;
        }
    }
    let nested =
        |e: &Src| m.origin_of(e.val) == Some(Origin::Index) && matches!(m.def(e.val), Some(Op::Alu(AluOp::Bcsel, _)));
    let deeper = s.els[..s.n].iter().filter(|e| nested(e)).count();
    if deeper == s.n {
        for e in &s.els[..s.n] {
            let w = usize::from(width(m, e.val));
            if (0..w).any(|c| usize::from(e.swizzle[c]) != c) {
                return Err(bad());
            }
            gather(m, e.val, level + 1, r)?;
        }
        return Ok(());
    }
    if deeper != 0 || r.leaf_level.is_some_and(|l| l != level) || r.n + s.n > MAX_ELEMENTS {
        return Err(bad());
    }
    r.leaf_level = Some(level);
    r.leaves[r.n..r.n + s.n].copy_from_slice(&s.els[..s.n]);
    r.n += s.n;
    Ok(())
}

/// The slot of element 0, and the place in the chain of each level's
/// index, of a read at run-time indices: each element a whole read of one
/// slot of one holder, the chains alike but at those places, where
/// element `(j0, j1, ..)` is `j0` at level 0's place, `j1` at level 1's
/// ([`elements`] for one index).
fn read_slots(m: &Module<'_>, r: &Reads) -> Result<(Slot, [usize; MAX_LEVELS]), PassError> {
    let bad = || shape(DYN_SHAPE);
    let w = usize::from(width(m, r.leaves[0].val));
    let mut slots_ = [None; MAX_ELEMENTS];
    for (j, e) in r.leaves[..r.n].iter().enumerate() {
        let op = *m.def(e.val).ok_or_else(bad)?;
        let whole = (0..w).all(|c| usize::from(e.swizzle[c]) == c) && usize::from(width(m, e.val)) == w;
        slots_[j] = load_slot(m, op).filter(|_| whole);
    }
    let mut at = [0; MAX_LEVELS];
    if r.levels == 1 {
        let (s0, a) = elements(m, &slots_[..r.n])?;
        at[0] = a;
        return Ok((s0, at));
    }
    /* element (j0, j1, ..) is the leaf at sum(j_d * stride_d) */
    let mut stride = [1usize; MAX_LEVELS];
    for d in (0..r.levels - 1).rev() {
        stride[d] = stride[d + 1] * r.len[d + 1];
    }
    if stride[0] * r.len[0] != r.n {
        return Err(bad());
    }
    let s0 = slots_[0].ok_or_else(bad)?;
    let p0 = slot_path(m, s0).ok_or_else(bad)?;
    let path_of = |x: Option<Slot>| -> Result<Path, PassError> {
        let x = x.ok_or_else(bad)?;
        let p = slot_path(m, x).ok_or_else(bad)?;
        if x.holder != s0.holder || p.n != p0.n {
            return Err(bad());
        }
        Ok(p)
    };
    for d in 0..r.levels {
        /* the element 1 of level d, 0 of the others: its one step */
        let p = path_of(slots_[stride[d]])?;
        let mut diff = (0..p.n).filter(|&i| p.steps[i] != p0.steps[i]);
        let (Some(i), None) = (diff.next(), diff.next()) else { return Err(bad()) };
        if (p.steps[i], p0.steps[i]) != (Step::Elem(1), Step::Elem(0))
            || at[..d].contains(&i)
            || array_len_at(m, s0.holder, &p0, i) != Some(r.len[d] as u16)
        {
            return Err(bad());
        }
        at[d] = i;
    }
    for (k, x) in slots_[..r.n].iter().enumerate() {
        let p = path_of(*x)?;
        let mut want = p0;
        for d in 0..r.levels {
            want.steps[at[d]] = Step::Elem(((k / stride[d]) % r.len[d]) as u16);
        }
        if want.steps[..want.n] != p.steps[..p.n] {
            return Err(bad());
        }
    }
    Ok((s0, at))
}

/// The values the read at run-time indices whose last `Bcsel` is `v`
/// reads, written to `out`: its elements' reads, and each index with the
/// values of its expression ([`index_reads`] marked them). `None` when
/// `v` is no such read, or `out` is too short. A grafted right-hand side
/// that holds the read moves it whole (glsl_ir.rs `grafts`): the reads
/// are what a store between kills.
pub(super) fn index_read_values(m: &Module<'_>, chain: &[Chain], v: ValueId, out: &mut [ValueId]) -> Option<usize> {
    if m.origin_of(v) != Some(Origin::Index)
        || !matches!(m.def(v), Some(Op::Alu(AluOp::Bcsel, _)))
        || chain.get(v.0 as usize) != Some(&Chain::No)
    {
        return None;
    }
    if let Some(r) = aggregate_uniform::struct_reads(m, v) {
        return aggregate_uniform::read_values(chain, v, &r, out);
    }
    let r = reads(m, v).ok()?;
    let mut n = 0;
    let mut put = |x: ValueId| -> Option<()> {
        *out.get_mut(n)? = x;
        n += 1;
        Some(())
    };
    for e in &r.leaves[..r.n] {
        put(e.val)?;
    }
    for d in 0..r.levels {
        let x = r.index[d].val;
        if chain.get(x.0 as usize) != Some(&Chain::Index(v.0)) {
            return None;
        }
        put(x)?;
        for (k, c) in chain.iter().enumerate() {
            if *c == Chain::Index(x.0) {
                put(ValueId(k as u32))?;
            }
        }
    }
    Some(n)
}

/// The values of the run-time index `x` below it, when it is an
/// expression (`s[2 - i]`, `b[ui_one + 1]`): GLSL keeps the expression in
/// the `ir_dereference_array`'s index, never grafted or shared
/// (opt_tree_grafting.cpp:178-300), and glsl_to_nir evaluates it where it
/// dereferences ([`Tx::dynamic_index`]). Each value an operation of the
/// source (no built-in's step) or a variable's read, read once, by the
/// expression; the constants are made at their use. `None` when `x` is no
/// such expression.
fn index_tree(m: &Module<'_>, uses: &[u16], chain: &[Chain], x: ValueId) -> Option<([ValueId; 16], usize)> {
    let read = |v: ValueId| {
        matches!(m.def(v), Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }))
    };
    let op = |v: ValueId| {
        matches!(m.def(v), Some(Op::Alu(a, _)) if *a != AluOp::Bcsel)
            && matches!(m.origin_of(v), Some(Origin::Plain | Origin::Sub))
    };
    if !op(x) {
        return None;
    }
    let mut tree = [x; 16];
    let (mut n, mut k) = (0, 0);
    let mut at = x;
    loop {
        if let Some(&Op::Alu(a, srcs)) = m.def(at).filter(|_| op(at)) {
            for s in &srcs[..a.arity()] {
                let v = s.val;
                if int_bool::is_konst(m, v) {
                    continue;
                }
                if v == x
                    || tree[..n].contains(&v)
                    || n == tree.len()
                    || uses.get(v.0 as usize) != Some(&1)
                    || chain[v.0 as usize] != Chain::No
                    || !(read(v) || op(v))
                {
                    return None;
                }
                tree[n] = v;
                n += 1;
            }
        }
        if k == n {
            return Some((tree, n));
        }
        at = tree[k];
        k += 1;
    }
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
    let nodes = block_from(m, m.body, first, 0).ok_or_else(bad)?;
    let mut w = Write {
        index: Src::id(first),
        value: Src::id(first),
        n: 0,
        stores: [first; MAX_ELEMENTS],
        parts: [[first; 3]; MAX_ELEMENTS],
    };
    for node in nodes {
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

/// The nodes of the block of `r`, or of a block inside it (an if's arm,
/// a loop's body), that holds instruction `v`, from `v` to the block's
/// end: a write at a run-time index is stores of one block, at the top of
/// `main` or in a loop's body (`for (..) { a[i] = ..; }`).
pub(super) fn block_from<'a>(m: &Module<'a>, r: ir::Range, v: ValueId, depth: u32) -> Option<&'a [Node]> {
    if depth > MAX_DEPTH {
        return None;
    }
    let nodes = m.nodes_of(r);
    for (k, n) in nodes.iter().enumerate() {
        let inner = match *n {
            Node::Instr(x) if x.0 == v.0 => return nodes.get(k..),
            Node::If { then_, else_, .. } => {
                block_from(m, then_, v, depth + 1).or_else(|| block_from(m, else_, v, depth + 1))
            }
            Node::Loop { body, .. } => block_from(m, body, v, depth + 1),
            _ => None,
        };
        if inner.is_some() {
            return inner;
        }
    }
    None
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

/// The value `v` is the source of a store of a copy of a whole structure.
fn copied_member(m: &Module<'_>, v: ValueId) -> bool {
    m.instrs.iter().enumerate().any(|(k, op)| {
        matches!(*op, Op::StoreLocal { src, .. } if src.val == v)
            && matches!(m.origin_of(ValueId(k as u32)), Some(Origin::Whole { rhs: ir::MatRhs::Variable, .. }))
    })
}

/// The run-time indices into arrays (the selects the front end makes,
/// [`Origin::Index`]): each element's read, compare and inner select is
/// [`Chain::Inner`] (not made); the index's read is [`Chain::Index`] of the
/// select's last `Bcsel`, made where glsl_to_nir evaluates it
/// ([`Tx::index_read`]), and read once; an index that is an expression is
/// made there whole ([`index_tree`]). A chain of several run-time indices
/// is one read ([`reads`]). Refused: what [`reads`] and [`read_slots`] do
/// not take, an index of another form or that something else reads too.
pub(super) fn index_reads(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    const_structures(m, uses, chain);
    super::user_calls::unreturned(m, uses, chain);
    index_writes(m, uses, chain)?;
    whole_copies(m, uses, chain)?;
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
        /* a member's read of a structure uniform's element copied whole
         * ([`whole_copies`]) */
        if chain[i] == Chain::Inner && copied_member(m, v) {
            continue;
        }
        /* the last Bcsel of its select: no other select's rest, nor an
         * element of a select of the chain's earlier index ([`reads`]) */
        let inner = m.instrs.iter().enumerate().any(|(k, op)| {
            matches!(*op, Op::Alu(AluOp::Bcsel, [_, e, r]) if (r.val == v || e.val == v) && m.origin_of(ValueId(k as u32)) == Some(Origin::Index))
        });
        if inner {
            continue;
        }
        let s = select(m, v)?;
        /* a structure uniform array's leaf at one or more run-time
         * indices (aggregate_uniform.rs) */
        if uniform_select(m, &s).is_none() {
            if let Some(r) = aggregate_uniform::struct_reads(m, v) {
                aggregate_uniform::mark_reads(m, uses, chain, v, &r)?;
                continue;
            }
        }
        /* a matrix uniform array's column: one level; else the levels of
         * the chain ([`reads`]) */
        let r = if uniform_select(m, &s).is_some() {
            let r = reads(m, v)?;
            if r.levels != 1 {
                return Err(shape(DYN_SHAPE));
            }
            r
        } else {
            let r = reads(m, v)?;
            read_slots(m, &r)?;
            r
        };
        let one = |x: ValueId| uses.get(x.0 as usize) == Some(&1);
        if r.leaves[..r.n].iter().any(|e| !one(e.val) || chain[e.val.0 as usize] != Chain::No)
            || r.inner[..r.n_inner].iter().any(|&x| !one(x))
        {
            return Err(shape("a run-time index's select whose values are read for something else too"));
        }
        /* each level's index: a variable's read or an expression, read by
         * that level's compares alone */
        let mut trees = [([v; 16], 0); MAX_LEVELS];
        for d in 0..r.levels {
            let x = r.index[d].val;
            let i = x.0 as usize;
            let var = matches!(
                m.def(x),
                Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
            ) && m.origin_of(x) == Some(Origin::Plain);
            if !var {
                trees[d] = index_tree(m, uses, chain, x)
                    .ok_or(shape("a run-time index that is an expression of a form not built"))?;
            }
            if uses.get(i) != Some(&(r.eqs[d] as u16))
                || chain[i] != Chain::No
                || r.index[..d].iter().any(|y| y.val == x)
            {
                return Err(shape("a run-time index whose read is read for something else too"));
            }
        }
        for e in &r.leaves[..r.n] {
            chain[e.val.0 as usize] = Chain::Inner;
        }
        for &x in &r.inner[..r.n_inner] {
            chain[x.0 as usize] = Chain::Inner;
        }
        for (d, (tree, n)) in trees.iter().enumerate().take(r.levels) {
            let x = r.index[d].val;
            for t in &tree[..*n] {
                chain[t.0 as usize] = Chain::Index(x.0);
            }
            chain[x.0 as usize] = Chain::Index(v.0);
            uses[x.0 as usize] = 1;
        }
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

/// An assignment to a whole structure ([`Origin::Whole`]): the form of its
/// right-hand side, and its stores in the order stored.
pub(super) struct Whole {
    rhs: ir::MatRhs,
    pub(super) n: usize,
    pub(super) stores: [ValueId; MAX_ELEMENTS],
}

/// The assignment to a whole structure that the store `v` is of: the
/// stores marked from slot 0 up, in instruction order.
pub(super) fn whole(m: &Module<'_>, v: ValueId) -> Result<Whole, PassError> {
    let bad = || shape("an assignment to a whole structure whose stores the IR does not keep together");
    let mut cur: Option<Whole> = None;
    for i in 0..m.instrs.len() {
        let Op::StoreLocal { .. } = m.instrs[i] else { continue };
        let Some(Origin::Whole { slot, rhs, .. }) = m.origin_of(ValueId(i as u32)) else { continue };
        if slot == 0 {
            if let Some(w) = cur.take().filter(|w| w.stores[..w.n].contains(&v)) {
                return Ok(w);
            }
            let mut w = Whole { rhs, n: 1, stores: [ValueId(i as u32); MAX_ELEMENTS] };
            w.stores[0] = ValueId(i as u32);
            cur = Some(w);
        } else if let Some(w) = cur.as_mut().filter(|w| usize::from(slot) == w.n && w.rhs == rhs && w.n < MAX_ELEMENTS)
        {
            w.stores[w.n] = ValueId(i as u32);
            w.n += 1;
        } else {
            return Err(bad());
        }
    }
    cur.filter(|w| w.stores[..w.n].contains(&v)).ok_or_else(bad)
}

/// The type entry at the first `len` steps of the chain `p` of a local
/// of type `ty`.
fn type_at(m: &Module<'_>, ty: u16, p: &Path, len: usize) -> Option<u16> {
    let mut t = ty;
    for step in &p.steps[..len] {
        t = match (*m.aggregates.get(usize::from(t))?, *step) {
            (Aggregate::Array { elem, .. }, Step::Elem(_)) => elem,
            (Aggregate::Struct { .. }, Step::Field(f)) => {
                let Aggregate::Field { ty: ft, .. } = *m.aggregates.get(usize::from(t) + 1 + usize::from(f))? else {
                    return None;
                };
                ft
            }
            _ => return None,
        };
    }
    Some(t)
}

/// The structure the slots `slots` (of a local, in order) are all of:
/// the slot of its first leaf, the length of its chain and its type. The
/// IR keeps the slots only, so the structure is the outermost one of as
/// many slots that holds them all.
fn structure_of(m: &Module<'_>, slots_: &[Slot]) -> Result<(Slot, usize, u16), PassError> {
    let bad = || shape("an assignment to a whole structure whose slots are not one structure's");
    let s0 = *slots_.first().ok_or_else(bad)?;
    let Holder::Local { ty, .. } = s0.holder else { return Err(bad()) };
    let p0 = slot_path(m, s0).ok_or_else(bad)?;
    for (k, s) in slots_.iter().enumerate() {
        if s.holder != s0.holder || usize::from(s.k) != usize::from(s0.k) + k {
            return Err(bad());
        }
    }
    let last = slot_path(m, slots_[slots_.len() - 1]).ok_or_else(bad)?;
    for len in 0..=p0.n {
        if p0.steps[..len] != last.steps[..len.min(last.n)] || len > last.n {
            break;
        }
        let t = type_at(m, ty, &p0, len).ok_or_else(bad)?;
        let first_leaf = p0.steps[len..p0.n].iter().all(|s| matches!(s, Step::Elem(0) | Step::Field(0)));
        /* the whole of an array variable too: a parameter's copy
         * (local_arrays.rs) */
        let whole_array = len == 0 && matches!(m.aggregates.get(usize::from(t)), Some(Aggregate::Array { .. }));
        if (matches!(m.aggregates.get(usize::from(t)), Some(Aggregate::Struct { .. })) || whole_array)
            && first_leaf
            && slots(m, t, 0) == Some(slots_.len() as u32)
        {
            return Ok((s0, len, t));
        }
    }
    Err(bad())
}

/// The slots the stores of `w` write.
fn whole_slots(m: &Module<'_>, w: &Whole) -> Result<[Slot; MAX_ELEMENTS], PassError> {
    let bad = || shape("an assignment to a whole structure whose slots are not one structure's");
    let mut out = [Slot { holder: Holder::Local { first: 0, ty: 0 }, k: 0 }; MAX_ELEMENTS];
    for (k, s) in w.stores[..w.n].iter().enumerate() {
        let Some(&Op::StoreLocal { local, write_mask, .. }) = m.def(*s) else { return Err(bad()) };
        let full = (1u8 << m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps)) - 1;
        if write_mask & full != full {
            return Err(bad());
        }
        out[k] = local_slot(m, local.0 as usize).ok_or_else(bad)?;
    }
    Ok(out)
}

/// The slots a whole copy's stores read, each a whole read of a slot of
/// a local.
fn copied_slots(m: &Module<'_>, w: &Whole) -> Result<[Slot; MAX_ELEMENTS], PassError> {
    let bad = || shape("a copy of a whole structure that is no local's (a uniform's: not built)");
    let mut out = [Slot { holder: Holder::Local { first: 0, ty: 0 }, k: 0 }; MAX_ELEMENTS];
    for (k, s) in w.stores[..w.n].iter().enumerate() {
        let Some(&Op::StoreLocal { src, .. }) = m.def(*s) else { return Err(bad()) };
        let Some(&op @ Op::LoadLocal { comps, .. }) = m.def(src.val) else { return Err(bad()) };
        let whole = (0..usize::from(comps)).all(|c| usize::from(src.swizzle[c]) == c);
        out[k] = load_slot(m, op).filter(|_| whole).ok_or_else(bad)?;
    }
    Ok(out)
}

/// Whether every argument of the structure constructor `w` is a constant:
/// GLSL makes one constant of it and no `record_ctor`
/// ([`Tx::constant_structure_store`]).
fn constant_ctor(m: &Module<'_>, w: &Whole) -> bool {
    w.stores[..w.n]
        .iter()
        .all(|s| matches!(m.def(*s), Some(&Op::StoreLocal { src, .. }) if int_bool::is_konst(m, src.val)))
}

/// Whether the type entries `a` and `b` are one GLSL type.
fn same_type(m: &Module<'_>, a: u16, b: u16) -> bool {
    a == b
        || matches!(
            (m.aggregates.get(usize::from(a)), m.aggregates.get(usize::from(b))),
            (Some(Aggregate::Struct { name: x, .. }), Some(Aggregate::Struct { name: y, .. })) if x == y
        )
        || match (m.aggregates.get(usize::from(a)), m.aggregates.get(usize::from(b))) {
            /* an array parameter and its argument (local_arrays.rs) */
            (Some(&Aggregate::Array { len: x, elem: e }), Some(&Aggregate::Array { len: y, elem: f })) => {
                x == y
                    && matches!(
                        (m.aggregates.get(usize::from(e)), m.aggregates.get(usize::from(f))),
                        (Some(Aggregate::Leaf { ty: p, cols: 1, .. }), Some(Aggregate::Leaf { ty: q, cols: 1, .. })) if p == q
                    )
            }
            _ => false,
        }
}

/// The copy of a whole structure the store `v` is of, with the type of
/// its local, when its stores read a structure uniform's rows
/// (aggregate_uniform.rs `uniform_copy`).
fn uniform_whole(m: &Module<'_>, v: ValueId) -> Option<(Whole, u16)> {
    let Some(&Op::StoreLocal { src, .. }) = m.def(v) else { return None };
    if !matches!(m.def(src.val), Some(Op::LoadUniform { .. } | Op::Alu(AluOp::Bcsel, _))) {
        return None;
    }
    let w = whole(m, v).ok()?;
    if w.rhs != ir::MatRhs::Variable {
        return None;
    }
    let dst = whole_slots(m, &w).ok()?;
    let (_, _, dty) = structure_of(m, &dst[..w.n]).ok()?;
    aggregate_uniform::uniform_copy(m, &w.stores[..w.n], dty).map(|_| (w, dty))
}

/// The copies of a whole structure (`t = s`, [`Origin::Whole`] of a
/// variable): their reads are [`Chain::Inner`], made by the copy at its
/// last store ([`Tx::whole_store`]).
fn whole_copies(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let Op::StoreLocal { local, src, .. } = m.instrs[i] else { continue };
        let Some(Origin::Whole { rhs: ir::MatRhs::Variable, .. }) = m.origin_of(ValueId(i as u32)) else { continue };
        /* a structure uniform's copy to compare it: a plain store of a
         * leaf (from_ir/mod.rs `is_uniform_copy_slot`) */
        if super::is_uniform_copy_slot(m, local.0 as usize) {
            continue;
        }
        /* a copy of a structure uniform's element (aggregate_uniform.rs
         * `mark_copy`), marked at its first store */
        if let Some((w, dty)) = uniform_whole(m, ValueId(i as u32)) {
            if w.stores[0].0 as usize == i && !aggregate_uniform::mark_copy(m, uses, chain, &w.stores[..w.n], dty)? {
                return Err(shape("a copy of a whole structure that is no local's, or whose reads are read again"));
            }
            continue;
        }
        if !matches!(m.def(src.val), Some(Op::LoadLocal { .. })) || uses.get(src.val.0 as usize) != Some(&1) {
            return Err(shape("a copy of a whole structure that is no local's, or whose reads are read again"));
        }
        chain[src.val.0 as usize] = Chain::Inner;
    }
    Ok(())
}

/// Whether the local structure `h` is `const` ([`Origin::Whole`]'s
/// `konst`): stored by its declaration's initializer alone.
fn const_structure(m: &Module<'_>, h: Holder) -> bool {
    let mut any = false;
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::StoreLocal { local, .. } = *op else { continue };
        if local_slot(m, local.0 as usize).is_none_or(|s| s.holder != h) {
            continue;
        }
        if !matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Whole { konst: true, .. })) {
            return false;
        }
        any = true;
    }
    any
}

/// Whether the read `v` is a read GLSL does not make: a slot of a `const`
/// structure read by the initializers of `const` structures alone
/// (`const T t = T(s, ..)`), which ast_to_hir folds to the constant of
/// the whole right-hand side (ast_to_hir.cpp:4841-4873), reading no
/// variable.
fn folded_const_read(m: &Module<'_>, v: ValueId) -> bool {
    let Some(&op @ Op::LoadLocal { index: None, .. }) = m.def(v) else { return false };
    let Some(s) = load_slot(m, op) else { return false };
    if !matches!(s.holder, Holder::Local { .. }) || !const_structure(m, s.holder) {
        return false;
    }
    let mut readers = 0;
    let mut stores = true;
    for (i, x) in m.instrs.iter().enumerate() {
        let mut here = false;
        x.for_each_src(|s| here |= s.val == v);
        if !here {
            continue;
        }
        readers += 1;
        stores &= matches!(*x, Op::StoreLocal { .. })
            && matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Whole { konst: true, .. }));
    }
    readers > 0 && stores
}

/// Whether the `const` structure `h` is read nowhere GLSL reads it: each
/// of its reads is folded by ast_to_hir (glsl_const.rs folds those where
/// GLSL evaluates, [`folded_const_read`] the ones of another `const`
/// structure's initializer).
fn unread_const_structure(m: &Module<'_>, h: Holder) -> bool {
    const_structure(m, h)
        && m.instrs.iter().enumerate().all(|(i, op)| {
            !matches!(*op, Op::LoadLocal { .. })
                || load_slot(m, *op).is_none_or(|s| s.holder != h)
                || folded_const_read(m, ValueId(i as u32))
        })
}

/// The `const` local structures (`const S s = S(..)`): GLSL folds the
/// initializer to one constant and makes it the variable's constant
/// value (ast_to_hir.cpp:4841-4873), which ast_to_hir reads where it
/// folds (glsl_const.rs: a call's or a constructor's argument, another
/// `const` structure's initializer). A read of the latter kind is no
/// read ([`folded_const_read`], [`Chain::Dead`]). A structure so read
/// nowhere else is removed with its assignment by `do_dead_code_unlinked`
/// (opt_dead_code.cpp:46-120): its stores are [`Chain::Dead`]. What
/// remains of the declaration in Mesa, `assignment_tmp = constant`
/// (ast_to_hir.cpp:1083-1092, read by nothing once the structure's
/// assignment is gone), is glsl_to_nir's copy of the constant's
/// `const_temp` to the temporary (glsl_to_nir.cpp:2833-2847, :1903-1913),
/// into a variable no instruction reads: `nir_lower_vars_to_ssa` and
/// `nir_opt_dce` leave none of it, so it is not made. A structure read
/// elsewhere is assigned its constant ([`Tx::record_ctor_store`]).
fn const_structures(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) {
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        if folded_const_read(m, v) {
            chain[i] = Chain::Dead;
            continue;
        }
        let Op::StoreLocal { local, src, .. } = m.instrs[i] else { continue };
        let Some(s) = local_slot(m, local.0 as usize) else { continue };
        if !matches!(s.holder, Holder::Local { .. }) || !unread_const_structure(m, s.holder) {
            continue;
        }
        chain[i] = Chain::Dead;
        if let Some(u) = uses.get_mut(src.val.0 as usize) {
            *u = u.saturating_sub(1);
        }
    }
}

/// The locals of several slots that GLSL removes or keeps otherwise than
/// the IR: a holder no instruction reads is dead code
/// (`do_dead_code_unlinked`, opt_dead_code.cpp:167). A structure is built
/// in the next step; the shapes of one GLSL grafts that are not built are
/// refused here (aggregate_select.rs).
pub(super) fn holders(m: &Module<'_>, roles: &[super::user_calls::Role]) -> Result<(), PassError> {
    for x in m.aggregates {
        let Aggregate::Decl { first, ty } = *x else { continue };
        /* a matrix written whole only is locals.rs's */
        if super::locals::is_matrix_local(m, first.0 as usize) {
            continue;
        }
        let n = slots(m, ty, 0).ok_or(shape("a local of several slots of a type the record does not describe"))?;
        let of = |l: LocalId| (first.0..first.0 + n).contains(&l.0);
        /* a `const` structure GLSL reads nowhere ([`const_structures`]) */
        if unread_const_structure(m, Holder::Local { first: first.0, ty }) {
            continue;
        }
        /* no assignment either (a `const` matrix whose reads and stores
         * glsl_const.rs folded away): nothing of it is built, as nothing
         * of it is left in GLSL */
        let touched = |op: &Op| matches!(*op, Op::StoreLocal { local, .. } if of(local));
        if !m.instrs.iter().any(|op| matches!(*op, Op::LoadLocal { local, .. } if of(local)))
            && m.instrs.iter().any(touched)
        {
            return Err(shape("an array or structure local never read (GLSL's dead code removes its assignments)"));
        }
    }
    super::aggregate_select::refused(m, roles)
}

/// The key bit of an argument's own `record_ctor` ([`Tx::record_ctor_var`]).
const INNER_CTOR: u32 = 1 << 31;

/// What fills a field of a structure constructor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    /// A leaf of one slot: the argument's value assigned to it.
    Leaf,
    /// A structure of leaves that an argument's own constructor fills
    /// (`S(x, T(p, q))`), copied into the field.
    Ctor,
    /// A structure variable as the argument (`S(x, t)`): GLSL copies it
    /// whole into the field (the structure at `src`'s first `len` steps).
    Copy { src: Slot, len: usize },
}

/// A field of a structure constructor: its stores (`start`, `len` of the
/// constructor's, in order), its type entry, and what fills it.
#[derive(Clone, Copy)]
struct CtorField {
    start: usize,
    len: usize,
    ty: u16,
    kind: FieldKind,
}

impl CtorField {
    /// A structure argument: copied into the field whole.
    fn nested(&self) -> bool {
        self.kind != FieldKind::Leaf
    }
}

/// The structure variable the stores `run` copy whole, of the type `ty`:
/// the first slot of it and the length of its chain. `None` when a store
/// is no whole read of a slot of a structure local, or the slots are not
/// one structure of that type.
fn copied_structure(m: &Module<'_>, run: &[ValueId], ty: u16) -> Option<(Slot, usize)> {
    let mut src = [Slot { holder: Holder::Local { first: 0, ty: 0 }, k: 0 }; MAX_ELEMENTS];
    for (k, s) in run.iter().enumerate() {
        let &Op::StoreLocal { src: x, .. } = m.def(*s)? else { return None };
        let op @ Op::LoadLocal { local, comps, index: None } = *m.def(x.val)? else { return None };
        let whole = (0..usize::from(comps)).all(|c| usize::from(x.swizzle[c]) == c);
        if !whole || !in_structure(m, local) {
            return None;
        }
        *src.get_mut(k)? = load_slot(m, op)?;
    }
    let (s0, len, sty) = structure_of(m, &src[..run.len()]).ok()?;
    same_type(m, ty, sty).then_some((s0, len))
}

/// The fields of the constructor `w` of the structure type `dty`: each a
/// leaf of one slot, a structure of such leaves that an argument's own
/// constructor fills (`S(x, T(p, q), c)`), or a structure variable copied
/// whole (`S(x, t)`). A deeper nesting by constructor, an array or a
/// matrix member: refused.
fn ctor_fields(m: &Module<'_>, w: &Whole, dty: u16) -> Result<([CtorField; 64], usize), PassError> {
    let nested_refusal = || {
        shape("a constructor of a structure with a structure, array or matrix member (nested record_ctor: not built)")
    };
    let Some(&Aggregate::Struct { fields, .. }) = m.aggregates.get(usize::from(dty)) else {
        return Err(shape("a structure constructor"));
    };
    let leaf = |t: u16| matches!(m.aggregates.get(usize::from(t)), Some(Aggregate::Leaf { cols: 1, .. }));
    let mut out = [CtorField { start: 0, len: 0, ty: 0, kind: FieldKind::Leaf }; 64];
    let n = usize::from(fields);
    if n > out.len() {
        return Err(nested_refusal());
    }
    let mut at = 0;
    for (f, x) in out.iter_mut().enumerate().take(n) {
        let Some(&Aggregate::Field { ty, .. }) = m.aggregates.get(usize::from(dty) + 1 + f) else {
            return Err(shape("a structure constructor"));
        };
        *x = if leaf(ty) {
            CtorField { start: at, len: 1, ty, kind: FieldKind::Leaf }
        } else {
            let Some(&Aggregate::Struct { fields: g, .. }) = m.aggregates.get(usize::from(ty)) else {
                return Err(nested_refusal());
            };
            let len = slots(m, ty, 0).ok_or_else(nested_refusal)? as usize;
            let run = w.stores[..w.n].get(at..at + len).ok_or_else(nested_refusal)?;
            /* a structure variable as the argument: GLSL copies it whole
             * into the field (a constructor of the variable's leaves read
             * in order gives the same values) */
            if let Some((src, l)) = copied_structure(m, run, ty) {
                CtorField { start: at, len, ty, kind: FieldKind::Copy { src, len: l } }
            } else if (0..usize::from(g)).all(|j| {
                matches!(m.aggregates.get(usize::from(ty) + 1 + j), Some(&Aggregate::Field { ty: t, .. }) if leaf(t))
            }) {
                CtorField { start: at, len, ty, kind: FieldKind::Ctor }
            } else {
                return Err(nested_refusal());
            }
        };
        at += x.len;
    }
    if at != w.n {
        return Err(nested_refusal());
    }
    Ok((out, n))
}

/// Whether the value `v` is read by the one instruction `by` alone.
fn read_by_alone(m: &Module<'_>, v: ValueId, by: ValueId) -> bool {
    let mut readers = 0;
    let mut other = false;
    for (i, x) in m.instrs.iter().enumerate() {
        x.for_each_src(|s| {
            if s.val == v {
                readers += 1;
                other |= i != by.0 as usize;
            }
        });
    }
    readers == 1 && !other
}

/// The field stores of a structure constructor that GLSL makes after the
/// statements of the constructor's later arguments: ast_function hirs
/// every argument first (a vector constructor among them assigns its own
/// temporary) and assigns the fields of its `record_ctor` after, in order
/// (`process_parameters`, then emit_record_constructor,
/// ast_function.cpp:1965-1992); the front end stores each field once its
/// argument is made. When another variable's store stands between the
/// first field's store and the last, each field's store before the last
/// is [`Chain::CtorLater`] of the last, as glsl_ir.rs `later_lanes` makes
/// a vector constructor's lanes: [`defer_rhs`] makes its right-hand side
/// there, where GLSL's tree grafting leaves it. When the last field is a
/// structure, the last store is an argument's own, and
/// [`Tx::record_ctor_store`] makes every field's assignment after it: the
/// plain fields' stores are [`Chain::CtorTail`] of the last. The reads of a structure
/// variable copied whole into a field are [`Chain::Inner`]: the copy reads
/// the variable ([`Tx::record_ctor_store`]).
pub(super) fn record_ctor_fields(m: &Module<'_>, chain: &mut [Chain]) {
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        if !matches!(m.origin_of(v), Some(Origin::Whole { slot: 0, rhs: ir::MatRhs::Constructor, .. })) {
            continue;
        }
        let Ok(w) = whole(m, v) else { continue };
        let Ok(dst) = whole_slots(m, &w) else { continue };
        let Ok((_, _, dty)) = structure_of(m, &dst[..w.n]) else { continue };
        let Ok((groups, n)) = ctor_fields(m, &w, dty) else { continue };
        let stores = &w.stores[..w.n];
        /* a structure variable's reads, copied by the field's copy */
        for x in groups[..n].iter().filter(|x| matches!(x.kind, FieldKind::Copy { .. })) {
            for &s in &stores[x.start..x.start + x.len] {
                let Some(&Op::StoreLocal { src, .. }) = m.def(s) else { continue };
                let r = src.val.0 as usize;
                if chain[r] == Chain::No && read_by_alone(m, src.val, s) {
                    chain[r] = Chain::Inner;
                }
            }
        }
        /* another variable's store between the stores `a` and `b` */
        let other = |a: ValueId, b: ValueId| {
            (a.0 + 1..b.0).any(|k| {
                !stores.contains(&ValueId(k))
                    && matches!(m.instrs[k as usize], Op::StoreLocal { .. } | Op::StoreOutput { .. })
            })
        };
        let mut later = |run: &[ValueId], last: ValueId| {
            for s in run {
                if chain[s.0 as usize] == Chain::No {
                    chain[s.0 as usize] = Chain::CtorLater { last: last.0, first: false };
                }
            }
        };
        /* an argument's constructor: its fields after its arguments */
        for x in groups[..n].iter().filter(|x| x.kind == FieldKind::Ctor) {
            let run = &stores[x.start..x.start + x.len];
            if let (Some(&a), Some(&b)) = (run.first(), run.last()) {
                if other(a, b) {
                    later(&run[..run.len() - 1], b);
                }
            }
        }
        /* the plain fields after every argument (a structure argument's
         * stores among them); after the last when it is an argument's own
         * ([`Tx::record_ctor_store`]) */
        let (Some(&first), Some(&last)) = (stores.first(), stores.last()) else { continue };
        if groups[..n].last().is_some_and(|x| x.nested()) {
            for x in groups[..n].iter().filter(|x| !x.nested()) {
                let s = stores[x.start];
                if chain[s.0 as usize] == Chain::No {
                    chain[s.0 as usize] = Chain::CtorTail(last.0);
                }
            }
            continue;
        }
        let nested = groups[..n].iter().any(|x| x.nested());
        if !nested && !other(first, last) {
            continue;
        }
        for x in groups[..n].iter().filter(|x| !x.nested()) {
            let s = stores[x.start];
            if s != last && chain[s.0 as usize] == Chain::No {
                chain[s.0 as usize] = Chain::CtorLater { last: last.0, first: false };
            }
        }
    }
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
                if half && base != BaseType::Float16 {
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
            Aggregate::Struct { name, fields } => {
                if half {
                    return Err(shape("a 16-bit local of several slots other than an array of floats (not built)"));
                }
                if let Some(id) = self.b.sh.struct_by_name(name) {
                    return Ok(Type::structure(id));
                }
                /* the fields' types first, a structure among them made */
                let mut tys = [Type::vec(BaseType::Float, 1); 64];
                let n = usize::from(fields);
                if n > tys.len() {
                    return Err(bad());
                }
                for (f, t) in tys.iter_mut().enumerate().take(n) {
                    let Aggregate::Field { ty: ft, .. } = *m.aggregates.get(usize::from(ty) + 1 + f).ok_or_else(bad)?
                    else {
                        return Err(bad());
                    };
                    *t = self.aggregate_type(ft, false, depth + 1)?;
                }
                let id = self.b.sh.struct_create(name)?;
                for (f, &t) in tys.iter().enumerate().take(n) {
                    let Aggregate::Field { name: fname, .. } =
                        *m.aggregates.get(usize::from(ty) + 1 + f).ok_or_else(bad)?
                    else {
                        return Err(bad());
                    };
                    self.b.sh.struct_field_add(id, fname, t)?;
                }
                /* every field in declaration order: its layout is known
                 * (nir_lower_vars_to_explicit_types lays out a structure
                 * local Mesa keeps in scratch memory) */
                self.b.sh.struct_complete(id);
                Ok(Type::structure(id))
            }
            Aggregate::Decl { .. } | Aggregate::Temporary { .. } | Aggregate::Field { .. } => Err(bad()),
        }
    }

    /// The variable of a holder: a local's function temporary of its
    /// type, named as the declaration, of the declaration's qualifier
    /// (glsl_to_nir.cpp:468), an array varying's variable of the array's
    /// type at its first element's place.
    pub(super) fn holder_var(&mut self, h: Holder) -> Result<VarId, PassError> {
        let m = self.m;
        match h {
            Holder::Local { first, ty } => {
                let first = first as usize;
                if let Some(&v) = self.locals.get(first).filter(|v| !v.is_none()) {
                    /* it gave its place away (user_calls.rs `close_piece`) */
                    if v == super::GAVE {
                        self.b.sh.reopen();
                        return Err(super::REOPENED);
                    }
                    return Ok(v);
                }
                let id = LocalId(first as u32);
                let half = self.local_bits(id) == 16;
                let nty = self.aggregate_type(ty, half, 0)?;
                let word = m.local_word_of(id).ok_or(shape("no record of the locals' precision qualifiers"))?;
                /* a bool and a structure have no precision (ast_to_hir.cpp
                 * `select_gles_precision`) */
                let word = if half {
                    super::precision::half_word(word, m.locals[first].name)
                        .ok_or(shape(super::precision::NO_HALF_WORD))?
                } else {
                    word as u8
                };
                let precision = if matches!(nty.base, BaseType::Bool | BaseType::Struct(_)) { 0 } else { word };
                let var = self.b.sh.var_create(Var {
                    mode: mode::FUNCTION_TEMP,
                    ty: nty,
                    precision,
                    location: -1,
                    location_frac: 0,
                    interpolation: 0,
                    centroid: false,
                    driver_location: 0,
                    name: m.locals[first].name,
                })?;
                self.locals[first] = var;
                Ok(var)
            }
            Holder::Input { k, len, cols } => {
                let k = usize::from(k);
                if !self.inputs[k].is_none() {
                    return Ok(self.inputs[k]);
                }
                let d = m.inputs[k];
                let (_, rows, ..) = io_type(&d).ok_or(shape("an input of a non-square matrix type (ES 3.00)"))?;
                let location = self.varying_location(k)?;
                self.inputs[k] = self.io_var(mode::SHADER_IN, &d, rows, cols, u32::from(len), location)?;
                Ok(self.inputs[k])
            }
            Holder::Output { k, len, cols } => {
                let k = usize::from(k);
                if !self.outputs[k].is_none() {
                    return Ok(self.outputs[k]);
                }
                let d = m.outputs[k];
                if len == 0 {
                    return self.matrix_output_var(k);
                }
                let (_, rows, ..) = io_type(&d).ok_or(shape("an output of a non-square matrix type (ES 3.00)"))?;
                /* a fragment output's as `Tx::output_var`'s: GLSL places the
                 * array at its first element's location */
                let location = match d.kind {
                    IoKind::Colour => super::vars::FRAG_RESULT_DATA0 + i32::from(d.location),
                    _ => self.varying_location(k)?,
                };
                self.outputs[k] = self.io_var(mode::SHADER_OUT, &d, rows, cols, u32::from(len), location)?;
                Ok(self.outputs[k])
            }
        }
    }

    /// The dereference of slot `s`: the indices of its chain from the last
    /// to the first (glsl_to_nir.cpp:2916-2929 evaluates an array's index
    /// before the array), each an `ir_constant`'s `const_temp` read
    /// ([`Tx::index`]) but at the places `dynamic` names (the select's root
    /// and, per run-time index, its place and its index), whose index is
    /// the read made there ([`Tx::dynamic_index`]); then `deref_var` and the
    /// chain.
    fn slot_deref(&mut self, s: Slot, dynamic: Option<(ValueId, &[(usize, Src)])>) -> Result<DefId, PassError> {
        let p = slot_path(self.m, s).ok_or(shape(DYN_SHAPE))?;
        self.chain_deref(s, p.n, dynamic)
    }

    /// The dereference of the matrix whose column 0 is slot `s`
    /// ([`matrix_slot`]): its chain without the column's step.
    pub(super) fn matrix_slot_deref(&mut self, s: Slot) -> Result<DefId, PassError> {
        let p = slot_path(self.m, s).ok_or(shape(DYN_SHAPE))?;
        self.chain_deref(s, p.n.saturating_sub(1), None)
    }

    /// [`Tx::slot_deref`] of the store `v`; at an index the front end
    /// folded (folded_index.rs), the array's element at the index's read.
    pub(super) fn store_slot_deref(&mut self, v: ValueId, s: Slot) -> Result<DefId, PassError> {
        let Some(index) = self.folded_index_read(v)? else { return self.slot_deref(s, None) };
        let p = slot_path(self.m, s).ok_or(shape(DYN_SHAPE))?;
        if p.n != 1 || !matches!(p.steps[0], Step::Elem(_)) {
            return Err(shape("a folded index of an array of arrays or structures (not built)"));
        }
        let var = self.holder_var(s.holder)?;
        let d = self.b.deref_var(var)?;
        let x = self.b.sh.deref_array_create(d, index)?;
        self.b.insert(x)?;
        Ok(self.b.sh.instr(x).def)
    }

    /// [`Tx::slot_deref`] of the first `len` steps of slot `s`'s chain.
    fn chain_deref(
        &mut self,
        s: Slot,
        len: usize,
        dynamic: Option<(ValueId, &[(usize, Src)])>,
    ) -> Result<DefId, PassError> {
        let mut p = slot_path(self.m, s).ok_or(shape(DYN_SHAPE))?;
        p.n = len.min(p.n);
        let mut index = [DefId::NONE; 8];
        for i in (0..p.n).rev() {
            let Step::Elem(e) = p.steps[i] else { continue };
            let at = dynamic.and_then(|(root, d)| d.iter().find(|x| x.0 == i).map(|x| (root, x.1)));
            index[i] = match at {
                Some((root, x)) => self.dynamic_index(root, x)?,
                None => self.index(u32::from(e))?,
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
    /// its read made here ([`Chain::Index`]), one lane of it. An index
    /// that is an expression is made here whole, its values in their order,
    /// as glsl_to_nir evaluates the `ir_dereference_array`'s index
    /// (glsl_to_nir.cpp:2916-2929), each value marked of the index
    /// ([`index_tree`], aggregate_uniform.rs `index_tree`).
    pub(super) fn dynamic_index(&mut self, root: ValueId, x: Src) -> Result<DefId, PassError> {
        let i = x.val.0 as usize;
        if self.chain[i] != Chain::Index(root.0) {
            return Err(shape(DYN_SHAPE));
        }
        self.chain[i] = Chain::No;
        for k in 0..i {
            if self.chain[k] == Chain::Index(x.val.0) {
                self.chain[k] = Chain::No;
                self.instr(ValueId(k as u32))?;
            }
        }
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
        /* an assignment to a whole structure */
        if matches!(m.origin_of(v), Some(Origin::Whole { .. })) {
            self.whole_store(v)?;
            return Ok(true);
        }
        /* a write at a run-time index, made whole by its first store */
        if m.origin_of(src.val) == Some(Origin::IndexStore) {
            if self.chain[v.0 as usize] == Chain::Inner {
                return Ok(true);
            }
            let w = write(m, v)?;
            let (s0, at) = write_elements(m, &w)?;
            let start = self.statement_start();
            let (deref, _) = self.at(start, |t| t.slot_deref(s0, Some((v, &[(at, w.index)]))))?;
            let comps = self.deref_comps(deref);
            let want = self.deref_bits(deref);
            self.store_to(None, deref, want, comps, w.value, write_mask & ((1 << comps) - 1), true)?;
            return Ok(true);
        }
        let at = self.statement_start();
        let (deref, _) = self.at(at, |t| t.store_slot_deref(v, s))?;
        let comps = self.deref_comps(deref);
        let want = self.deref_bits(deref);
        /* a slot of the source's variable: a masked store is a store
         * through a swizzled left-hand side */
        self.store_to(Some(v), deref, want, comps, src, write_mask & ((1 << comps) - 1), true)?;
        Ok(true)
    }

    /// A store of an assignment to a whole structure ([`whole`]). A copy
    /// (`t = s`) is made at its last store: `nir_copy_deref` of the
    /// left-hand side's chain and the right-hand side's, made in that order
    /// (glsl_to_nir.cpp:1903-1913), as `nir_split_var_copies` and
    /// `nir_lower_var_copies` lower it ([`Tx::split_copy`]). A
    /// constructor (`s = S(a, b)`) is GLSL's `record_ctor`: an assignment
    /// to each of its fields in turn (ast_function.cpp:1965-1992), each at
    /// its store, then at the last the copy of the temporary.
    fn whole_store(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let w = whole(m, v)?;
        let k = w.stores[..w.n].iter().position(|&s| s == v).ok_or(shape("an assignment to a whole structure"))?;
        let dst = whole_slots(m, &w)?;
        let (d0, dlen, dty) = structure_of(m, &dst[..w.n])?;
        match w.rhs {
            ir::MatRhs::Variable => {
                if k + 1 != w.n {
                    return Ok(());
                }
                /* a structure uniform's element (aggregate_uniform.rs) */
                if let Some(c) = aggregate_uniform::uniform_copy(m, &w.stores[..w.n], dty) {
                    if self.b.sh.block_last_instr(self.block) != self.last_store {
                        return Err(shape("a structure copy after a value of a later statement"));
                    }
                    let dd = self.chain_deref(d0, dlen, None)?;
                    let sd = self.uniform_copy_deref(&c)?;
                    self.split_copy(dd, sd, dty, 0)?;
                    return self.end_statement();
                }
                let src = copied_slots(m, &w)?;
                let (s0, slen, sty) = structure_of(m, &src[..w.n])?;
                if !same_type(m, dty, sty) {
                    return Err(shape("a copy of a whole structure of another type"));
                }
                /* the block the builder is in: a copy after an `if` (a
                 * parameter's copy back after a body that ends in one) */
                if self.b.sh.block_last_instr(self.block) != self.last_store {
                    return Err(shape("a structure copy after a value of a later statement"));
                }
                let dd = self.chain_deref(d0, dlen, None)?;
                /* `t = s` of a structure GLSL grafted: `t = record_ctor`,
                 * or `t = constant`, which `s` holds
                 * ([`Tx::constant_structure_store`]) */
                let ctor = match super::aggregate_select::graft_source(m, self.roles, w.stores[0]) {
                    Some(ctor) if !constant_ctor(m, &whole(m, ctor)?) => Some(ctor),
                    _ => None,
                };
                let sd = match ctor {
                    Some(ctor) => {
                        let rc = self.record_ctor_var(ctor.0, sty)?;
                        self.b.deref_var(rc)?
                    }
                    None => self.chain_deref(s0, slen, None)?,
                };
                self.split_copy(dd, sd, dty, 0)?;
                self.end_statement()
            }
            ir::MatRhs::Constructor => self.record_ctor_store(&w, k, d0, dlen, dty),
            ir::MatRhs::Expression => {
                Err(shape("a structure assigned the value of an expression (a call or a select: not built)"))
            }
        }
    }

    /// Store `k`'s assignment of the structure constructor `w` (of type
    /// `dty`, to the structure at the first `dlen` steps of `d0`'s chain).
    /// GLSL's `record_ctor` is assigned field by field after every
    /// argument is made (ast_function.cpp:1965-1992; highp: an argument
    /// that is no constant and no mediump value makes the temporary
    /// highp, lower_precision.cpp:584-606), and copied to the destination
    /// after its last field. An argument that is itself a structure's
    /// constructor ([`ctor_fields`]) is made while the arguments are, into
    /// a `record_ctor` of its own, each of its fields at its store; the
    /// outer `record_ctor`'s field is then a copy of it, made in the
    /// field's turn: before the next plain field's assignment
    /// ([`record_ctor_fields`] makes those at the last store). A structure
    /// variable as the argument is so copied too, from its own chain. When
    /// the last field is a structure, the last store is an argument's, and
    /// every field of the outer `record_ctor` is assigned after it, in
    /// order ([`Chain::CtorTail`]).
    fn record_ctor_store(&mut self, w: &Whole, k: usize, d0: Slot, dlen: usize, dty: u16) -> Result<(), PassError> {
        let m = self.m;
        if constant_ctor(m, w) {
            return self.constant_structure_store(w.stores[k]);
        }
        /* a read `const` structure initialized from another `const`
         * structure (`const T t = T(s, ..)`): GLSL's whole constant, whose
         * lanes the folded reads hold ([`folded_const_read`]) */
        for s in &w.stores[..w.n] {
            let Some(&Op::StoreLocal { src, .. }) = m.def(*s) else { return Err(shape("a structure constructor")) };
            if folded_const_read(m, src.val) {
                return Err(shape(
                    "a const structure read whose initializer reads another const structure (its folded constant: \
                     not built)",
                ));
            }
        }
        let (groups, n) = ctor_fields(m, w, dty)?;
        let g = groups[..n]
            .iter()
            .position(|f| (f.start..f.start + f.len).contains(&k))
            .ok_or(shape("a structure constructor"))?;
        let field = groups[g];
        let Some(&Op::StoreLocal { src, write_mask, .. }) = m.def(w.stores[k]) else {
            return Err(shape("a structure constructor"));
        };
        let last = k + 1 == w.n;
        /* the last field a structure: every field's assignment after the
         * last argument's statements, at the last store
         * ([`record_ctor_fields`]) */
        let tail = groups[..n].last().is_some_and(|x| x.nested());
        match field.kind {
            /* the argument's own record_ctor, its field `k - start` */
            FieldKind::Ctor => {
                let key = w.stores[field.start].0 | INNER_CTOR;
                let rc = self.record_ctor_var(key, field.ty)?;
                self.ctor_field_store(rc, (k - field.start) as u32, src, write_mask)?;
                if !last {
                    return Ok(());
                }
            }
            /* read by the field's copy */
            FieldKind::Copy { .. } => {
                if self.chain[src.val.0 as usize] != Chain::Inner {
                    return Err(shape(
                        "a structure constructor with a structure variable as an argument read again (not built)",
                    ));
                }
                if !last {
                    return Ok(());
                }
            }
            /* made by the last store ([`Chain::CtorTail`], below) */
            FieldKind::Leaf if tail => {
                let rc = self.record_ctor_var(w.stores[0].0, dty)?;
                return self.ctor_field_store(rc, g as u32, src, write_mask);
            }
            FieldKind::Leaf => {}
        }
        let rc = self.record_ctor_var(w.stores[0].0, dty)?;
        if tail {
            for (f, x) in groups[..n].iter().enumerate() {
                if x.nested() {
                    self.ctor_field_copy(rc, f, x, w)?;
                    continue;
                }
                /* the plain field's store, its right-hand side with it */
                let s = w.stores[x.start];
                if self.chain[s.0 as usize] != Chain::CtorTail(w.stores[w.n - 1].0) {
                    return Err(shape("a structure constructor whose field is stored out of its order"));
                }
                self.chain[s.0 as usize] = Chain::No;
                self.instr(s)?;
            }
        } else {
            /* the copies of the structure arguments since the last plain
             * field */
            let mut f0 = g;
            while f0 > 0 && groups[f0 - 1].nested() {
                f0 -= 1;
            }
            for (f, x) in groups.iter().enumerate().take(g).skip(f0) {
                self.ctor_field_copy(rc, f, x, w)?;
            }
            self.ctor_field_store(rc, g as u32, src, write_mask)?;
        }
        if !last {
            return Ok(());
        }
        /* grafted into the structure's one copy (aggregate_select.rs) */
        if super::aggregate_select::ctor_grafted(m, self.roles, w.stores[0]) {
            return self.end_statement();
        }
        let dd = self.chain_deref(d0, dlen, None)?;
        let sd = self.b.deref_var(rc)?;
        self.split_copy(dd, sd, dty, 0)?;
        self.end_statement()
    }

    /// The assignment of the structure argument `x` to field `f` of the
    /// `record_ctor` `rc` of the constructor `w`: `nir_copy_deref` of the
    /// field's chain and of the argument's (its own `record_ctor`, or the
    /// structure variable's chain), split and lowered ([`Tx::split_copy`]).
    fn ctor_field_copy(&mut self, rc: VarId, f: usize, x: &CtorField, w: &Whole) -> Result<(), PassError> {
        let dd = self.b.deref_var(rc)?;
        let dd = self.b.sh.deref_struct_create(dd, f as u32)?;
        self.b.insert(dd)?;
        let dd = self.b.sh.instr(dd).def;
        let sd = match x.kind {
            FieldKind::Copy { src, len } => self.chain_deref(src, len, None)?,
            _ => {
                let inner = self.record_ctor_var(w.stores[x.start].0 | INNER_CTOR, x.ty)?;
                self.b.deref_var(inner)?
            }
        };
        self.split_copy(dd, sd, x.ty, 1)?;
        self.end_statement()
    }

    /// The store `v` of a structure constructor of constants (`S s =
    /// S(1.0, vec2(2.0))`, `const U v = U(S(..), T(..))`): one constant
    /// of the structure type (ast_function.cpp:2452-2453; a `const`
    /// variable's initializer folded, ast_to_hir.cpp:4841-4873), which
    /// tree grafting moves into the variable's assignment from its
    /// `assignment_tmp` (opt_tree_grafting.cpp:348-395). glsl_to_nir
    /// copies the constant's `const_temp` to the variable
    /// (glsl_to_nir.cpp:2833-2847, :1903-1913) and the variable's
    /// constant initializer is the same constant (ast_to_hir.cpp:4904);
    /// `nir_split_var_copies` and `nir_lower_var_copies` make the copy a
    /// store of each leaf in turn, whose value `nir_lower_vars_to_ssa`
    /// makes the constant itself. Each slot's store is so made here, at
    /// its place in the IR's order (the leaves' order), its left-hand
    /// side's chain first.
    fn constant_structure_store(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let Some(&Op::StoreLocal { local, src, write_mask, .. }) = m.def(v) else {
            return Err(shape("a structure constructor"));
        };
        let s = local_slot(m, local.0 as usize).ok_or(shape("a structure constructor"))?;
        let at = self.statement_start();
        let (deref, _) = self.at(at, |t| t.store_slot_deref(v, s))?;
        let comps = self.deref_comps(deref);
        let want = self.deref_bits(deref);
        self.store_to(None, deref, want, comps, src, write_mask & ((1 << comps) - 1), true)
    }

    /// The `record_ctor` of type `ty` of the constructor whose key is
    /// `key` (its first store's value id, [`INNER_CTOR`] marking an
    /// argument's), made at its first use.
    fn record_ctor_var(&mut self, key: u32, ty: u16) -> Result<VarId, PassError> {
        if let Some(&(_, var)) = self.record_ctors.as_slice().iter().find(|x| x.0 == key) {
            return Ok(var);
        }
        let nty = self.aggregate_type(ty, false, 0)?;
        let var = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: nty,
            precision: super::vars::HIGHP,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name: "record_ctor",
        })?;
        self.record_ctors.push(self.arena, (key, var)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        Ok(var)
    }

    /// The assignment of `src` to field `f` of the `record_ctor` `rc`.
    fn ctor_field_store(&mut self, rc: VarId, f: u32, src: Src, write_mask: u8) -> Result<(), PassError> {
        let at = self.statement_start();
        let (lhs, _) = self.at(at, |t| {
            let d = t.b.deref_var(rc)?;
            let x = t.b.sh.deref_struct_create(d, f)?;
            t.b.insert(x)?;
            Ok(t.b.sh.instr(x).def)
        })?;
        let comps = self.deref_comps(lhs);
        let want = self.deref_bits(lhs);
        self.store_to(None, lhs, want, comps, src, write_mask & ((1 << comps) - 1), false)
    }

    /// The copy of a value of type `ty` from `src` to `dst`, as
    /// `nir_split_var_copies` splits it (nir_split_var_copies.c:61-82: a
    /// structure field by field, the source's `deref_struct` and then the
    /// destination's, as GCC evaluates the call's arguments) and
    /// `nir_lower_var_copies` lowers each part (nir_lower_var_copies.c
    /// :51-91: an array or matrix element by element, the source's
    /// element first, then the load and the store). An array of
    /// structures, whose elements' chains lower_var_copies builds again,
    /// is refused.
    fn split_copy(&mut self, dst: DefId, src: DefId, ty: u16, depth: u32) -> Result<(), PassError> {
        let m = self.m;
        let bad = || shape("a copy of a structure the record does not describe");
        if depth > MAX_DEPTH {
            return Err(bad());
        }
        match *m.aggregates.get(usize::from(ty)).ok_or_else(bad)? {
            Aggregate::Leaf { cols, .. } if cols > 1 => {
                for j in 0..cols {
                    let s = self.array_imm(src, j)?;
                    let d = self.array_imm(dst, j)?;
                    self.copy_leaf(d, s)?;
                }
                Ok(())
            }
            Aggregate::Leaf { .. } => self.copy_leaf(dst, src),
            Aggregate::Array { len, elem } => {
                if !matches!(m.aggregates.get(usize::from(elem)), Some(Aggregate::Leaf { cols: 1, .. })) {
                    return Err(shape("a copy of an array of structures or matrices (not built)"));
                }
                let len = u8::try_from(len).map_err(|_| bad())?;
                for j in 0..len {
                    let s = self.array_imm(src, j)?;
                    let d = self.array_imm(dst, j)?;
                    self.copy_leaf(d, s)?;
                }
                Ok(())
            }
            Aggregate::Struct { fields, .. } => {
                for f in 0..usize::from(fields) {
                    let Aggregate::Field { ty: ft, .. } = *m.aggregates.get(usize::from(ty) + 1 + f).ok_or_else(bad)?
                    else {
                        return Err(bad());
                    };
                    let s = self.b.sh.deref_struct_create(src, f as u32)?;
                    self.b.insert(s)?;
                    let d = self.b.sh.deref_struct_create(dst, f as u32)?;
                    self.b.insert(d)?;
                    let (s, d) = (self.b.sh.instr(s).def, self.b.sh.instr(d).def);
                    self.split_copy(d, s, ft, depth + 1)?;
                }
                Ok(())
            }
            Aggregate::Decl { .. } | Aggregate::Temporary { .. } | Aggregate::Field { .. } => Err(bad()),
        }
    }

    /// The load of `src` and its store to `dst`, whole.
    fn copy_leaf(&mut self, dst: DefId, src: DefId) -> Result<(), PassError> {
        let comps = self.deref_comps(src);
        let v = self.load_deref(src, comps)?;
        self.store_deref(dst, v, comps, (1 << comps) - 1)
    }

    /// A matrix uniform's column at a run-time index ([`UniColumn`]): the
    /// column's index first, then the element's (glsl_to_nir evaluates the
    /// last index first), `deref_var`, the element's `deref_array`, the
    /// column's, and `load_deref`.
    fn uniform_column_read(&mut self, root: ValueId, s: &Select, c: &UniColumn) -> Result<Val, PassError> {
        let mark = self.mark(self.b.cursor);
        let col = match c.col {
            Some(j) => self.index(u32::from(j))?,
            None => self.dynamic_index(root, s.index)?,
        };
        let i = match c.elem {
            None => Some(self.dynamic_index(root, s.index)?),
            Some(k) if self.m.uniforms[c.u].array_len > 1 => Some(self.index(u32::from(k))?),
            Some(_) => None,
        };
        let var = self.uniform_var(c.u, c.rows, c.cols, c.base)?;
        let mut e = self.b.deref_var(var)?;
        if let Some(i) = i {
            let x = self.b.sh.deref_array_create(e, i)?;
            self.b.insert(x)?;
            e = self.b.sh.instr(x).def;
        }
        let x = self.b.sh.deref_array_create(e, col)?;
        self.b.insert(x)?;
        let x = self.b.sh.instr(x).def;
        let def = self.load_deref(x, c.rows)?;
        let def = self.narrow_read(root, def)?;
        self.first[root.0 as usize] = self.made_since(mark);
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }

    /// The read at run-time indices whose select's last `Bcsel` is `root`
    /// ([`index_reads`]): the element's chain with each index's read made
    /// at its place among the indices, then `load_deref`.
    pub(super) fn index_read(&mut self, root: ValueId) -> Result<Val, PassError> {
        let s = select(self.m, root)?;
        if let Some(c) = uniform_select(self.m, &s) {
            return self.uniform_column_read(root, &s, &c);
        }
        if let Some(r) = aggregate_uniform::struct_reads(self.m, root) {
            return self.struct_element_read(root, &r);
        }
        let r = reads(self.m, root)?;
        let (s0, at) = read_slots(self.m, &r)?;
        let mut dynamic = [(0, Src::id(root)); MAX_LEVELS];
        for (d, x) in dynamic.iter_mut().enumerate().take(r.levels) {
            *x = (at[d], r.index[d]);
        }
        let mark = self.mark(self.b.cursor);
        let d = self.slot_deref(s0, Some((root, &dynamic[..r.levels])))?;
        let comps = self.deref_comps(d);
        let def = self.load_deref(d, comps)?;
        let def = self.narrow_read(root, def)?;
        self.first[root.0 as usize] = self.made_since(mark);
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }
}
