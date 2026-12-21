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
//! The vertex walk ([`walk`]): the front end's IR in order, each
//! instruction's lanes made as NIR.

use super::*;

/// Every store to an invariant output (`invariant`; to a non-invariant one
/// when false) is a copy: an attribute, a uniform or a constant, read
/// directly or through locals stored the same way (no ALU operation, no
/// look-up, no indexed read).
pub(super) fn output_copies(m: &Module<'_>, invariant: bool) -> bool {
    fn copy(m: &Module<'_>, v: ValueId, depth: u8) -> bool {
        match m.def(v) {
            Some(IrOp::LoadInput { .. } | IrOp::LoadUniform { .. } | IrOp::ConstF32(_)) => true,
            Some(IrOp::LoadLocal { local, index: None, .. }) if depth < 8 => m.instrs.iter().all(|op| match op {
                IrOp::StoreLocal { local: l, index, src, .. } if l == local => {
                    index.is_none() && copy(m, src.val, depth + 1)
                }
                _ => true,
            }),
            _ => false,
        }
    }
    m.instrs.iter().all(|op| match op {
        IrOp::StoreOutput { slot, src }
            if m.outputs.iter().any(|o| o.is_invariant() == invariant && o.slot() == *slot) =>
        {
            copy(m, src.val, 0)
        }
        _ => true,
    })
}

/// The front end's lanes of every IR value, as [`Val`]s. The values' table
/// is in the scratch arena: at [`MAX_VALUES`] it is too large for a
/// compiling thread's stack.
pub(super) struct Walk<'s> {
    pub(super) vals: &'s mut [[Val; 4]],
    /// Every local's lanes, in the scratch arena too: at [`MAX_LOCALS`]
    /// the table is 16 KiB.
    pub(super) locals: &'s mut [[Val; 4]; MAX_LOCALS],
}

pub(super) fn lane(w: &Walk<'_>, s: ir::Src, i: usize) -> Val {
    w.vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[i] as usize & 3])
}

