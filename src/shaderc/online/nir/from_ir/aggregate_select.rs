// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Whole-aggregate selections and copies between locals (#11251, item
//! snir-aggsel).
//!
//! A `?:` of structures, arrays or matrices: GLSL ES 1.00 allows it, and
//! ast_to_hir makes it an `if` assigning a `conditional_tmp` whole, which
//! glsl_to_nir copies with `nir_copy_deref` and `nir_opt_peephole_select`
//! makes a `bcsel` per member after `nir_lower_vars_to_ssa`. No program of
//! dEQP-GLES2 has one (`tools/mali/snir_deqp.py` over the
//! DEQP_ES2_PROGRAMS harvest: every `?:` selects a scalar or a vector), so
//! nothing is built for it here: the path refuses it by name (a matrix's
//! "a select (?: is an if in GLSL IR ...)", a structure's "an assignment to
//! a whole structure whose slots are not one structure's"), and the old
//! path takes the program as before.
//!
//! A copy of a whole structure between locals is aggregates.rs's
//! ([`Tx::whole_store`], [`Tx::split_copy`]). This file is the one shape of
//! it GLSL changes before glsl_to_nir: a structure local `s` assigned whole
//! once by a constructor and dereferenced once more by a whole copy
//! (`S s = S(..); t = s;`, or `func(s)`, whose inlining copies `s` whole to
//! the parameter). GLSL's tree grafting (`tree_grafting_basic_block`,
//! opt_tree_grafting.cpp:346-399: a variable written whole, `assigned_count`
//! 1, `referenced_count` 2, not a global) moves the right-hand side of `s =
//! record_ctor` to its one other dereference, looked for in the rest of the
//! assignment's basic block (`try_tree_grafting`, :313-343): `s =
//! record_ctor` is removed and the copy is `t = record_ctor`, made where `t
//! = s` was. glsl_to_nir then copies
//! `record_ctor` to `t`, split field by field ([`graft_source`]); `s` is no
//! more ([`ctor_grafted`]). What is not built of that shape is refused by
//! name ([`refused`]), as it was before: a right-hand side that is no
//! constructor (GLSL grafts the variable), and control flow between the
//! two (the walk ends at the basic block's end and GLSL keeps `s`).

use super::aggregates::{block_from, holds_struct, slots, whole};
use super::*;
use crate::shaderc::online::ir::{self, Aggregate, LocalId};

/// A structure local GLSL grafts: the first store of its constructor's
/// assignment and the first store of the copy that reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Graft {
    ctor: ValueId,
    copy: ValueId,
}

