// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Structure and array parameters of the shader's own functions (#11251):
//! the locals of several slots a call makes, which aggregates.rs's
//! variables did not cover.
//!
//! The front end gives a structure or an array parameter one local per
//! slot, as a declaration's (lower.rs `inline`), copies the argument's
//! variable to them slot by slot before the body and, for `out` and
//! `inout`, copies them back after it; its record names the run and its
//! type ([`CallParam::Run`], [`Aggregate::Decl`]). glsl_to_nir makes one
//! variable `param` of the parameter's type and copies whole
//! (glsl_to_nir.cpp:1836-1848 `nir_copy_deref(param, argument)` for a type
//! that is no vector or scalar, :1866-1874 the copy back), which
//! `nir_split_var_copies` and `nir_lower_var_copies` lower before the
//! first `nir_lower_vars_to_ssa` (gl_nir_linker.c:1359-1360): field by
//! field, element by element, a load and a store each.
//!
//! [`user_calls::expand`](super::user_calls::expand) keeps the run one
//! variable (one name, [`Role::Param`](super::Role)), makes the copy in
//! at the parameter's place among the call's parameters and marks both
//! copies [`Origin::Whole`] of a variable, so that aggregates.rs makes
//! each as it makes `t = s` of two structures: the two chains, then the
//! split copy. In the body a field or an element of the parameter is a
//! slot of that variable (aggregates.rs `local_slot`), read and written
//! through its dereference chain, at a run-time index too.
//!
//! Refused by name: a parameter that is no structure and no array of
//! scalars or vectors, a copy whose other side is no whole slot of a
//! local (a uniform structure passed by value), and an argument that is
//! a 16-bit local, which lower_precision passes through a 32-bit `lowerp`
//! converted element by element (lower_precision.cpp:1283-1312,
//! `convert_split_assignment`).

use super::*;
use crate::shaderc::online::ir::{Aggregate, CallParam, LocalId, Prec, Range, UserCall};

fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// Whether the local `l` is a slot of a structure or array parameter
/// ([`CallParam::Run`]): Mesa's `param` variable, not the source's.
pub(in super::super) fn is_run_param(m: &Module<'_>, l: usize) -> bool {
    m.user_calls.iter().flat_map(|c| c.params.iter()).any(|p| {
        matches!(*p, CallParam::Run { first, slots, .. }
            if (first.0 as usize..first.0 as usize + usize::from(slots)).contains(&l))
    })
}

/// The parameter of `slots` locals from `first` is one the copies are
/// built for: a structure, or an array of scalars or vectors, of as many
/// slots as its record's type.
pub(super) fn check(m: &Module<'_>, first: LocalId, slots: u16) -> Result<(), PassError> {
    let ty = m
        .aggregates
        .iter()
        .find_map(|x| match *x {
            Aggregate::Decl { first: f, ty } if f == first => Some(ty),
            _ => None,
        })
        .ok_or(shape("a structure or array parameter of no recorded type"))?;
    match m.aggregates.get(usize::from(ty)) {
        Some(Aggregate::Struct { .. }) => {}
        Some(&Aggregate::Array { elem, len })
            if len == slots && matches!(m.aggregates.get(usize::from(elem)), Some(Aggregate::Leaf { cols: 1, .. })) => {
        }
        _ => return Err(shape("a parameter that is an array of structures or matrices (not built)")),
    }
    let run = m.locals.get(first.0 as usize..first.0 as usize + usize::from(slots));
    if run.is_none_or(|r| r.iter().any(|d| !core::ptr::eq(d.name, r[0].name))) {
        return Err(shape("a structure or array parameter whose slots are not one run of locals"));
    }
    Ok(())
}