/// The vertex walk of [`build`]; `numbering` models Mesa's IR where it
/// numbers the attribute locations ([`Nir::numbering_walk`]); without `pair` a kept-flat constant lane
/// beside an interpolated lane is not refused ([`build`] asks whether that
/// pair is a shader's only refusal).
pub(super) fn walk<'s>(
    m: &Module<'_>,
    scratch: &Arena<'s>,
    reads: Option<&[(u8, u8)]>,
    moved: &[super::super::motion::Moved],
    fp16: &dyn Fn(&str) -> bool,
    numbering: bool,
    pair: bool,
) -> Result<Nir<'s>, MaliError> {
    if m.instrs.len() > MAX_VALUES {
        return Err(MaliError::TooManyValues);
    }
    if m.locals.len() > MAX_LOCALS {
        return Err(MaliError::TooManyLocals);
    }
    let mut vs = Nir::new(scratch)?;
    /* a vertex walk's expression products, by their roots ([`Nir::exprs`]) */
    vs.exprs = scratch.alloc_filled(MAX_NODES, ExprRec::NONE).map_err(|_| MaliError::OutOfScratch)?;
    vs.numbering_walk = numbering;
    let vals = scratch.alloc_filled(MAX_VALUES, [Val::Undef; 4]).map_err(|_| MaliError::OutOfScratch)?;
    let w = &mut Walk { vals, locals: super::super::nir_fs::local_table(scratch)? };
    let mut position: Option<[Val; 4]> = None;
    let mut point_size: Option<Val> = None;
    let mut varyings: [Option<[Val; 4]>; MAX_VARYINGS] = [None; MAX_VARYINGS];
    /* (in the scratch arena: 4 states of 17 kB would put the frame over clippy's
     * stack threshold) a flattened `if` ([`vs_steps`]): its condition, the state before it
     * and its then side's; `phis`, the varying lanes it wrote ([`vs_join`]) */
    let ifs = scratch.alloc_filled(VS_IF_DEPTH, None::<VsIf>).map_err(|_| MaliError::OutOfScratch)?;
    /* the else side's state as an `if` is joined ([`vs_join`]), in the
     * arena for the same reason */
    let join = &mut scratch.alloc_filled(1, None::<VsState>).map_err(|_| MaliError::OutOfScratch)?[0];
    let mut nifs = 0usize;
    let mut phis = 0u64;
    /* the constant lanes of a mediump vector stored beside computed ones,
     * which the vertex shader stores (the `StoreOutput` arm below) */
    let mut kept = 0u64;
    /* those beside fp16 uniform sums alone: flat ([`uniform_sum16`]) */
    let mut kept_uniform = 0u64;
    let mut joined = false;
    /* the selects of an `if` under another kept `if`, as node ranges, and
     * the `if`'s [`VsIf::begin`]. Where the `if` around leaves a lane the
     * nested one sets as it was, the join collapses the pair as Mesa does
     * (deqp_ctrlres_vs_nested_bool's `LSHIFT_AND.i32`, [`vs_collapse`]).
     * Mesa flattens any other pair with words no reference of this walk
     * draws (deqp_ctrlflow_vs_elseif's paired `FCMP_OR.v2f16`), so a shader
     * whose output reads one of these selects is refused. Where every one
     * is dead (the nested `if` writes values a later store overwrites,
     * which `nir_opt_dce` removes with its selects) the shader is the one
     * without them: deqp_ctrlres_vs_nested_long, CT-4 of
     * mali-ctrlres-lowering.md */
    let mut nested: [VsSels; 8] = [(0, 0, 0); 8];
    let mut nnested = 0usize;
    /* the joins that collapsed such a pair as Mesa does ([`vs_collapse`]) */
    let mut collapsed = VsCollapsed::NONE;
    /* where Mesa's link resolves each lane (`nir_scalar_resolved`, through
     * `mov` and `vec`): 0 a scalar of its own (the lane's value names it),
     * or 1 + 4 * value + lane, a component of the vector operation `value`
     * ([`vec_origins`]); per IR value, per local and per varying lane */
    let origins = scratch.alloc_filled(MAX_VALUES, [0u16; 4]).map_err(|_| MaliError::OutOfScratch)?;
    let mut local_origins = [[0u16; 4]; MAX_LOCALS];
    let mut varying_origins = [[0u16; 4]; MAX_VARYINGS];
    /* the origins at an `if` the walk folds (`nir_opt_dead_cf`), per depth:
     * before it (`2 * depth`) and after its then side (`2 * depth + 1`), so
     * that the side the fold drops leaves no origin of its own stores
     * (random.all_features.vertex.88: `v_color`'s lanes stayed keyed to the
     * dropped side's `log(log(d + ..))`, uniforms alone, which made its
     * constant lanes flat beside `-m`; Mesa's are interpolated,
     * deqp_varyconst_allfeat_vs_88). A kept `if` is not looked at here. In
     * the arena, for the frame size reason of `ifs`. `folded_else`: the
     * folded `if` at that depth has an else side (its `Step::Else` came) */
    let mut folded_else = [false; VS_IF_DEPTH];
    let folded_origins = scratch
        .alloc_filled(2 * VS_IF_DEPTH, ([[0u16; 4]; MAX_LOCALS], [[0u16; 4]; MAX_VARYINGS]))
        .map_err(|_| MaliError::OutOfScratch)?;
    /* the loop being walked ([`Step::LoopBegin`]) */
    let mut lp = VsLoop::None;
    /* the loops around it, innermost last (a nested counted loop,
     * [`vs_loop_shape`]) */
    let mut outer = [VsLoop::None; 4];
    let mut nouter = 0;
    let mut kept_loop: Option<KeptLoop<'_>> = None;
    /* the kept loop around `kept_loop`: a kept loop in a kept loop, each
     * with no jumps (deqp_loops2_vs_for_uni_nested) */
    let mut outer_kept: Option<KeptLoop<'_>> = None;
    /* a kept loop in `outer_kept` was walked: the outer one is of a pair */
    let mut nested_seen = false;
    /* the body of the kept loop with no jumps being walked */
    let mut kept_body: Option<ir::Range> = None;
    /* the kept loop is one with jumps ([`Kj`]) */
    let mut kj: Option<Kj> = None;
    /* the kept loop (the outer one of a nest) is a `do .. while` whose
     * test is at the bottom of its body ([`vs_dw_nest_kept`]) */
    let mut dw_outer = false;
    /* the 16-bit pair phis of the outer loops of kept nests, each with its
     * loop ([`vs_shrink_pair_phis`]) */
    let mut nest_pairs = [(0u16, 0u8); 2 * VS_PAIR_LOCALS];
    let mut nnest_pairs = 0;
    /* the outer loop of the kept nest being walked stores a float local in
     * its own body besides the inner loop (the `nested_tricky_dataflow`
     * shapes) */
    let mut nest_stores = false;
    /* the product of compare results the walk is in ([`vs_chain_step`]) */
    /* in the scratch arena: a chain holds a factor's condition for each of
     * up to MAX_MASK_CHAIN (192) statements, too large for the stack */
    let mask_chains: &mut [MaskChain; MAX_MASK_CHAINS] = scratch
        .alloc_filled(MAX_MASK_CHAINS, MaskChain::NONE)
        .map_err(|_| MaliError::OutOfScratch)?
        .try_into()
        .map_err(|_| MaliError::Defect(Defect::IrIndex))?;
    /* a guarded unroll ([`VsLadder`]), and each node's IR instruction and
     * pass in it (the front end's count of vector operations,
     * [`vs_ladder_flatten`]) */
    let mut ladder: Option<VsLadder<'_>> = None;
    let mut laddered = false;
    /* the array a ladder reads is of `float`s ([`vs_ladder_flatten`]) */
    let mut ladder_scalar = false;
    let group_of = scratch.alloc_filled(MAX_NODES, u16::MAX).map_err(|_| MaliError::OutOfScratch)?;
    let pass_of = scratch.alloc_filled(MAX_NODES, 0u8).map_err(|_| MaliError::OutOfScratch)?;
    let steps = vs_steps(m, scratch)?;
    vs_ir_dead(m, steps, scratch, vs.ir_dead)?;
    let exact_values = invariant_values(m, scratch)?;
    vs.medium_build = alu_sized::vs_medium_tree(m);
    vs.chain16 = vs_chain16_ok(m);
    vs.chain16v = vs_vchain16_ok(m);
    let live = vs_ir_live(m, scratch)?;
    let mut k = 0;
    while k < steps.len() {
        let step = steps[k];
        k += 1;
        if let Some(ld) = ladder.as_mut() {
            if let Some(id) = ld.last.take() {
                for n in ld.marked..vs.n {
                    group_of[n] = id;
                    pass_of[n] = ld.pass as u8;
                }
            }
            ld.marked = vs.n;
            if let Step::Instr(id) = step {
                ld.last = Some(id.0 as u16);
            }
        }
        let id = match step {
            Step::Instr(id) => {
                vs.exact_build = exact_values.get(id.0 as usize).copied().unwrap_or(false);
                vs.exact_medium = vs.exact_build && m.prec_of(ValueId(id.0)) == Prec::Medium;
                vs.medium_value = alu_sized::vs_medium_value(m, id);
                /* a store after an exit test of a kept loop with jumps:
                 * the test is built first ([`vs_kj_flush`]) */
                /* (one of a local read nowhere after the loop, before
                 * the next exit test: Mesa merges the two tests,
                 * [`vs_dwexits_defer`]) */
                if let (Some(j), Some(s), Some(&IrOp::StoreLocal { local, .. })) =
                    (kj.as_mut(), kept_loop.as_mut(), m.instr(id))
                {
                    if j.nframes > 0 || !super::kept_dwexits::vs_dwexits_defer(m, steps, k, j.end, local.0 as usize) {
                        vs_kj_flush(&mut vs, s, j)?;
                    }
                }
                id
            }
            Step::Refuse(e) => return Err(e),
            /* a counted loop (its head test folds on the counter's
             * constants) is unrolled, pass after pass, as `simple_unroll`
             * does (nir_opt_loop_unroll.c:105; gm2_intloop_const_vs); one
             * whose test reads a run-time value is kept ([`vs_kept_begin`];
             * gm2_cf_loop_uni_vs) */
            Step::LoopBegin(body, end) => {
                let Some(head) = m.nodes_of(body).iter().find_map(|n| match *n {
                    IrNode::If { cond, .. } => Some(cond),
                    _ => None,
                }) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                /* a mediump loop reading a uniform array by its counter
                 * under a run-time bound: unrolled behind its guards
                 * ([`VsLadder`]) */
                if let (VsLoop::None, None, false, Some(trips)) = (
                    lp,
                    kept_loop.as_ref(),
                    super::super::nir_fs::ir_folds(m, head.val, w.locals, 0),
                    super::super::nir_fs::uniform_read_trips(m, m.nodes_of(body)),
                ) {
                    if !vs_ladder_medium(m, m.nodes_of(body)) {
                        return Err(MaliError::LoopVertex);
                    }
                    let nl = m.locals.len().max(1);
                    let rows = scratch
                        .alloc_filled((trips as usize + 1) * nl, [Val::Undef; 4])
                        .map_err(|_| MaliError::OutOfScratch)?;
                    ladder = Some(VsLadder {
                        trips,
                        pass: 0,
                        frames: [(Val::Undef, 0, 0); super::super::nir_fs::MAX_UNROLL_ITERATIONS + 1],
                        nframes: 0,
                        rows,
                        nl,
                        last: None,
                        marked: vs.n,
                    });
                    laddered = true;
                    ladder_scalar = vs_ladder_scalar(m, m.nodes_of(body));
                    lp = VsLoop::Unroll { end: end as usize, pass: 0, first: vs.n, guess: None };
                    continue;
                }
                let guess = super::super::nir_fs::guessed_trips(m, m.nodes_of(body));
                let mut counted = super::super::nir_fs::ir_folds(m, head.val, w.locals, 0) || guess.is_some();
                let mut past_limit = false;
                /* a counted loop past `max_unroll_iterations` passes, its
                 * carried mediump vector in 16-bit pairs: Mesa keeps it
                 * (nir_opt_loop_unroll.c:1112-1150), the bound a pushed
                 * word (deqp_loops2_vs_do_con_101_iterations: `ICMP_OR.s32
                 * .ge.m1 r1, r2, u5.w1, 0x0` of the 101) */
                if counted && guess.is_none() && matches!(lp, VsLoop::None) {
                    let init = |l: ir::LocalId, _float: bool| match w.locals.get(l.0 as usize).map(|v| v[0]) {
                        Some(Val::Const(bits)) => Some(bits),
                        _ => None,
                    };
                    let entries = crate::shaderc::online::loop_count::constant_loop_entries(m, body, &init);
                    if entries.is_some_and(|e| e as usize > super::super::nir_fs::MAX_UNROLL_ITERATIONS + 1) {
                        counted = false;
                        past_limit = true;
                        /* the do-while Mesa makes of it, its first test
                         * folded (the fragment walk's `rotated_loop`): the
                         * body after the head test first, then the steps
                         * before it and the test, on the stepped counter
                         * (deqp_shapes loops_vs_for_constant, `for (i = 0;
                         * i < 101; i++)`: Mesa's words those of
                         * deqp_loops2_vs_do_con_101_iterations). Taken for
                         * a body of instructions alone, where Mesa peels
                         * the first test ([`super::super::nir_fs::peels_initial_break`]):
                         * a body that only moves lanes keeps its test at
                         * the top (`while (i++ < 101) res = res.yzwx;`,
                         * the exit taking the header's values), and one
                         * whose steps before the test store a local (that
                         * `i++`) and is peeled has no reference: the
                         * rotation drops those steps' first pass */
                        let end = end as usize;
                        let nodes = m.nodes_of(body);
                        let at = nodes.iter().position(|n| matches!(n, IrNode::If { .. }));
                        let h = (k..end).find(|&j| matches!(steps[j], Step::Head(_)));
                        if let (Some(h), Some(at)) = (
                            h.filter(|&h| {
                                (k..end).all(|j| j == h || matches!(steps[j], Step::Instr(_))) && h + 1 < end
                            }),
                            at,
                        ) {
                            match super::super::nir_fs::peels_initial_break(m, &nodes[..at], &nodes[at + 1..]) {
                                Some(true) => steps[k..end].rotate_left(h - k + 1),
                                Some(false) => {}
                                None => return Err(MaliError::LoopVertex),
                            }
                        }
                    }
                }
                /* a kept loop in a kept loop, neither with jumps, the
                 * outer's head test taken: the outer's state set aside
                 * until the inner one ends */
                if matches!(lp, VsLoop::Kept)
                    && !counted
                    && kj.is_none()
                    && outer_kept.is_none()
                    && kept_loop.as_ref().is_some_and(|s| s.next != Val::Undef || dw_outer)
                {
                    /* the outer body storing a float local besides the
                     * inner loop (deqp_loops2_vs_for_uni_nested_tricky_dataflow_1's
                     * `res = coords;`, _2's `res = coords.wxyz; .. coords =
                     * res;`): Mesa narrows the stored vector once before the
                     * outer loop ([`vs_kept_begin`]'s CSE), carries one phi
                     * per pair of equal values ([`vs_merge_pair_phis`]) and
                     * only the halves read past the loop
                     * ([`vs_shrink_pair_phis`]); tests/mali_vsloop_tricky.rs.
                     * In a `do .. while` nest ([`vs_dw_nest_kept`]) it
                     * compiles too (tests/mali_vsloop_dwnest.rs) */
                    nest_stores = !dw_outer
                        && kept_body.is_some_and(|b| {
                            m.nodes_of(b).iter().any(|nd| match *nd {
                                IrNode::Instr(id) => matches!(m.instr(id),
                                Some(IrOp::StoreLocal { local, .. })
                                    if m.locals.get(local.0 as usize).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32)),
                                _ => false,
                            })
                        });
                    outer_kept = kept_loop.take();
                    nested_seen = true;
                    vs_kept_begin(&mut vs, scratch, m, body, w.locals, false, &mut kept_loop)?;
                    continue;
                }
                /* a loop in a loop: both unrolled, or no reference */
                if !matches!(lp, VsLoop::None) {
                    if matches!(lp, VsLoop::Kept) || !counted || nouter == outer.len() {
                        return Err(MaliError::LoopVertex);
                    }
                    outer[nouter] = lp;
                    nouter += 1;
                }
                lp = if counted {
                    VsLoop::Unroll { end: end as usize, pass: 0, first: vs.n, guess }
                } else {
                    vs_kept_begin(&mut vs, scratch, m, body, w.locals, false, &mut kept_loop)?;
                    kept_body = Some(body);
                    /* a counted loop kept past the limit with no fp16 pair
                     * carried (a highp one) has no vertex reference
                     * (mali_int_loops.rs `a_counted_loop_of_33_passes_stays_refused`) */
                    if past_limit && kept_loop.as_ref().is_some_and(|s| s.npair == 0) {
                        return Err(MaliError::LoopVertex);
                    }
                    VsLoop::Kept
                };
                continue;
            }
            Step::Head(src) => {
                /* a kept loop's 16-bit test is taken as it is ([`vs_kept_head`]) */
                let mut c = match (lp, lane(w, src, 0)) {
                    (VsLoop::Kept, c) if vs_is_mask16(&vs, c) => c,
                    (_, c) => vs_widen(&mut vs, c)?,
                };
                if let (VsLoop::Unroll { guess: Some(trips), .. }, false, Some(&IrOp::Alu(AluOp::Ilt, [a, _, _]))) =
                    (lp, matches!(c, Val::Const(_)), m.def(src.val))
                {
                    if let Val::Const(i) = lane(w, a, 0) {
                        c = Val::Const(if (i as i32) < trips as i32 { u32::MAX } else { 0 });
                    }
                }
                if let (Some(ld), VsLoop::Unroll { end, .. }) = (ladder.as_mut(), lp) {
                    let p = ld.pass;
                    ld.pass += 1;
                    /* past the pass after the array's end: the `if`s
                     * close, innermost first, and the loop is left */
                    if p > ld.trips {
                        vs_ladder_close(m, &mut vs, ld, w.locals, group_of, pass_of)?;
                        ladder = None;
                        lp = VsLoop::None;
                        k = end + 1;
                        continue;
                    }
                    if !vs_is_icmp32(&vs, c) || ld.nframes == ld.frames.len() {
                        return Err(MaliError::LoopVertex);
                    }
                    let nl = ld.nl;
                    let i = ld.nframes;
                    ld.rows[i * nl..(i + 1) * nl].copy_from_slice(&w.locals[..nl]);
                    let before = vs.cur;
                    let then_first = vs.new_block(before)?;
                    vs.cur = then_first;
                    ld.frames[i] = (c, before, then_first);
                    ld.nframes += 1;
                    continue;
                }
                match (lp, kept_loop.as_mut()) {
                    /* the counter's test, folded: past the last pass the
                     * loop is left, the rest of that pass dead */
                    (VsLoop::Unroll { end, first, .. }, _) if c == Val::Const(0) => {
                        if vs.n - first
                            > super::super::nir_fs::LOOP_UNROLL_LIMIT * super::super::nir_fs::MAX_UNROLL_ITERATIONS
                        {
                            return Err(MaliError::LoopVertex);
                        }
                        lp = VsLoop::None;
                        if nouter > 0 {
                            nouter -= 1;
                            lp = outer[nouter];
                        }
                        k = end + 1;
                    }
                    (VsLoop::Unroll { .. }, _) if matches!(c, Val::Const(_)) => {}
                    (VsLoop::Kept, Some(s)) if s.next == Val::Undef => vs_kept_head(&mut vs, s, c, w.locals)?,
                    /* a test that does not fold in a pass of an unrolled
                     * loop (`complex_unroll`) has no vertex reference */
                    _ => return Err(MaliError::LoopVertex),
                }
                continue;
            }
            /* a `do .. while` around jump-free kept loops, its trailing
             * exit test its only jump: a kept loop whose test is taken at
             * the bottom ([`vs_dw_nest_kept`]; deqp_loops2_vs_do_uni_nested) */
            Step::JLoop(end, body)
                if matches!(lp, VsLoop::None)
                    && kept_loop.is_none()
                    && vs_dw_nest_kept(m, steps, k, end as usize, body, w.locals) =>
            {
                vs_kept_begin(&mut vs, scratch, m, body, w.locals, false, &mut kept_loop)?;
                kept_body = Some(body);
                dw_outer = true;
                lp = VsLoop::Kept;
                continue;
            }
            /* a loop unrolled with its jumps ([`vs_put_jloop`]): pass after
             * pass, each jump's condition folded, until a `break` leaves it */
            /* one whose first jump no pass folds is a loop Mesa keeps
             * ([`vs_jloop_kept`], [`Kj`]; plan #402 lower-vsloop2) */
            /* (or a `do .. while` whose first jump holds in the first pass
             * and whose bottom test no pass folds, [`vs_dwexits_kept`]) */
            Step::JLoop(end, body)
                if matches!(lp, VsLoop::None)
                    && (vs_jloop_kept(m, steps, k, body, w.locals)
                        || super::kept_dwexits::vs_dwexits_kept(m, steps, k, end as usize, body, w.locals)) =>
            {
                vs_kept_begin(&mut vs, scratch, m, body, w.locals, true, &mut kept_loop)?;
                lp = VsLoop::Kept;
                let nl = m.locals.len().max(1);
                kj = Some(Kj {
                    end: end as usize,
                    frames: [None; KJ_FRAMES],
                    nframes: 0,
                    pend: [(Val::Undef, false, Val::Undef); 3],
                    npend: 0,
                    pend_len: 0,
                    rows: scratch
                        .alloc_filled((super::kept_dwexits::DW_ROW + 1) * nl, [Val::Undef; 4])
                        .map_err(|_| MaliError::OutOfScratch)?,
                    nl,
                });
                continue;
            }
            Step::JLoop(end, _) => {
                if !matches!(lp, VsLoop::None) {
                    if matches!(lp, VsLoop::Kept) || nouter == outer.len() {
                        return Err(MaliError::LoopVertex);
                    }
                    outer[nouter] = lp;
                    nouter += 1;
                }
                lp = VsLoop::Unroll { end: end as usize, pass: 0, first: vs.n, guess: None };
                continue;
            }
            /* the bottom test of a `do .. while` kept around kept loops
             * (`if (c) {} else break;`, [`vs_dw_nest_kept`]): the head test
             * of [`vs_kept_head`], where it stands; its `break` skipped */
            Step::JIf(src, at) if dw_outer && outer_kept.is_none() && kj.is_none() && matches!(lp, VsLoop::Kept) => {
                let Some(&Step::JElse(x)) = (at as usize).checked_sub(1).and_then(|i| steps.get(i)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let c = match lane(w, src, 0) {
                    c if vs_is_mask16(&vs, c) => c,
                    c => vs_widen(&mut vs, c)?,
                };
                match kept_loop.as_mut() {
                    Some(s) if s.next == Val::Undef => vs_kept_head(&mut vs, s, c, w.locals)?,
                    _ => return Err(MaliError::LoopVertex),
                }
                k = x as usize;
                continue;
            }
            /* in a kept loop: an exit test, or a `continue`'s `if`
             * ([`KjFrame`]) */
            Step::JIf(src, at) if kj.is_some() => {
                let (Some(j), Some(s)) = (kj.as_mut(), kept_loop.as_mut()) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let at = at as usize;
                let Some(&Step::JElse(x)) = at.checked_sub(1).and_then(|i| steps.get(i)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let x = x as usize;
                let c = lane(w, src, 0);
                let end_of_loop = j.end;
                /* `if (c) {} else break;` (the loop goes on with `c`) and
                 * `if (c) break;` */
                let exit = if at - 1 == k && x == at + 1 && matches!(steps[at], Step::Brk) {
                    Some(false)
                } else if at - 1 == k + 1 && x == at && matches!(steps[k], Step::Brk) {
                    Some(true)
                } else {
                    None
                };
                if let Some(on) = exit {
                    if !vs_is_icmp32(&vs, c) {
                        return Err(MaliError::LoopVertex);
                    }
                    k = x;
                    let nl = j.nl;
                    let same = j.npend == 0 || j.row(Kj::PEND) == &w.locals[..nl];
                    let Some(fi) = j.nframes.checked_sub(1) else {
                        /* outside a `continue`'s `if`: one more test of the
                         * exit, as long as nothing was stored since the last */
                        /* or one Mesa merges with it, the locals that
                         * changed read nowhere after the loop
                         * ([`vs_dwexits_merge`]) */
                        let merged = !same
                            && super::kept_dwexits::vs_dwexits_merge(
                                m,
                                steps,
                                k,
                                end_of_loop,
                                j.row(Kj::PEND),
                                &w.locals[..nl],
                            );
                        if !same && !merged {
                            vs_kj_flush(&mut vs, s, j)?;
                        }
                        if j.npend == j.pend.len() || s.next != Val::Undef {
                            return Err(MaliError::LoopVertex);
                        }
                        j.pend((c, on, Val::Undef), vs.len, w.locals);
                        continue;
                    };
                    let unstored = j.row(1 + 2 * fi) == &w.locals[..nl];
                    let (npend, full) = (j.npend, j.npend == j.pend.len());
                    let Some(f) = j.frames[fi].as_mut() else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    let side = usize::from(f.in_then);
                    /* a `break` that opens the else side: `if (!c) { if (d)
                     * break; .. }`, one more test of the exit behind `!c` */
                    if side == 0 && on && fi == 0 && !f.swap && unstored && same && !full && s.next == Val::Undef {
                        let ne = vs_inverse_test(&mut vs, f.cond)?;
                        (f.cond, f.swap) = (ne, true);
                        let len = if npend == 0 { f.len0 } else { vs.len };
                        j.pend((c, on, ne), len, w.locals);
                        continue;
                    }
                    /* a test that ends the side (the `do .. while`'s, which
                     * each `continue` copies) */
                    let last = match side {
                        0 => matches!(steps[k], Step::Cont) || k == end_of_loop,
                        _ => k == f.then.1,
                    };
                    if !last || f.exits[side].is_some() {
                        return Err(MaliError::LoopVertex);
                    }
                    f.exits[side] = Some(if on { c } else { vs_inverse_test(&mut vs, c)? });
                    continue;
                }
                /* `if (c) { .. continue; }`: the else side first */
                if at < k + 2
                    || !matches!(steps[at - 2], Step::Cont)
                    || j.nframes == j.frames.len()
                    || !vs_is_icmp32(&vs, c)
                {
                    return Err(MaliError::LoopVertex);
                }
                j.set_row(1 + 2 * j.nframes, w.locals);
                j.frames[j.nframes] = Some(KjFrame {
                    cond: c,
                    swap: false,
                    in_then: false,
                    then: (k, at - 2),
                    exits: [None; 2],
                    n0: vs.n,
                    len0: vs.len,
                });
                j.nframes += 1;
                k = at;
                continue;
            }
            Step::JElse(_) | Step::Brk if kj.is_some() => return Err(MaliError::LoopVertex),
            /* a `continue` ends the pass: the then side's own, or the
             * body's last statement (what follows it never runs) */
            Step::Cont if kj.is_some() => {
                let Some(j) = kj.as_ref() else { return Err(MaliError::Defect(Defect::IrIndex)) };
                if let Some(f) = j.nframes.checked_sub(1).and_then(|i| j.frames[i].as_ref()) {
                    if f.in_then && k - 1 != f.then.1 {
                        return Err(MaliError::LoopVertex);
                    }
                }
                k = j.end;
                continue;
            }
            Step::LoopEnd(_) if kj.is_some() => {
                let (Some(j), Some(s)) = (kj.as_mut(), kept_loop.as_mut()) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let mut again = false;
                let mut second_exit = false;
                while let Some(fi) = j.nframes.checked_sub(1) {
                    let Some(f) = j.frames[fi].as_mut() else { return Err(MaliError::Defect(Defect::IrIndex)) };
                    /* the else side is walked: now the then side */
                    if !f.in_then {
                        f.in_then = true;
                        k = f.then.0;
                        let nl = j.nl;
                        j.set_row(2 + 2 * fi, w.locals);
                        w.locals[..nl].copy_from_slice(j.row(1 + 2 * fi));
                        again = true;
                        break;
                    }
                    /* both sides end in the bottom test, the first exit
                     * built: a second exit ([`vs_dwexits_exit`]) */
                    let second = super::kept_dwexits::vs_dwexits_take(s, j);
                    vs_kj_close(&mut vs, s, j, w.locals)?;
                    if let Some(mask) = second {
                        super::kept_dwexits::vs_dwexits_exit(&mut vs, s, j, mask, w.locals)?;
                        second_exit = true;
                    }
                }
                if again {
                    continue;
                }
                vs_kj_flush(&mut vs, s, j)?;
                vs_kept_end(&mut vs, s, w.locals, false, false)?;
                if second_exit {
                    super::kept_dwexits::vs_dwexits_join(&mut vs, m, steps, j.end, s, j, w.locals)?;
                }
                kept_loop = None;
                lp = VsLoop::None;
                kj = None;
                continue;
            }
            /* in an unrolled one, a jump's condition that does not fold in a
             * pass: a loop Mesa keeps whose first jump folded (`complex_unroll`
             * takes none of these), no reference */
            Step::JIf(src, at) => {
                match lane(w, src, 0) {
                    Val::Const(0) => k = at as usize,
                    Val::Const(_) => {}
                    _ => return Err(MaliError::LoopVertex),
                }
                continue;
            }
            Step::JElse(at) => {
                k = at as usize;
                continue;
            }
            Step::Brk => {
                let VsLoop::Unroll { end, first, .. } = lp else { return Err(MaliError::Defect(Defect::IrIndex)) };
                if vs.n - first > super::super::nir_fs::LOOP_UNROLL_LIMIT * super::super::nir_fs::MAX_UNROLL_ITERATIONS
                {
                    return Err(MaliError::LoopVertex);
                }
                lp = VsLoop::None;
                if nouter > 0 {
                    nouter -= 1;
                    lp = outer[nouter];
                }
                k = end + 1;
                continue;
            }
            Step::Cont => {
                let VsLoop::Unroll { end, .. } = lp else { return Err(MaliError::Defect(Defect::IrIndex)) };
                k = end;
                continue;
            }
            Step::LoopEnd(begin) => {
                match lp {
                    /* `simple_unroll` takes a trip count of at most
                     * `max_unroll_iterations` (bifrost_compile.h:140) */
                    VsLoop::Unroll { ref mut pass, .. } => {
                        *pass += 1;
                        if *pass > super::super::nir_fs::MAX_UNROLL_ITERATIONS {
                            return Err(MaliError::LoopVertex);
                        }
                        k = begin as usize + 1;
                    }
                    VsLoop::Kept => {
                        let mut s = kept_loop.take().ok_or(MaliError::Defect(Defect::IrIndex))?;
                        /* a loop of a nested pair stepping `i` in its
                         * header (`while (i++ < n)`): with a latch of no
                         * work Mesa keeps the step there (deqp_loops2_vs_wh_uni_nested),
                         * one of work is refused ([`vs_whnest_split_refused`]) */
                        /* a bottom-tested loop in a `do .. while` nest
                         * ([`vs_dw_nest_kept`]): its step and test are the
                         * last of its header, its latch holds no work, so
                         * there is nothing to split (deqp_loops2_vs_do_uni_nested's
                         * inner `++j < ui_three`) */
                        let bottom = dw_outer && matches!(steps.get(k.wrapping_sub(2)), Some(Step::Head(_)));
                        /* nor a `while (j++ < n)` loop in an outer body
                         * storing the vector it carries: its latch holds no
                         * work either, and Mesa's words of every
                         * `nested_tricky_dataflow` while nest are those of
                         * the unsplit header (tests/mali_vsloop_tricky.rs) */
                        let unsplit = bottom || nest_stores;
                        vs_kept_end(&mut vs, &mut s, w.locals, true, nested_seen && !unsplit)?;
                        lp = VsLoop::None;
                        if outer_kept.is_some() {
                            kept_loop = outer_kept.take();
                            lp = VsLoop::Kept;
                            /* a pair the outer body stored before the inner
                             * loop and the inner loop carries: the outer
                             * latch's `vec2`s read the inner exit's halves,
                             * so they stand after it (deqp_loops2_vs_for_uni_nested_tricky_dataflow_2's
                             * `coords = res;`) */
                            if let Some(o) = kept_loop.as_mut() {
                                for p in o.pair_at[..o.npair].iter_mut().filter(|p| p.1 != u16::MAX) {
                                    if s.phis[..s.nphi].iter().any(|q| q.1 == p.0 && q.2 & VS_PAIR != 0) {
                                        p.1 = vs.len as u16;
                                    }
                                }
                            }
                        } else {
                            if nested_seen {
                                vs_merge_pair_phis(&mut vs, &mut s, w.locals);
                                for p in s.phis[..s.nphi].iter().filter(|p| p.2 & VS_PAIR != 0 && p.2 & VS_LONE == 0) {
                                    if let Some(e) = nest_pairs.get_mut(nnest_pairs) {
                                        *e = (p.0, s.lp);
                                        nnest_pairs += 1;
                                    }
                                }
                            }
                            nested_seen = false;
                            nest_stores = false;
                            dw_outer = false;
                        }
                    }
                    VsLoop::None => return Err(MaliError::Defect(Defect::IrIndex)),
                }
                continue;
            }
            Step::If(c) => {
                /* a 16-bit mask as its 32-bit `i2i32` ([`vs_widen`]) */
                let cond = vs_widen(&mut vs, lane(w, c, 0))?;
                let live = VsLive {
                    locals: w.locals,
                    position: &mut position,
                    point_size: &mut point_size,
                    varyings: &mut varyings,
                };
                vs_if_begin(ifs.get_mut(nifs).ok_or(MaliError::ControlFlow)?, cond, vs.n, &live);
                if let (Val::Const(_), Some(s)) = (cond, folded_origins.get_mut(2 * nifs)) {
                    *s = (local_origins, varying_origins);
                    folded_else[nifs] = false;
                }
                nifs += 1;
                continue;
            }
            Step::Else => {
                let f = nifs.checked_sub(1).and_then(|i| ifs[i].as_mut()).ok_or(MaliError::Defect(Defect::IrIndex))?;
                if let Val::Const(_) = f.cond {
                    let d = 2 * (nifs - 1);
                    if let Some(s) = folded_origins.get_mut(d + 1) {
                        *s = (local_origins, varying_origins);
                    }
                    if let Some(&s) = folded_origins.get(d) {
                        (local_origins, varying_origins) = s;
                        folded_else[nifs - 1] = true;
                    }
                }
                let live = VsLive {
                    locals: w.locals,
                    position: &mut position,
                    point_size: &mut point_size,
                    varyings: &mut varyings,
                };
                vs_if_else(f, live);
                continue;
            }
            Step::EndIf => {
                nifs = nifs.checked_sub(1).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let live = VsLive {
                    locals: w.locals,
                    position: &mut position,
                    point_size: &mut point_size,
                    varyings: &mut varyings,
                };
                /* a folded `if`: the origins of the side it keeps. With an
                 * else side: after the then side when that is kept (the
                 * else side's are those the walk left). Without one: those
                 * before it when the then side is dropped */
                if let Some(Val::Const(c)) = ifs.get(nifs).and_then(Option::as_ref).map(|f| f.cond) {
                    let side = match (folded_else[nifs], c != 0) {
                        (true, true) => Some(2 * nifs + 1),
                        (false, false) => Some(2 * nifs),
                        _ => None,
                    };
                    if let Some(&s) = side.and_then(|k| folded_origins.get(k)) {
                        (local_origins, varying_origins) = s;
                    }
                }
                let (j, n) = vs_if_end(
                    &mut vs,
                    ifs,
                    nifs,
                    live,
                    join,
                    &mut phis,
                    kept_loop.as_mut(),
                    &nested[..nnested],
                    &mut collapsed,
                )?;
                if let Some(n) = n {
                    *nested.get_mut(nnested).ok_or(MaliError::ControlFlow)? = n;
                    nnested += 1;
                }
                joined |= j;
                continue;
            }
        };
        /* a value no output or condition reads: `nir_opt_dce` removed it
         * before Mesa asks any width or form question ([`vs_ir_live`]) */
        if live.get(id.0 as usize) == Some(&false) {
            continue;
        }
        if let (Some(IrOp::Alu(..)), Some(o)) = (m.instr(id), nifs.checked_sub(1).and_then(|i| ifs[i].as_mut())) {
            o.alu[usize::from(o.then.is_some())] += 1;
        }
        let op = m.instr(id).ok_or(MaliError::Defect(Defect::IrIndex))?;
        let width = m.comps_of(ValueId(id.0)) as usize;
        let mut out = [Val::Undef; 4];
        /* a uniform array read at an index the walk folded to a constant
         * (an unrolled loop's counter, [`VsLoop::Unroll`]): Mesa's
         * unrolling makes the deref's index a constant before
         * `nir_lower_uniforms_to_ubo`, so the read is the constant-index one
         * (deqp_uniarray_loop_float_vs, byte-equal to float_const_vs; the
         * fragment walk's rule, nir_fs.rs `walk_nodes`); the index clamped
         * as the IR reads it */
        let folded;
        let op = match *op {
            IrOp::LoadUniformIdx { base_dw, stride_dw, len, index, comps } if len > 0 => match lane(w, index, 0) {
                Val::Const(k) => {
                    let k = (k as i32).clamp(0, i32::from(len) - 1) as u16;
                    folded = IrOp::LoadUniform { dword_off: base_dw + k * stride_dw, comps };
                    &folded
                }
                _ => op,
            },
            _ => op,
        };
        match *op {
            IrOp::ConstF32(bits) => out = bits.map(Val::Const),
            /* a 32-bit integer constant is its bits (NIR's `load_const`
             * has no type); vid.vert's `% 4` and `== k`, inst.vert's `== 3` */
            IrOp::ConstI32(bits) => out = bits.map(|b| Val::Const(b as u32)),
            /* a boolean literal is NIR's 0 / ~0 (`nir_const_value` of a
             * 1-bit `true` once `pan_nir_lower_bool_to_bitsize` widens it;
             * nir_fs.rs folds it the same): the rsg programs' `true` and
             * `bool(1)` fold through [`fold_int`] and the `bcsel` arm
             * (deqp_intval_rsg_conv_vs; plan #377 lower-intval-2) */
            IrOp::ConstBool(bits) => out = bits.map(|b| Val::Const(if b { u32::MAX } else { 0 })),
            IrOp::LoadInput { slot: IoSlot::Attrib(loc), comps } => {
                let n = vs.load(Kind::Input { loc, comps })?;
                for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                    *o = Val::Lane(n, c as u8);
                }
            }
            /* gl_VertexID and gl_InstanceID: the preloaded r60 and r61
             * (builtin_43, builtin_47.expect.json: `LSHIFT_AND.i32 r0, r60^,
             * ..`, `ICMP_OR.u32.eq.m1 r4, r61^, ..`) */
            IrOp::LoadInput { slot: slot @ (IoSlot::VertexId | IoSlot::InstanceId), .. } => {
                let reg =
                    if slot == IoSlot::VertexId { super::super::ra::VERTEX_ID } else { super::super::ra::INSTANCE_ID };
                out[0] = Val::Lane(vs.load(Kind::Preload { reg })?, 0);
            }
            IrOp::LoadInput { .. } => return Err(MaliError::SpecialInput),
            IrOp::LoadUniform { dword_off, comps } => {
                let (u, total) = uniform_of_stage(m, dword_off, true)?;
                /* a struct's mediump matrix member, one an array or not:
                 * fp32 in Mesa's block, narrowed where mediump operations
                 * read it ([`member16`]) */
                let member = member16(u, fp16);
                /* a highp matrix array's column passed on to mediump
                 * operations through the parameters it is copied to
                 * (dEQP's `compare_mat4(u_var[1], ..)`,
                 * [`vs_copied_to_medium`]): Mesa's block holds it fp32 and
                 * the column is narrowed a pair of words at a time, as a
                 * mediump member's (deqp_vsuniarr3_mat4_highp: `MOV.i32 r0,
                 * u6.w0`, `V2F32_TO_V2F16 r0, u5.w1, r0^`); read any other
                 * way it has no reference */
                let highp_arr = matrix_array(u).is_some() && !fp16_uniform(u, fp16) && !member;
                if highp_arr && !vs_copied_to_medium(&vs, m, ValueId(id.0))? {
                    return Err(MaliError::UniformArray);
                }
                let float = matches!(u.gl_type as u32, GL_FLOAT | GL_FLOAT_VEC2 | GL_FLOAT_VEC3 | GL_FLOAT_VEC4);
                vs.members16 |= member;
                /* the load Mesa makes: the whole vector, or one column, or
                 * one element of a vec4 array */
                let (base, size) = if let Some((_, rows, stride)) = matrix_cols(u.gl_type) {
                    (u.dword_off + (dword_off - u.dword_off) / stride * stride, rows)
                } else if let Some(load) = element_load(u, dword_off) {
                    load
                } else {
                    (u.dword_off, total)
                };
                let first = dword_off - base;
                if first + comps as u16 > size {
                    return Err(MaliError::Defect(Defect::IrIndex));
                }
                if fp16_uniform(u, fp16) && array_element(u).is_some() {
                    /* an fp16 array element: each word its own load (its
                     * offset is no constant to `nir_lower_uniforms_to_ubo`,
                     * so the alignment is 4 and the load is cut a word a
                     * piece, select.rs `UboLayout::load_of`), a node of two
                     * lanes a word, each lane widened by its own `f2f32`
                     * where an fp32 operation reads it (deqp_uniarray_vec4_const_vs:
                     * `FADD.v2f16 r0, u6.w1, r0` of the zw words) */
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        let k = first as usize + c;
                        let word = (k / 2 * 2) as u16;
                        let n = vs.load16(Kind::Uniform { dword: base + word, comps: (size - word).min(2) as u8 })?;
                        *o = vs.alu(Alu::F2f32, Val::Lane(n, (k % 2) as u8), Val::Undef, Val::Undef)?;
                    }
                } else if fp16_uniform(u, fp16) {
                    /* a mediump float uniform is fp16 in the block
                     * (lower_precision.cpp:1023-1060 with
                     * `fp16_const_buffers`), each lane read widened by its
                     * own `f2f32` (`F16_TO_F32 r4, u4.w1.h1`,
                     * vsfp16_19_hello.expect.json; docs/notes/mali-precision.md) */
                    let n = vs.load16(Kind::Uniform { dword: base, comps: size as u8 })?;
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        let l = Val::Lane(n, (first as usize + c) as u8);
                        *o = vs.alu(Alu::F2f32, l, Val::Undef, Val::Undef)?;
                    }
                } else if member {
                    /* a mediump matrix member's column: its fp32 words,
                     * each narrowed where a mediump operation reads it
                     * (`f2fmp`, [`vs_is_member32`]), as a float member's.
                     * Mesa pairs the narrowings by the load pieces the
                     * block's alignment cuts and the vectorizer joins
                     * ([`pair_narrowings`], select.rs `UboLayout::load_of`,
                     * `join_loads`), not by column: a column at an odd
                     * word pairs across columns, a word alone is `FADD.f32
                     * .h0`, and `MKVEC.v2i16` rebuilds the column's pairs
                     * ([`rebuild_together`]; deqp_vsuniarr2_struct_mat4_arr,
                     * struct_vec3_mat2) */
                    let n = vs.load(Kind::Uniform { dword: base, comps: size as u8 })?;
                    vs.member_f16[n as usize / 64] |= 1 << (n % 64);
                    vs.member_mat[n as usize / 64] |= 1 << (n % 64);
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        *o = Val::Lane(n, (first as usize + c) as u8);
                    }
                } else if highp_arr {
                    /* a highp matrix array's column read by mediump
                     * operations: its fp32 words narrowed a pair at a time (`f2fmp` of the column, cut into its
                     * aligned pairs: `MOV.i32 r0, u6.w0`, `V2F32_TO_V2F16
                     * r0, u5.w1, r0^`, deqp_vsuniarr_unused_mat2), a row
                     * left alone narrowed by itself (a mat3's z), each lane
                     * widened by its own `f2f32` where an fp32 operation
                     * reads it, as an fp16 uniform's */
                    let n = vs.load(Kind::Uniform { dword: base, comps: size as u8 })?;
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        let k = (first as usize + c) as u8;
                        let lo = k & !1;
                        let f = if lo + 1 < size as u8 {
                            vs_node16w(&mut vs, Alu::F2f16, [Val::Lane(n, lo), Val::Lane(n, lo + 1), Val::Undef], 2)?
                        } else {
                            vs_node16w(&mut vs, Alu::F2f16, [Val::Lane(n, lo), Val::Undef, SCALAR_F2F16], 1)?
                        };
                        *o = vs.alu(Alu::F2f32, Val::Lane(f, k - lo), Val::Undef, Val::Undef)?;
                    }
                } else {
                    let n = vs.load(Kind::Uniform { dword: base, comps: size as u8 })?;
                    if float && u.name.contains('.') && fp16(u.name) {
                        vs.member_f16[n as usize / 64] |= 1 << (n % 64);
                    }
                    for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                        *o = Val::Lane(n, (first as usize + c) as u8);
                    }
                }
            }
            /* a float array's element at an int uniform: Mesa's 32-bit
             * `load_ubo(0, base + (index << 2))`, `LSHIFT_OR.i32`,
             * `IADD_IMM.i32` and `LD_PKA.i32` (uniarray_vs.expect.json's
             * varying program, docs/notes/mali-uniform-arrays.md) */
            /* a mediump vec2, vec3 or vec4 array's fp16 element at an int
             * uniform ([`uniform_idx16`]): each lane widened by its own
             * `f2f32` where an fp32 operation reads it, as a constant
             * index's element (deqp_uniarray_dyn_vec{2,3,4}_vs) */
            IrOp::LoadUniformIdx { base_dw, index, comps, .. }
                if uniform_of(m, base_dw).is_ok_and(|(u, _)| u.array_len > 1 && fp16_uniform(u, fp16)) =>
            {
                let n = uniform_idx16(&mut vs, m, base_dw, comps, lane(w, index, 0))?;
                for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                    *o = vs.alu(Alu::F2f32, Val::Lane(n, c as u8), Val::Undef, Val::Undef)?;
                }
            }
            IrOp::LoadUniformIdx { base_dw, stride_dw, index, comps, .. } => {
                /* a struct array's member: its element's stride (glsl.rs
                 * `struct_array_reads`); an array's own element, none */
                let stride = match uniform_of(m, base_dw) {
                    Ok((u, _)) if u.array_len <= 1 && u.dword_off == base_dw && u.name.contains("].") => stride_dw,
                    _ => 0,
                };
                let n = uniform_idx_at(&mut vs, m, base_dw, stride, comps, lane(w, index, 0))?;
                for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                    *o = Val::Lane(n, c as u8);
                }
            }
            IrOp::LoadLocal { local, index: None, comps } => {
                let s = w.locals.get(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
                out[..comps as usize].copy_from_slice(&s[..comps as usize]);
            }
            IrOp::StoreLocal { local, index: None, src, write_mask } => {
                let mut lanes = [Val::Undef; 4];
                for (i, t) in lanes.iter_mut().enumerate() {
                    *t = lane(w, src, i);
                }
                /* a mediump local stores an integer's float narrowed
                 * (lower_precision: `float(res)` of the operator suite's
                 * `mediump vec4 color`, [`vs_narrow_stored`]); a boolean's
                 * float (`b2f`, no precision) and a constant (fp32 bits in
                 * the walk, fp16 where a 16-bit operation reads it) stay as
                 * they are; a highp local widens a 16-bit lane */
                let medium = local_class_of(m, local)? == Prec::Medium;
                for (i, t) in lanes.iter_mut().enumerate() {
                    if write_mask & (1 << i) == 0 {
                        continue;
                    }
                    *t = match (medium, vs_alu_of(&vs, *t)) {
                        (true, Some((Alu::I2f | Alu::U2f, _))) if !vs_is_f16(&vs, *t) => vs_narrow_stored(&mut vs, *t)?,
                        /* a 16-bit mask stays one: a bool local has no
                         * precision, and its users widen it where they are
                         * 32-bit ([`vs_widen`]) */
                        (false, _) if vs_is_mask16(&vs, *t) => *t,
                        (false, _) => vs_widen(&mut vs, *t)?,
                        _ => *t,
                    };
                }
                let s = w.locals.get_mut(local.0 as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
                for (i, t) in lanes.iter().enumerate() {
                    if write_mask & (1 << i) != 0 {
                        s[i] = *t;
                    }
                }
                /* a local a kept loop carries as 16-bit pairs: its `vec2`s
                 * stand after its last store ([`vs_latch_vec16`]); one stored
                 * before the head test (a `do .. while`) has them after the
                 * test, in the latch, and the exit reads the phis' halves
                 * (deqp_loops_vs_dowhile_uni: Mesa's `MKVEC.v2i16` pair after
                 * the `BRANCHZ`, `F16_TO_F32 r0, r0^.h1` of the exit) */
                if let Some(kl) = kept_loop.as_mut().filter(|kl| kl.next != Val::Undef) {
                    let n = kl.npair;
                    if let Some(p) = kl.pair_at[..n].iter_mut().find(|p| u32::from(p.0) == local.0) {
                        p.1 = vs.len as u16;
                    }
                }
            }
            IrOp::LoadLocal { .. } | IrOp::StoreLocal { .. } => return Err(MaliError::IndexedLocal),
            IrOp::StoreOutput { slot, src } => {
                let mut lanes = [Val::Undef; 4];
                for (i, t) in lanes.iter_mut().enumerate() {
                    *t = lane(w, src, i);
                }
                /* a varying holds only its declared lanes (one declaration
                 * per location: a matrix's column, an array's element). A
                 * source's lanes past them are whatever its value holds (a
                 * folded swizzle's constant fills all four, a folded
                 * `float(q)` only the first), and a lane one store fills
                 * and another does not is a `sel` of an undef at the join,
                 * which the link's constant pass refuses
                 * (conditionals.combined.37: `g = vec4(..).yx.t`, then
                 * `if (..) g = float(q)`) */
                if let IoSlot::Varying(_) = slot {
                    let n = m.outputs.iter().find(|d| d.slot() == slot).map_or(4, |d| usize::from(d.components));
                    for t in lanes.iter_mut().skip(n) {
                        *t = Val::Undef;
                    }
                }
                /* a mediump vector stored to an output is widened whole
                 * (`f2f32` of the vector, lower_precision): with a computed
                 * lane among them, Mesa's link sees every lane of it
                 * computed (`nir_scalar_is_const` does not see through the
                 * conversion, and `nir_lower_alu_width` cuts it only after
                 * the link), so a constant lane is neither propagated into
                 * the fragment shader nor made flat: the vertex shader
                 * stores it, as the fp16 value it holds (`kept`;
                 * deqp_intval_opvs_add_int_highp's `IADD_IMM.i32 r2, 0x0,
                 * #0x3F19A000`, the 0.6 rounded to fp16). A vector whose
                 * computed lanes read no attribute is convergent whole, and
                 * the link's rule for it is the flat one below
                 * (deqp_misc_spill_*, deqp_unitype_vsmat3_lowp: uniforms
                 * alone beside constants; Mesa keeps vsmat3_lowp's 1.0 in
                 * its flat `.v4` too, the fp16 sums' `f2f32` hiding it,
                 * which the link's refusal of a kept lane from no
                 * attribute stands before). Each 16-bit lane is its own
                 * `f2f32` (`F16_TO_F32 r1, r0.h0`), in lane order at the
                 * store. */
                let medium = medium_src(&vs, m, src)?;
                /* or of fp16 uniforms alone (deqp_uniarray_*_const_vs's
                 * `vec4(res, 0.0, 1.0)` of a mediump array's sum: the
                 * constants stored in the flat `.v4` beside it, `IADD_IMM.i32
                 * r4, 0x0, #0x0`, `kept_flat` below) */
                let attr = lanes.iter().any(|l| matches!(l, Val::Lane(n, _) if vs.reads_attribute(*n)));
                let usum = lanes.iter().any(|l| matches!(l, Val::Lane(n, _) if uniform_sum16(&vs, *n)));
                let computed = attr || usum;
                for (i, t) in lanes.iter_mut().enumerate() {
                    match (*t, slot) {
                        (Val::Const(c), IoSlot::Varying(loc)) if medium && computed => {
                            *t = Val::Const(as_f16(c)?);
                            kept |= 1 << (loc as usize * 4 + i);
                            if !attr {
                                kept_uniform |= 1 << (loc as usize * 4 + i);
                            }
                        }
                        _ => *t = vs_widen(&mut vs, *t)?,
                    }
                }
                match slot {
                    IoSlot::Position => position = Some(lanes),
                    IoSlot::Varying(loc) => {
                        *varyings.get_mut(loc as usize).ok_or(MaliError::VaryingLocation)? = Some(lanes)
                    }
                    IoSlot::PointSize => {
                        vs.note(Prod::PointSize);
                        point_size = Some(lanes[0]);
                    }
                    _ => return Err(MaliError::FragOutput),
                }
            }
            IrOp::Alu(a, s) => {
                let at = AluSite { id: ValueId(id.0), a, s, width, kept: kept_loop.is_some() || outer_kept.is_some() };
                /* Mesa's fold of the pair first ([`vs_fold_exp_log`]),
                 * then at 16 bits where one of the forms takes it
                 * ([`forms`]) */
                if !vs_fold_exp_log(m, w, &at, &mut out)
                    && !vs_fold_rcp_exp(&mut vs, m, w, &at, &mut out)?
                    && !vs_fold_cmp(&mut vs, m, w, &at, &mut out)?
                    && !vs_form16(&mut vs, m, w, &at, &mut out)?
                {
                    vs_alu32(&mut vs, m, w, mask_chains, &at, &mut out)?;
                }
            }
            IrOp::Tex {
                dim: dim @ (TexDim::D2 | TexDim::Cube),
                shadow: false,
                proj: false,
                ret: ScalarType::F32,
                sampler,
                coord,
                lod: TexLod::Lod(level),
                offset: None,
            } => {
                let cube = dim == TexDim::Cube;
                /* a build that reports ES 2.0 reads a vertex stage's cube
                 * as the 2D array of its faces, so the unit wraps and
                 * filters inside the face as ES 2.0 3.7.5 does
                 * (`cube_noseam`, docs/notes/mali-cube-noseam.md) */
                let layers = cube && super::super::vertex_cubes_as_layers();
                let mut layer = Val::Undef;
                let (s, t) = if layers {
                    let (x, y, z) = (lane(w, coord, 0), lane(w, coord, 1), lane(w, coord, 2));
                    let (s, t, l) = vs.cube_layer(x, y, z)?;
                    layer = l;
                    (s, t)
                } else if cube {
                    /* [`Nir::cube_desc`]. A constant lane of the direction
                     * stays an operand: the intrinsics fold no constant,
                     * and `va_lower_constants` makes it an immediate
                     * (case114_v.expect.json's `CUBEFACE1 r2, 0x3F800000,
                     * r1, r0`), every lane of a direction of constants too
                     * (vslookup_101_cubelod.expect.json's `CUBEFACE1 r0,
                     * 0x3F800000, 0x0, 0x0`) */
                    let (x, y, z) = (lane(w, coord, 0), lane(w, coord, 1), lane(w, coord, 2));
                    vs.cube_desc(x, y, z)?
                } else {
                    /* a constant lane: its FAU word moved to the staging
                     * register, whether the other lane is a constant too
                     * (unitype_100.expect.json's `textureLod(vtex,
                     * vec2(0.25), 0.0)`, `MOV.i32 r2, u6.w0` and `MOV.i32
                     * r3, u6.w0`) or an attribute's lane used in place
                     * (case149_vstexconst{,_s}.expect.json, `MOV.i32 r1,
                     * u5.w1` / `MOV.i32 r0, u5.w1`) */
                    (lane(w, coord, 0), lane(w, coord, 1))
                };
                let level = lane(w, level, 0);
                /* the texels' width (mali-vs-lookups.md §7): a look-up of
                 * a lowp or mediump sampler is fp16 in Mesa's NIR
                 * (lower_precision's builtin), and `pan_nir_fuse_io_cvt`
                 * makes it fp32 again only when every reader converts it
                 * up (`f2f32`). It stays fp16 when a mediump product or
                 * sum reads it, the reader of [`vs_alu16u`]
                 * (gm2_texvert_3's `texture2D(s, uv).xyz * 2.0 - 1.0`);
                 * after `nir_opt_cse` that holds for each copy of one
                 * look-up (gm2_texvert_4) */
                let medium = vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium;
                let half = (medium || vs_tex_to_medium_local(m, id)) && vs_tex_read16(&vs, m, id)?;
                /* `nir_scalar_is_zero`: the bits 0 */
                let explicit = level != Val::Const(F32_ZERO);
                let x = if explicit { vs.sfixed_8_8(level)? } else { Val::Undef };
                let kind = Kind::VsTex { explicit, cube, layers, sampler, index: 0, medium };
                let src = if layers {
                    /* the layer and the level, staged after S and T */
                    let k = Kind::VsTexLayer { explicit };
                    let ls = [layer, x, Val::Undef];
                    let seen = vs.order[..vs.len]
                        .iter()
                        .copied()
                        .find(|&n| vs.nodes[n as usize].kind == k && vs.nodes[n as usize].src == ls);
                    let p = match seen {
                        Some(p) => p,
                        None => vs.push(k, ls)?,
                    };
                    [s, t, Val::Lane(p, 0)]
                } else {
                    [s, t, x]
                };
                /* a second look-up of one sampler at one coordinate and
                 * level is the first's (`nir_opt_cse`; gm2_texvert_4: one
                 * TEX_SINGLE, both varyings read it). One built fp32 that
                 * a later copy wants fp16 has no form here */
                let seen = vs.order[..vs.len]
                    .iter()
                    .copied()
                    .find(|&k| vs.nodes[k as usize].kind == kind && vs.nodes[k as usize].src == src);
                let n = match seen {
                    Some(k) if half && vs.nodes[k as usize].bits != 16 => return Err(MaliError::TexVertex),
                    Some(k) => k,
                    None => vs.push_sized(kind, src, if half { 16 } else { 32 })?,
                };
                for (c, o) in out.iter_mut().enumerate() {
                    *o = Val::Lane(n, c as u8);
                }
            }
            IrOp::Tex { .. } | IrOp::TexSize { .. } => return Err(MaliError::TexVertex),
            /* fragment only (the front end refuses it in a vertex shader) */
            IrOp::Discard => return Err(MaliError::DiscardForm),
        }
        let origin = |origins: &[[u16; 4]], s: ir::Src, i: usize| {
            origins.get(s.val.0 as usize).map_or(0, |o| o[s.swizzle[i] as usize & 3])
        };
        let mut made = [0u16; 4];
        match *op {
            IrOp::LoadLocal { local, index: None, .. } => {
                made = local_origins.get(local.0 as usize).copied().unwrap_or([0; 4]);
            }
            IrOp::StoreLocal { local, index: None, src, write_mask } => {
                if let Some(t) = local_origins.get_mut(local.0 as usize) {
                    for (i, t) in t.iter_mut().enumerate() {
                        if write_mask & (1 << i) != 0 {
                            *t = origin(origins, src, i);
                        }
                    }
                }
            }
            IrOp::StoreOutput { slot: IoSlot::Varying(loc), src } => {
                if let Some(t) = varying_origins.get_mut(loc as usize) {
                    for (i, t) in t.iter_mut().enumerate() {
                        *t = origin(origins, src, i);
                        /* a lane of no vector operation that is an fp16
                         * value widened at the store: lower_precision's
                         * `f2f32` of the whole mediump vector, whose
                         * components the link keys apart
                         * (deqp_varylink2_loop_bcast,
                         * deqp_vsloop4_idx_vec2_dl_static: `vec3(res)`
                         * stored three times, `VAR0.xyz`); so is a lane of
                         * one that an earlier lane of the store reads too
                         * (deqp_fmares_k6_const_mediump_mat2_vec2's
                         * `vec4(res.x, res.y, res.x, 1.0)`: `res.x`
                         * stored twice) */
                        if *t == 0 || (0..i).any(|j| origin(origins, src, j) == *t) {
                            let v = lane(w, src, i);
                            /* (a lane of uniforms alone the link merges
                             * and propagates as it is:
                             * deqp_posvary_flat_lane_vec4_v86) */
                            let widened = match v {
                                Val::Lane(n, _) if !vs.reads_attribute(n) => false,
                                Val::Lane(n, _) => match vs.nodes[n as usize] {
                                    NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } => vs_is_f16(&vs, x),
                                    /* a mediump value a kept loop carries
                                     * in a header phi still 32 bits wide
                                     * here, fp16 in Mesa's NIR: the same
                                     * `f2f32` of the vector, one store per
                                     * lane (`res += tmp[i]` of dEQP's
                                     * vec{2,3,4}_*_write_dynamic_loop_subscript_read_vertex
                                     * whose `tmp` enters the loop at 32
                                     * bits; deqp_varylink2_loop_bcast's
                                     * phi is 16 bits, the arm below). A
                                     * phi of an `if`'s join is none
                                     * (fsload_dup_phi) */
                                    NirNode { kind: Kind::Phi, bits: 32, .. } => {
                                        vs.loops[..vs.nloops].iter().any(|r| r.header == vs.block[n as usize])
                                            && matches!(medium_src(&vs, m, src), Ok(true))
                                    }
                                    _ => vs_is_f16(&vs, v),
                                },
                                _ => false,
                            };
                            if widened {
                                *t = (1 + 4 * id.0 as usize + i).min(u16::MAX as usize) as u16;
                            }
                        }
                    }
                }
            }
            IrOp::Alu(a, s) => made = vec_origins(w, id.0, a, &s, width, &out, |s, i| origin(origins, s, i)),
            _ => {}
        }
        if let Some(o) = origins.get_mut(id.0 as usize) {
            *o = made;
        }
        if let Some(v) = w.vals.get_mut(id.0 as usize) {
            *v = out;
        }
    }
    /* a lane that is a component of a vector operation is as divergent as
     * the operation (`nir_vertex_divergence_analysis` marks a definition,
     * not its components): beside a lane that reads an attribute, a lane of
     * uniforms alone or a constant is interpolated like it, stored as it is
     * (deqp_varylink_va_multi3's `u_colorScale * color`, whose `z` is the
     * uniform: a `MOV` in the smooth `.v3`; deqp_varylink_draw_multi's
     * `.. * 0.5 + 0.5`, whose `w` is 1.0: stored in the smooth `.v4`).
     * `divergent`: those lanes; `apart`: every lane of a vector operation.
     * The operation is the link's, before the back end's late fold
     * ([`vs_fmul`]): in a shader with one, an operand lane that reads an
     * attribute makes it divergent too, though the fold left no lane of
     * the result reading it (random.conditionals.vertex.25's `v_color *
     * vec4(d, b, false, c)`, whose `(f + e) * 0.0` the fold makes 0.0: the
     * constant and uniform lanes beside it interpolated) */
    let late = vs.late_fold || numbering;
    let operand_divergent = |t: u16| match m.instr(ir::InstrId((t as u32 - 1) / 4)) {
        Some(IrOp::Alu(_, s)) => s.iter().any(|&s| {
            (0..4).any(|i| matches!(lane(w, s, i), Val::Lane(n, _) if !vs.convergent(n) && vs.reads_attribute(n)))
        }),
        _ => false,
    };
    let (mut divergent, mut apart) = (0u64, 0u64);
    for (l, tags) in varying_origins.iter().enumerate() {
        for (c, &t) in tags.iter().enumerate() {
            if t == 0 {
                continue;
            }
            let of = w.vals.get((t as usize - 1) / 4).copied().unwrap_or([Val::Undef; 4]);
            /* a vector operation of constants alone is a constant to the
             * link: Mesa's GLSL front end folds it before NIR
             * (`ir_constant_expression.cpp`; deqp_constprod_fma_matmul_const_vs's
             * `in0 * in1` of two `const mat2`, whose columns' lanes the
             * fragment shader takes as constants) */
            if of.iter().all(|v| matches!(v, Val::Const(_) | Val::Undef)) {
                continue;
            }
            apart |= 1 << (l * 4 + c);
            if of.iter().any(|v| matches!(*v, Val::Lane(n, _) if !vs.convergent(n))) || (late && operand_divergent(t)) {
                divergent |= 1 << (l * 4 + c);
            }
        }
    }
    /* a constant lane of a vector operation the link does not fold (it folds
     * an operation of constants alone, and the back end scalarises after the
     * link) is no constant to the link: the vertex shader stores it (`kept`),
     * flat with the operation's other lanes when no lane of it reads an
     * attribute (`kept_flat`; deqp_varylink_draw_single's `vec4(u * color,
     * 1.0) * 0.5 + 0.5`: four flat lanes, the 1.0 an `IADD_IMM.i32`). So
     * in a shader with a late fold ([`vs_fmul`]), in both of its walks
     * (deqp_attrnum_be_v19's `e * vec4(d, c, b, a)`: the lanes `e.y * c`
     * and `e.w * a`, constants in both walks, stored beside the one the late
     * fold makes a constant; [`build`] takes back the constants the
     * numbering walk does not have) */
    let mut kept_flat = kept_uniform;
    for (l, lanes) in varyings.iter().enumerate() {
        for (c, v) in lanes.iter().flatten().enumerate() {
            let bit = 1u64 << (l * 4 + c);
            if matches!(v, Val::Const(_)) && apart & bit != 0 && (phis | kept) & bit == 0 {
                kept |= bit;
                if divergent & bit == 0 {
                    kept_flat |= bit;
                }
            }
        }
    }
    /* the columns of a mediump matrix varying stored with a constant lane
     * (`kept`): each column is one `f2f32` of a vector to the link, whose
     * lanes it resolves to the conversion's components, so none of them
     * equals another lane and the equal diagonal is stored twice beside
     * the stored constants; the GLSL linker packs the columns into one
     * varying (`lower_packed_varyings`, the reference's
     * `packed:out0[0],out0[1]`). Measured: deqp_varylink2_mat2's
     * `mat2(in0)` of a mediump float, four stores `in0, 0.0, 0.0, in0`;
     * deqp_varylink2_float_to_mat4, sixteen. A matrix of a converted int
     * (deqp_varylink2_int_to_mat2's `mat2(in0)`: the `i2f` a scalar, no
     * kept lane) merges and propagates as any varying: one store */
    let matrix = m
        .outputs
        .iter()
        .filter(|o| o.kind == IoKind::Varying && super::super::glsl::columns(o.gl_type) > 1)
        .map(|o| 0xfu64.checked_shl(u32::from(o.location) * 4).unwrap_or(0))
        .filter(|&b| kept & b != 0)
        .fold(0u64, |b, o| b | o);
    /* an invariant output keeps its arithmetic exact in Mesa (no
     * contraction): refused, unless every invariant output is a copy (an
     * attribute, a uniform or a constant, through locals), which has no
     * arithmetic to keep exact. Measured: deqp_misc_invariant_position,
     * `invariant gl_Position; gl_Position = a_pos;`, whose position
     * program is the non-invariant one's, the viewport transform fused
     * (`FMA.f32 r0, r0^, u0.w0, u0.w1`). The test is the specification's,
     * wider than Mesa's ([`super::super::mesa_invariant`]): a shader under
     * `#pragma STDGL invariant(all)` with no declared output is refused
     * too (unless its outputs are copies), though Mesa compiles it as
     * without the pragma. Lowered: a shader whose arithmetic all goes to
     * outputs declared invariant (every other output a copy, no pragma)
     * is built exact, with no late fusion ([`fuse`]): an exact `fmul`
     * stays `FMA.f32 a, b, -0` and its `fadd` a separate `FADD.f32`, the
     * viewport transform still fused, as made
     * (deqp_misc2_invariant_posonly). Exactness is per value
     * ([`Nir::mark_exact`], before [`fuse`]): an invariant output beside a
     * computed non-invariant one keeps exact the terms they share
     * (`nir_opt_cse` carries `exact` into the one left,
     * deqp_misc2_invariant_cse), the rest of the other output fused. The
     * pragma's stays refused */
    let exact = m.outputs.iter().any(|o| o.is_invariant()) && !output_copies(m, true);
    let pragma = m.outputs.iter().any(|o| o.invariant == crate::shaderc::online::ir::Invariance::Pragma);
    if exact && pragma {
        return Err(MaliError::Invariant);
    }
    /* the locations the output lanes read, whichever the fragment shader
     * reads ([`build`]) */
    if numbering {
        for (l, lanes) in varyings.iter().enumerate() {
            for (c, &v) in lanes.iter().flatten().enumerate() {
                let read = vs.inputs_of(&[v])?;
                if let Some(x) = vs.lane_inputs.get_mut(4 * l + c) {
                    *x = read;
                }
            }
        }
    } else if vs.late_fold {
        let mut roots = [Val::Undef; 4 * MAX_VARYINGS + 5];
        let lanes = varyings.iter().flatten().flatten().chain(position.iter().flatten()).chain(point_size.iter());
        for (r, &v) in roots.iter_mut().zip(lanes) {
            *r = v;
        }
        vs.output_inputs = vs.inputs_of(&roots)?;
    }
    /* the constant lanes of the shader's own stores, which Mesa's link
     * propagates into the fragment shader before it moves code
     * (nir_opt_varyings.c:2880-2900, `propagate_uniform_expressions`: a
     * constant is a uniform expression): [`super::super::link::VaryingConsts`] */
    for o in m.outputs.iter().filter(|o| o.kind == IoKind::Varying) {
        /* a varying declared and never written: each lane an undef, which
         * the link takes into the fragment shader's loads and stores no
         * slot for ([`super::super::link::VaryingConsts::push_undef`]) */
        let Some(lanes) = varyings.get(o.location as usize).copied().flatten() else {
            for c in 0..o.components.min(4) {
                vs.consts.push_undef(o.location, c);
            }
            continue;
        };
        for (c, l) in lanes.iter().enumerate().take(o.components as usize) {
            let phi = phis & (1 << (o.location as usize * 4 + c)) != 0;
            match *l {
                /* a constant both sides of an `if` store is a phi when the
                 * link runs: stored flat ([`vs_join`]) */
                Val::Const(_) if phi => vs.consts.push_flat(o.location, c as u8),
                /* a constant lane of a mediump vector the link sees computed:
                 * stored by this stage, read interpolated (`kept`) */
                Val::Const(_) if kept_flat & (1 << (o.location as usize * 4 + c)) != 0 => {
                    vs.consts.push_flat(o.location, c as u8)
                }
                Val::Const(_) if kept & (1 << (o.location as usize * 4 + c)) != 0 => {}
                Val::Const(bits) => vs.consts.push(o.location, c as u8, bits),
                /* a lane of a vector operation that reads an attribute in
                 * another lane: interpolated (`divergent`) */
                Val::Lane(..) if divergent & (1 << (o.location as usize * 4 + c)) != 0 => {}
                /* a lane of uniforms alone, which the link promotes to
                 * flat ([`super::super::link::VaryingConsts::push_flat`]) */
                Val::Lane(n, _) if vs.convergent(n) => vs.consts.push_flat(o.location, c as u8),
                _ => {}
            }
        }
    }
    /* the interpolated lanes equal to an earlier one, which Mesa's link
     * merges (`deduplicate_outputs`): [`super::super::link::VaryingConsts::push_equal`] */
    let decls: [Option<&ir::IoDecl<'_>>; MAX_VARYINGS] =
        core::array::from_fn(|i| m.outputs.iter().filter(|o| o.kind == IoKind::Varying).nth(i));
    /* a lane's value: the vertex shader's outputs are temporaries stored
     * at its end (`nir_lower_io_passes`, nir_lower_io.c:1434-1453), so
     * deduplicate_outputs compares the values the lanes hold there,
     * wherever a vertex `if` wrote them (b15: equal on both sides; v01,
     * v15, v19: one lane before or after the `if`). A join of two values
     * (a select or a phi) Mesa merges too (b13 stores two lanes), but its
     * vertex words for the join are not this back end's (the third
     * review's b14): those lanes stay apart and the program is refused
     * (`VaryingDuplicate`). The interpolation qualifier is the fragment
     * shader's ([`super::super::link::FsConsts::class`]'s reader, nir_fs.rs
     * `layout`) */
    let lane_at = |o: &ir::IoDecl<'_>, c: usize| {
        if matrix & 1u64.checked_shl(u32::from(o.location) * 4 + c as u32).unwrap_or(0) != 0 {
            return None;
        }
        let l = varyings.get(o.location as usize).copied().flatten()?;
        let phi = phis & (1 << (o.location as usize * 4 + c)) != 0;
        match l[c & 3] {
            Val::Lane(n, _) if phi && matches!(vs.nodes[n as usize].kind, Kind::Phi | Kind::Alu(Alu::Bcsel)) => None,
            Val::Lane(n, _) if vs.nodes[n as usize].kind == Kind::Phi => None,
            /* the key is where the link resolves the lane, not divergence
             * (`deduplicate_outputs`' `nir_scalar_resolved`): two lanes of
             * one uniform value merge (varymerge_equal's `vec4(u *
             * vec3(1.0), 1.0)`: one flat lane), two components of one vector
             * operation do not, equal or not (deqp_varylink_draw_single:
             * three lanes of `ffma(u, 0.5, 0.5)`, each stored) */
            Val::Lane(..) => Some((varying_origins[o.location as usize & (MAX_VARYINGS - 1)][c & 3], l[c & 3])),
            _ => None,
        }
    };
    let mut equal = [(0u8, 0u8, 0u8, 0u8); 4 * MAX_VARYINGS];
    let mut nequal = 0;
    for (i, o) in decls.iter().enumerate().filter_map(|(i, o)| o.map(|o| (i, o))) {
        for c in 0..(o.components as usize).min(4) {
            let Some(v) = lane_at(o, c) else { continue };
            let earlier = decls[..=i].iter().flatten().find_map(|e| {
                let last = if e.location == o.location { c } else { e.components as usize };
                (0..last.min(4)).find(|&d| lane_at(e, d) == Some(v)).map(|d| (e.location, d as u8))
            });
            if let (Some((l, d)), Some(x)) = (earlier, equal.get_mut(nequal)) {
                *x = (o.location, c as u8, l, d);
                nequal += 1;
            }
        }
    }
    for &(l, c, of_l, of_c) in &equal[..nequal] {
        vs.consts.push_equal(l, c, of_l, of_c);
    }
    /* the fragment shader's moved expressions, cloned at the end of the
     * shader's own code (nir_opt_varyings.c:4398-4401) */
    super::super::motion::apply(&mut vs, &mut varyings, moved)?;
    let p = position.ok_or(MaliError::NoPosition)?;
    if nnested != 0 {
        /* only the lanes this build stores: a varying the fragment shader
         * does not read is dead at Mesa's link (`remove_dead_varyings`),
         * its selects with it, and no read at all is the link's constant
         * walk ([`super::super::vs_constants`]; random.conditionals.combined.15's
         * `h`, `o + 4.0` or 1.0 by a nested `if`, unread: its `b` is the
         * fragment shader's constant 1.0) */
        let stored =
            |l: usize, c: usize| reads.is_none_or(|r| r.iter().any(|&(rl, m)| usize::from(rl) == l && m >> c & 1 != 0));
        let lanes = varyings
            .iter()
            .enumerate()
            .flat_map(|(l, v)| v.iter().flatten().enumerate().filter(move |&(c, _)| stored(l, c)).map(|(_, v)| v));
        let outs = position.iter().flatten().chain(point_size.iter()).chain(lanes);
        for v in outs {
            if let Val::Lane(n, _) | Val::Pair(n, _) = *v {
                if vs.reads_node(n, |x, _| nested[..nnested].iter().any(|r| (r.0..r.1).contains(&x))) {
                    return Err(MaliError::ControlFlow);
                }
            }
            if collapsed.refuses(&vs, *v) {
                return Err(MaliError::ControlFlow);
            }
        }
    }
    if p.contains(&Val::Undef) {
        return Err(MaliError::PositionLane);
    }
    /* the varyings, laid out as Mesa's link does (nir_opt_varyings): it
     * propagates a constant lane into the fragment shader (sel_v_const: a
     * program's vertex shader is built for a fragment shader that took the
     * constant lanes, mod.rs `compile_fs_for_vs`, so it stores none of
     * them), promotes a lane that reads no attribute to flat (sel_v_uniform,
     * below) and merges two lanes of equal value (sel_v_duplicate, refused:
     * the layout would not be this stage's alone) */
    let decls = m.outputs.iter().filter(|o| o.kind == IoKind::Varying);
    vs.nvar = generic_layout(decls.clone().map(|o| (o.location, o.components, o.gl_type)), &mut vs.varyings)?;
    /* a shader alone that stores a constant lane is built for its own lanes
     * less its constant ones, the layout the link's fragment shader reads
     * once they are folded into it (codegen.rs `compile_vs_without_consts`,
     * which this makes the shader's own compile) */
    let mut own = [(0u8, 0u8); MAX_VARYINGS];
    let mut nown = 0;
    let konst = |o: &&ir::IoDecl<'_>, c: u8| match varyings.get(o.location as usize).copied().flatten() {
        /* never written: an undef the link takes (`push_undef`) */
        None => true,
        Some(l) => {
            matches!(l[c as usize & 3], Val::Const(_))
                && (phis | kept) & (1 << (o.location as usize * 4 + (c as usize & 3))) == 0
        }
    };
    /* a lane equal to an earlier one, which the link's fragment shader reads
     * from that one: a shader alone is built without it too (the three
     * equal colour lanes of gm2_arithconst_3's `diffuse * Albedo.rgb`) */
    let dup = |o: &&ir::IoDecl<'_>, c: u8| equal[..nequal].iter().any(|e| (e.0, e.1) == (o.location, c));
    let reads = match reads {
        None if decls.clone().any(|o| (0..o.components).any(|c| konst(&o, c) || dup(&o, c))) => {
            for o in decls {
                let mask = (0..o.components).filter(|&c| !konst(&o, c) && !dup(&o, c)).fold(0u8, |m, c| m | 1 << c);
                if mask == 0 {
                    continue;
                }
                *own.get_mut(nown).ok_or(MaliError::VaryingLocation)? = (o.location, mask);
                nown += 1;
            }
            vs.own_reads = Some((own, nown));
            Some(&own[..nown])
        }
        r => r,
    };
    compact_layout(&mut vs, reads);
    let mut seen = [(0u16, Val::Undef); 4 * MAX_VARYINGS];
    let mut nseen = 0;
    /* each stored lane's class in scalar slot order (`fs_assign_slot_groups`,
     * nir_opt_varyings.c:5228-5290): interpolated (`smooth`) or convergent
     * (`flat`: uniforms alone, a constant the link sees computed by a phi
     * or a vector operation of uniforms); [`fill`] packs them */
    let mut classes = [(0u8, 0u8, false); 4 * MAX_VARYINGS];
    let mut nclasses = 0;
    /* a convergent lane that is a constant (of a phi, or kept beside a
     * vector operation of uniforms): with an interpolated lane beside it,
     * Mesa's link may propagate the constant rather than fill a free word
     * (no reference draws the pair, mali_draw_oom's
     * `conditionals_attribute_select`), so the pair stays refused */
    let mut const_flat = false;
    /* the convergent lanes behind a kept loop's phi (`loop_convergent`) */
    let mut loop_flat = 0u64;
    /* an interpolated lane with a phi and no attribute behind it: the
     * vector operation's lanes that `divergent` takes as interpolated for
     * their phi, which Mesa's analysis may find convergent (no reference
     * beside a `loop_flat` lane: mali_glmark2_cfl_draw's `vec3(d, 0.5, 1.0
     * - d)` of a loop on a constant stays refused) */
    let mut phi_smooth = false;
    for k in 0..vs.nvar {
        let v = vs.varyings[k];
        if vs.masks[k] != (1 << v.comps) - 1 {
            /* a part (or none) of it is stored */
            vs.note(Prod::VaryingCompacted);
        }
        let lanes = match varyings.get(v.location as usize).copied().flatten() {
            Some(l) => l,
            /* never written and so not stored ([`compact_layout`] over
             * the reads the undef lanes left out) */
            None if vs.masks[k] == 0 => continue,
            None => return Err(MaliError::VaryingForm),
        };
        let attr = |l: Val| match l {
            Val::Lane(id, c) => match vs.nodes[id as usize].kind {
                Kind::Input { loc, .. } => Some((id, loc, c)),
                _ => None,
            },
            _ => None,
        };
        let whole = attr(lanes[0]).is_some_and(|(id, loc, _)| {
            let declared = m.inputs.iter().find(|d| d.slot() == IoSlot::Attrib(loc)).map(|d| d.components);
            declared == Some(v.comps)
                && lanes[..v.comps as usize].iter().enumerate().all(|(c, l)| *l == Val::Lane(id, c as u8))
        });
        let stored = (0..v.comps as usize).filter(|&c| vs.masks[k] & (1 << c) != 0);
        for (c, l) in stored.map(|c| (c, lanes[c])) {
            let (mut flat, mut smooth) = (false, false);
            match l {
                Val::Undef => return Err(MaliError::VaryingForm),
                Val::Const(_) if phis & (1 << (v.location as usize * 4 + c)) != 0 => {
                    flat = true;
                    const_flat = true;
                }
                /* a constant lane of a vector operation of uniforms: stored
                 * flat beside them (`kept_flat`) */
                Val::Const(_) if kept_flat & (1 << (v.location as usize * 4 + c)) != 0 => {
                    const_flat = true;
                    vs.prods |= 1 << Prod::VaryingComputed as u32;
                    classes[nclasses] = (v.location, c as u8, true);
                    nclasses += 1;
                    continue;
                }
                /* a lane the back end's fold made a constant, which the
                 * link saw computed ([`build`]) and the fragment shader
                 * reads: stored as it is, each store its own constant
                 * (gm2_arithconst_4), equal or not to another; a constant
                 * lane of a mediump vector the same (`kept`) */
                Val::Const(_) if vs.late_fold || kept & (1 << (v.location as usize * 4 + c)) != 0 => {
                    vs.prods |= 1 << Prod::VaryingComputed as u32;
                    classes[nclasses] = (v.location, c as u8, false);
                    nclasses += 1;
                    continue;
                }
                Val::Const(_) => return Err(MaliError::VaryingNotFromAttribute),
                /* a convergent lane (`nir_vertex_divergence_analysis`: no
                 * attribute behind it) is promoted to flat, its store
                 * below: one behind a texture look-up (a `tex` is no
                 * uniform expression, nir_opt_varyings.c:2846-2878), a
                 * uniform array read at a run-time index (measured:
                 * uniarray_vs.expect.json keeps the `LD_PKA.i32` in the
                 * varying program), or uniforms alone (117, 181, 191, 199:
                 * the link neither propagates nor moves them, the
                 * fragment shader loads them flat, varyconst_*.expect.json) */
                Val::Lane(..) if divergent & (1 << (v.location as usize * 4 + c)) != 0 => smooth = true,
                Val::Lane(n, _) if vs.uniform_only(n) => flat = true,
                /* fp16 arithmetic of fp16 array elements read at a run-time
                 * index (`uniform_idx16`), widened at the store: convergent,
                 * flat beside the constant lanes kept with it
                 * (deqp_uniarray_dyn_vec2_vs's `vec4(res, 0.0, 1.0)`, the
                 * fragment shader's `.v4.src_flat32`) */
                Val::Lane(n, _) if widened_sum16(&vs, n) => flat = true,
                /* a look-up or a run-time indexed read with no attribute
                 * behind it: convergent too (the conversion below) */
                Val::Lane(n, _) if !vs.reads_attribute(n) && vs.convergent(n) => flat = true,
                /* no attribute behind it but a kept loop's header phi of
                 * uniforms and constants, the loop left on tests of such
                 * values alone: convergent (`visit_loop_header_phi` and
                 * `visit_loop_exit_phi`, nir_divergence_analysis.c:1450-1519,
                 * with no divergent source and no divergent break). Measured
                 * where it takes an interpolated vec4's free word
                 * (deqp_vsloopvary_*: `vec4(s.a, s.b.xy, s.c)`, the int
                 * member's `S32_TO_F32` stored as it is in the smooth
                 * `.v4`); a vec4 of its own has no reference and stays
                 * refused, as does one beside a `phi_smooth` lane
                 * (`loop_flat`, after [`fill`]) */
                Val::Lane(n, _) if loop_convergent(&vs, n) => {
                    flat = true;
                    loop_flat |= 1 << (v.location as usize * 4 + c);
                }
                /* no attribute behind it, and no reference of its form
                 * (a phi of uniforms) */
                Val::Lane(n, _) if !vs.reads_attribute(n) && !vs.reads_tex(n) && !vs.reads_indexed(n) => {
                    return Err(MaliError::VaryingNotFromAttribute);
                }
                Val::Lane(..) => smooth = true,
                Val::Pair(..) => return Err(MaliError::Defect(Defect::IrIndex)),
            }
            debug_assert!(flat != smooth);
            if let (true, Val::Lane(n, _)) = (smooth, l) {
                phi_smooth |= !vs.reads_attribute(n) && vs.reads(n, |k| k == Kind::Phi);
            }
            classes[nclasses] = (v.location, c as u8, flat);
            nclasses += 1;
            let key = (varying_origins[v.location as usize & (MAX_VARYINGS - 1)][c], l);
            let in_matrix = matrix & 1u64.checked_shl(u32::from(v.location) * 4 + c as u32).unwrap_or(0) != 0;
            if seen[..nseen].contains(&key) && !in_matrix {
                return Err(MaliError::VaryingDuplicate);
            }
            seen[nseen] = key;
            nseen += 1;
            if !whole {
                let p = if attr(l).is_some() { Prod::VaryingSwizzle } else { Prod::VaryingComputed };
                vs.prods |= 1 << p as u32;
            }
        }
        if whole {
            vs.note(Prod::Varying);
        }
    }
    if pair && const_flat && classes[..nclasses].iter().any(|l| !l.2) {
        return Err(MaliError::VaryingNotFromAttribute);
    }
    /* the convergent lanes that take the interpolated vec4's free words:
     * stored as they are, no conversion */
    let mut words = [0u8; 4 * MAX_VARYINGS];
    let filled = fill(&classes[..nclasses], &mut words)?;
    if loop_flat != 0 && (loop_flat & !filled != 0 || phi_smooth) {
        return Err(MaliError::VaryingNotFromAttribute);
    }
    for (&(loc, c, _), &w) in classes[..nclasses].iter().zip(&words) {
        if let Some(k) = vs.varyings[..vs.nvar].iter().position(|v| v.location == loc) {
            vs.lane_words[k][c as usize & 3] = w;
        }
    }
    /* the viewport transform, before the position's store */
    vs.user = false;
    vs.exact_build = false;
    vs.user_end = vs.n;
    let scale = vs.load(Kind::Sysval(Sysval::ViewportScale))?;
    let offset = vs.load(Kind::Sysval(Sysval::ViewportOffset))?;
    vs.note(if matches!(p[3], Val::Const(_)) { Prod::ViewportConstW } else { Prod::ViewportW });
    /* a w that selects between constants none of which is below zero:
     * Mesa's range analysis takes a zero of either sign as zero, so `1/w`
     * is not negative and the clamp's `fmax` goes, and the w the
     * reciprocal reads is the +0.0 one (deqp_constop_nz_shared_vs's `w`
     * of `a_position * -0.0` or 1.0: `CSEL ... 0x3F800000, 0x0`, then
     * `FRCP`, `FMIN` alone) */
    let nonneg = |v: Val| matches!(v, Val::Const(k) if k == F32_NEG_ZERO || (k >> 31 == 0 && plain(k)));
    let pz = |v: Val| if v == Val::Const(F32_NEG_ZERO) { Val::Const(F32_ZERO) } else { v };
    /* a w of ±0.0: `frcp` is ±inf, which the clamp takes to ±2^15 only
     * when the whole position is a constant vector (the first
     * nir_opt_constant_folding folds the chain:
     * deqp_cfold2_zero_operand_rcp_inf). With a lane not constant
     * (`vec4(p, 0.0, 0.0)`) the w reaches `frcp` as a constant only after
     * copy propagation, and nir_opt_algebraic drops the clamp first: Mesa
     * stores w = +inf (pan_shc), not lowered. The constant vector is the
     * IR's: one store of a constant, not lanes the walk folded */
    let mut stores = m.instrs.iter().filter_map(|op| match op {
        IrOp::StoreOutput { slot: IoSlot::Position, src } => Some(src.val),
        _ => None,
    });
    let const_position = match (stores.next(), stores.next()) {
        (Some(v), None) => matches!(m.def(v), Some(IrOp::ConstF32(_))),
        _ => false,
    };
    if is_zero(p[3]) && !const_position {
        return Err(MaliError::ConstantFold);
    }
    let mut w = p[3];
    let mut clamp_low = true;
    if let Some((Alu::Bcsel, [c, a, b])) = vs_alu_of(&vs, w) {
        if nonneg(a) && nonneg(b) {
            if a == Val::Const(F32_NEG_ZERO) || b == Val::Const(F32_NEG_ZERO) {
                w = vs.alu(Alu::Bcsel, c, pz(a), pz(b))?;
            }
            clamp_low = false;
        }
    }
    let r = vs.alu(Alu::Frcp, w, Val::Undef, Val::Undef)?;
    let r = if clamp_low { vs.alu(Alu::Fmax, r, Val::Const(W_RECIP_MIN), Val::Undef)? } else { r };
    let wr = vs.alu(Alu::Fmin, r, Val::Const(W_RECIP_MAX), Val::Undef)?;
    let mut ndc = [Val::Undef; 3];
    for (c, d) in ndc.iter_mut().enumerate() {
        *d = vs.alu(Alu::Fmul, p[c], wr, Val::Undef)?;
    }
    let mut s = [Val::Undef; 3];
    for (c, d) in s.iter_mut().enumerate() {
        *d = vs.alu(Alu::Fmul, ndc[c], Val::Lane(scale, c as u8), Val::Undef)?;
    }
    let mut screen = [Val::Undef; 4];
    for c in 0..3 {
        screen[c] = vs.alu(Alu::Fadd, s[c], Val::Lane(offset, c as u8), Val::Undef)?;
    }
    screen[3] = wr;
    /* nir_lower_point_size (bifrost_nir.c: a minimum of 1.0) on the fp16
     * point size (pan_nir_collect_varyings: PSIZ is fp16), after the
     * viewport transform: the outputs are stored in slot order */
    let psiz = match point_size {
        /* the front end writes gl_PointSize as one float */
        Some(Val::Undef) => return Err(MaliError::Defect(Defect::IrIndex)),
        Some(x) => {
            let h = vs.alu(Alu::F2f16, x, Val::Undef, Val::Undef)?;
            Some(vs.alu_sized(Alu::Fmax, 16, h, Val::Const(F16_ONE), Val::Undef)?)
        }
        None => None,
    };
    /* pan_nir_lower_vs_outputs: the stores, at the end, the varyings in
     * the layout's order (measured: sel_v_color_uv_written_reversed) */
    let lea = vs.push(Kind::Lea { out: 0 }, [Val::Undef; 3])?;
    for (c, v) in screen.iter().enumerate() {
        store(&mut vs, 0, lea, c as u8, false, *v)?;
    }
    if let Some(x) = psiz {
        let lea = vs.push(Kind::Lea { out: 2 }, [Val::Undef; 3])?;
        store(&mut vs, 2, lea, 0, false, x)?;
    }
    if vs.masks[..vs.nvar].iter().any(|&m| m != 0) {
        /* a convergent varying promoted to flat (nir_opt_varyings.c:
         * 4964-5002, the compaction's `FS_VEC4_TYPE_FLAT` path): since
         * interpolation would have turned an infinity into a NaN, the
         * producer stores `ffma(x, 0.0, x)`, exact (`build_convert_inf_to_
         * nan`, :1111-1117), before the store of each lane, when the
         * fragment shader's use of the input preserves NaNs
         * (`uses_preserve_nans`, :1094-1108: a store, an `if`, a
         * NaN-preserving operation). The pair's fragment shader is not
         * known here; a colour stored or an `if` tested is the shape
         * measured (tools/mali/testdata/cube_vs), so the conversion is
         * made for every convergent lane. Exact: no algebraic rule folds
         * the `ffma` (the node is pushed, not built by [`Nir::alu`]). */
        /* one conversion of a value, whichever lanes store it
         * (`nir_opt_cse`; deqp_varylink_draw_single: one `FMA.f32 r0, r0^,
         * 0x0, r0^`, stored three times) */
        let mut converted = [(Val::Undef, Val::Undef); 4 * MAX_VARYINGS];
        let mut nconverted = 0;
        for k in 0..vs.nvar {
            let v = vs.varyings[k];
            let Some(lanes) = varyings.get_mut(v.location as usize).and_then(|l| l.as_mut()) else { continue };
            for (c, l) in lanes.iter_mut().enumerate().take(v.comps as usize) {
                let Val::Lane(n, _) = *l else { continue };
                if vs.masks[k] & (1 << c) == 0 || vs.reads_attribute(n) {
                    continue;
                }
                /* interpolated with its vector's other lanes (`divergent`),
                 * or a convergent lane in an interpolated vec4 ([`fill`]) */
                if (divergent | filled) & (1 << (v.location as usize * 4 + c)) != 0 {
                    continue;
                }
                if let Some(&(_, y)) = converted[..nconverted].iter().find(|x| x.0 == *l) {
                    *l = y;
                    continue;
                }
                /* a select of two constants that is an `if`'s phi
                 * ([`vs_join`]; `phis`): nir_opt_if's `opt_split_alu_of_phi`
                 * moves the `ffma` into the `if`'s sides, where it folds on
                 * the constants: a new select of the same constants in the
                 * `ffma`'s place (vsarith_188_predif: the 0.25 / 0.75 lane's
                 * `CSEL` after the other lanes' `FMA`s), the first one left
                 * to [`dce`]. GLSL's own `c ? 1.0 : 0.0` is a `bcsel` from
                 * the start and keeps its exact `ffma`
                 * (deqp_intval_uniapi_bool_initial_vs: `CSEL.u32.eq` then
                 * `FMA.f32 r0, r0^, 0x0, r0^`). */
                let phi = phis & (1 << (v.location as usize * 4 + c)) != 0;
                if let (true, Some((Alu::Bcsel, src @ [_, Val::Const(_), Val::Const(_)]))) = (phi, vs_alu_of(&vs, *l)) {
                    let f = NirNode { kind: Kind::Alu(Alu::Bcsel), src, bits: 32, width: 1 };
                    *l = Val::Lane(vs.push_node(f)?, 0);
                    continue;
                }
                vs.note(Prod::VaryingConvergent);
                let x = *l;
                let f = NirNode { kind: Kind::Alu(Alu::Ffma), src: [x, Val::Const(F32_ZERO), x], bits: 32, width: 1 };
                *l = Val::Lane(vs.push_node(f)?, 0);
                if let Some(e) = converted.get_mut(nconverted) {
                    *e = (x, *l);
                    nconverted += 1;
                }
            }
        }
        let lea = vs.push(Kind::Lea { out: 1 }, [Val::Undef; 3])?;
        /* in word order (deqp_varylink2_vec_uniform: the uniform lane 1
         * stored last, at word 3) */
        let mut order = [(0u8, 0u8, 0u8); 4 * MAX_VARYINGS];
        let mut norder = 0;
        for k in 0..vs.nvar {
            for c in (0..vs.varyings[k].comps).filter(|&c| vs.masks[k] & (1 << c) != 0) {
                *order.get_mut(norder).ok_or(MaliError::VaryingLocation)? = (vs.lane_words[k][c as usize], k as u8, c);
                norder += 1;
            }
        }
        order[..norder].sort_unstable();
        for &(word, k, c) in &order[..norder] {
            let v = vs.varyings[k as usize];
            let lanes = varyings[v.location as usize].ok_or(MaliError::Defect(Defect::IrIndex))?;
            /* the output's store is per 16-byte slot: a slot's first
             * word past offset 0 is its `iadd` (constant second) */
            store(&mut vs, 1, lea, word, word.is_multiple_of(4), lanes[c as usize])?;
        }
    }
    /* the values of the invariant outputs, exact ([`Nir::mark_exact`]) */
    if exact {
        let mut roots = [Val::Undef; 4 * MAX_VARYINGS + 5];
        let mut nroots = 0;
        let mut root = |v: Val| {
            if let Some(r) = roots.get_mut(nroots) {
                *r = v;
                nroots += 1;
            }
        };
        for o in m.outputs.iter().filter(|o| o.is_invariant()) {
            match o.kind {
                IoKind::Position => p.iter().for_each(|&v| root(v)),
                IoKind::PointSize => point_size.iter().for_each(|&v| root(v)),
                IoKind::Varying => {
                    varyings.get(o.location as usize).copied().flatten().iter().flatten().for_each(|&v| root(v))
                }
                _ => {}
            }
        }
        vs.mark_exact(&roots[..nroots]);
    }
    if laddered {
        vs_ladder_flatten(&mut vs, group_of, pass_of, ladder_scalar);
    }
    /* a [`vs_chain16`] shader's dead fp32 and widened nodes do not keep
     * its products from fusing (Mesa's `nir_opt_dce` runs before
     * `nir_opt_algebraic_late`); its two products of one value left
     * unfused are one two-lane product ([`vectorize_cprod16`]) */
    if vs.chain16 {
        dce(&mut vs, None);
    }
    /* a [`vs_vchain16`] shader's likewise, and its folded products with
     * one lane read are that lane's ([`vs_vchain16_shrink`]); one with
     * more than the chain's own forms keeps the constant product's
     * refusal ([`vs_vchain16_plain`]) */
    if vs.vchain_built {
        dce(&mut vs, None);
        if !vs_vchain16_plain(&vs) {
            return Err(MaliError::ArithConstant);
        }
        vs_vchain16_shrink(&mut vs);
    }
    vs_shrink_pair_phis(&mut vs, &nest_pairs[..nnest_pairs])?;
    fuse(&mut vs);
    late_rules(&mut vs);
    dce(&mut vs, None);
    if vs.chain16 {
        vectorize_cprod16(&mut vs);
    }
    /* each live look-up's descriptor index: its sampler's rank by binding
     * among the samplers the live look-ups read (`textures_used` after
     * DCE; a look-up no output reads binds nothing), the fragment's rule
     * (nir_fs.rs `layout`; vslookup_149_rank.expect.json: `u_s2` then
     * `u_s0` read are handles 0x20011801 and 0x20001800) */
    let mut read = 0u64;
    for k in 0..vs.len {
        if let Kind::VsTex { sampler, .. } = vs.nodes[vs.order[k] as usize].kind {
            read |= 1u64.checked_shl(u32::from(sampler)).ok_or(MaliError::Defect(Defect::IrIndex))?;
        }
    }
    for k in 0..vs.len {
        if let Kind::VsTex { sampler, ref mut index, .. } = vs.nodes[vs.order[k] as usize].kind {
            *index = match vs_sampler_key(m, sampler) {
                /* a sampler in an array of structs: Mesa's location order */
                Some(key) => (0..64u8)
                    .filter(|&b| read & (1u64 << b) != 0)
                    .filter(|&b| vs_sampler_key(m, b).is_some_and(|k| k < key))
                    .count() as u8,
                None => (read & ((1u64 << sampler) - 1)).count_ones() as u8,
            };
        }
    }
    shrink(&mut vs, m)?;
    move_members16(&mut vs);
    vs_move_postprocess(&mut vs, scratch)?;
    /* a fragment expression the link moved in (`nir_opt_varyings`) is
     * cloned before the link's own `nir_opt_move` run (bifrost_nir.c:889),
     * so the loads it reads move twice: two attribute loads that share it
     * as their first user swap at each run and keep their order
     * (deqp_mixprec3_hp2_sum's moved `in0 + in1`: `a_in0`'s `.v3` load,
     * then `a_in1`'s, then the `FADD.f32`) */
    if !moved.is_empty() {
        opt_move(&mut vs, scratch)?;
    }
    /* `pan_nir_lower_bool_to_bitsize` makes the `i2i32` of a 16-bit
     * compare that a 32-bit `iand` reads right before that `iand`, where
     * the first run of `nir_move_comparisons` put the compare
     * (deqp_texmiscres_tv_rnd_2d_ivec: the texel compare's
     * `FCMP_OR.v2f16.lt.m1` and `S16_TO_S32` after the `ivecN ==` chain,
     * before the last `LSHIFT_AND.i32`); the compare then follows it */
    move_before_users_by(&mut vs, scratch, &|vs, id| {
        matches!(vs.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::I2i32), src: [Val::Lane(k, _), ..], .. }
            if matches!(vs.nodes[k as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, .. }))
            && vs
                .uses(id)
                .all(|(u, _)| matches!(vs.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::Iand), bits: 32, .. }))
    })?;
    /* and the `i2i32` a `float(b)` reads (`bcsel_pan`, `CSEL.u32.eq`) right
     * before that select, lane by lane (deqp_boolpix_bw_swz_bvec2_grg_vs:
     * `S16_TO_S32 r1, r0.h1`, its `CSEL`, then `S16_TO_S32 r0, r0^.h0` and
     * its `CSEL`) */
    move_before_users_by(&mut vs, scratch, &|vs, id| {
        matches!(vs.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::I2i32), src: [Val::Lane(k, _), ..], .. }
            if matches!(vs.nodes[k as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, .. }))
            && vs.uses(id).all(|(u, _)| {
                matches!(vs.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::B2f | Alu::Bcsel), bits: 32, .. })
            })
    })?;
    let _ = joined;
    /* one `nir_opt_move` run with `move_all` (bifrost_nir.c:375-381): the
     * loads (`nir_move_load_input`, `nir_move_load_ubo`), the compares
     * (`nir_move_comparisons`), the copies (`nir_move_copies`: a `vec2` of
     * fp16 halves, a `b2i32`) and the `load_const`s move in one backward
     * walk ([`move_all`]). A compare already right before its select keeps
     * its index, so a load that select reads lands after the compare
     * (deqp_fmavs_atan2_highp_float: `FCMP_OR.f32.ge.m1` of `a_in1.x`, then
     * `a_in0`'s `LD_ATTR_IMM`); `b2f`'s 1.0 stands between a compare and
     * its select, so two loads that compare keep their order
     * (deqp_vs16ref_cmp_eq_mediump_vec3: `a_in0`, then `a_in1`); a load
     * read by one compare alone follows it (deqp_ctrlres_vs_nested_bool's
     * `e`), and each compare stands before its first user
     * (vsarith_188_predif, deqp_intval_opvs_less_ivec4) */
    move_all(&mut vs, scratch, &|vs, id| {
        let k = vs.nodes[id as usize].kind;
        k.movable() || matches!(k, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i | Alu::Vec2))
    })?;
    /* an `inot` is a comparison to the pass too (`nir_alu_instr_is_comparison`,
     * nir.c:3313), and the pass runs twice on a vertex shader, before and
     * after `pan_nir_lower_bool_to_bitsize` (bifrost_nir.c:381 and the
     * link's run; measured on Mesa 26.2.1's per-pass NIR of
     * deqp_vsuarr_init_multi): the `inot` an `iand` reads beside a compare
     * ends up after that compare, `ior`, `ieq`, `inot`, `iand`
     * (`ICMP_OR.u32.eq.m1` then `LSHIFT_OR.i32 r2, 0x0, 0x0.b00, r2^.not`
     * before their `LSHIFT_AND.i32`) */
    /* an `inot` a 16-bit `iand` reads is read through the `i2i16` that
     * `pan_nir_lower_bool_to_bitsize` puts before the `iand`, so the second
     * run finds it before its user already, ahead of the compare beside it
     * (deqp_vsuniarr3_r99: `LSHIFT_OR.i32 r1, 0x0, 0x0.b00, u5.w1.not`, then
     * `FCMP_OR.v2f16`, then `LSHIFT_AND.v2i16`; [`vs_model_mask`] puts it
     * there) */
    move_before_users_by(&mut vs, scratch, &|vs, id| {
        matches!(vs.nodes[id as usize].kind, Kind::Alu(Alu::Inot))
            && !vs.uses(id).all(|(u, _)| vs.nodes[u as usize].bits == 16)
    })?;
    vs_mask_compares(&mut vs);
    move_compares16_late(&mut vs, scratch)?;
    Ok(vs)
}