/// The structure local of slots `first .. first + n` in the shape GLSL's
/// tree grafting looks at: a local of `main` (not a global) assigned once,
/// whole, whose one other dereference is a whole copy. Its graft when the
/// assignment is a constructor's and the copy is in the constructor's
/// block with only instructions between (Mesa's words are drawn for
/// that); `None` for a local of another shape, one a call makes for
/// itself ([`Role::of_call`]) or one that is returned. Refused by name: the shape
/// with another right-hand side (GLSL grafts the variable or the
/// expression), or with control flow between (GLSL keeps the local).
fn graft_of(m: &Module<'_>, roles: &[Role], first: u32, n: u32) -> Result<Option<Graft>, PassError> {
    let role = |l: u32| roles.get(l as usize).copied().unwrap_or(Role::None);
    /* a call's own variable is no GLSL one, or no assignment writes it */
    if first < u32::from(m.global_locals) || role(first).of_call() {
        return Ok(None);
    }
    let of = |l: LocalId| (first..first + n).contains(&l.0);
    let (mut assigned, mut copies, mut reads) = (0u32, 0u32, 0u32);
    let (mut whole0, mut copy) = (None, None);
    for (i, op) in m.instrs.iter().enumerate() {
        let v = ValueId(i as u32);
        match *op {
            Op::StoreLocal { local, .. } if of(local) => match m.origin_of(v) {
                Some(Origin::Whole { slot: 0, rhs, .. }) => {
                    assigned += 1;
                    whole0 = Some((v, rhs));
                }
                Some(Origin::Whole { .. }) => {}
                _ => assigned += 1,
            },
            Op::StoreLocal { local: to, src, .. }
                if matches!(m.origin_of(v), Some(Origin::Whole { slot: 0, rhs: ir::MatRhs::Variable, .. }))
                    && matches!(m.def(src.val), Some(&Op::LoadLocal { local, .. }) if of(local)) =>
            {
                /* `return s`: nothing is grafted into an `ir_return`
                 * (opt_tree_grafting.cpp has none) */
                if role(to.0) == Role::Return {
                    return Ok(None);
                }
                copies += 1;
                copy = Some(v);
            }
            Op::LoadLocal { local, .. } if of(local) => {
                /* a whole copy's reads are its own dereference */
                let in_copy = m.instrs.iter().enumerate().any(|(k, x)| {
                    matches!(*x, Op::StoreLocal { src, .. } if src.val.0 as usize == i)
                        && matches!(
                            m.origin_of(ValueId(k as u32)),
                            Some(Origin::Whole { rhs: ir::MatRhs::Variable, .. })
                        )
                });
                if !in_copy {
                    reads += 1;
                }
            }
            _ => {}
        }
    }
    let (Some((ctor, rhs)), Some(copy)) = (whole0, copy) else { return Ok(None) };
    if assigned != 1 || copies != 1 || reads != 0 {
        return Ok(None);
    }
    if rhs != ir::MatRhs::Constructor {
        /* a call's `<name>_retval`, an `assignment_tmp` or a
         * `conditional_tmp`: GLSL grafts none of these */
        let temporary = |x: &Aggregate<'_>| matches!(*x, Aggregate::Temporary { first: f } if f.0 == first);
        if m.aggregates.iter().any(temporary) {
            return Ok(None);
        }
        return Err(shape(
            "a structure assigned whole once from a variable or an expression and copied whole once \
             (GLSL grafts the right-hand side: not built)",
        ));
    }
    /* try_tree_grafting's walk: from the constructor's last store to the
     * copy, the instructions of one basic block */
    let w = whole(m, ctor)?;
    let last = w.stores[w.n - 1];
    let stop = || shape("a structure assigned whole once and copied whole once after control flow (not built)");
    for node in block_from(m, m.body, last, 0).ok_or_else(stop)? {
        match *node {
            Node::Instr(x) if x.0 == copy.0 => return Ok(Some(Graft { ctor, copy })),
            Node::Instr(_) => {}
            _ => return Err(stop()),
        }
    }
    Err(stop())
}

/// The grafts of every structure local of `m`, in declaration order (the
/// first refusal ends them).
fn grafts<'a>(m: &'a Module<'a>, roles: &'a [Role]) -> impl Iterator<Item = Result<Graft, PassError>> + 'a {
    m.aggregates.iter().filter_map(move |x| {
        let Aggregate::Decl { first, ty } = *x else { return None };
        if !holds_struct(m, ty) {
            return None;
        }
        graft_of(m, roles, first.0, slots(m, ty, 0)?).transpose()
    })
}

/// The structure locals of the grafting shape that are not built are
/// refused by name ([`graft_of`]); aggregates.rs `holders` asks first.
pub(super) fn refused(m: &Module<'_>, roles: &[Role]) -> Result<(), PassError> {
    grafts(m, roles).try_for_each(|g| g.map(|_| ()))
}

/// Whether the constructor's assignment whose first store is `ctor` is to
/// a structure GLSL grafts: its `record_ctor` is filled, and not copied.
pub(super) fn ctor_grafted(m: &Module<'_>, roles: &[Role], ctor: ValueId) -> bool {
    grafts(m, roles).any(|g| g.is_ok_and(|g| g.ctor == ctor))
}

/// The constructor (the first store of its assignment, the key of its
/// `record_ctor`) whose `record_ctor` the whole copy whose first store is
/// `copy` copies, when GLSL grafted it there.
pub(super) fn graft_source(m: &Module<'_>, roles: &[Role], copy: ValueId) -> Option<ValueId> {
    grafts(m, roles).filter_map(Result::ok).find(|g| g.copy == copy).map(|g| g.ctor)
}
