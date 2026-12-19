// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The walk's steps ([`Step`]) and the loops' shapes in them.

use super::*;

/// One step of the vertex walk: an instruction, or the bounds of an `if`
/// whose sides [`vs_steps`] flattens.
#[derive(Clone, Copy)]
pub(super) enum Step {
    Instr(ir::InstrId),
    If(ir::Src),
    Else,
    EndIf,
    /* a node the walk refuses, where it stands */
    Refuse(MaliError),
    /// A top-level loop of [`vs_loop_shape`]'s form: its body, and the index
    /// of its [`Step::LoopEnd`]. The body's steps follow: its instructions
    /// and its head test ([`Step::Head`]).
    LoopBegin(ir::Range, u32),
    /// The loop's head test, `if (c) {} else break;` (`Lower::break_unless`).
    Head(ir::Src),
    /// The end of a loop's body: the index of its [`Step::LoopBegin`] or
    /// [`Step::JLoop`].
    LoopEnd(u32),
    /// A loop of [`vs_put_jloop`]'s form, unrolled with its jumps: the
    /// index of its [`Step::LoopEnd`], and its body (what a loop Mesa keeps
    /// carries, [`vs_kept_begin`]). Its body's steps follow.
    JLoop(u32, ir::Range),
    /// An `if` holding a `break` or `continue` in a [`Step::JLoop`] body,
    /// whose condition folds in each pass of an unrolled loop (in a kept
    /// one it is an exit test or a `continue`'s `if`, [`Kj`]): the index of
    /// its else side's first step. Its then side follows, ended by a
    /// [`Step::JElse`].
    JIf(ir::Src, u32),
    /// The end of a [`Step::JIf`]'s then side: the index after its else
    /// side.
    JElse(u32),
    /// A `break` of the innermost unrolled loop.
    Brk,
    /// A `continue` of the innermost unrolled loop.
    Cont,
}

/// A loop body the vertex walk takes (plan #367 lower-int-loops,
/// docs/notes/mali-int-loops.md): instructions and one head test `if (c)
/// {} else break;` (`Lower::break_unless`), the first control-flow node,
/// nothing else. A `for` of a constant bound is unrolled ([`walk`]), one of
/// a run-time bound kept (gm2_cf_loop_uni_vs, glmark2 loop's vs 3cb0); an
/// `if`, a `continue` or a second `break` has no vertex reference. A loop
/// of this form after the head test nests (deqp_loops_vs_nested_const:
/// counted loops in a counted loop, all unrolled, the inner ones first as
/// `nir_opt_loop_unroll` takes them); a kept one nested in another, or
/// around one, is refused when it is walked (`intloop_loop_nested_vs`).
pub(super) fn vs_loop_shape(m: &Module<'_>, body: ir::Range) -> bool {
    let mut head = false;
    for nd in m.nodes_of(body) {
        match *nd {
            IrNode::Instr(_) => {}
            IrNode::If { then_, else_, .. } if !head && then_.is_empty() && m.nodes_of(else_) == [IrNode::Break] => {
                head = true
            }
            IrNode::Loop { body, .. } if head && vs_loop_shape(m, body) => {}
            _ => return false,
        }
    }
    head
}

/// The body of a loop as [`vs_loop_shape`] takes it: `body`, or `body` up to
/// a `continue` that stands in it outside any `if` when that part has the
/// form (plan #402 lower-vsloop2, docs/notes/mali-deqp-vsloop2.md S2-0).
/// The front end lowers `continue` as a copy of the loop's step and the
/// jump, so what follows the jump (the loop's own step) never runs, and a
/// `continue` that ends a pass is no jump at all:
/// deqp_vsloop2_for_dyn_unconditional_continue's `{ res = res.yzwx;
/// continue; }` is Mesa's plain kept loop.
pub(super) fn vs_shape_body(m: &Module<'_>, body: ir::Range) -> Option<ir::Range> {
    if vs_loop_shape(m, body) {
        return Some(body);
    }
    let at = m.nodes_of(body).iter().position(|nd| *nd == IrNode::Continue)?;
    let cut = ir::Range { first: body.first, len: at as u32 };
    vs_loop_shape(m, cut).then_some(cut)
}