/// Node `n` is convergent though a phi is behind it
/// (`nir_vertex_divergence_analysis`): it reads no attribute, look-up or
/// run-time indexed element, every phi behind it is a kept loop's header
/// phi, and every `break` of those loops tests such a value too. A header
/// phi is divergent by a divergent source or a divergent continue alone
/// (`visit_loop_header_phi`, nir_divergence_analysis.c:1450-1479), the
/// value after the loop by a divergent break (`visit_loop_exit_phi`,
/// :1488-1519).
fn loop_convergent(vs: &Nir<'_>, n: u16) -> bool {
    let header = |x: u16| vs.loops[..vs.nloops].iter().position(|r| r.header == vs.block[x as usize]);
    let quiet = |n: u16| {
        !vs.reads_node(n, |x, k| match k {
            Kind::Uniform { .. } | Kind::Alu(_) => false,
            Kind::Phi => header(x).is_none(),
            _ => true,
        })
    };
    if !quiet(n) {
        return false;
    }
    /* the loops whose phis are behind it; a break's test may bring another
     * loop's phi, whose breaks are looked at in their turn */
    let todo = core::cell::Cell::new(0u64);
    let mut done = 0u64;
    let marks = |n: u16| {
        vs.reads_node(n, |x, k| {
            if let (Kind::Phi, Some(l)) = (k, header(x)) {
                todo.set(todo.get() | 1u64.checked_shl(l as u32).unwrap_or(0));
            }
            false
        });
    };
    marks(n);
    while todo.get() & !done != 0 {
        let l = (todo.get() & !done).trailing_zeros();
        done |= 1 << l;
        for r in vs.ifs[..vs.nifs].iter().filter(|r| r.live && r.brk == Some(l as u8)) {
            match r.cond {
                Val::Const(_) => {}
                Val::Lane(c, _) | Val::Pair(c, _) if quiet(c) => marks(c),
                _ => return false,
            }
        }
    }
    true
}
