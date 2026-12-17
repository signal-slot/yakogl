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
//! Phis split from their operations, invariant values, liveness and
//! overwritten stores.

use super::*;

/// `opt_split_alu_of_phi` (nir_opt_if.c) on kept loop `s` at its latch:
/// an integer `iadd` in the header of a 32-bit phi and a constant, whose
/// value on entry folds, becomes a phi of its own: that constant from the
/// pre-header, and the `iadd` of the phi's latch value at the end of the
/// latch. Every reader of the header's `iadd` reads the new phi, which
/// stands after the header's phis. The `while (i++ < n)` counter
/// (deqp_vsloop3_wh_uni_function_call_inout: `IADD_IMM.i32.reconverge r3,
/// 0x0, #0x1` in the pre-header, `IADD_IMM.i32 r3, r5, #0x1` and `MOV.i32
/// r2, r5^` in the latch). The pass counter's own step is not split (Mesa
/// has no pass counter); a compare, a conversion or a `mov` never is.
///
/// Mesa splits nothing when the continue block, our `latch`, holds no work
/// (`nir_block_contains_work`: only `vec`s and `mov`s, nir_opt_if.c:400-405,
/// so as not to fight `opt_loop_peel_initial_break`): the `res = res.yzwx`
/// body (deqp_loops2_vs_wh_dyn_unconditional_continue, the first loop of
/// deqp_vsloop3_wh_dyn_sequence) and a `do_while`'s empty block after its
/// test (deqp_vsloop3_do_dyn_function_call_inout). The inlined `inout`
/// call's work is its parameter's `f2f32` (the highp parameter, before
/// nir_opt_algebraic folds `f2f16(f2f32(x))`). A loop with a `continue`
/// (a header of more than two predecessors) is never split: the caller
/// passes only the jump-free kept loop.
pub(super) fn vs_split_alu_of_phi(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    latch: u8,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    nested: bool,
) -> Result<(), MaliError> {
    /* a loop of a nested kept pair ([`walk`]'s `outer_kept`) stepping its
     * counter in the header (`while (i++ < n)`): Mesa's step and copies
     * there are of another form (deqp_loops2_vs_wh_uni_nested: `ICMP_OR
     * .s32.ge.m1 r3, r2, u5.w1` then `IADD_IMM.i32 r2, r2^, #0x1` before
     * the `BRANCHZ`, the other pair copied around the inner loop in
     * deqp_loops2_vs_wh_dyn_nested), no reference of ours yet */
    if nested
        && (s.first..vs.n).any(|j| {
            vs.block[j] == s.header
                && matches!(vs.nodes[j], NirNode { kind: Kind::Alu(Alu::Iadd), src: [Val::Lane(p, 0), Val::Const(_), _], .. }
                    if s.phis[..s.nphi].iter().any(|q| q.0 == p && q.2 & VS_PAIR == 0))
        })
    {
        return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
    }
    let work = (s.first..vs.n).any(|j| {
        vs.block[j] == latch
            && !matches!(vs.nodes[j].kind, Kind::Phi | Kind::Alu(Alu::Vec2))
            && Val::Lane(j as u16, 0) != s.next
    });
    if !work {
        return Ok(());
    }
    let phi_of = |vs: &Nir<'_>, v: Val| -> Option<u16> {
        let Val::Lane(n, 0) = v else { return None };
        s.phis[..s.nphi]
            .iter()
            .find(|p| p.0 == n && p.2 & VS_PAIR == 0)
            .map(|p| p.0)
            .filter(|&n| vs.nodes[n as usize].bits == 32 && vs.nodes[n as usize].width == 1)
    };
    let mut k = 0;
    while k < vs.len {
        let id = vs.order[k];
        k += 1;
        if usize::from(id) < s.first || vs.block[id as usize] != s.header || Val::Lane(id, 0) == s.next {
            continue;
        }
        let nd = vs.nodes[id as usize];
        let NirNode { kind: Kind::Alu(Alu::Iadd), src: [a, b, _], bits: 32, width: 1 } = nd else { continue };
        let (Some(p), Val::Const(c)) = (phi_of(vs, a), b) else { continue };
        let Val::Const(init) = vs.nodes[p as usize].src[0] else { continue };
        let latch_v = vs.nodes[p as usize].src[1];
        let prev = Val::Const(init.wrapping_add(c));
        /* the copy at the end of the latch, then the phi after the header's */
        let copy =
            vs.push_node(NirNode { kind: Kind::Alu(Alu::Iadd), src: [latch_v, b, Val::Undef], bits: 32, width: 1 })?;
        let last_phi = (0..vs.len)
            .filter(|&j| {
                vs.block[vs.order[j] as usize] == s.header && matches!(vs.nodes[vs.order[j] as usize].kind, Kind::Phi)
            })
            .max()
            .ok_or(MaliError::Defect(Defect::IrIndex))?;
        let np = vs.insert_before(
            last_phi + 1,
            NirNode { kind: Kind::Phi, src: [prev, Val::Lane(copy, 0), Val::Undef], bits: 32, width: 1 },
        )?;
        vs.block[np as usize] = s.header;
        if last_phi + 1 < k {
            k += 1;
        }
        /* the body's places move one on */
        for q in s.pair_at[..s.npair].iter_mut().filter(|q| q.1 != u16::MAX && usize::from(q.1) > last_phi) {
            q.1 += 1;
        }
        /* `nir_def_replace`: every reader of the `iadd` reads the phi */
        let (from, to) = (Val::Lane(id, 0), Val::Lane(np, 0));
        for j in 0..vs.n {
            if j == usize::from(np) {
                continue;
            }
            for x in vs.nodes[j].src.iter_mut() {
                if *x == from {
                    *x = to;
                }
            }
        }
        for l in locals.iter_mut().chain(s.brk_locals.iter_mut()) {
            for x in l.iter_mut() {
                if *x == from {
                    *x = to;
                }
            }
        }
    }
    Ok(())
}