/// The steps [`vs_steps`] makes of a loop of [`vs_loop_shape`]'s form.
pub(super) fn vs_loop_steps(m: &Module<'_>, body: ir::Range) -> usize {
    2 + m
        .nodes_of(body)
        .iter()
        .map(|nd| match *nd {
            IrNode::Loop { body, .. } => vs_loop_steps(m, body),
            _ => 1,
        })
        .sum::<usize>()
}

/// The steps of loop `body` ([`vs_loop_shape`]) into `steps` from `k`:
/// [`Step::LoopBegin`], the body's instructions, its head test and its
/// nested loops, then [`Step::LoopEnd`].
pub(super) fn put_loop(m: &Module<'_>, body: ir::Range, steps: &mut [Step], k: &mut usize) {
    let begin = *k;
    steps[*k] = Step::LoopBegin(body, (begin + vs_loop_steps(m, body) - 1) as u32);
    *k += 1;
    for nd in m.nodes_of(body) {
        match *nd {
            IrNode::Instr(id) => {
                steps[*k] = Step::Instr(id);
                *k += 1;
            }
            IrNode::If { cond, .. } => {
                steps[*k] = Step::Head(cond);
                *k += 1;
            }
            IrNode::Loop { body, .. } => put_loop(m, body, steps, k),
            _ => {
                steps[*k] = Step::Refuse(MaliError::LoopVertex);
                *k += 1;
            }
        }
    }
    steps[*k] = Step::LoopEnd(begin as u32);
    *k += 1;
}

/// Node list `nodes` jumps in the loop it is in: a `break` or a `continue`
/// outside a nested loop.
pub(super) fn vs_jumps(m: &Module<'_>, nodes: &[IrNode]) -> bool {
    nodes.iter().any(|nd| match *nd {
        IrNode::Break | IrNode::Continue => true,
        IrNode::If { then_, else_, .. } => vs_jumps(m, m.nodes_of(then_)) || vs_jumps(m, m.nodes_of(else_)),
        _ => false,
    })
}

/// How many `if`s deep the deepest jump of `nodes` stands ([`vs_jumps`]),
/// `None` with no jump.
pub(super) fn vs_jump_depth(m: &Module<'_>, nodes: &[IrNode]) -> Option<usize> {
    nodes
        .iter()
        .filter_map(|nd| match *nd {
            IrNode::Break | IrNode::Continue => Some(0),
            IrNode::If { then_, else_, .. } => {
                vs_jump_depth(m, m.nodes_of(then_)).max(vs_jump_depth(m, m.nodes_of(else_))).map(|d| d + 1)
            }
            _ => None,
        })
        .max()
}

/// Calls `f` on each node of `nodes` and of the lists under it, but the
/// body `skip` of a loop.
pub(super) fn vs_visit(m: &Module<'_>, nodes: &[IrNode], skip: Option<ir::Range>, f: &mut dyn FnMut(&IrNode)) {
    for nd in nodes {
        f(nd);
        match *nd {
            IrNode::If { then_, else_, .. } => {
                vs_visit(m, m.nodes_of(then_), skip, f);
                vs_visit(m, m.nodes_of(else_), skip, f);
            }
            IrNode::Loop { body, .. } if Some(body) != skip => vs_visit(m, m.nodes_of(body), skip, f),
            _ => {}
        }
    }
}