/// The other side of a parameter's copy is a 32-bit local: a 16-bit one
/// goes through lower_precision's `lowerp`.
fn full_width(m: &Module<'_>, other: LocalId) -> Result<(), PassError> {
    let float = m.locals.get(other.0 as usize).is_some_and(|d| d.ty.scalar == ScalarType::F32);
    if float && m.local_prec_of(other) == Prec::Medium {
        return Err(shape(
            "a structure or array parameter whose argument is a 16-bit local (lower_precision's lowerp, converted \
             element by element: not built)",
        ));
    }
    Ok(())
}

/// The copy of the argument to the parameter of `slots` locals from
/// `first`, among the call `c`'s arguments (the nodes before `at_body` of
/// its list): each slot's read of the argument's slot and its store, in
/// the slots' order.
pub(super) fn copy_in<'a>(
    m: &Module<'_>,
    arena: &Arena<'a>,
    c: &UserCall<'_>,
    list: Range,
    at_body: usize,
    first: LocalId,
    slots: u16,
) -> Result<&'a [(u32, u32)], PassError> {
    let bad = || shape("a structure or array parameter whose argument is not a local copied slot by slot");
    let nodes = &m.nodes_of(list)[..at_body];
    let here =
        |v: u32| (c.start..c.body).contains(&v) && nodes.iter().any(|n| matches!(*n, Node::Instr(i) if i.0 == v));
    let pairs = arena.alloc_filled(usize::from(slots), (0u32, 0u32)).map_err(oom)?;
    for (j, pair) in pairs.iter_mut().enumerate() {
        let l = LocalId(first.0 + j as u32);
        let store = nodes
            .iter()
            .rev()
            .find_map(|n| match *n {
                Node::Instr(i)
                    if (c.start..c.body).contains(&i.0)
                        && matches!(m.instrs[i.0 as usize], Op::StoreLocal { local, index: None, .. } if local == l) =>
                {
                    Some(i.0)
                }
                _ => None,
            })
            .ok_or_else(bad)?;
        let Op::StoreLocal { src, .. } = m.instrs[store as usize] else { return Err(bad()) };
        let Some(&Op::LoadLocal { local: from, index: None, .. }) = m.def(src.val) else { return Err(bad()) };
        if !here(src.val.0) || src.val.0 >= store {
            return Err(bad());
        }
        full_width(m, from)?;
        *pair = (src.val.0, store);
    }
    Ok(pairs)
}

/// The copy back of the parameter of `slots` locals from `first` after
/// the call `c`'s body: each slot's read and its store to the argument's
/// slot, in the slots' order.
pub(super) fn copy_back<'a>(
    m: &Module<'_>,
    arena: &Arena<'a>,
    c: &UserCall<'_>,
    first: LocalId,
    slots: u16,
) -> Result<&'a [(u32, u32)], PassError> {
    let bad = || shape("an out structure or array parameter that is not copied back slot by slot to a local");
    let pairs = arena.alloc_filled(usize::from(slots), (0u32, 0u32)).map_err(oom)?;
    for (j, pair) in pairs.iter_mut().enumerate() {
        let l = LocalId(first.0 + j as u32);
        let found = (c.tail..c.end).find_map(|i| match m.instrs[i as usize] {
            Op::StoreLocal { local, src, index: None, .. }
                if matches!(m.def(src.val), Some(&Op::LoadLocal { local: p, index: None, .. }) if p == l) =>
            {
                Some((src.val.0, i, local))
            }
            _ => None,
        });
        let (load, store, target) = found.ok_or_else(bad)?;
        if !(c.tail..c.end).contains(&load) {
            return Err(bad());
        }
        full_width(m, target)?;
        *pair = (load, store);
    }
    Ok(pairs)
}

/// Whether the local `read` is a slot of an `out` or `inout`
/// [`CallParam::Run`] of the call `c`: a store of its read after the body
/// is the copy back, to the argument's variable.
pub(super) fn copies_back(c: &UserCall<'_>, read: LocalId) -> bool {
    c.params.iter().any(|q| {
        matches!(*q, CallParam::Run { first, slots, out: true, .. }
            if (first.0..first.0 + u32::from(slots)).contains(&read.0))
    })
}