/// The IR values an invariant output reads, one flag per value: glsl's
/// `propagate_invariance` makes every variable an invariant output's
/// assignment reads invariant too, and glsl_to_nir makes the assignments
/// to them exact. A local read is every store to it. The pragma's
/// outputs are refused before this matters ([`build`]). A matrix
/// product's term ([`is_mat_product_term`]) is not exact: Mesa splits the
/// product out of the assignment into `ir_var_temporary` columns
/// (lower_mat_op_to_vec.cpp) after the last `propagate_invariance`
/// (glsl_parser_extras.cpp:2291-2318), and glsl_to_nir builds exact only an
/// assignment to an invariant or precise variable (glsl_to_nir.cpp:1899):
/// the zero term of `u_mat * vec4(p.xyz, 0.0)` folds away
/// (deqp_foldvs_exact_fmazero). What the term reads stays marked.
pub(super) fn invariant_values<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s mut [bool], MaliError> {
    let marks = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let IrOp::StoreOutput { slot, .. } = op {
            marks[i] = m.outputs.iter().any(|o| o.is_invariant() && o.slot() == *slot);
        }
    }
    loop {
        let mut changed = false;
        for i in (0..m.instrs.len()).rev() {
            if !marks[i] {
                continue;
            }
            let op = &m.instrs[i];
            let mut mark = |v: ValueId| {
                if let Some(x) = marks.get_mut(v.0 as usize).filter(|x| !**x) {
                    *x = true;
                    changed = true;
                }
            };
            op.for_each_src(|s| mark(s.val));
            if let IrOp::LoadLocal { local, .. } = *op {
                for (j, o) in m.instrs.iter().enumerate() {
                    if matches!(*o, IrOp::StoreLocal { local: l, .. } if l == local) {
                        mark(ValueId(j as u32));
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (i, x) in marks.iter_mut().enumerate() {
        if *x && is_mat_product_term(m, ValueId(i as u32)) {
            *x = false;
        }
    }
    Ok(marks)
}

/// The IR instructions of vertex module `m` Mesa's `nir_opt_dce` keeps,
/// one flag per value: the output stores and the `if` conditions (a loop's
/// head test among them), and to a fixed point what they read, through
/// values and locals ([`super::super::mark_reads`]), as the fragment walk's
/// `nir_fs::ir_live`. A store to a local that a later store overwrites
/// whole before any read ([`overwritten_stores`]) reads nothing: Mesa's
/// `nir_lower_vars_to_ssa` leaves it no use, and `nir_opt_dce` drops it and
/// what only it reads (deqp_constrnd_atan_zero_lanes_vs: `vec4 b =
/// acos(atan(v_color)); b = ...;`). What this drops no output depends on.
pub(super) fn vs_ir_live<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], MaliError> {
    let oom = |_| MaliError::OutOfScratch;
    let live = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    let live_local = scratch.alloc_filled(m.locals.len(), false).map_err(oom)?;
    let overwritten = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    overwritten_stores(m, m.nodes_of(m.body), scratch, overwritten)?;
    /* and, to a fixed point, a whole store of a local among `main`'s own
     * statements that a later one replaces before a live value loads it
     * (nir_fs.rs `replaced_stores`, the fragment walk's rule): a load only
     * a replaced store read is no read (deqp_kfold_k2_neglit_expr_vs:
     * `v_color = vec4(c, ..) - ..; v_color = v_color; v_color = vec4(d,
     * e, b, d);`, where Mesa's program loads `c` for the later `a = c`
     * alone, after `d`) */
    let pending = scratch.alloc_filled(m.locals.len(), None::<u32>).map_err(oom)?;
    for _ in 0..=m.instrs.len() {
        for (l, op) in live.iter_mut().zip(m.instrs) {
            *l = matches!(op, IrOp::StoreOutput { .. } | IrOp::Discard);
        }
        for n in m.nodes {
            if let IrNode::If { cond, .. } = n {
                if let Some(l) = live.get_mut(cond.val.0 as usize) {
                    *l = true;
                }
            }
        }
        live_local.fill(false);
        super::super::mark_reads(m, live, live_local, |i| overwritten[i]);
        /* an overwritten store is marked with its local's other stores, and
         * read nothing (the `folded` closure above): it is no store at all */
        for (l, o) in live.iter_mut().zip(overwritten.iter()) {
            *l &= !*o;
        }
        if !super::super::nir_fs::replaced_stores(m, live, pending, overwritten) {
            break;
        }
    }
    Ok(live)
}

/// Marks in `overwritten` each store of node list `nodes` that a later
/// store of the same list replaces whole (no index, every lane of a local
/// that is no array) before anything reads that local. `pending` holds,
/// per local, the last such store of the list not read since; each list
/// has its own, from `scratch`. A read
/// anywhere in a nested `if` or loop, and any jump, ends every pending
/// store; a store in a nested `if` or loop ends none (it may not run) and
/// replaces none. Each nested list is scanned on its own.
pub(in super::super) fn overwritten_stores(
    m: &Module<'_>,
    nodes: &[IrNode],
    scratch: &Arena<'_>,
    overwritten: &mut [bool],
) -> Result<(), MaliError> {
    let pending = scratch.alloc_filled(m.locals.len(), None::<u32>).map_err(|_| MaliError::OutOfScratch)?;
    for n in nodes {
        match *n {
            IrNode::Instr(id) => match m.instr(id) {
                Some(&IrOp::LoadLocal { local, .. }) => {
                    if let Some(p) = pending.get_mut(local.0 as usize) {
                        *p = None;
                    }
                }
                Some(&IrOp::StoreLocal { local, index, write_mask, .. }) => {
                    let whole = m.locals.get(local.0 as usize).is_some_and(|d| {
                        let all = (1u8 << d.ty.comps.min(4)) - 1;
                        index.is_none() && d.array_len == 1 && write_mask & all == all
                    });
                    if let Some(p) = pending.get_mut(local.0 as usize) {
                        if let (true, Some(s)) = (whole, *p) {
                            if let Some(o) = overwritten.get_mut(s as usize) {
                                *o = true;
                            }
                        }
                        *p = if whole { Some(id.0) } else { None };
                    }
                }
                _ => {}
            },
            IrNode::If { then_, else_, .. } => {
                for r in [then_, else_] {
                    overwritten_stores(m, m.nodes_of(r), scratch, overwritten)?;
                    end_read_locals(m, m.nodes_of(r), pending);
                }
            }
            IrNode::Loop { body, .. } => {
                overwritten_stores(m, m.nodes_of(body), scratch, overwritten)?;
                end_read_locals(m, m.nodes_of(body), pending);
            }
            IrNode::Break | IrNode::Continue | IrNode::Return => pending.fill(None),
        }
    }
    Ok(())
}

/// Ends the pending store ([`overwritten_stores`]) of each local that node
/// list `nodes` reads anywhere, and every one when it holds a jump.
pub(super) fn end_read_locals(m: &Module<'_>, nodes: &[IrNode], pending: &mut [Option<u32>]) {
    for n in nodes {
        match *n {
            IrNode::Instr(id) => {
                if let Some(&IrOp::LoadLocal { local, .. }) = m.instr(id) {
                    if let Some(p) = pending.get_mut(local.0 as usize) {
                        *p = None;
                    }
                }
            }
            IrNode::If { then_, else_, .. } => {
                end_read_locals(m, m.nodes_of(then_), pending);
                end_read_locals(m, m.nodes_of(else_), pending);
            }
            IrNode::Loop { body, .. } => end_read_locals(m, m.nodes_of(body), pending),
            IrNode::Break | IrNode::Continue | IrNode::Return => pending.fill(None),
        }
    }
}
