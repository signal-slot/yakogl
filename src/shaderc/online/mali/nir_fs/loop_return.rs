// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A `return` inside a kept fragment loop, as Mesa's break plus flag.
//!
//! The front end inlines a function whose loop returns as
//! `nir_lower_returns` does (`Lower::lower_run`): the return side `T` of
//! `if (c) T` in the loop body stores the result slot `S` and the return
//! flag `F` (`F = true`) and breaks, and after the loop the rest of the
//! function runs under `if (F) {} else R`. When `R` is `T`'s instructions
//! (dEQP's `getCoords` of `return.return_in_dynamic_loop_*_fragment`:
//! `return coords;` inside the loop and after it), the return edge leaves
//! with the same locals `R` reads, so `T` is a plain `if (c) break;`: the
//! flag stays `false` and the `if` after the loop runs `R`. Mesa reaches
//! that form too: the slot's phi at the exit keeps only an undef from the
//! other exit and folds, the select after the loop is `bcsel(F, x, x)`, so
//! the flag is dead and `opt_loop_merge_terminators` (nir_opt_loop.c:
//! 648-712) merges `c` into the head test (deqp_loops2_fs_ret_dyn: one
//! `LSHIFT_OR` of the two compares, one `BRANCHZ`). The slot and the flag
//! get no header phi (`nir_opt_remove_phis`): [`drop_return_lanes`].
//!
//! A return side whose value is not `R`'s keeps today's refusal.

use super::*;

/// The bool `b` that source `s` is, when its value is a constant.
fn const_bool(m: &Module<'_>, s: ir::Src) -> Option<bool> {
    match m.def(s.val) {
        Some(ir::Op::ConstBool(b)) => Some(b[s.swizzle[0] as usize & 3]),
        _ => None,
    }
}

/// Run `nodes` ends in the front end's `F = true` (`Lower::set_flag`):
/// `ConstBool(true)` then the store of it into the one-lane bool `F`.
/// The flag and the run before the pair.
fn flag_pair<'n>(m: &Module<'_>, nodes: &'n [Node]) -> Option<(usize, &'n [Node])> {
    let [rest @ .., Node::Instr(c), Node::Instr(s)] = nodes else { return None };
    let Some(&ir::Op::StoreLocal { local, index: None, src, write_mask: 1 }) = m.instr(*s) else { return None };
    let flag = local.0 as usize;
    let d = m.locals.get(flag)?;
    let is_bool = d.name.is_empty() && d.ty.scalar == ir::ScalarType::Bool && d.ty.comps == 1;
    (is_bool && src.val.0 == c.0 && matches!(m.instr(*c), Some(ir::Op::ConstBool([true, ..])))).then_some((flag, rest))
}

/// The return side `then_` of `if (c) then_` in a loop body: instructions
/// that store only unnamed locals (the result slot), no output, discard or
/// indexed store, then `F = true` and `break`. The flag and the slot.
pub(super) fn return_side(m: &Module<'_>, then_: ir::Range) -> Option<(usize, usize)> {
    let (Node::Break, run) = m.nodes_of(then_).split_last()? else { return None };
    let (flag, instrs) = flag_pair(m, run)?;
    let mut slot = None;
    for n in instrs {
        let Node::Instr(id) = *n else { return None };
        match m.instr(id)? {
            &ir::Op::StoreLocal { local, index: None, .. } => {
                let l = local.0 as usize;
                if l == flag || !m.locals.get(l)?.name.is_empty() {
                    return None;
                }
                slot = slot.or(Some(l));
            }
            ir::Op::StoreLocal { .. } | ir::Op::StoreOutput { .. } | ir::Op::Discard => return None,
            _ => {}
        }
    }
    Some((flag, slot?))
}

/// Run `nodes` loads local `l`, itself or in a nested region.
fn loads(m: &Module<'_>, nodes: &[Node], l: usize) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Instr(id) => matches!(m.instr(id), Some(&ir::Op::LoadLocal { local, .. }) if local.0 as usize == l),
        Node::If { then_, else_, .. } => loads(m, m.nodes_of(then_), l) || loads(m, m.nodes_of(else_), l),
        Node::Loop { body, .. } => loads(m, m.nodes_of(body), l),
        _ => false,
    })
}

/// The nodes after the loop whose body begins where `nodes` does, in the
/// run that holds it.
fn after_loop<'a>(m: &Module<'a>, nodes: &[Node]) -> Option<&'a [Node]> {
    let size = core::mem::size_of::<Node>();
    let off = (nodes.as_ptr() as usize).checked_sub(m.nodes.as_ptr() as usize)?;
    if off % size != 0 || off / size >= m.nodes.len() {
        return None;
    }
    let first = (off / size) as u32;
    let li = m.nodes.iter().position(|n| matches!(*n, Node::Loop { body, .. } if body.first == first))?;
    /* the run that holds node `li`: `main`'s body, or a region of a node */
    let holds = |r: ir::Range| (r.first as usize..(r.first + r.len) as usize).contains(&li);
    let mut runs = core::iter::once(m.body).chain(m.nodes.iter().flat_map(|n| {
        match *n {
            Node::If { then_, else_, .. } => [Some(then_), Some(else_)],
            Node::Loop { body, .. } => [Some(body), None],
            _ => [None, None],
        }
        .into_iter()
        .flatten()
    }));
    let r = runs.find(|&r| holds(r))?;
    m.nodes.get(li + 1..(r.first + r.len) as usize)
}

