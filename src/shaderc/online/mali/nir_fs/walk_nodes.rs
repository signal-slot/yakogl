// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk of a run of nodes: the control flow around each instruction.

use super::*;

/// The nodes of one run: `main`'s body (`top`), a side of an `if`, or a
/// pass of a loop being unrolled. `after` is where an `if` that ends the
/// run joins: the instruction the run's successor begins with (the
/// program's end for `main`, [`walk_if`] for a side). The run ends by
/// falling through or by the `break` or `continue` it met ([`Flow`]).
/// `lp` is the loop when the run is (the rest of) one of its passes: there
/// an `if` with a run-time condition may `break` ([`walk_guard`]) or
/// `continue` ([`IfExit::Continue`]).
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_nodes(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    nodes: &[Node],
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    top: bool,
    after: usize,
    lp: Option<Unroll<'_>>,
) -> Result<Flow, MaliError> {
    /* the nodes a merged terminator took ([`merged_break`]) */
    let mut skip = 0;
    /* a continue `if` whose else side's `break` a merged terminator took,
     * and the mask its selects read */
    let mut taken: Option<(usize, Val)> = None;
    for (k, n) in nodes.iter().enumerate() {
        if k < skip {
            continue;
        }
        let id = match *n {
            Node::Instr(id) => id,
            /* a `return` that ends `main` is the end of the program */
            Node::Return if top && k + 1 == nodes.len() => continue,
            Node::If { cond, .. } if f.ir_live.get(cond.val.0 as usize) == Some(&false) => continue,
            Node::If { cond, then_, else_ } => {
                let c = vals.get(cond.val.0 as usize).map_or(Val::Undef, |v| v[cond.swizzle[0] as usize & 3]);
                /* the join's place: the instruction after the `if`, or the
                 * run's successor */
                let join = match nodes.get(k + 1) {
                    Some(Node::Instr(id)) => id.0 as usize,
                    _ => after,
                };
                /* `if (c) discard;` with no else is one `demote_if`
                 * ([`Fs::discard`]) */
                let lone_discard = m.nodes_of(then_).iter().find_map(|n| match *n {
                    Node::Instr(id) if matches!(m.instr(id), Some(ir::Op::Discard)) => Some(id.0 as usize),
                    _ => None,
                });
                if let (Some(at), 1, true) = (lone_discard, then_.len, else_.is_empty()) {
                    f.discard(c, at)?;
                    continue;
                }
                /* the head test of a loop unrolled by its guessed trip
                 * count ([`guessed_trips`]): taken while the counter is
                 * below it, its run-time bound dropped */
                let mut c = c;
                if let Some(lp) = lp.filter(|lp| lp.nodes.as_ptr() == nodes.as_ptr() && !matches!(c, Val::Const(_))) {
                    let head = nodes.iter().position(|n| !matches!(n, Node::Instr(_))) == Some(k);
                    if let (true, Some(trips), Some(&ir::Op::Alu(AluOp::Ilt, [a, _, _]))) =
                        (head, guessed_trips(m, lp.nodes), m.def(cond.val))
                    {
                        if let Some(Val::Const(i)) = vals.get(a.val.0 as usize).map(|v| v[a.swizzle[0] as usize & 3]) {
                            c = Val::Const(if (i as i32) < trips as i32 { u32::MAX } else { 0 });
                        }
                    }
                }
                /* a condition the walk folded (an unrolled loop's test on
                 * its counter): the side it picks runs in place, the other
                 * is dead (`nir_opt_dead_cf` after the folding) */
                if let Val::Const(mask) = c {
                    let side = if mask != 0 { then_ } else { else_ };
                    match walk_nodes(f, m, m.nodes_of(side), vals, locals, prec, false, join, None)? {
                        Flow::Next => continue,
                        flow => return Ok(flow),
                    }
                }
                let (t, e) = (m.nodes_of(then_), m.nodes_of(else_));
                /* the head test `if (i < x) {} else break;` of a mediump
                 * loop unrolled by the array it reads ([`read_trips`]):
                 * the guard of the pass, `if (i >= x) break;` (the
                 * inverse compare), the rest of the pass and the passes
                 * after it its continue side; the pass with the counter
                 * at the array's length is the last ([`Fs::past_end`]) */
                if let Some(lp) = lp.filter(|lp| lp.nodes.as_ptr() == nodes.as_ptr() && !prec.highp) {
                    let head = nodes.iter().position(|n| !matches!(n, Node::Instr(_))) == Some(k);
                    if let (true, true, Some(trips), Some(&ir::Op::Alu(AluOp::Ilt, [a, _, _]))) =
                        (head, t.is_empty() && e == [Node::Break], read_trips(m, lp.nodes), m.def(cond.val))
                    {
                        let Some(Val::Const(i)) = vals.get(a.val.0 as usize).map(|v| v[a.swizzle[0] as usize & 3])
                        else {
                            return Err(MaliError::LoopForm);
                        };
                        if i as i32 > trips as i32 {
                            return Err(MaliError::Defect(Defect::IrIndex));
                        }
                        let nc = f.inverse_compare(c)?;
                        f.past_end = i == trips;
                        return walk_guard(f, m, nc, cond.val, &nodes[k + 1..], lp, vals, locals, prec);
                    }
                }
                if let (Some(lp), true) = (lp, e.is_empty()) {
                    /* `if (c) break;`: the guard the rest of the loop
                     * nests in */
                    if t == [Node::Break] {
                        return walk_guard(f, m, c, cond.val, &nodes[k + 1..], lp, vals, locals, prec);
                    }
                }
                /* the head test `if (c) {} else break;` of a loop whose body
                 * ends in a `break` ([`kept_loop`]: `wrapper_unroll`): the
                 * one pass under `c` */
                if let (Some(lp), true, true) = (lp, t.is_empty(), e == [Node::Break]) {
                    /* or that always returns, the return's `if` its end
                     * ([`loop_return::always_returns`]) */
                    let always = super::loop_return::always_returns(m, nodes);
                    if (ends_in_break(nodes) || always.is_some()) && lp.nodes.as_ptr() == nodes.as_ptr() {
                        let Some(brk) = always.or_else(|| nodes.iter().rposition(|n| *n == Node::Break)) else {
                            return Err(MaliError::Defect(Defect::IrIndex));
                        };
                        let pass = &nodes[k + 1..brk];
                        /* `opt_if_simplification` swaps the empty then side
                         * under `inot(c)`, the inverse compare: the pass is
                         * the else side (deqp_loops_fs_uncond_break's
                         * `ICMP_OR.s32.ge`, the `MUX`es' sides swapped). A
                         * highp shader's `if` is a region, as it stood */
                        let (c, t, e) = match prec.highp {
                            true => (c, pass, &[][..]),
                            false => (f.inverse_compare(c)?, &[][..], pass),
                        };
                        if walk_if(f, m, c, t, e, IfExit::Plain, vals, locals, prec, after)? != Flow::Next {
                            return Err(MaliError::LoopForm);
                        }
                        return Ok(Flow::Break);
                    }
                }
                if let (Some(_), true) = (lp, e.is_empty()) {
                    /* `if (c) { ...; continue; }`: the rest of the pass is
                     * its else side (`opt_loop_last_block`, nir_opt_loop.c:
                     * 208-300), the join the pass's end */
                    if t.last() == Some(&Node::Continue) {
                        let rest = &nodes[k + 1..];
                        return walk_if(f, m, c, t, rest, IfExit::Continue, vals, locals, prec, after);
                    }
                }
                /* a mediump kept do-while's `if (c1) break;` before its tail
                 * test ([`break_before_tail`]): one terminator at the tail,
                 * `ior(inot(c2), c1)` (the later condition first, as
                 * `opt_loop_merge_terminators` builds it), the hidden
                 * counter OR-ed into `c1`'s compare (its third source; the
                 * condition's form the selection takes is `ior(compare, x)`) */
                let whole = f.kept_body == (nodes.as_ptr() as usize, nodes.len());
                let merge = match (f.kept.is_some() && f.loops == 0 && whole && !prec.highp, f.cap) {
                    (true, Some(cap)) if cap.next == Val::Undef && t == [Node::Break] && e.is_empty() => {
                        tail_after_break(m, nodes, k)
                    }
                    _ => None,
                };
                if let (Some(j), Some(cap)) = (merge, f.cap) {
                    if walk_nodes(f, m, &nodes[k + 1..j], vals, locals, prec, false, after, None)? != Flow::Next {
                        return Err(MaliError::LoopForm);
                    }
                    let Node::If { cond: c2, .. } = nodes[j] else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let c2v = vals.get(c2.val.0 as usize).map_or(Val::Undef, |v| v[c2.swizzle[0] as usize & 3]);
                    let nc2 = f.inverse_compare(c2v)?;
                    let at = c2.val.0 as usize;
                    let next = f.op32(Alu::Iadd, [Val::Lane(cap.phi, 0), Val::Const(u32::MAX), Val::Undef], at)?;
                    let stop = f.op32(Alu::Icmp(Cmpf::Lt), [next, Val::Const(0), Val::Undef], at)?;
                    let c1 = f.op32(Alu::Ior, [c, stop, Val::Undef], at)?;
                    f.cap = Some(LoopCap { next, ..cap });
                    for v in [Val::Lane(cap.phi, 0), next, stop] {
                        if let (Val::Lane(n, _), Some(slot)) = (v, f.cap_nodes.get_mut(usize::from(f.ncap))) {
                            *slot = n;
                            f.ncap += 1;
                        }
                    }
                    let both = f.op32(Alu::Ior, [nc2, c1, Val::Undef], at)?;
                    let join = match nodes.get(j + 1) {
                        Some(Node::Instr(id)) => id.0 as usize,
                        _ => after,
                    };
                    walk_if(f, m, both, &[Node::Break], &[], IfExit::Plain, vals, locals, prec, join)?;
                    skip = j + 1;
                    continue;
                }
                /* `if (c) {} else break;` (the front end's test of a loop,
                 * `Lower::break_unless`) in a loop Mesa keeps:
                 * `opt_if_simplification` (nir_opt_if.c:741-782) swaps the
                 * sides under `inot(c)`, which `nir_opt_algebraic` folds into
                 * the inverse compare (`inot(ilt(a, b))` is `ige(a, b)`) */
                /* a kept loop's lone `if (c) break;` ([`kept_loop`]): its
                 * terminator, the test taken as it is */
                let head_break = f.kept.is_some()
                    && f.loops == 0
                    && t == [Node::Break]
                    && e.is_empty()
                    && f.kept_body == (nodes.as_ptr() as usize, nodes.len())
                    && f.cap.is_some_and(|cap| cap.next == Val::Undef);
                if (f.kept.is_some() && f.loops == 0 && t.is_empty() && e == [Node::Break]) || head_break {
                    let first_head = f.nir.n;
                    let mut c = if head_break { c } else { f.inverse_compare(c)? };
                    /* the loop's head test (the body's first `if`,
                     * [`kept_loop`]) also leaves once the hidden counter
                     * runs out ([`loop_cap_limit`]): `count - 1`, its
                     * compare with 0, OR-ed into the mask */
                    let head = f.kept_body == (nodes.as_ptr() as usize, nodes.len());
                    if let Some(cap) = f.cap.filter(|cap| head && cap.next == Val::Undef) {
                        let at = cond.val.0 as usize;
                        let next = f.op32(Alu::Iadd, [Val::Lane(cap.phi, 0), Val::Const(u32::MAX), Val::Undef], at)?;
                        let stop = f.op32(Alu::Icmp(Cmpf::Lt), [next, Val::Const(0), Val::Undef], at)?;
                        c = f.op32(Alu::Ior, [c, stop, Val::Undef], at)?;
                        f.cap = Some(LoopCap { next, ..cap });
                        for v in [Val::Lane(cap.phi, 0), next, stop] {
                            if let (Val::Lane(n, _), Some(slot)) = (v, f.cap_nodes.get_mut(usize::from(f.ncap))) {
                                *slot = n;
                                f.ncap += 1;
                            }
                        }
                    }
                    /* the head test then `if (c2) break;` with only
                     * instructions between: one terminator
                     * (`opt_loop_merge_terminators`, nir_opt_loop.c:554-602,
                     * 648-712: `ior(c2, !c)`, the second condition first;
                     * deqp_loops_fs_cond_break's `ICMP_OR.u32.eq` then
                     * `LSHIFT_OR` into the head's mask) */
                    let end_head = f.nir.n;
                    let mut join = join;
                    if let Some((j, else_break)) = head.then(|| merged_break(m, nodes, k)).flatten() {
                        if walk_nodes(f, m, &nodes[k + 1..j], vals, locals, prec, false, after, None)? != Flow::Next {
                            return Err(MaliError::LoopForm);
                        }
                        let Node::If { cond: c2, else_: brk_side, .. } = nodes[j] else {
                            return Err(MaliError::Defect(Defect::IrIndex));
                        };
                        let lane_of = |vals: &[[Val; 4]], s: ir::Src| {
                            vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[0] as usize & 3])
                        };
                        let mut c2v = lane_of(vals, c2);
                        let mut ior_at = cond.val.0 as usize;
                        if else_break {
                            /* `if (c0) continue; else if (c3) break;`: the
                             * break's terminator is `iand(c3, !c0)`, the
                             * continue's selects read `!c0`
                             * (deqp_loops_fs_mixed: `ICMP_OR.u32.ne`, the
                             * `ICMP_AND.u32.eq` of it, then the head's
                             * compare, `LSHIFT_OR`, four `MUX.v2i16` on the
                             * `ne`) */
                            let e3 = m.nodes_of(brk_side);
                            let (Some(Node::If { cond: c3, .. }), instrs) = (e3.last(), &e3[..e3.len() - 1]) else {
                                return Err(MaliError::Defect(Defect::IrIndex));
                            };
                            if walk_nodes(f, m, instrs, vals, locals, prec, false, after, None)? != Flow::Next {
                                return Err(MaliError::LoopForm);
                            }
                            let at = c3.val.0 as usize;
                            let nc0 = f.inverse_compare(c2v)?;
                            let c3v = lane_of(vals, *c3);
                            let and = f.op32(Alu::Iand, [c3v, nc0, Val::Undef], at)?;
                            /* the head's compare and the cap's words sink to
                             * the merged `ior`, after the `iand` (`nir_opt_move`
                             * of comparisons) */
                            let Val::Lane(an, _) = and else { return Err(MaliError::Defect(Defect::IrIndex)) };
                            sink_after(f, first_head..end_head, an)?;
                            ior_at = at;
                            c2v = and;
                            taken = Some((j, nc0));
                            skip = j;
                        } else {
                            skip = j + 1;
                        }
                        c = f.op32(Alu::Ior, [c2v, c, Val::Undef], ior_at)?;
                        join = match nodes.get(j + 1) {
                            Some(Node::Instr(id)) => id.0 as usize,
                            _ => after,
                        };
                    }
                    walk_if(f, m, c, &[Node::Break], &[], IfExit::Plain, vals, locals, prec, join)?;
                    continue;
                }
                /* `if (c) { step; continue; }` at the top of a kept loop's
                 * body, the front end's copy of the `for` step before the
                 * `continue` (`Lower::loop_body`): Mesa's NIR has the step
                 * once, in the loop's continue construct, which
                 * `nir_lower_continue_constructs` inlines at the body's end
                 * after moving the code that follows the `continue`'s `if`
                 * into its other side (`lower_jumps_in_if`,
                 * nir_lower_continue_constructs.c:91-140); the then side left
                 * empty, `opt_if_simplification` swaps the sides under the
                 * inverse compare. So: `if (!c) { rest } else {}`, then the
                 * step, in the latch (intloop_divnest.expect.json: `i != 2`
                 * branches over the inner loop to the outer latch, `j != 1`
                 * over the inner body to the `j++` of the inner latch). A
                 * then side with more than the step has no reference */
                let mut taken_mask = taken.filter(|t| t.0 == k).map(|t| t.1);
                /* a mediump do-while's `if (c0) { tail; continue; } else if
                 * (c3) break;` ([`else_break`]): the second exit */
                let dw_break = match (f.kept.is_some() && f.loops == 0 && !prec.highp, e.is_empty(), taken_mask) {
                    (true, false, None) if f.kept_body == (nodes.as_ptr() as usize, nodes.len()) => {
                        continue_before_tail(m, nodes).filter(|&kc| kc == k).and_then(|_| else_break(m, e))
                    }
                    _ => None,
                };
                if f.kept.is_some()
                    && f.loops == 0
                    && (e.is_empty() || taken_mask.is_some() || dw_break.is_some())
                    && t.last() == Some(&Node::Continue)
                {
                    if f.kept_body != (nodes.as_ptr() as usize, nodes.len()) {
                        return Err(MaliError::LoopForm);
                    }
                    let rest = &nodes[k + 1..];
                    let s = &t[..t.len() - 1];
                    /* a bare `continue` that ends the body (its step's copy
                     * before it, the dead step after it): the body's end
                     * (deqp_loops_fs_double_continue, the same words as
                     * fs_cond_continue) */
                    let rest = match rest.iter().position(|n| *n == Node::Continue) {
                        Some(p)
                            if p >= s.len()
                                && same_instrs(m, s, &rest[p - s.len()..p])
                                && same_instrs(m, s, &rest[p + 1..]) =>
                        {
                            &rest[..p]
                        }
                        _ => rest,
                    };
                    /* a do-while's tail, its test too ([`continue_before_tail`]) */
                    let tail = &rest[rest.len().saturating_sub(s.len())..];
                    let dw_tail = !prec.highp && same_tail(m, s, tail);
                    if rest.len() < s.len() || !(same_instrs(m, s, tail) || dw_tail) {
                        return Err(MaliError::LoopForm);
                    }
                    let (moved, step) = rest.split_at(rest.len() - s.len());
                    let join = match step.first() {
                        Some(Node::Instr(id)) => id.0 as usize,
                        _ => after,
                    };
                    /* the `break` on `iand(c3, !c0)`, a branch to the exit
                     * before the rest; the rest's selects on `!c0` */
                    if let Some(c3) = dw_break {
                        if walk_nodes(f, m, &e[..e.len() - 1], vals, locals, prec, false, after, None)? != Flow::Next {
                            return Err(MaliError::LoopForm);
                        }
                        let nc0 = f.inverse_compare(c)?;
                        let c3v = vals.get(c3.val.0 as usize).map_or(Val::Undef, |v| v[c3.swizzle[0] as usize & 3]);
                        let brk = f.op32(Alu::Iand, [c3v, nc0, Val::Undef], c3.val.0 as usize)?;
                        let first = match rest.first() {
                            Some(Node::Instr(id)) => id.0 as usize,
                            _ => join,
                        };
                        walk_if(f, m, brk, &[Node::Break], &[], IfExit::Plain, vals, locals, prec, first)?;
                        taken_mask = Some(nc0);
                    }
                    /* a mediump body's rest of ALU work alone is flattened
                     * by the peephole into selects on the compare itself
                     * (`bcsel(c, before, after)`: deqp_loops_fs_cond_continue's
                     * `ICMP_OR.u32.eq` and four `MUX.v2i16`) */
                    let flow = if let Some(nc) = taken_mask {
                        walk_if(f, m, nc, moved, &[], IfExit::Plain, vals, locals, prec, join)?
                    } else if prec.highp {
                        let c = f.inverse_compare(c)?;
                        walk_if(f, m, c, moved, &[], IfExit::Plain, vals, locals, prec, join)?
                    } else {
                        walk_if(f, m, c, &[], moved, IfExit::Plain, vals, locals, prec, join)?
                    };
                    if flow != Flow::Next {
                        return Err(MaliError::LoopForm);
                    }
                    /* the do-while's tail test is the loop's one terminator:
                     * it takes the hidden counter, as a head test does */
                    if dw_tail {
                        f.kept_body = (step.as_ptr() as usize, step.len());
                    }
                    return walk_nodes(f, m, step, vals, locals, prec, false, after, None);
                }
                walk_if(f, m, c, t, e, IfExit::Plain, vals, locals, prec, join)?;
                continue;
            }
            Node::Loop { body, .. } if kept_loop(f, m, body, locals) || top_tested_loop(f, m, body, locals) => {
                walk_kept_loop(f, m, body, vals, locals, prec, None)?;
                continue;
            }
            Node::Loop { body, .. } if rotated_loop(f, m, body, locals).is_some() => {
                walk_kept_loop(f, m, body, vals, locals, prec, rotated_loop(f, m, body, locals))?;
                continue;
            }
            Node::Loop { body, .. } => {
                walk_loop(f, m, body, vals, locals, prec)?;
                continue;
            }
            Node::Break if f.loops > 0 || f.kept.is_some() => return Ok(Flow::Break),
            Node::Continue if f.loops > 0 => return Ok(Flow::Continue),
            _ => return Err(MaliError::ControlFlow),
        };
        if let Some(out) = walk_instr(f, m, id, vals, locals, prec, top, lp)? {
            vals[id.0 as usize] = out;
        }
    }
    Ok(Flow::Next)
}