/// A loop `nir_opt_dead_cf` removes (nir_opt_dead_cf.c:172-240,
/// `node_is_dead`): its body stores no output, discards nothing and holds
/// no `return`, and nothing after it reads a value it makes or a local it
/// stores (no phi follows it). deqp_vsloop_uni_only_continue's `do {
/// continue; } while (++i < ui_three);`: the bound is never read. A local
/// read anywhere outside the body counts as read after it.
pub(super) fn vs_dead_loop(m: &Module<'_>, body: ir::Range) -> bool {
    let mut effect = false;
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    vs_visit(m, m.nodes_of(body), None, &mut |nd| match *nd {
        IrNode::Instr(id) => {
            (lo, hi) = (lo.min(id.0), hi.max(id.0));
            effect |= matches!(m.instr(id), Some(IrOp::StoreOutput { .. } | IrOp::Discard) | None);
        }
        IrNode::Return => effect = true,
        _ => {}
    });
    if effect {
        return false;
    }
    let inside = |v: ir::ValueId| -> bool {
        if v.0 < lo || v.0 > hi {
            return false;
        }
        let mut found = false;
        vs_visit(m, m.nodes_of(body), None, &mut |nd| found |= *nd == IrNode::Instr(ir::InstrId(v.0)));
        found
    };
    let stored = |l: ir::LocalId| -> bool {
        let mut found = false;
        vs_visit(m, m.nodes_of(body), None, &mut |nd| {
            if let IrNode::Instr(id) = *nd {
                found |= matches!(m.instr(id), Some(IrOp::StoreLocal { local, .. }) if *local == l);
            }
        });
        found
    };
    let mut read = false;
    vs_visit(m, m.nodes_of(m.body), Some(body), &mut |nd| match *nd {
        IrNode::Instr(id) => {
            if let Some(op) = m.instr(id) {
                op.for_each_src(|s| read |= inside(s.val));
                if let IrOp::LoadLocal { local, .. } = *op {
                    read |= stored(local);
                }
            }
        }
        IrNode::If { cond, .. } => read |= inside(cond.val),
        _ => {}
    });
    !read
}