/// The return side `then_` of the loop whose body is `nodes` is the rest
/// of the function after the loop: the loop is followed by the front end's
/// `if (F) {} else R` on a load of the flag, and `then_`'s instructions are
/// `R`'s ([`same_instrs`]), the flag's `F = true` taken out of both. The
/// slot and the flag are not loaded in the body.
fn same_as_rest(m: &Module<'_>, nodes: &[Node], then_: ir::Range) -> bool {
    let Some((flag, slot)) = return_side(m, then_) else { return false };
    let Some(rest) = after_loop(m, nodes) else { return false };
    let [Node::Instr(ld), Node::If { cond, then_: none, else_: r }, ..] = *rest else { return false };
    let loads_flag = matches!(m.instr(ld), Some(&ir::Op::LoadLocal { local, index: None, .. })
        if local.0 as usize == flag);
    if !loads_flag || cond.val.0 != ld.0 || none.len != 0 {
        return false;
    }
    let t = m.nodes_of(then_);
    let Some((_, t)) = flag_pair(m, &t[..t.len() - 1]) else { return false };
    let r = m.nodes_of(r);
    let r = match flag_pair(m, r) {
        Some((g, r)) if g == flag => r,
        Some(_) => return false,
        None => r,
    };
    same_instrs(m, t, r) && !loads(m, nodes, slot) && !loads(m, nodes, flag)
}

/// Node `j` of loop body `nodes` is `if (c) T` (no else) on a run-time
/// condition, `T` a return side ([`return_side`]) the same as the rest of
/// the function after the loop: it is `if (c) break;`, merged into the
/// head test ([`merged_break`]), `T` never walked.
pub(super) fn is_return_break(m: &Module<'_>, nodes: &[Node], j: usize) -> bool {
    let Some(&Node::If { cond, then_, else_ }) = nodes.get(j) else { return false };
    else_.len == 0 && const_bool(m, cond).is_none() && same_as_rest(m, nodes, then_)
}

/// Loop body `nodes` always returns: its last control node is `if (true)
/// T`, `T` a return side the same as the rest of the function after the
/// loop. The body runs once, ending there (`wrapper_unroll`, as a body that
/// ends in a `break`: [`kept_loop`]); the index of that `if`
/// (deqp_loops_limits_ret_always: no loop, the head test an `if` around
/// the one pass).
pub(super) fn always_returns(m: &Module<'_>, nodes: &[Node]) -> Option<usize> {
    let j = nodes.iter().rposition(|n| !matches!(n, Node::Instr(_)))?;
    let Node::If { cond, then_, else_ } = nodes[j] else { return None };
    (else_.len == 0 && const_bool(m, cond) == Some(true) && same_as_rest(m, nodes, then_)).then_some(j)
}

/// Clear, in the header's `masks` of kept loop body `nodes`, the lanes of
/// the locals stored only on return sides that never run as stores (one
/// [`is_return_break`] takes, or one behind a constant `false`) and never
/// loaded in the body: the slot and the flag get no header phi, as Mesa's
/// `nir_opt_remove_phis` leaves none (their phis would carry the value
/// they entered with, unchanged).
pub(super) fn drop_return_lanes(m: &Module<'_>, nodes: &[Node], masks: &mut [u8; MAX_LOCALS]) {
    let dead = |j: usize| match nodes[j] {
        Node::If { cond, then_, else_ } => {
            else_.len == 0
                && return_side(m, then_).is_some()
                && (const_bool(m, cond) == Some(false) || is_return_break(m, nodes, j))
        }
        _ => false,
    };
    /* the lanes stored on those sides, and those stored anywhere else */
    let (mut sides, mut rest) = ([0u8; MAX_LOCALS], [0u8; MAX_LOCALS]);
    for (j, n) in nodes.iter().enumerate() {
        let into = if dead(j) { &mut sides } else { &mut rest };
        /* an indexed store refused the loop before ([`stored_lanes`]) */
        let _ = match *n {
            Node::Instr(id) => match m.instr(id) {
                Some(&ir::Op::StoreLocal { local, write_mask, .. }) => {
                    if let Some(x) = into.get_mut(local.0 as usize) {
                        *x |= write_mask;
                    }
                    Ok(false)
                }
                _ => Ok(false),
            },
            Node::If { then_, else_, .. } => stored_lanes(m, then_, into).and(stored_lanes(m, else_, into)),
            Node::Loop { body, .. } => stored_lanes(m, body, into),
            _ => Ok(false),
        };
    }
    for (l, mask) in masks.iter_mut().enumerate() {
        if sides[l] != 0 && rest[l] == 0 && !loads(m, nodes, l) {
            *mask = 0;
        }
    }
}
