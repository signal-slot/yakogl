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
//! An argument that is a 16-bit array (a mediump float local, which
//! lower_precision stores at 16 bits, while a parameter stays at 32,
//! lower_precision.cpp:1018-1030) is passed through a 32-bit temporary
//! `lowerp` of the parameter's type (lower_precision.cpp:1283-1312):
//! `lowerp[i] = f162f(arr[i])` element by element before the call for
//! `in` and `inout` (`convert_split_assignment`, each inserted before the
//! call), the call's argument `lowerp`, and `arr[i] = f2fmp(lowerp[i])`
//! after the call for `out` and `inout`, each inserted right after the
//! call, so the last element first. [`low_argument`] finds such an
//! argument; [`user_calls::expand`](super::user_calls::expand) gives it a
//! run of locals named `lowerp` ([`LowRun`]) and makes the statements.
//!
//! An argument that is a uniform structure or an element of a uniform
//! array of them (`shade(u_lights[i], n)`) is the same copy: the front end
//! stores each member's row, at a run-time index a select among the
//! elements' rows, as `Light l = u_lights[i];` does. [`copy_values`] is
//! what each member's store reads, which moves to the parameter's place
//! with it, and aggregate_uniform.rs makes the copy of the element's
//! dereference (the index evaluated once, there).
//!
//! Refused by name: a parameter that is no structure and no array of
//! scalars or vectors, a copy whose other side is no whole slot of a
//! local and no uniform structure's member (a constructor passed by
//! value), an index a later argument writes, and a structure argument
//! with a 16-bit slot.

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

/// A structure or array parameter whose argument is a 16-bit array: the
/// 32-bit `lowerp` run it is passed through (the module doc).
#[derive(Clone, Copy)]
pub(super) struct LowRun<'a> {
    pub call: u32,
    /// The parameter's first slot, its slots and the argument's first.
    pub first: LocalId,
    pub slots: u16,
    pub target: LocalId,
    /// The first of `lowerp`'s locals, one per slot.
    pub lowerp: u32,
    /// The copy back's (read, store) of each slot (`out` and `inout`;
    /// empty for `in`).
    pub back: &'a [(u32, u32)],
}

/// The local `l` is stored at 16 bits.
fn half(m: &Module<'_>, l: LocalId) -> bool {
    m.locals.get(l.0 as usize).is_some_and(|d| d.ty.scalar == ScalarType::F32) && m.local_prec_of(l) == Prec::Medium
}

/// The first slot of the argument of the parameter of `slots` locals
/// from `first` when the argument is a 16-bit array, whose slots the
/// copies `copy_in` and `copy_back` ([`copy_in`], [`copy_back`]; empty
/// when the parameter has none) read and write in order; None for a
/// 32-bit argument.
pub(super) fn low_argument(
    m: &Module<'_>,
    first: LocalId,
    copy_in: &[(u32, u32)],
    copy_back: &[(u32, u32)],
) -> Result<Option<LocalId>, PassError> {
    let other =
        |k: usize, &(load, store): &(u32, u32)| match (k, m.instrs.get(load as usize), m.instrs.get(store as usize)) {
            (0, Some(&Op::LoadLocal { local, .. }), _) => Some(local),
            (1, _, Some(&Op::StoreLocal { local, .. })) => Some(local),
            _ => None,
        };
    /* a uniform structure's members: a structure is 32-bit */
    if copy_in.first().is_some_and(|&(v, _)| !matches!(m.instrs.get(v as usize), Some(Op::LoadLocal { .. }))) {
        return Ok(None);
    }
    let mut base = None;
    let mut any = false;
    let mut all = true;
    for (k, pairs) in [copy_in, copy_back].into_iter().enumerate() {
        for (j, pair) in pairs.iter().enumerate() {
            let l = other(k, pair).ok_or(shape("a structure or array parameter's copy of no local"))?;
            let b = *base.get_or_insert(LocalId(l.0.wrapping_sub(j as u32)));
            any |= half(m, l);
            all &= half(m, l) && l.0 == b.0.wrapping_add(j as u32);
        }
    }
    if !any {
        return Ok(None);
    }
    let array = m.aggregates.iter().any(|x| {
        matches!(*x, Aggregate::Decl { first: f, ty } if f == first
            && matches!(m.aggregates.get(usize::from(ty)), Some(Aggregate::Array { .. })))
    });
    match base {
        Some(b) if all && array => Ok(Some(b)),
        _ => Err(shape(
            "a structure parameter whose argument has a 16-bit slot, or an array parameter whose 16-bit argument is \
             not one array's slots in order (not built)",
        )),
    }
}