/// The locals IR value `v` reads, through the operations it is made of,
/// set in `out`.
pub(super) fn vs_cond_locals(m: &Module<'_>, v: ir::ValueId, depth: u32, out: &mut dyn FnMut(ir::LocalId)) {
    match m.def(v) {
        Some(&IrOp::LoadLocal { local, .. }) => out(local),
        Some(&IrOp::Alu(a, s)) if depth < 16 => {
            for x in s.iter().take(super::super::nir_fs::ir_arity(a)) {
                vs_cond_locals(m, x.val, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// A loop whose jumps' conditions read a local an earlier loop of the same
/// list stores (deqp_loops3_vs_fn_after_seq: `for (; i < 10; i++)` after
/// `for (i = 0; i < 6; i++)`): Mesa's loop analysis finds no constant start
/// for its counter before the first loop is unrolled, so it keeps the
/// second (fitted to that reference, not derived from a Mesa pass).
pub(super) fn vs_counter_after_loop(m: &Module<'_>, before: &[IrNode], body: ir::Range) -> bool {
    let mut after = false;
    for nd in m.nodes_of(body) {
        let IrNode::If { cond, then_, else_ } = *nd else { continue };
        if !vs_jumps(m, m.nodes_of(then_)) && !vs_jumps(m, m.nodes_of(else_)) {
            continue;
        }
        vs_cond_locals(m, cond.val, 0, &mut |l| {
            for b in before {
                let IrNode::Loop { body: earlier, .. } = *b else { continue };
                vs_visit(m, m.nodes_of(earlier), None, &mut |n| {
                    if let IrNode::Instr(id) = *n {
                        after |= matches!(m.instr(id), Some(IrOp::StoreLocal { local, .. }) if *local == l);
                    }
                });
            }
        });
    }
    after
}

/// Writes `s` at `steps[*k]` when `steps` has room (an empty `steps`
/// counts), and moves `k` on.
pub(super) fn vs_put(steps: &mut [Step], k: &mut usize, s: Step) {
    if let Some(x) = steps.get_mut(*k) {
        *x = s;
    }
    *k += 1;
}

/// The steps of a vertex loop [`vs_loop_shape`] does not take, at
/// `steps[*k..]` (with an empty `steps`, only counted in `k`): unrolled
/// with its jumps, as `simple_unroll` and `complex_unroll` leave it once
/// every jump's condition has folded (nir_opt_loop_unroll.c; plan #402
/// lower-vsloop, docs/notes/mali-deqp-vsloop.md). Its body holds
/// instructions, `break`, `continue`, `if`s and nested loops; an `if` that
/// holds a jump is a [`Step::JIf`], whose condition must fold in each pass
/// (one that does not is a loop Mesa keeps, which the walk takes as one
/// when its first jump is such, [`vs_jloop_kept`], and refuses else where it
/// meets the `if`); another `if` is flattened as at the top ([`vs_side`]). `before`
/// is the list's nodes before the loop ([`vs_counter_after_loop`]).
///
/// Two forms are refused here as loops Mesa keeps: a `return` in the body,
/// and a jump three or more `if`s deep (deqp_loops3_vs_fn_mixed's `if ..
/// continue; else if .. {} else if .. break; else return`; fitted to that
/// reference). A body whose first jump is its head test `if (c) {} else
/// break;` and whose next one an unconditional `break` is one pass
/// (`wrapper_unroll`, then `nir_opt_if` and `nir_opt_peephole_select`):
/// `if (c) { .. }`, flattened ([`vs_side`]; deqp_vsmix_dyn_unconditional_break).
pub(super) fn vs_put_jloop(m: &Module<'_>, before: &[IrNode], body: ir::Range, steps: &mut [Step], k: &mut usize) {
    let nodes = m.nodes_of(body);
    let mut ret = false;
    vs_visit(m, nodes, None, &mut |nd| ret |= *nd == IrNode::Return);
    if ret || vs_jump_depth(m, nodes).is_some_and(|d| d >= 3) || vs_counter_after_loop(m, before, body) {
        return vs_put(steps, k, Step::Refuse(MaliError::LoopVertex));
    }
    /* the one guarded pass */
    let jump = |nd: &IrNode| match *nd {
        IrNode::Break | IrNode::Continue => true,
        IrNode::If { then_, else_, .. } => vs_jumps(m, m.nodes_of(then_)) || vs_jumps(m, m.nodes_of(else_)),
        _ => false,
    };
    let mut js = nodes.iter().enumerate().filter(|(_, nd)| jump(nd)).map(|(j, _)| j);
    if let (Some(h), Some(b)) = (js.next(), js.next()) {
        let head = match nodes[h] {
            IrNode::If { cond, then_, else_ } if then_.is_empty() && m.nodes_of(else_) == [IrNode::Break] => Some(cond),
            _ => None,
        };
        /* the unconditional `break` may be the end of an `if` whose
         * condition folds to its then side (an inlined `if (true) return
         * x;`, its result slot and flag stored before the `break`:
         * deqp_vsloop_ret_dynamic_loop_always), whose stores join the pass */
        let tail = vs_folded_break(m, nodes[b]);
        if let (Some(cond), Some(tail)) = (head, tail) {
            if nodes[..h].iter().all(|nd| matches!(nd, IrNode::Instr(_))) {
                let rest = ir::Range { first: body.first + h as u32 + 1, len: (b - h - 1) as u32 };
                for nd in &nodes[..h] {
                    if let IrNode::Instr(id) = *nd {
                        vs_put(steps, k, Step::Instr(id));
                    }
                }
                match (vs_side(m, rest, 1), vs_side(m, tail, 1)) {
                    (Ok(n), Ok(t)) if steps.is_empty() => *k += n + t + 3,
                    (Ok(_), Ok(_)) => {
                        vs_put(steps, k, Step::If(cond));
                        vs_put_side(m, rest, steps, k);
                        vs_put_side(m, tail, steps, k);
                        vs_put(steps, k, Step::Else);
                        vs_put(steps, k, Step::EndIf);
                    }
                    (Err(e), _) | (_, Err(e)) => vs_put(steps, k, Step::Refuse(e)),
                }
                return;
            }
        }
    }
    let begin = *k;
    vs_put(steps, k, Step::JLoop(0, body));
    vs_put_jnodes(m, nodes, steps, k);
    vs_put(steps, k, Step::LoopEnd(begin as u32));
    if let Some(x) = steps.get_mut(begin) {
        *x = Step::JLoop((*k - 1) as u32, body);
    }
}

/// The steps of node list `nodes` of a [`vs_put_jloop`] body.
pub(super) fn vs_put_jnodes(m: &Module<'_>, nodes: &[IrNode], steps: &mut [Step], k: &mut usize) {
    for (j, nd) in nodes.iter().enumerate() {
        match *nd {
            IrNode::Instr(id) => vs_put(steps, k, Step::Instr(id)),
            IrNode::Break => vs_put(steps, k, Step::Brk),
            IrNode::Continue => vs_put(steps, k, Step::Cont),
            IrNode::Return => vs_put(steps, k, Step::Refuse(MaliError::LoopVertex)),
            IrNode::Loop { body, .. } if vs_dead_loop(m, body) => {}
            IrNode::Loop { body, .. } if vs_shape_body(m, body).is_some() => {
                let body = vs_shape_body(m, body).unwrap_or(body);
                if steps.is_empty() {
                    *k += vs_loop_steps(m, body);
                } else {
                    put_loop(m, body, steps, k);
                }
            }
            IrNode::Loop { body, .. } => vs_put_jloop(m, &nodes[..j], body, steps, k),
            IrNode::If { cond, then_, else_ } => {
                let jumps = vs_jumps(m, m.nodes_of(then_)) || vs_jumps(m, m.nodes_of(else_));
                match vs_const_cond(m, cond) {
                    Some(t) => vs_put_jnodes(m, m.nodes_of(if t { then_ } else { else_ }), steps, k),
                    None if jumps => {
                        let at = *k;
                        vs_put(steps, k, Step::JIf(cond, 0));
                        vs_put_jnodes(m, m.nodes_of(then_), steps, k);
                        let e = *k;
                        vs_put(steps, k, Step::JElse(0));
                        vs_put_jnodes(m, m.nodes_of(else_), steps, k);
                        if let Some(x) = steps.get_mut(at) {
                            *x = Step::JIf(cond, (e + 1) as u32);
                        }
                        if let Some(x) = steps.get_mut(e) {
                            *x = Step::JElse(*k as u32);
                        }
                    }
                    None => match (vs_side(m, then_, 1), vs_side(m, else_, 1)) {
                        (Ok(a), Ok(b)) if steps.is_empty() => *k += a + b + 3,
                        (Ok(_), Ok(_)) => {
                            vs_put(steps, k, Step::If(cond));
                            vs_put_side(m, then_, steps, k);
                            vs_put(steps, k, Step::Else);
                            vs_put_side(m, else_, steps, k);
                            vs_put(steps, k, Step::EndIf);
                        }
                        (Err(e), _) | (_, Err(e)) => vs_put(steps, k, Step::Refuse(e)),
                    },
                }
            }
        }
    }
}

/// Node `nd` of a loop body as an unconditional `break`: the `break`
/// itself (an empty range before it), or an `if` whose condition folds
/// ([`vs_const_cond`]) to a side that ends in a `break` and jumps nowhere
/// else, the range of that side's nodes before the `break`.
fn vs_folded_break(m: &Module<'_>, nd: IrNode) -> Option<ir::Range> {
    match nd {
        IrNode::Break => Some(ir::Range::EMPTY),
        IrNode::If { cond, then_, else_ } => {
            let side = if vs_const_cond(m, cond)? { then_ } else { else_ };
            let (last, before) = m.nodes_of(side).split_last()?;
            if *last != IrNode::Break || vs_jumps(m, before) {
                return None;
            }
            Some(ir::Range { first: side.first, len: side.len - 1 })
        }
        _ => None,
    }
}