/// Whether the value `v` is a member of a uniform structure: its row, or
/// a select among the rows of an array's elements at a run-time index.
fn uniform_member(m: &Module<'_>, v: ValueId) -> bool {
    match m.def(v) {
        Some(Op::LoadUniform { .. }) => true,
        Some(Op::Alu(AluOp::Bcsel, _)) => m.origin_of(v) == Some(Origin::Index),
        _ => false,
    }
}

/// The copy of the argument to the parameter of `slots` locals from
/// `first`, among the call `c`'s arguments (the nodes before `at_body` of
/// its list): each slot's value (a read of the argument's slot, or of a
/// uniform structure's member) and its store, in the slots' order.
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
        if !matches!(m.def(src.val), Some(Op::LoadLocal { index: None, .. })) && !uniform_member(m, src.val) {
            return Err(bad());
        }
        if !here(src.val.0) || src.val.0 >= store {
            return Err(bad());
        }
        *pair = (src.val.0, store);
    }
    Ok(pairs)
}

/// The values the copy `pairs` ([`copy_in`]) of the call `c` stores, with
/// everything of the call's arguments they are made of, as (value, slot):
/// what goes to the parameter's place with the slot's store, in order, a
/// value several slots read with the first of them.
pub(super) fn copy_values<'a>(
    m: &Module<'_>,
    arena: &Arena<'a>,
    c: &UserCall<'_>,
    pairs: &[(u32, u32)],
) -> Result<AVec<'a, (u32, u32)>, PassError> {
    let mut all: AVec<'a, (u32, u32)> = AVec::new();
    for (j, &(value, _)) in pairs.iter().enumerate() {
        let start = all.len();
        all.push(arena, (value, j as u32)).map_err(oom)?;
        let mut k = start;
        while k < all.len() {
            let v = all[k].0;
            k += 1;
            let op = m.instrs[v as usize];
            match op {
                Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::ConstI32(_) | Op::ConstF32(_) | Op::Alu(..) => {}
                /* the argument's own slot */
                Op::LoadLocal { index: None, .. } if v == value => {}
                /* an index, read later than the source has it: no store
                 * between */
                Op::LoadLocal { local, index: None, .. } => {
                    let written = |op: &Op| matches!(*op, Op::StoreLocal { local: l, .. } if l == local);
                    if m.instrs[v as usize..c.body as usize].iter().any(written) {
                        return Err(shape("a parameter's argument at an index a later argument writes"));
                    }
                }
                _ => return Err(shape("a uniform structure passed at an index of another kind of value")),
            }
            let mut full = Ok(());
            op.for_each_src(|s| {
                let x = s.val.0;
                if (c.start..c.body).contains(&x) && !all.as_slice().iter().any(|a| a.0 == x) && full.is_ok() {
                    full = all.push(arena, (x, j as u32)).map_err(oom);
                }
            });
            full?;
        }
        all.as_mut_slice()[start..].sort_unstable();
    }
    Ok(all)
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
            Op::StoreLocal { src, index: None, .. }
                if matches!(m.def(src.val), Some(&Op::LoadLocal { local: p, index: None, .. }) if p == l) =>
            {
                Some((src.val.0, i))
            }
            _ => None,
        });
        let (load, store) = found.ok_or_else(bad)?;
        if !(c.tail..c.end).contains(&load) {
            return Err(bad());
        }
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
