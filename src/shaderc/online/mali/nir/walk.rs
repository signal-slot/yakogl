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
    /* those of `phis` an `if` of a divergent condition joined (an
     * attribute behind it): the link's phi is divergent
     * (`nir_divergence_analysis` of an `if`'s merge), so a lane both
     * sides store as one constant is interpolated, not flat
     * (deqp_varyconst_allfeat_vs_88) */
    let mut phis_divergent = 0u64;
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
    /* the origins of an `if` the walk folds (`nir_opt_dead_cf`), per depth:
     * before it (`2 * depth`) and after its then side (`2 * depth + 1`), so
     * that the side the fold drops leaves no origin of its own stores
     * (random.all_features.vertex.88: `v_color`'s lanes keyed to the dead
     * side's `log(log(d + ..))`, uniforms alone, made its constant lanes
     * flat beside `-m`; Mesa's are interpolated,
     * deqp_varyconst_allfeat_vs_88). A kept `if` is not looked at here. In
     * the arena, for the frame size reason of `ifs` */
    let folded_origins = scratch
        .alloc_filled(2 * VS_IF_DEPTH, ([[0u16; 4]; MAX_LOCALS], [[0u16; 4]; MAX_VARYINGS]))
        .map_err(|_| MaliError::OutOfScratch)?;
    /* the loop being walked ([`Step::LoopBegin`]) */
    let mut lp = VsLoop::None;
    /* the loops around it, innermost last (a nested counted loop,
     * [`vs_loop_shape`]) */
    let mut outer = [VsLoop::None; 4];
    let mut nouter = 0;
    let mut kept_loop: Option<KeptLoop> = None;
    /* the kept loop around `kept_loop`: a kept loop in a kept loop, each
     * with no jumps (deqp_loops2_vs_for_uni_nested) */
    let mut outer_kept: Option<KeptLoop> = None;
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
    /* [`vs_vchain16`] built an operation of this shader */
    let mut vchain_built = false;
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
                    vs_kept_begin(&mut vs, m, body, w.locals, false, &mut kept_loop)?;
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
                    vs_kept_begin(&mut vs, m, body, w.locals, false, &mut kept_loop)?;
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
                vs_kept_begin(&mut vs, m, body, w.locals, false, &mut kept_loop)?;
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
                vs_kept_begin(&mut vs, m, body, w.locals, true, &mut kept_loop)?;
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
                let cond = ifs.get(nifs).and_then(Option::as_ref).map(|f| f.cond);
                let divergent_if = matches!(cond, Some(Val::Lane(n, _)) if !vs.convergent(n));
                /* a folded `if` that keeps its then side: the origins after
                 * it (the else side's are those it left) */
                if let (Some(Val::Const(c)), Some(&s)) = (cond, folded_origins.get(2 * nifs + 1)) {
                    if c != 0 {
                        (local_origins, varying_origins) = s;
                    }
                }
                let before = phis;
                phis = 0;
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
                if divergent_if {
                    phis_divergent |= phis;
                }
                phis |= before;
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
            /* a negated literal glsl.rs leaves to the walk, read by more
             * than one product (`-2.0 * a` of a matrix), is the fp16 pair
             * arm's ([`vs_alu16`]); in any other arm (a mat3's or mat4's
             * column, a highp one) Mesa's `fneg(fadd(a, a))` has no
             * reference (deqp_cfold3_fn_datatypes_mat3_vs,
             * deqp_arithconst2_negmat4_vs): refused by name */
            IrOp::Alu(AluOp::Fmul, s)
                if neg_literal_operand(m, &s)
                    && !(vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_pairs16(&vs, m, w, &s, width)?) =>
            {
                return Err(MaliError::ArithConstant);
            }
            /* a mediump vector product or sum of a shader that halves a
             * mediump vector local's swizzled lanes again and again: fp16
             * on the narrowed pairs the chain started from, its constants
             * folded ([`vs_vchain16`]); not the product an `exp2` reads,
             * which is `exp`'s `x * log2 e`, made fp16 under its kernel
             * ([`vs_kernel16`]: deqp_vskern16_exp beside its
             * `color = color * 0.50`) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
                if vs.chain16v
                    && !m
                        .instrs
                        .iter()
                        .any(|op| matches!(op, IrOp::Alu(AluOp::Fexp2, e) if e[0].val == ValueId(id.0)))
                    && kept_loop.is_none()
                    && outer_kept.is_none()
                    && width >= 2
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_vchain16_operands(&vs, m, w, &s, width)? =>
            {
                let mut x = [[Val::Undef; 4]; 2];
                for (k, xk) in x.iter_mut().enumerate() {
                    for (i, l) in xk.iter_mut().enumerate().take(width) {
                        *l = lane(w, s[k], i);
                    }
                }
                vs_vchain16(&mut vs, a, &x, width, &mut out)?;
                vchain_built = true;
            }
            /* such a shader's vector insert at a constant index (`tmp[i] =
             * coords.x` of an unrolled loop): a mixed pair is a 16-bit
             * select under the constant mask ([`vs_vchain16_select`]) */
            IrOp::Alu(AluOp::Bcsel, s)
                if vs.chain16v
                    && kept_loop.is_none()
                    && outer_kept.is_none()
                    && width >= 2
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_vchain16_select_ok(&vs, m, w, &s, width)? =>
            {
                vs_vchain16_select(&mut vs, w, &s, width, &mut out)?;
                vchain_built = true;
            }
            /* and its read of an array of mediump vectors at a run-time
             * index: the index bisected, each pair selected at 16 bits
             * ([`vs_vchain16_index`]) */
            IrOp::Alu(AluOp::Bcsel, s)
                if vs.chain16v
                    && kept_loop.is_none()
                    && outer_kept.is_none()
                    && width >= 2
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_vchain16_index_ok(&vs, m, w, &s, width)?.is_some() =>
            {
                let (ent, n) = vs_vchain16_index_ok(&vs, m, w, &s, width)?.ok_or(MaliError::Defect(Defect::IrIndex))?;
                let Some(&IrOp::Alu(AluOp::Ieq, [i, ..])) = m.def(s[0].val) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                vs_vchain16_index(&mut vs, w, i, &ent[..n], width, &mut out)?;
                vchain_built = true;
            }
            /* a product or sum the front end classed mediump over a
             * mediump local's narrowed lanes and constants: fp16, in lane
             * pairs ([`vs_alu16`]) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_pairs16(&vs, m, w, &s, width)? =>
            {
                vs_alu16(&mut vs, a, m, w, &s, width, id.0 as usize, &mut out)?;
            }
            /* a scalar mediump product or sum of a shader that halves a
             * mediump local again and again: fp16, its constant chains
             * folded ([`vs_chain16`]) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd), s)
                if vs.chain16
                    && width == 1
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_chain16_operands(&vs, m, w, &s)? =>
            {
                out[0] = vs_chain16(&mut vs, a, [lane(w, s[0], 0), lane(w, s[1], 0)])?;
            }
            /* a mediump product of a mediump local's lanes, one
             * attribute's, and one constant: fp16 on the load's narrowed
             * pairs ([`vs_fmul16_input`]) */
            IrOp::Alu(AluOp::Fmul, s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_fmul16_input_ok(&vs, m, w, &s, width, ValueId(id.0))?.is_some() =>
            {
                let k = vs_fmul16_input_ok(&vs, m, w, &s, width, ValueId(id.0))?
                    .ok_or(MaliError::Defect(Defect::IrIndex))?;
                /* a float local's one lane, repeated as the front end
                 * repeats it ([`vs_fmul16_width`]) */
                let wd = vs_fmul16_width(m, w, &s, k, width, ValueId(id.0));
                vs_fmul16_input(&mut vs, w, &s, k, wd, &mut out)?;
                if wd == 1 {
                    let x = out[0];
                    out[1..width].fill(x);
                }
            }
            /* one over fp16 uniforms and mediump attributes: fp16 too, the
             * uniform's words read whole ([`vs_alu16u`]) */
            IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd | AluOp::Ffma | AluOp::Fneg), s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_uniform16(&vs, m, w, a, &s, width)? =>
            {
                if a == AluOp::Fmul && is_attr_vec_mat_term(m, a, &s) {
                    vs_mat16_inputs(&mut vs, m, &s)?;
                }
                vs_alu16u(&mut vs, a, m, w, &s, width, &mut out)?;
            }
            /* a kept loop's head test of its fp16 counter ([`vs_kept_cmp16`]) */
            IrOp::Alu(AluOp::Flt, s)
                if kept_loop.is_some()
                    && width == 1
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_kept_cmp16(&vs, w, &s).is_some() =>
            {
                let [x, y] = vs_kept_cmp16(&vs, w, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let nd = NirNode { kind: Kind::Alu(Alu::Fcmp(Cmpf::Lt)), src: [x, y, Val::Undef], bits: 16, width: 1 };
                out[0] = Val::Lane(vs.push_node(nd)?, 0);
            }
            /* the mediump sum an `int()` alone reads, of a mediump
             * attribute's lane and a constant ([`vs_f2i_sum16`]): fp16 */
            IrOp::Alu(AluOp::Fadd, s)
                if width == 1
                    && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                    && vs_f2i_sum16(&vs, m, w, ValueId(id.0), &s)?.is_some() =>
            {
                let (n, c, k) =
                    vs_f2i_sum16(&vs, m, w, ValueId(id.0), &s)?.ok_or(MaliError::Defect(Defect::IrIndex))?;
                let x = vs_narrow_input(&mut vs, n, c)?;
                let k = Val::Const(u32::from(crate::shaderc::online::mesa_fold::f32_to_f16(f32::from_bits(k))));
                out[0] = Val::Lane(vs_node16w(&mut vs, Alu::Fadd, [x, k, Val::Undef], 1)?, 0);
            }
            /* `abs` of a mediump local's lanes (mediump attributes'): fp16,
             * one lane at a time ([`vs_fabs16`]) */
            IrOp::Alu(AluOp::Fabs, s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_abs16(&vs, m, w, &s, width)? =>
            {
                vs_fabs16(&mut vs, m, w, &s, width, &mut out)?;
            }
            /* `fract` of the same lanes: fp16 too ([`vs_ffract16`]) */
            IrOp::Alu(AluOp::Ffract, s)
                if vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium && vs_abs16(&vs, m, w, &s, width)? =>
            {
                vs_ffract16(&mut vs, m, w, &s, width, &mut out)?;
            }
            /* `ceil` and `sign` of the same lanes ([`ceilsign16::vs_ceilsign16`]) */
            IrOp::Alu(a @ (AluOp::Fceil | AluOp::Fsign), s)
                if super::ceilsign16::vs_ceilsign16(&mut vs, m, w, a, &s, width, id.0, &mut out)? => {}
            IrOp::Alu(a, s) => {
                /* a mediump operation of a lowp or mediump sampler's texels
                 * other than the fp16 arms' is fp16 in Mesa too, a form
                 * this fp32 walk does not build (mali-vs-lookups.md §7) */
                let medium = vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium;
                if medium
                    && (0..super::super::nir_fs::ir_arity(a)).any(|k| {
                        (0..width.max(1)).any(|i| {
                            matches!(lane(w, s[k], i), Val::Lane(n, _)
                                if matches!(vs.nodes[n as usize].kind, Kind::VsTex { medium: true, .. }))
                        })
                    })
                {
                    return Err(MaliError::TexVertex);
                }
                /* lanes an arm makes for every lane at once, at lane 0 */
                let mut held = [Val::Undef; 4];
                let mut held2 = [Val::Undef; 4];
                let split = if a == AluOp::Fmul { split_const(w, &s, width) } else { [false; 2] };
                /* the operands' lanes, a 16-bit one widened ([`vs_widen`]) */
                let mut xs = [[Val::Undef; 4]; 3];
                for (k, xk) in xs.iter_mut().enumerate().take(super::super::nir_fs::ir_arity(a)) {
                    for (i, x) in xk.iter_mut().enumerate().take(width.max(1)) {
                        /* but the fp16 sum an `int()` reads ([`vs_f2i_sum16`]) */
                        let v = lane(w, s[k], i);
                        let sum16 = a == AluOp::F2i
                            && matches!(v, Val::Lane(n, 0) if vs.nodes[n as usize]
                                == NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, ..vs.nodes[n as usize] }
                                && matches!(vs.nodes[n as usize].src[1], Val::Const(_)));
                        *x = if sum16 { v } else { vs_widen(&mut vs, v)? };
                    }
                }
                /* an invariant output's sum or product of a 16-bit value
                 * and another run-time one that no fp16 arm took: the highp
                 * `gl_Position += vec4(value.xyz / 1.0 + a_input.xyz * 0.1,
                 * 1.0)` in a loop (deqp_vscprod_inv_loop3_lowp, Mesa's 82
                 * words against 99 here), the mediump `a_input + 0.05 *
                 * vec4(fract(value.xyz / 1.0e2), 1.0)`
                 * (deqp_loops2_vs_inv_mediump_2, Mesa's all at 16 bits).
                 * Mesa's words are not this fp32 walk's, so they keep the
                 * refusal they had */
                if matches!(a, AluOp::Fadd | AluOp::Fmul) && vs.exact_build {
                    let half16 = |v: Val| matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 16);
                    let konst = |v: Val| matches!(v, Val::Const(_));
                    if (0..2)
                        .any(|k| (0..width.max(1)).any(|i| half16(lane(w, s[k], i)) && !konst(lane(w, s[1 - k], i))))
                    {
                        return Err(MaliError::ArithConstant);
                    }
                }
                /* a constant times a 16-bit product with a constant
                 * ([`vs_fmul16_input`]'s) that the pair arm did not take (a
                 * vec3's, whose third lane is alone): Mesa's is fp16 too,
                 * folded (nir_opt_algebraic.py:2406) or, exact, kept; this
                 * fp32 walk has neither form: refused by name */
                if a == AluOp::Fmul && medium {
                    let cprod = |v: Val| {
                        matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
                            NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, src: [_, Val::Const(_), _], .. }))
                    };
                    let konst = |v: Val| matches!(v, Val::Const(_));
                    if (0..2).any(|k| (0..width.max(1)).any(|i| konst(lane(w, s[k], i)) && cprod(lane(w, s[1 - k], i))))
                    {
                        return Err(MaliError::ArithConstant);
                    }
                }
                /* `degrees`: Mesa's factor is the literal 57.29578
                 * (builtin_functions.cpp `_degrees`, 0x42652EE1), the front
                 * end's `180.0 / PI` in fp32 one ulp below it; this fp32
                 * product takes Mesa's word, as the fragment walk's
                 * (deqp_constprod_constchain_degrees_vs's FAU word). At 16
                 * bits both round to the same half */
                if a == AluOp::Fmul {
                    const DEGREES: u32 = (180.0 / core::f32::consts::PI).to_bits();
                    for (k, xk) in xs.iter_mut().enumerate().take(2) {
                        if matches!(m.def(s[k].val), Some(IrOp::ConstF32(c)) if c.iter().all(|&b| b == DEGREES)) {
                            *xk = [Val::Const(DEGREES + 1); 4];
                        }
                    }
                }
                /* a mediump compare against a constant: at 16 bits, every
                 * lane at once ([`vs_cmp16`]) */
                let lanes = match vs_cmp16_ok(&vs, m, w, a, &s, width)? {
                    Some((k, wd)) => {
                        vs_cmp16(&mut vs, w, a, &s, k, wd, &mut out)?;
                        0
                    }
                    None => width,
                };
                /* a mediump kernel of a vec3 or vec4 runs lane by lane in
                 * Mesa's narrowing groups ([`vs_kernel_groups`]) */
                let ord = if medium { vs_kernel_groups(&vs, a, &xs[0], lanes) } else { [0, 1, 2, 3] };
                for &l in ord.iter().take(lanes) {
                    let o = &mut out[l];
                    let x = |k: usize| xs[k][l];
                    /* a lane past an operand's: the front end gives a
                     * built-in or a `++` of a narrower local the width of
                     * its result (`abs` of a `vec2` local, four lanes), and
                     * Mesa's operation has the operand's width, so nothing
                     * is computed for the lane (deqp_varylink_op_abs_vec2:
                     * the `abs` of two lanes only). A reduction reads its
                     * operands whole at lane 0 */
                    let reduces = matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball);
                    /* a select with one undef arm is its other arm
                     * (nir_opt_undef.c `opt_undef_csel`): the `bcsel(i ==
                     * k, x, old)` the front end makes of a store at a
                     * run-time index (`tmp[ui_zero] = x`) into a local not
                     * yet written (deqp_posvaryres_struct_local_loop) */
                    if a == AluOp::Bcsel && x(0) != Val::Undef && (x(1) == Val::Undef) != (x(2) == Val::Undef) {
                        *o = if x(1) == Val::Undef { x(2) } else { x(1) };
                        continue;
                    }
                    /* atan's sign: the front end's `fabs(t) * fsign(x)`
                     * (builtin_call.rs `atan`) is Mesa's `nir_copysign(t,
                     * x)`, `ior(iand(t, 0x7fffffff), iand(x, 0x80000000))`
                     * with the sign's mask built first (nir_builtin_builder.h;
                     * deqp_fmaloc_fma_atan: `LSHIFT_AND.i32 r1, r2^, 0x0.b00,
                     * u9.w0`, `LSHIFT_AND.i32 r0, r0^, 0x0.b00, 0x7FFFFFFF`,
                     * `LSHIFT_OR.i32`), on the vector before it is
                     * scalarised: every lane's sign mask, every lane's
                     * magnitude, then each lane's `ior` (made at lane 0,
                     * `held`). The `fsign` only it reads is not built
                     * ([`atan_vs::is_atan_fsign`]). An `atan` of constants
                     * is the op-by-op fold below, and a mediump one is
                     * fp16 in Mesa (K11 of
                     * docs/notes/mali-fmares2-lowering.md), no form here */
                    if a == AluOp::Fsign && atan_vs::is_atan_fsign(m, id.0 as usize) && !matches!(x(0), Val::Const(_)) {
                        if medium {
                            return Err(MaliError::Arithmetic);
                        }
                        *o = Val::Undef;
                        continue;
                    }
                    if let Some((t, sx)) = atan_vs::atan_sign(m, a, &s).filter(|_| !medium) {
                        let u = Val::Undef;
                        let tv = |i: usize| {
                            lane(w, ir::Src { val: t.val, swizzle: [t.swizzle[s[0].swizzle[i] as usize & 3]; 4] }, 0)
                        };
                        let xv = |i: usize| {
                            lane(w, ir::Src { val: sx.val, swizzle: [sx.swizzle[s[1].swizzle[i] as usize & 3]; 4] }, 0)
                        };
                        if l == 0 {
                            let live = |i: usize| !matches!(tv(i), Val::Const(_) | Val::Undef) && xv(i) != Val::Undef;
                            for (i, h) in held.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                                let xi = vs_widen(&mut vs, xv(i))?;
                                *h = vs.alu(Alu::Iand, xi, Val::Const(0x8000_0000), u)?;
                            }
                            for (i, h) in held2.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                                *h = vs.alu(Alu::Iand, tv(i), Val::Const(0x7fff_ffff), u)?;
                            }
                        }
                        /* a lane of constants among the others (`atan(vec4(c,
                         * c, 0, 0))`, random.trigonometric.vertex.17) is
                         * NIR's constant fold of the same `ior`/`iand` */
                        if let (Val::Const(ct), Val::Const(cx)) = (tv(l), xv(l)) {
                            *o = Val::Const((ct & 0x7fff_ffff) | (cx & 0x8000_0000));
                            continue;
                        }
                        if matches!(tv(l), Val::Const(_)) {
                            return Err(MaliError::Arithmetic);
                        }
                        *o = if held[l] == Val::Undef { u } else { vs.alu(Alu::Ior, held2[l], held[l], u)? };
                        continue;
                    }
                    if !reduces && (0..super::super::nir_fs::ir_arity(a)).any(|k| x(k) == Val::Undef) {
                        *o = Val::Undef;
                        continue;
                    }
                    /* a mediump operation on a built-in kernel's result
                     * (`tan`'s `sin(x) * (1.0 / cos(x))`, `log`'s `log2(x) *
                     * ln 2`), or a kernel of a computed mediump operand
                     * (`exp`'s `exp2(x * log2 e)`): Mesa's are fp16 around
                     * the fp32 kernel (deqp_arith_op_angle_tan_vs_mediump:
                     * `FRCP.f16`, `FMA.v2f16`), arith step 6, no form in
                     * this fp32 walk. `pow`'s `exp2(log2(a) * b)` is the
                     * one `fpow` at either precision
                     * (deqp_arith_op_exponential_pow_vs_mediump) */
                    if medium {
                        /* the forms built fp16 around the kernel ([`vs_kernel16`]) */
                        if let Some(v) = vs_kernel16(&mut vs, m, w, a, id.0, &s, l, lanes)? {
                            *o = v;
                            continue;
                        }
                        let kernel = |v: Val| {
                            matches!(
                                vs_alu_of(&vs, v),
                                Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow, _))
                            )
                        };
                        let arity = super::super::nir_fs::ir_arity(a);
                        let pow_inner = a == AluOp::Fmul
                            && m.instrs
                                .iter()
                                .any(|op| matches!(op, IrOp::Alu(AluOp::Fexp2, e) if e[0].val == ValueId(id.0)));
                        if (0..arity).any(|k| kernel(x(k))) && !pow_inner {
                            return Err(MaliError::Arithmetic);
                        }
                        let pow = matches!(vs_alu_of(&vs, x(0)), Some((Alu::Fmul, [p, q, _]))
                            if vs.is_alu(p, Alu::Flog2) || vs.is_alu(q, Alu::Flog2));
                        /* a mediump kernel of a vec3 or a vec4 (`sin`,
                         * `cos` of three lanes or four, `exp2`, `log2` of
                         * four): compared with Mesa's words for the lanes
                         * of one attribute's load, which run in its
                         * narrowing groups ([`vs_kernel_groups`],
                         * deqp_arithres_vswide_*). Any other operand of
                         * that many lanes has no reference: refused, not
                         * guessed */
                        /* (a scalar's operand is one lane in every lane) */
                        let n =
                            (0..lanes).filter(|&i| xs[0][i] != Val::Undef && !xs[0][..i].contains(&xs[0][i])).count();
                        let wide = match a {
                            AluOp::Fsin | AluOp::Fcos => n > 2,
                            AluOp::Fexp2 | AluOp::Flog2 => n > 3 && !pow,
                            _ => false,
                        };
                        let load = |v: Val| match v {
                            Val::Lane(n, _)
                                if matches!(
                                    vs.nodes[n as usize],
                                    NirNode { kind: Kind::Input { .. }, bits: 32, .. }
                                ) =>
                            {
                                Some(n)
                            }
                            _ => None,
                        };
                        if wide
                            && !(0..lanes)
                                .filter(|&i| xs[0][i] != Val::Undef)
                                .all(|i| load(xs[0][i]).is_some() && load(xs[0][i]) == load(xs[0][0]))
                        {
                            return Err(MaliError::Arithmetic);
                        }
                        if matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2)
                            && vs_alu_of(&vs, x(0)).is_some()
                            && !(a == AluOp::Fexp2 && pow)
                        {
                            return Err(MaliError::Arithmetic);
                        }
                    }
                    /* a mediump sum or product of two constants: fp16 at
                     * each step, every constant rounded to half and every
                     * result too (lower_precision, then
                     * `nir_opt_constant_folding` at 16 bits; [`fold16`]).
                     * deqp_constop_mat3sub_vs's `in0 - in1` and the sum of
                     * its columns: x is -2^-11 (`0x9000`) where fp32 gives
                     * -2.98e-8, which no fp16 holds. A result fp16 holds
                     * only as a subnormal keeps the fp32 fold */
                    if let (AluOp::Fadd | AluOp::Fmul, Val::Const(p), Val::Const(q)) = (a, x(0), x(1)) {
                        if medium {
                            if let Ok(c) = fold16(a, p, q) {
                                *o = Val::Const(c);
                                continue;
                            }
                        }
                    }
                    /* a statement of a product of compare results */
                    if a == AluOp::Fmul && l == 0 && width <= 1 {
                        if let Some(v) = vs_chain_step(&mut vs, m, mask_chains, id.0, &s, x(0), x(1))? {
                            *o = v;
                            continue;
                        }
                    }
                    *o = match a {
                        AluOp::Fadd => vs_fadd(&mut vs, m, &s, x(0), x(1))?,
                        AluOp::Fneg => vs.alu(Alu::Fneg, x(0), Val::Undef, Val::Undef)?,
                        /* `a / b` is `a * rcp(b)` from the front end */
                        AluOp::Frcp => vs.alu(Alu::Frcp, x(0), Val::Undef, Val::Undef)?,
                        /* a lane past the source's: the front end gives
                         * `normalize`'s product of a vec3 and its `rsq` four
                         * lanes (builtin_call.rs), the last undefined */
                        AluOp::Fmul if x(0) == Val::Undef || x(1) == Val::Undef => Val::Undef,
                        /* `atan`'s `fabs(t) * fsign(x)` is Mesa's
                         * `copysign(t, x)` ([`vs_atan_sign`]) */
                        AluOp::Fmul
                            if vs_atan_sign(m, &s).is_some()
                                && !(matches!(x(0), Val::Const(_)) && matches!(x(1), Val::Const(_))) =>
                        {
                            let (t, xv) = vs_atan_sign(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
                            let (t, xv) = (lane(w, t, l), lane(w, xv, l));
                            let sign = vs.alu(Alu::Iand, xv, Val::Const(0x8000_0000), Val::Undef)?;
                            let mag = vs.alu(Alu::Iand, t, Val::Const(0x7fff_ffff), Val::Undef)?;
                            vs.alu(Alu::Ior, mag, sign, Val::Undef)?
                        }
                        /* `refract`'s `eta * (eta * (1.0 - d * d))`
                         * ([`refract_eta2`]) */
                        AluOp::Fmul if !medium && refract_eta2(m, &s).is_some() => {
                            let e = refract_eta2(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
                            let e = vs_widen(&mut vs, lane(w, e, l))?;
                            let inner = vs.alu(Alu::Fmul, e, x(1), Val::Undef)?;
                            vs.alu(Alu::Fmul, e, inner, Val::Undef)?
                        }
                        /* `asin`'s sign times its body, Mesa's operand order
                         * ([`is_asin_sign`]) */
                        AluOp::Fmul if is_asin_sign(m, &s) => vs.alu(Alu::Fmul, x(1), x(0), Val::Undef)?,
                        /* `smoothstep`'s last product: the front end's `(t *
                         * t) * (3.0 - 2.0 * t)` is Mesa's `t * (t * (3.0 -
                         * 2.0 * t))` (builtin_functions.cpp `_smoothstep`, as
                         * nir_fs.rs; gm2_fma_3..5: `FMA.f32 r2, r1, r2^,
                         * 0x0.neg`, then `FMA.f32 r1, r1^, r2^, 0x0.neg`) */
                        AluOp::Fmul if vs_smoothstep_tail(&vs, x(0), x(1)).is_some() => {
                            let t = vs_smoothstep_tail(&vs, x(0), x(1)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                            let ti = vs.alu(Alu::Fmul, t, x(1), Val::Undef)?;
                            vs.alu(Alu::Fmul, t, ti, Val::Undef)?
                        }
                        /* a constant over a product read once (:2393); not
                         * a lane whose zero only the back end folds
                         * ([`split_const`], [`vs_fmul`]). The other lanes of
                         * such a vector take the rule once the back end has
                         * scalarised them (deqp_varylink_draw_multi's
                         * `vec4(u * color, 1.0) * 0.5`: `u * 0.5` first,
                         * `FMA.f32 r0, u3.w1, 0x38000000.h1, r0^.neg`, then
                         * each lane's `FMA.f32 r, r0, a, 0.5`) */
                        AluOp::Fmul
                            if medium && vs_cmp_side(&vs, x(0)).is_some() && vs_cmp_side(&vs, x(1)).is_some() =>
                        {
                            match vs_cmp_and(&mut vs, x(0), x(1))? {
                                Some(v) => v,
                                None => vs_fmul(&mut vs, split, x(0), x(1))?,
                            }
                        }
                        /* the product of two `b2f` of a 32-bit integer's
                         * compare against 0 (dEQP's `compare_ivecN`, the
                         * product of `compare_int`s of an int uniform's
                         * words): `b2f(iand(a, b))` and `ieq(umax(x, y), 0)`
                         * ([`vs_zero_and`]) */
                        AluOp::Fmul if vs_zero_test(&vs, x(0)).is_some() && vs_zero_test(&vs, x(1)).is_some() => {
                            vs_zero_and(&mut vs, x(0), x(1))?
                        }
                        /* any other product of two `b2f` of 32-bit
                         * booleans: `b2f(iand(a, b))` (nir_opt_algebraic.py:1679),
                         * the `iand` of a compare its `ICMP_AND` (opt.rs
                         * `fuse_cmp`); deqp_unif2_arr_int_array's three
                         * `compare_int`s: `ICMP_OR.u32.eq.m1`, two
                         * `ICMP_AND.u32.eq.m1`, one `CSEL.u32.eq`;
                         * arr_bool_array's `[0] == false`, `[1] == true`,
                         * `[2] == true`: `LSHIFT_OR.i32 .. u5.w1.not`, two
                         * `LSHIFT_AND.i32` ([`vs_b2f_mask`]) */
                        AluOp::Fmul if vs_b2f_mask(&vs, m, x(0)).is_some() && vs_b2f_mask(&vs, m, x(1)).is_some() => {
                            vs_b2f_and(&mut vs, m, x(0), x(1))?
                        }
                        AluOp::Fmul if split == [false; 2] || !(is_zero(x(0)) || is_zero(x(1))) => {
                            match vs_fmul_const_up(&mut vs, m, &s, x(0), x(1))? {
                                Some(v) => v,
                                None => vs_fmul(&mut vs, split, x(0), x(1))?,
                            }
                        }
                        AluOp::Fmul => vs_fmul(&mut vs, split, x(0), x(1))?,
                        /* a matrix product's last term by a `w` of 1.0
                         * (`M * vec4(p, 1.0)`): `fmul(c3, 1.0)` is `c3`
                         * (nir_opt_algebraic.py:292) and the term `fadd(acc,
                         * c3)`, the sum first as GLSL's `add(acc, term)`
                         * (S1 of docs/notes/mali-vs-constant-products.md,
                         * vsfold_one.expect.json's `FADD.f32 r1, r1^,
                         * u9.w0`). A sum of two terms is S2, which moves the
                         * column into the first term, every lane's
                         * `ffma(c0, x, c3)` first, then every lane's
                         * `ffma(c1, y, ..)` (made at lane 0, `held`;
                         * gm2_arithconst_1's `vec4(position, 0.0, 1.0)`,
                         * [`vs_two_terms`]) */
                        AluOp::Ffma
                            if is_mat_term(m, &s) && mat_column(m, &s) == Some(3) && x(1) == Val::Const(F32_ONE) =>
                        {
                            vs.note(Prod::MatProduct);
                            if l == 0 && vs_two_terms(&vs, x(2)).is_some() {
                                let mut terms = [[Val::Undef; 4]; 4];
                                for (i, t) in terms.iter_mut().enumerate().take(width) {
                                    *t = vs_two_terms(&vs, lane(w, s[2], i)).ok_or(MaliError::ArithConstant)?;
                                }
                                let mut first = [Val::Undef; 4];
                                for (i, f) in first.iter_mut().enumerate().take(width) {
                                    *f = vs.alu(Alu::Ffma, terms[i][0], terms[i][1], lane(w, s[0], i))?;
                                }
                                for (i, h) in held.iter_mut().enumerate().take(width) {
                                    *h = vs.alu(Alu::Ffma, terms[i][2], terms[i][3], first[i])?;
                                }
                            }
                            match held[l] {
                                Val::Undef if vs_two_terms(&vs, x(2)).is_some() => {
                                    return Err(MaliError::ArithConstant);
                                }
                                Val::Undef => vs.alu(Alu::Fadd, x(2), x(0), Val::Undef)?,
                                h => h,
                            }
                        }
                        /* any other term by 1.0 or -1.0 (a `w` of -1.0, a
                         * `z` of 1.0): NIR's rules
                         * (:311-314) meet it inside the vector sums of the
                         * product, which no reference draws in this stage */
                        AluOp::Ffma
                            if is_mat_term(m, &s)
                                && [x(0), x(1)].iter().any(|v| matches!(v, Val::Const(F32_ONE | F32_MINUS_ONE))) =>
                        {
                            return Err(MaliError::ArithConstant);
                        }
                        /* a mat3's or mat2's column has no lane past its rows
                         * (the front end's term is four lanes wide) */
                        AluOp::Ffma if is_mat_term(m, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) => Val::Undef,
                        /* earlier terms folded away: Mesa's order of the
                         * sum's first two products ([`vs_mat_refold`]),
                         * every lane's head first, at lane 0 (`held`) */
                        AluOp::Ffma if is_mat_term(m, &s) => {
                            vs.note(Prod::MatProduct);
                            let column = mat_column(m, &s);
                            let t = |i: usize| [xs[0][i], xs[1][i], xs[2][i]];
                            /* a mat3's or mat2's lane past its rows is undef */
                            let rows = |i: &usize| xs[0][*i] != Val::Undef && xs[2][*i] != Val::Undef;
                            if l == 0 && (0..width).filter(rows).all(|i| vs_mat_refold(&vs, column, t(i)).is_some()) {
                                let mut head = [Val::Undef; 4];
                                for (i, h) in head.iter_mut().enumerate().take(width).filter(|(i, _)| rows(i)) {
                                    *h = vs.alu(Alu::Fmul, xs[0][i], xs[1][i], Val::Undef)?;
                                }
                                for (i, h) in held.iter_mut().enumerate().take(width).filter(|(i, _)| rows(i)) {
                                    *h = match vs_mat_refold(&vs, column, t(i)) {
                                        Some(MatRefold::Swap([p, q])) => vs.alu(Alu::Ffma, p, q, head[i])?,
                                        _ => head[i],
                                    };
                                }
                            }
                            match held[l] {
                                Val::Undef => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                                h => h,
                            }
                        }
                        /* the front end's `mod(x, y)`: `FMA.f32 r0,
                         * y.neg, floor, x` (gl_test case 221, gm2_fma_6) */
                        AluOp::Ffma if is_fmod(m, &s) => vs_fmod(&mut vs, x(2), x(0), x(1))?,
                        /* `cross(a, b)`: the front end's `ffma(a.yzx, b.zxy,
                         * fneg(fmul(a.zxy, b.yzx)))` is what Mesa's late
                         * fusion makes of GLSL's `a.yzx * b.zxy - a.zxy *
                         * b.yzx`, the first product fused and the `fneg` the
                         * addend's `.neg` (vsfma_cross.expect.json,
                         * docs/notes/mali-vs-fma.md) */
                        AluOp::Ffma if is_cross(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                        /* `mix(a, b, t)`: Mesa's `lower_flrp` makes `a + t
                         * * (b - a)`, the front end's `ffma(t, b - a, a)`
                         * (gm2_fma_7: every lane's `FADD.f32 d, b, a.neg`,
                         * then `FMA.f32 r, t, d, a`); `smoothstep`'s `3.0 -
                         * 2.0 * t`, `FMA.f32 r, 0x40000000.neg, t, 3.0`
                         * (gm2_fma_3..5) */
                        AluOp::Ffma if is_mix(m, &s) || is_smoothstep_inner(m, &s) => {
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* `reflect(I, N)`: `dot(N, I) * -2.0` is
                         * `fneg(fadd(d, d))` (`fmul(a, 2.0)`, then the
                         * `fneg` taken up the product), the `fneg` the
                         * `.neg` of each lane's `FMA.f32 r, d.neg, N, I`
                         * (gm2_fma_8: `FADD.f32 r4, r4^, r4^`); made once
                         * at lane 0 (`held`) */
                        AluOp::Ffma if is_reflect(m, &s) => {
                            if l == 0 {
                                let Some(IrOp::Alu(_, [d, ..])) = m.def(s[0].val) else {
                                    return Err(MaliError::Defect(Defect::IrIndex));
                                };
                                let d = lane(w, *d, 0);
                                let d2 = vs.alu(Alu::Fadd, d, d, Val::Undef)?;
                                held[0] = vs.alu(Alu::Fneg, d2, Val::Undef, Val::Undef)?;
                            }
                            vs.alu(Alu::Ffma, held[0], x(1), x(2))?
                        }
                        /* `reflect(I, N)` of mediump floats: Mesa's
                         * `ffma(-(N + N), I * N, I)` at 16 bits, each
                         * attribute lane narrowed alone, I first
                         * (deqp_fmares_k7_reflect_mediump_float: `FADD.f32
                         * r0.h0` of I and of N, `FADD.v2f16 r2, r1.h00,
                         * r1.h00`, `FMA.v2f16 r1, r0.h00, r1^.h00, 0x0.neg`,
                         * `FMA.v2f16 r0, r2^.neg.h00, r1^.h00, r0^.h00`);
                         * made once at lane 0 (`held`) */
                        AluOp::Ffma if medium && is_reflect1(m, &s) && vs_reflect16_ok(&vs, x(1), x(2)) => {
                            if l == 0 {
                                held[0] = vs_reflect16(&mut vs, x(1), x(2))?;
                            }
                            held[0]
                        }
                        /* `reflect(I, N)` of floats, fp32: `ffma(-(N + N),
                         * I * N, I)` ([`is_reflect1`]), the front end's
                         * product `fmul(N, I)` left to [`dce`]; made once
                         * at lane 0 (`held`), every lane reads it */
                        AluOp::Ffma if !medium && is_reflect1(m, &s) => {
                            if l == 0 {
                                let (n, i) = (x(1), x(2));
                                let n2 = vs.alu(Alu::Fadd, n, n, Val::Undef)?;
                                let neg = vs.alu(Alu::Fneg, n2, Val::Undef, Val::Undef)?;
                                /* its own node: the front end's `fmul(N,
                                 * I)` stands before the sum, and Mesa's
                                 * `I * N` after it (the commutative CSE of
                                 * [`Nir::alu`] would take the earlier one) */
                                let p = Val::Lane(vs.push(Kind::Alu(Alu::Fmul), [i, n, Val::Undef])?, 0);
                                held[0] = vs.alu(Alu::Ffma, neg, p, i)?;
                            }
                            held[0]
                        }
                        /* K6a, highp: a `const matN` column times an
                         * attribute's lane ([`is_const_mat_term`]). A zero
                         * entry's term is gone (`fmul(a, 0.0)`), an entry of
                         * 1.0 over nothing yet is the lane itself, any other
                         * is `FMA.f32 r, #entry, lane, acc`, the entry a
                         * FAU word (deqp_fmares_k6_const_highp_mat4_vec4:
                         * `FMA.f32 r0, u5.w1, r3, r0^` of the identity with
                         * a fourth column). An entry of 1.0 over a sum has
                         * no reference and stays refused */
                        AluOp::Ffma if !medium && is_const_mat_term(m, &s) && x(2) == Val::Undef => Val::Undef,
                        AluOp::Ffma
                            if !medium
                                && is_const_mat_term(m, &s)
                                && matches!(x(0), Val::Const(c) if plain(c))
                                && (vs.numbering_walk
                                    || is_zero(x(0))
                                    || !is_zero(x(2)) && x(0) != Val::Const(F32_ONE)
                                    || is_zero(x(2))) =>
                        {
                            vs.note(Prod::MatProduct);
                            if vs.numbering_walk {
                                /* the folds are the back end's, after Mesa
                                 * numbers the attribute locations
                                 * ([`vs_fmul`]): every lane stays read */
                                Val::Lane(vs.push(Kind::Alu(Alu::Ffma), [x(0), x(1), x(2)])?, 0)
                            } else if is_zero(x(0)) {
                                vs.late_fold |= !matches!(x(1), Val::Const(_));
                                x(2)
                            } else if !is_zero(x(2)) {
                                vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                            } else if x(0) == Val::Const(F32_ONE) {
                                x(1)
                            } else {
                                vs.alu(Alu::Fmul, x(0), x(1), Val::Undef)?
                            }
                        }
                        /* K6c, highp: an attribute matrix's column times a
                         * uniform matrix's lane ([`is_attr_mat_term`]): each
                         * lane's `FMA.f32` chain, the uniform's words in the
                         * FAU (deqp_fmares_k6_dyn_highp_mat3_mat3,
                         * k6_mulassign_highp_mat4) */
                        AluOp::Ffma
                            if !medium && is_attr_mat_term(m, &s) && (x(0) == Val::Undef || x(2) == Val::Undef) =>
                        {
                            Val::Undef
                        }
                        AluOp::Ffma
                            if !medium && is_attr_mat_term(m, &s) && (0..3).all(|i| matches!(x(i), Val::Lane(..))) =>
                        {
                            vs.note(Prod::MatProduct);
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* K6b, highp: an attribute matrix's column times a
                         * splat lane of an attribute vector
                         * ([`is_attr_vec_mat_term`]): each lane's `FMA.f32`
                         * over the earlier terms, as K6c
                         * (deqp_fmaloc_fma_attrmat_vec: `FMA.f32 r0, r8^,
                         * r4, r0^` of column 0 over column 1's product) */
                        AluOp::Ffma
                            if !medium
                                && is_attr_vec_mat_term(m, a, &s)
                                && (x(0) == Val::Undef || x(2) == Val::Undef) =>
                        {
                            Val::Undef
                        }
                        AluOp::Ffma
                            if !medium
                                && is_attr_vec_mat_term(m, a, &s)
                                && (0..3).all(|i| matches!(x(i), Val::Lane(..))) =>
                        {
                            vs.note(Prod::MatProduct);
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* of three constants, the fold of a built-in on
                         * constants ([`Nir::alu`]'s unfused `a * b + c`):
                         * the front end's `atan` polynomial of a constant
                         * (deqp_constrnd_atan_zero_lanes_vs) */
                        AluOp::Ffma if (0..3).all(|i| matches!(x(i), Val::Const(_))) => {
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* `asin`'s series, Mesa's `ffma(x * (1/6), x, 1.0)`
                         * ([`asin_series`]) */
                        AluOp::Ffma if asin_series(m, &s).is_some() => {
                            let xs = asin_series(m, &s).ok_or(MaliError::Defect(Defect::IrIndex))?;
                            let xl = vs_widen(&mut vs, lane(w, xs, l))?;
                            let p = vs.alu(Alu::Fmul, xl, Val::Const(SIXTH), Val::Undef)?;
                            vs.alu(Alu::Ffma, p, xl, Val::Const(F32_ONE))?
                        }
                        /* `refract` of mediump floats: Mesa's whole chain
                         * at 16 bits, its select included
                         * ([`vs_refract16`]); the walk's select of it
                         * reads that select */
                        AluOp::Ffma
                            if medium && refract_ffma_float(m, &s) && vs_refract16_ok(&vs, m, w, &s, l).is_some() =>
                        {
                            let [i, n, eta] =
                                vs_refract16_ok(&vs, m, w, &s, l).ok_or(MaliError::Defect(Defect::IrIndex))?;
                            vs_refract16(&mut vs, i, n, eta)?
                        }
                        /* `refract`'s `eta * I - t * N` (the fragment walk's
                         * `refract_ffma`; of floats, [`refract_ffma_float`]) */
                        AluOp::Ffma
                            if !medium && (super::super::nir_fs::refract_ffma(m, &s) || refract_ffma_float(m, &s)) =>
                        {
                            if held[l] == Val::Undef {
                                vs_refract(&mut vs, &xs, lanes, &mut held)?;
                            }
                            held[l]
                        }
                        /* `nir_atan`'s Horner polynomial in `u * u`, its
                         * fix-up `ffma(|u|, res, bias)` and atan2's
                         * `ffma(b2f(flip), pi/2, atan)` ([`atan_vs`]) of an
                         * fp32 operand: each lane's `FMA.f32`, the
                         * coefficients FAU words (deqp_fmaloc_fma_atan: five
                         * `FMA.f32 r4, r4^, r3, u6.w1`, then `FMA.f32 r0,
                         * r0^.abs, r3^, r1^`). Of a mediump operand Mesa's
                         * are fp16 (`FMA.v2f16`, `FRCP.f16`, `MUX.v2i16`;
                         * K11 of docs/notes/mali-fmares2-lowering.md), no
                         * form in this fp32 walk: refused by name */
                        AluOp::Ffma
                            if atan_vs::is_atan_poly(m, &s)
                                || atan_vs::is_atan_fixup(m, &s)
                                || atan_vs::is_atan2_arc(m, &s) =>
                        {
                            if medium {
                                return Err(MaliError::Arithmetic);
                            }
                            vs.alu(Alu::Ffma, x(0), x(1), x(2))?
                        }
                        /* a step of `asin`, `acos`, `atan` or `atan(y, x)`
                         * ([`is_trig_ffma`], deqp_fmavs2_trig_*) */
                        AluOp::Ffma if is_trig_ffma(m, &s) => vs.alu(Alu::Ffma, x(0), x(1), x(2))?,
                        AluOp::Ffma => return Err(MaliError::FusedMultiplyAdd),
                        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 if l == 0 => {
                            vs.note(Prod::Dot);
                            let n = match a {
                                AluOp::Fdot2 => 2,
                                AluOp::Fdot3 => 3,
                                _ => 4,
                            };
                            /* the dot product of two negated vectors is that
                             * of the vectors (`fdot(fneg(a), fneg(b))`,
                             * nir_opt_algebraic.py:4237-4239; `normalize` of
                             * a select of negations, [`vs_join`]:
                             * gm2_cf_earlyret_vs's `FMA.f32 r1, r2, r2,
                             * 0x0.neg` of the select) */
                            let unneg = |v: Val| match v {
                                Val::Lane(id, 0) if vs.is_alu(v, Alu::Fneg) => Some(vs.nodes[id as usize].src[0]),
                                _ => None,
                            };
                            let (mut la, mut lb) = ([Val::Undef; 4], [Val::Undef; 4]);
                            for i in 0..n {
                                (la[i], lb[i]) = (lane(w, s[0], i), lane(w, s[1], i));
                            }
                            if (0..n).all(|i| unneg(la[i]).is_some() && unneg(lb[i]).is_some()) {
                                for i in 0..n {
                                    (la[i], lb[i]) = (unneg(la[i]).unwrap_or(la[i]), unneg(lb[i]).unwrap_or(lb[i]));
                                }
                            }
                            let swap: [bool; 4] =
                                core::array::from_fn(|i| i < n && unneg(la[i]).is_none() && unneg(lb[i]).is_some());
                            let (va, vb) = (|i: usize| la[i], |i: usize| lb[i]);
                            if let Some(c) = const_dot(n, va, vb)? {
                                vs.note_user(Prod::Folded);
                                c
                            } else if (0..n).all(|i| lb[i] == Val::Const(F32_ONE) && vs_is_f16(&vs, la[i]))
                                && vs_class_of(&vs, m, ValueId(id.0))? == Prec::Medium
                            {
                                /* a mediump `dot(v, vec3(1.0))` of fp16
                                 * lanes: `fdot`'s products by 1.0 dropped,
                                 * the sums at 16 bits from the last lane
                                 * (deqp_vsloop4_idx_vec3_dl_direct:
                                 * `FADD.v2f16 r0, r2.h11, r3^.h00`, then
                                 * `FADD.v2f16 r0, r2^.h00, r0^.h00`) */
                                let mut acc = la[n - 1];
                                for i in (0..n - 1).rev() {
                                    acc = Val::Lane(vs_node16w(&mut vs, Alu::Fadd, [la[i], acc, Val::Undef], 1)?, 0);
                                }
                                acc
                            } else if let Some(d) = vs_dot_factored(&mut vs, m, w, &s, n)? {
                                d
                            } else {
                                let mut acc = vs.alu(Alu::Fmul, va(n - 1), vb(n - 1), Val::Undef)?;
                                for i in (0..n - 1).rev() {
                                    /* each term is an `fmul` before the late
                                     * fusion: `fmul(a, fneg(b))` is
                                     * `fneg(fmul(b, a))` (nir_opt_algebraic.py
                                     * :2387, `a` bound to the fneg's source),
                                     * fused as `ffma(fneg(b), a, acc)`, the
                                     * negated factor first (gm2_cprod_6's
                                     * `dot(n, -eye)`: `FMA.f32 r0, r2^.neg,
                                     * r5^, r0^.neg`) */
                                    let (p, q) = if swap[i] { (vb(i), va(i)) } else { (va(i), vb(i)) };
                                    acc = vs.alu(Alu::Ffma, p, q, acc)?;
                                }
                                acc
                            }
                        }
                        AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 => Val::Undef,
                        /* `imod(a, 2^k)` is `iand(a, 2^k - 1)`
                         * (nir_opt_algebraic.py's power-of-two rule;
                         * builtin_43's `LSHIFT_AND.i32 r0, r60^, 0x0.b00,
                         * u5.w1`, the 3 a FAU word) */
                        AluOp::Imod => match x(1) {
                            Val::Const(b) if (b as i32) > 0 && b.is_power_of_two() => {
                                vs.alu(Alu::Iand, x(0), Val::Const(b - 1), Val::Undef)?
                            }
                            _ => return Err(MaliError::IntValue),
                        },
                        /* logic and equality of two 16-bit masks: 16-bit
                         * ([`vs_mask_op16`]) */
                        AluOp::Iand | AluOp::Ior | AluOp::Ixor | AluOp::Ieq | AluOp::Ine
                            if vs_is_mask16(&vs, lane(w, s[0], l)) && vs_is_mask16(&vs, lane(w, s[1], l)) =>
                        {
                            vs_mask_op16(&mut vs, a, lane(w, s[0], l), lane(w, s[1], l))?
                        }
                        /* `ieq(b, true)` is `b` and `ieq(b, false)` is
                         * `inot(b)` (nir_opt_algebraic.py, as nir_fs.rs's
                         * int_lane): dEQP's `compare_bool(u_var, true)`
                         * (deqp_intval_uniapi_bool_vs) */
                        AluOp::Ieq | AluOp::Ine
                            if (matches!(x(1), Val::Const(0 | u32::MAX)) && vs_is_bool(&vs, m, x(0)))
                                || (matches!(x(0), Val::Const(0 | u32::MAX)) && vs_is_bool(&vs, m, x(1))) =>
                        {
                            let (b, c) = if matches!(x(1), Val::Const(_)) { (x(0), x(1)) } else { (x(1), x(0)) };
                            if (c == Val::Const(u32::MAX)) == (a == AluOp::Ieq) {
                                b
                            } else {
                                vs.alu(Alu::Inot, b, Val::Undef, Val::Undef)?
                            }
                        }
                        /* `ieq_pan`, a 0 / ~0 mask; `ior` of two masks is
                         * the compares' `ICMP_OR` (opt.rs `fuse_cmp`) */
                        AluOp::Ieq => vs.alu(Alu::Icmp(Cmpf::Eq), x(0), x(1), Val::Undef)?,
                        AluOp::Ior => vs.alu(Alu::Ior, x(0), x(1), Val::Undef)?,
                        /* `refract`'s select, made whole at 16 bits
                         * with its chain ([`vs_refract16`]) */
                        AluOp::Bcsel if vs_is_refract16(&vs, x(2)) => vs_refract16_select(&vs, x(2)),
                        /* `bcsel(a, b, b)` is `b` and `bcsel(a, 1.0, 0.0)`
                         * is `b2f32(a)` (nir_opt_algebraic.py), the
                         * `CSEL.u32.eq c, 0, 0, 1.0` of va_lower_isel */
                        AluOp::Bcsel if x(1) == x(2) => x(1),
                        /* `bcsel(inot(a), b, c)` is `bcsel(a, c, b)`
                         * (nir_opt_algebraic.py; deqp_intval_uniapi_bool_initial_vs's
                         * `u_var == false ? 1.0 : 0.0`: the `CSEL.u32.eq`
                         * with its arms swapped) */
                        AluOp::Bcsel if matches!(vs_alu_of(&vs, x(0)), Some((Alu::Inot, _))) => {
                            let c = vs_alu_of(&vs, x(0)).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                            if x(2) == Val::Const(F32_ONE) && x(1) == Val::Const(F32_ZERO) {
                                vs.alu(Alu::B2f, c, Val::Undef, Val::Undef)?
                            } else {
                                vs.alu(Alu::Bcsel, c, x(2), x(1))?
                            }
                        }
                        AluOp::Bcsel if x(1) == Val::Const(F32_ONE) && x(2) == Val::Const(F32_ZERO) => {
                            vs.alu(Alu::B2f, x(0), Val::Undef, Val::Undef)?
                        }
                        /* two fp16 halves on a 32-bit compare's mask (a
                         * run-time lane write of a carried pair,
                         * deqp_vsloop4_*: `MUX.v2i16 r1, r1^, r0.h00, r3^`):
                         * a 16-bit select, as [`vs_join`]'s */
                        AluOp::Bcsel
                            if vs_is_icmp32(&vs, x(0))
                                && vs_lane16(&vs, x(1), false).is_some_and(|v| vs_is_f16_value(&vs, v))
                                && vs_lane16(&vs, x(2), false).is_some_and(|v| vs_is_f16_value(&vs, v)) =>
                        {
                            let (t, e) = (
                                vs_lane16(&vs, x(1), false).unwrap_or(Val::Undef),
                                vs_lane16(&vs, x(2), false).unwrap_or(Val::Undef),
                            );
                            match vs_bisect16(&mut vs, x(0), t, e)? {
                                Some(v) => v,
                                None => {
                                    let nd =
                                        NirNode { kind: Kind::Alu(Alu::Bcsel), src: [x(0), t, e], bits: 16, width: 1 };
                                    Val::Lane(vs.push_node(nd)?, 0)
                                }
                            }
                        }
                        AluOp::Bcsel => match vs_index_tree(&mut vs, m, w, &s, lanes, l, x(0), &xs[1], &xs[2])? {
                            /* an element of a store at a run-time index
                             * into a four-element array: Mesa's `ilt` tree */
                            Some(v) => v,
                            None => vs.alu(Alu::Bcsel, x(0), x(1), x(2))?,
                        },
                        /* the clamps of vsarith_182_fsat and _fsatfolded
                         * (docs/notes/mali-vs-compare-clamp.md section 3) */
                        /* of two computed highp operands, a plain fp32
                         * `FMAX` / `FMIN` (arith step 2;
                         * deqp_arith_op_common_clamp_vs_highp's `clamp(in0,
                         * in1, in2)`: `FMAX.f32 r0, r2^, r0^`, then
                         * `FMIN.f32 r0, r0^, r5^`). A mediump one is
                         * Mesa's fp16 pair (step 6): refused in
                         * [`vs_clamp`] */
                        AluOp::Fmax | AluOp::Fmin
                            if !medium && !matches!(x(0), Val::Const(_)) && !matches!(x(1), Val::Const(_)) =>
                        {
                            vs.alu(if a == AluOp::Fmax { Alu::Fmax } else { Alu::Fmin }, x(0), x(1), Val::Undef)?
                        }
                        AluOp::Fmax | AluOp::Fmin => vs_clamp(&mut vs, a, x(0), x(1))?,
                        /* `ceil` of a highp lane is one `FROUND.f32.rtp`
                         * (deqp_arith_op_common_ceil_vs_highp); `sign` is
                         * `b2f(0 < x) - b2f(x < 0)` (nir_opt_algebraic.py's
                         * `lower_fsign`), two `FCMP_OR.f32.lt.f1` and an
                         * `FADD.f32 a, b.neg` (deqp_arith_op_common_sign_vs
                         * _highp). The mediump ones are fp16 in Mesa (step
                         * 6): no form here */
                        /* `sin`, `cos`, `log2`, `exp2` of a computed fp32
                         * lane: Mesa's kernels (emit.rs `fsincos`,
                         * `flog2`, `fexp2`; deqp_arith_op_angle_sin_vs
                         * _highp). `exp2(log2(a) * b)` is `fpow(a, b)`
                         * (nir_opt_algebraic.py:1872; the front end's
                         * `pow`), the exponent scaled by the log
                         * (deqp_arith_op_exponential_pow_vs_highp) */
                        AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 if !matches!(x(0), Val::Const(_)) => {
                            let op = match a {
                                AluOp::Fsin => Alu::Fsin,
                                AluOp::Fcos => Alu::Fcos,
                                _ => Alu::Flog2,
                            };
                            let v = vs.alu(op, x(0), Val::Undef, Val::Undef)?;
                            /* a mediump lane's result is narrowed where it
                             * is made (lower_precision's `f2fmp` of each
                             * scalarised lane: the vec2 `sin`'s `FADD.f32
                             * r2.h0` between the two kernels); a highp one
                             * at its assignment ([`vs_narrow_assigned`]) */
                            if medium {
                                vs_narrow_stored(&mut vs, v)?;
                            }
                            v
                        }
                        AluOp::Fexp2 if !matches!(x(0), Val::Const(_)) => match vs_alu_of(&vs, x(0)) {
                            Some((Alu::Fmul, [p, q, _])) if vs.is_alu(p, Alu::Flog2) || vs.is_alu(q, Alu::Flog2) => {
                                /* an invariant output's: the rules below are
                                 * `fexp2(contract)` and NIR's exact `fpow` is
                                 * kept, the product by the exponent an
                                 * `FMA_RSCALE` factor of the `FEXP`
                                 * (deqp_foldvs_exact_pow2); not lowered */
                                if vs.exact_build {
                                    return Err(MaliError::AlgebraicForm);
                                }
                                let (l, b) = if vs.is_alu(p, Alu::Flog2) { (p, q) } else { (q, p) };
                                let base = vs_alu_of(&vs, l).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                                /* `fexp2(fmul(flog2(a), 2.0))` is `fmul(a,
                                 * a)` (nir_opt_algebraic.py:1876; jellyfish
                                 * vs 08a2's `pow(max(1.0 - d / r, 0.0),
                                 * 2.0)`: one `FMA.f32 r, a, a, 0x0.neg`, no
                                 * `FPOW_SC_DET`; gm2_pow2_1.._4). Only in a
                                 * shader with no tree Mesa computes at 16
                                 * bits ([`Nir::medium_build`], as the
                                 * constant products' fold): there Mesa's
                                 * `pow` is 16-bit under lower_precision and
                                 * its square an `FMA.v2f16`, which this fp32
                                 * walk does not make. The exponents the
                                 * rules beside it rewrite have no reference */
                                let two = b == Val::Const(2.0f32.to_bits());
                                if matches!(b, Val::Const(c) if matches!(f32::from_bits(c), 1.0 | 3.0 | 4.0))
                                    || (two && (medium || vs.medium_build))
                                {
                                    return Err(MaliError::AlgebraicForm);
                                }
                                if two {
                                    vs.alu(Alu::Fmul, base, base, Val::Undef)?
                                } else {
                                    vs.alu(Alu::Fpow, base, b, Val::Undef)?
                                }
                            }
                            _ => vs.alu(Alu::Fexp2, x(0), Val::Undef, Val::Undef)?,
                        },
                        AluOp::Fceil if !medium && !matches!(x(0), Val::Const(_)) => {
                            vs.alu(Alu::Fceil, x(0), Val::Undef, Val::Undef)?
                        }
                        AluOp::Fsign if !medium && !matches!(x(0), Val::Const(_)) => {
                            /* on the vector before it is scalarised: every
                             * lane's `0 < x`, then every lane's `x < 0`,
                             * then each lane's `fadd` (made at lane 0,
                             * `held`; a vec2's four `FCMP_OR.f32.lt.f1`
                             * before its two `FADD.f32`). Made at the first
                             * lane that reaches this arm: a constant lane 0
                             * folds in another, and the vector is refused */
                            if held[l] == Val::Undef {
                                let zero = Val::Const(F32_ZERO);
                                if (0..lanes).any(|i| matches!(xs[0][i], Val::Const(_))) {
                                    return Err(MaliError::Arithmetic);
                                }
                                /* a lane past the operand's has none */
                                let live = |i: usize| xs[0][i] != Val::Undef;
                                for (i, h) in held.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                                    let pos = vs.alu(Alu::Fcmp(Cmpf::Lt), zero, xs[0][i], Val::Undef)?;
                                    *h = vs.alu(Alu::B2f, pos, Val::Undef, Val::Undef)?;
                                }
                                for (i, h) in held2.iter_mut().enumerate().take(lanes).filter(|&(i, _)| live(i)) {
                                    let neg = vs.alu(Alu::Fcmp(Cmpf::Lt), xs[0][i], zero, Val::Undef)?;
                                    let n = vs.alu(Alu::B2f, neg, Val::Undef, Val::Undef)?;
                                    *h = vs.alu(Alu::Fneg, n, Val::Undef, Val::Undef)?;
                                }
                            }
                            vs.alu(Alu::Fadd, held[l], held2[l], Val::Undef)?
                        }
                        /* `abs` is the `.abs` modifier on its consumer and
                         * `floor` one `FROUND.f32.rtn` (vsarith_181_fmactrl,
                         * docs/notes/mali-vs-abs-if.md) */
                        /* `fabs` of a value never negative is the value
                         * ([`vs_not_negative`]) */
                        AluOp::Fabs if vs_not_negative(&vs, x(0)) => x(0),
                        /* `abs` of a select of values known not to be
                         * negative is the select (nir_opt_algebraic.py's
                         * `('fabs', 'a(is_not_negative)')`): atan2's `tan`,
                         * `bcsel(|x| == |y|, 1.0, |s| * |1 / t|)`, and the
                         * `u` `nir_atan` reduces it to
                         * (deqp_fmaloc_fma_atan2: `FCMP_OR.f32.ge.m1 r4,
                         * 0x3F800000, r0, 0x0` and `FMA.f32 r3, r3^, r5^,
                         * r4^`, no `.abs`) */
                        AluOp::Fabs if !medium && atan_vs::vs_abs_is_self(&vs, x(0)) => x(0),
                        AluOp::Fabs => vs.alu(Alu::Fabs, x(0), Val::Undef, Val::Undef)?,
                        AluOp::Ffloor => vs.alu(Alu::Ffloor, x(0), Val::Undef, Val::Undef)?,
                        /* `fract(a)` is `fadd(a, fneg(ffloor(a)))`
                         * (nir_opt_algebraic.py's `lower_ffract`, then
                         * `lower_fsub`), rewritten on the vector before
                         * it is scalarised: every lane's `ffloor` first
                         * (made at lane 0, `held`), then each lane's
                         * `fadd`; `FROUND.f32.rtn` and `FADD.f32 a, r.neg`
                         * (vsarith_fract.expect.json, whose pressure
                         * schedule differs in the lane-by-lane order) */
                        AluOp::Ffract if x(0) == Val::Undef => Val::Undef,
                        AluOp::Ffract => {
                            if l == 0 {
                                /* a lane past the operand's (a local vec2
                                 * copy, the front end's four lanes) has no
                                 * `ffloor` (deqp_posvary_fract_*) */
                                for (i, h) in held.iter_mut().enumerate().take(width) {
                                    let a = lane(w, s[0], i);
                                    *h = if a == Val::Undef {
                                        Val::Undef
                                    } else {
                                        vs.alu(Alu::Ffloor, a, Val::Undef, Val::Undef)?
                                    };
                                }
                            }
                            let n = vs.alu(Alu::Fneg, held[l], Val::Undef, Val::Undef)?;
                            vs.alu(Alu::Fadd, x(0), n, Val::Undef)?
                        }
                        /* `inversesqrt` is one `FRSQ.f32`
                         * (vsarith_vrcp.expect.json); `sqrt` is
                         * `frcp(frsq(a))` (`lower_fsqrt`,
                         * nir_opt_algebraic.py:1908, as nir_fs.rs):
                         * `FRSQ.f32` then `FRCP.f32` (gm2_vsarith_6,
                         * glmark2 function's `fract(sqrt(d))`) */
                        AluOp::Frsq => vs.alu(Alu::Frsq, x(0), Val::Undef, Val::Undef)?,
                        AluOp::Fsqrt if x(0) == Val::Undef => Val::Undef,
                        /* of a constant, `sqrtf` (correctly rounded): the
                         * GLSL folder's (ir_expression_operation.py's
                         * `sqrt`) and NIR's `fsqrt` fold, both before
                         * `lower_fsqrt` (deqp_constrnd_sqrt_zero_vs's
                         * `exp2(sqrt(0.0))`; `frcp(frsq(0.0))` is a
                         * reciprocal of an infinity) */
                        AluOp::Fsqrt if matches!(x(0), Val::Const(_)) => {
                            let Val::Const(c) = x(0) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                            vs.note_user(Prod::Folded);
                            Val::Const(fold::fold_float(AluOp::Fsqrt, c, 0, 0).ok_or(MaliError::ConstantFold)?)
                        }
                        /* `sqrt(exp2(a))` is `exp2(0.5 * a)`
                         * (nir_opt_algebraic.py's `('fsqrt', ('fexp2',
                         * a))`), and the half folds into a constant
                         * factor of `a` (`exp`'s `a * log2 e`), the
                         * constant first (deqp_constrnd_sqrt_zero_vs:
                         * `FMA.f32 r0, u.w, r0^, 0x0.neg` of log2 e / 2,
                         * one `FEXP.f32` and no `FRSQ`/`FRCP`) */
                        /* `fsqrt(contract)`: not in an invariant output's
                         * tree (deqp_foldvs_exact_sqrtexp, _sqrtexp2) */
                        AluOp::Fsqrt if !vs.exact_build && vs.is_alu(x(0), Alu::Fexp2) => {
                            let e = vs_alu_of(&vs, x(0)).map(|(_, s)| s[0]).unwrap_or(Val::Undef);
                            let half = |k: u32| {
                                let h = f32::from_bits(k) * 0.5;
                                (h.is_normal() && h * 2.0 == f32::from_bits(k)).then(|| h.to_bits())
                            };
                            let m = match vs_alu_of(&vs, e) {
                                Some((Alu::Fmul, [Val::Const(k), b, _])) | Some((Alu::Fmul, [b, Val::Const(k), _]))
                                    if !matches!(b, Val::Const(_)) && half(k).is_some() =>
                                {
                                    vs.alu(Alu::Fmul, Val::Const(half(k).unwrap_or(k)), b, Val::Undef)?
                                }
                                _ => vs.alu(Alu::Fmul, Val::Const(F32_HALF), e, Val::Undef)?,
                            };
                            vs.alu(Alu::Fexp2, m, Val::Undef, Val::Undef)?
                        }
                        /* `asin`'s root: every lane's `frsq`, then every
                         * lane's `frcp` ([`is_asin_root`]), made at the
                         * first lane walked (`held`) */
                        AluOp::Fsqrt
                            if is_asin_root(m, &s) && !(0..lanes).any(|i| matches!(xs[0][i], Val::Const(_))) =>
                        {
                            if held[l] == Val::Undef {
                                let mut r = [Val::Undef; 4];
                                for (i, ri) in r.iter_mut().enumerate().take(lanes) {
                                    if xs[0][i] != Val::Undef {
                                        *ri = vs.alu(Alu::Frsq, xs[0][i], Val::Undef, Val::Undef)?;
                                    }
                                }
                                for (i, ri) in r.iter().enumerate().take(lanes) {
                                    if *ri != Val::Undef {
                                        held[i] = vs.alu(Alu::Frcp, *ri, Val::Undef, Val::Undef)?;
                                    }
                                }
                            }
                            held[l]
                        }
                        AluOp::Fsqrt => {
                            let r = vs.alu(Alu::Frsq, x(0), Val::Undef, Val::Undef)?;
                            vs.alu(Alu::Frcp, r, Val::Undef, Val::Undef)?
                        }
                        /* a lane past the compared vector's (a vec2 or vec3
                         * compared as the front end's four lanes) */
                        AluOp::Feq | AluOp::Fne | AluOp::Flt | AluOp::Fle
                            if x(0) == Val::Undef || x(1) == Val::Undef =>
                        {
                            Val::Undef
                        }
                        /* a compare that only an `any` / `all` reads is not
                         * kept: [`vs_reduce`] reads its sources, and
                         * [`dce`] drops these */
                        AluOp::Feq => vs.alu(Alu::Fcmp(Cmpf::Eq), x(0), x(1), Val::Undef)?,
                        AluOp::Fne => vs.alu(Alu::Fcmp(Cmpf::Ne), x(0), x(1), Val::Undef)?,
                        /* `bool(x)` is `fneu(x, 0.0)` (glsl_to_nir.cpp's
                         * `f2b`); `float(b)` is `bcsel_pan(b, 1.0, 0.0)`
                         * (bifrost_nir_algebraic.py:127), the `CSEL.u32.eq
                         * c, 0, 0, 1.0` of va_lower_isel per lane
                         * (deqp_intval_opvs_less_ivec4's `vec4(bvec4)`);
                         * of a constant both fold ([`fold_int`]) */
                        AluOp::F2b | AluOp::B2f if x(0) == Val::Undef => Val::Undef,
                        AluOp::F2b | AluOp::B2f => match fold_int(a, x(0), x(1)) {
                            Some(v) => v,
                            /* of an fp16 uniform's lane, lower_precision's
                             * `f162b` (lower_precision.cpp:804): `fneu` of
                             * the half against 0, a 16-bit mask
                             * (deqp_ctrlres_vs_nested_bool's `bool(i)`, the
                             * `FCMP_OR.v2f16` of `u5.w1.h00`) */
                            None if a == AluOp::F2b && vs_uniform16_lane(&vs, x(0)).is_some() => {
                                let h = vs_uniform16_lane(&vs, x(0)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                                Val::Lane(
                                    vs_node16w(&mut vs, Alu::Fcmp(Cmpf::Ne), [h, Val::Const(0), Val::Undef], 1)?,
                                    0,
                                )
                            }
                            None if a == AluOp::F2b => {
                                vs.alu(Alu::Fcmp(Cmpf::Ne), x(0), Val::Const(F32_ZERO), Val::Undef)?
                            }
                            None => match vs_alu_of(&vs, x(0)) {
                                /* `b2f(inot(a))` is `bcsel_pan(a, 0.0, 1.0)`
                                 * (bifrost_nir_algebraic.py:129) */
                                Some((Alu::Inot, [c, ..])) => {
                                    vs.alu(Alu::Bcsel, c, Val::Const(F32_ZERO), Val::Const(F32_ONE))?
                                }
                                _ => vs.alu(Alu::B2f, x(0), Val::Undef, Val::Undef)?,
                            },
                        },
                        AluOp::Flt => vs.alu(Alu::Fcmp(Cmpf::Lt), x(0), x(1), Val::Undef)?,
                        /* GLSL's `<=` is `fge` with its sources swapped
                         * (glsl_to_nir.cpp:2488), as nir_fs.rs */
                        AluOp::Fle => vs.alu(Alu::Fcmp(Cmpf::Ge), x(1), x(0), Val::Undef)?,
                        AluOp::Bany | AluOp::Ball if l == 0 => vs_reduce(&mut vs, m, w, a, s[0])?,
                        AluOp::Bany | AluOp::Ball => Val::Undef,
                        /* the 32-bit conversions and shifts of
                         * intbool_199_vsc and intbool_89_flatlast
                         * (docs/notes/mali-int-and-size.md, vs-int-convert):
                         * `F32_TO_S32.rtz`, `F32_TO_U32.rtz`, `S32_TO_F32`,
                         * `U32_TO_F32`, `FROUND.f32.rtz`, `LSHIFT_OR.i32`,
                         * `ARSHIFT_OR.i32`, `RSHIFT_OR.i32`, `ISUB.s32`;
                         * constants fold as NIR's (`fold_int`). The front end
                         * gives a conversion of a scalar no width (four
                         * lanes): the lanes past its source's stay undefined */
                        AluOp::Ftrunc
                        | AluOp::F2i
                        | AluOp::F2u
                        | AluOp::I2f
                        | AluOp::U2f
                        | AluOp::Ishl
                        | AluOp::Ishr
                        | AluOp::Ushr
                        | AluOp::Ineg
                        | AluOp::Iadd
                            if x(0) == Val::Undef =>
                        {
                            Val::Undef
                        }
                        AluOp::Ftrunc => vs.alu(Alu::Ftrunc, x(0), Val::Undef, Val::Undef)?,
                        AluOp::F2i
                        | AluOp::F2u
                        | AluOp::I2f
                        | AluOp::U2f
                        | AluOp::Ishl
                        | AluOp::Ishr
                        | AluOp::Ushr
                        | AluOp::Ineg
                        | AluOp::Iadd => match fold_int(a, x(0), x(1)) {
                            Some(v) => v,
                            None => {
                                let alu_of = |v: Val| match v {
                                    Val::Lane(n, 0) => match vs.nodes[n as usize] {
                                        NirNode { kind: Kind::Alu(op), src, width: 1, .. } => Some((op, src)),
                                        _ => None,
                                    },
                                    _ => None,
                                };
                                let (p, q) = (x(0), x(1));
                                let (op, s0, s1) = match a {
                                    /* of an fp16 sum ([`vs_f2i_sum16`]):
                                     * `F16_TO_S32.rtz` */
                                    AluOp::F2i if vs_is_f16(&vs, p) => (Alu::F2i32, p, Val::Undef),
                                    AluOp::F2i => (Alu::F2i, p, Val::Undef),
                                    AluOp::F2u => (Alu::F2u, p, Val::Undef),
                                    /* `i2f32(f2i32(a))` is `ftrunc(a)`
                                     * (nir_opt_algebraic.py:1250) */
                                    AluOp::I2f => match alu_of(p) {
                                        Some((Alu::F2i, [t, ..])) => (Alu::Ftrunc, t, Val::Undef),
                                        _ => (Alu::I2f, p, Val::Undef),
                                    },
                                    AluOp::U2f => (Alu::U2f, p, Val::Undef),
                                    AluOp::Ishl => (Alu::Ishl, p, q),
                                    AluOp::Ishr => (Alu::Ishr, p, q),
                                    AluOp::Ushr => (Alu::Ushr, p, q),
                                    AluOp::Ineg => (Alu::Ineg, p, Val::Undef),
                                    /* GLSL's `a - b` is `iadd(a, ineg(b))`,
                                     * which is `isub(a, b)`
                                     * (nir_opt_algebraic.py); the `ineg`
                                     * is left to `nir_opt_dce` */
                                    _ => match (alu_of(p), alu_of(q)) {
                                        (_, Some((Alu::Ineg, [b, ..]))) => (Alu::Isub, p, b),
                                        (Some((Alu::Ineg, [b, ..])), _) => (Alu::Isub, q, b),
                                        /* any other sum: `IADD.s32`, or
                                         * `IADD_IMM.i32` with a constant
                                         * (opt.rs; deqp_intval_opvs_add_int_highp
                                         * and _post_increment_int, plan #377
                                         * lower-intval-2) */
                                        _ => (Alu::Iadd, p, q),
                                    },
                                };
                                vs.alu(op, s0, s1, Val::Undef)?
                            }
                        },
                        /* one of constants folds as NIR's ([`fold_int`]):
                         * the `&&` of two compares of constants
                         * (deqp_constop_struct_param_out_vs's `s.red ==
                         * vec3(1.0, 0.0, 0.0) && s.blue == ..`) */
                        AluOp::Iand | AluOp::Ixor | AluOp::Inot | AluOp::Bnot
                            if matches!(fold_int(a, x(0), x(1)), Some(Val::Const(_)))
                                && matches!(x(0), Val::Const(_))
                                && (matches!(a, AluOp::Inot | AluOp::Bnot) || matches!(x(1), Val::Const(_))) =>
                        {
                            fold_int(a, x(0), x(1)).ok_or(MaliError::Defect(Defect::IrIndex))?
                        }
                        /* a lane past the operands' (a scalar's conversion
                         * is four lanes wide, as above) */
                        AluOp::Imul
                        | AluOp::Idiv
                        | AluOp::Iand
                        | AluOp::Ixor
                        | AluOp::Ilt
                        | AluOp::Ile
                        | AluOp::Ine
                        | AluOp::Ult
                        | AluOp::Ule
                        | AluOp::Imin
                        | AluOp::Imax
                            if x(0) == Val::Undef || x(1) == Val::Undef =>
                        {
                            Val::Undef
                        }
                        /* `/` of two run-time integers: the `nir_lower_idiv`
                         * sequence ([`vs_idiv`]) */
                        AluOp::Idiv => vs_idiv(&mut vs, x(0), x(1))?,
                        AluOp::B2i | AluOp::I2b | AluOp::Inot | AluOp::Bnot if x(0) == Val::Undef => Val::Undef,
                        /* the 32-bit integer operations of the dEQP
                         * operator suite's `*_vertex` cases, the compares
                         * and bool logic (plan #377 lower-intval-2,
                         * docs/notes/mali-deqp-intval.md section 8): an
                         * integer stays 32 bits in every precision
                         * (`caps->int16` is false), a boolean is a 0 / ~0
                         * mask of its compare's width. Constants fold as
                         * NIR's ([`fold_int`]). */
                        AluOp::Imul
                        | AluOp::Iand
                        | AluOp::Ixor
                        | AluOp::Ilt
                        | AluOp::Ile
                        | AluOp::Ine
                        | AluOp::Ult
                        | AluOp::Ule
                        | AluOp::Imin
                        | AluOp::Imax
                        | AluOp::B2i
                        | AluOp::I2b
                        | AluOp::Inot
                        | AluOp::Bnot => match fold_int(a, x(0), x(1)) {
                            Some(v) => v,
                            None => {
                                let (p, q) = (x(0), x(1));
                                match a {
                                    /* `IMUL.i32` (deqp_intval_opvs_mul_ivec3_mediump) */
                                    AluOp::Imul => vs.alu(Alu::Imul, p, q, Val::Undef)?,
                                    /* `LSHIFT_AND.i32`, `LSHIFT_XOR.i32` */
                                    AluOp::Iand => vs.alu(Alu::Iand, p, q, Val::Undef)?,
                                    AluOp::Ixor => vs.alu(Alu::Ixor, p, q, Val::Undef)?,
                                    /* `ICMP_OR.s32.lt.m1` (deqp_intval_opvs_less_ivec4);
                                     * GLSL's `<=` is `ige` with its sources
                                     * swapped (glsl_to_nir.cpp:2488) */
                                    AluOp::Ilt => vs.alu(Alu::Icmp(Cmpf::Lt), p, q, Val::Undef)?,
                                    AluOp::Ile => vs.alu(Alu::Icmp(Cmpf::Ge), q, p, Val::Undef)?,
                                    AluOp::Ine => vs.alu(Alu::Icmp(Cmpf::Ne), p, q, Val::Undef)?,
                                    AluOp::Ult => vs.alu(Alu::Ucmp(Cmpf::Lt), p, q, Val::Undef)?,
                                    AluOp::Ule => vs.alu(Alu::Ucmp(Cmpf::Ge), q, p, Val::Undef)?,
                                    /* `CSEL.s32.lt` / `.gt` (bifrost_compile.c:3061-3070) */
                                    AluOp::Imin => vs.alu(Alu::Imin, p, q, Val::Undef)?,
                                    AluOp::Imax => vs.alu(Alu::Imax, p, q, Val::Undef)?,
                                    /* `MUX.i32 0, 1, b` */
                                    AluOp::B2i => vs.alu(Alu::B2i, p, Val::Undef, Val::Undef)?,
                                    /* `i2b(a)` is `ine(a, 0)`: of a bool
                                     * uniform's word (0 / ~0 in the FAU,
                                     * `UniformBooleanTrue`) it is the word
                                     * itself (deqp_intval_uniapi_bool_vs's
                                     * `CSEL.u32.eq r0, u5.w1, 0x0, ..`); of
                                     * another integer the compare */
                                    AluOp::I2b if vs_is_uniform_word(&vs, m, p) => p,
                                    AluOp::I2b => vs.alu(Alu::Icmp(Cmpf::Ne), p, Val::Const(0), Val::Undef)?,
                                    /* `!` of a run-time boolean; the walk's
                                     * users fold it (`bcsel(inot(a), b, c)`
                                     * is `bcsel(a, c, b)` below) */
                                    _ => vs.alu(Alu::Inot, p, Val::Undef, Val::Undef)?,
                                }
                            }
                        },
                        /* `%` with a run-time divisor and the unsigned
                         * forms have no reference (ES 1.00 has neither) */
                        AluOp::Udiv | AluOp::Umod | AluOp::Umin | AluOp::Umax => return Err(MaliError::IntValue),
                        /* `log2`, `exp2`, `pow`, `exp` and `log` of constants:
                         * the GLSL front end folds the call with the C
                         * library at fp32 ([`super::super::nir_fs::libm_call`]), as
                         * in the fragment walk; `fold::fold_float`'s op-by-op
                         * fold has no exact form for them
                         * (deqp_arith_constexpr_flog2_vs_highp,
                         * deqp_arith_constexpr_fexp2_vs_highp). A result that
                         * is not zero or a normal float has no reference */
                        _ if (0..super::super::nir_fs::ir_arity(a)).all(|i| matches!(x(i), Val::Const(_)))
                            && super::super::nir_fs::libm_call(m, a, &s, w.vals, l).is_some() =>
                        {
                            let (f, p, q) =
                                super::super::nir_fs::libm_call(m, a, &s, w.vals, l).ok_or(MaliError::ConstantFold)?;
                            let r = crate::shaderc::online::mesa_fold::fold_glsl(f, p, q).to_bits();
                            /* a lane past the call's exact width
                             * ([`ir::Module::lanes_of`]): the front end
                             * records a built-in of a constant `vec2` or
                             * `vec3` four lanes wide (`comps`) and the
                             * constant's padding lanes are 0, so `log2` or
                             * `log` of them is -inf. Mesa's call has the
                             * argument's width and computes nothing for the
                             * lane (deqp_vsconst3_random_vertex56's `log(vec2(63,
                             * 355))`) */
                            if !plain(r) && m.lanes_of(ValueId(id.0)).is_some_and(|n| l >= usize::from(n)) {
                                Val::Undef
                            } else if !plain(r) {
                                return Err(MaliError::ConstantFold);
                            } else {
                                vs.note_user(Prod::Folded);
                                Val::Const(r)
                            }
                        }
                        /* another operation of constant lanes: the folds
                         * `fold::fold_float` makes exactly (`sign`, an
                         * `exp2` of an integer, ...), which are the bits
                         * any libm gives; the others keep the refusal */
                        _ if (0..super::super::nir_fs::ir_arity(a)).all(|i| matches!(x(i), Val::Const(_))) => {
                            let c = |i: usize| match x(i) {
                                Val::Const(c) => c,
                                _ => 0,
                            };
                            let r = fold::fold_float(a, c(0), c(1), c(2)).ok_or(MaliError::Arithmetic)?;
                            vs.note_user(Prod::Folded);
                            Val::Const(r)
                        }
                        _ => return Err(MaliError::Arithmetic),
                    };
                }
                /* a mediump product built at 32 bits ([`Nir::medium32`]) */
                if medium && a == AluOp::Fmul {
                    for o in out.iter().take(lanes) {
                        if let Val::Lane(n, _) = *o {
                            if vs.nodes[n as usize].kind == Kind::Alu(Alu::Fmul) && vs.nodes[n as usize].bits == 32 {
                                vs.medium32[n as usize / 64] |= 1 << (n % 64);
                            }
                        }
                    }
                }
                /* a dot product (and a reduction) is one value, whatever
                 * width the IR gives it */
                if matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4 | AluOp::Bany | AluOp::Ball) {
                    out = [out[0]; 4];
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
                 * link runs: stored flat ([`vs_join`]), or interpolated
                 * where the `if`'s condition is divergent (`phis_divergent`:
                 * read as an ordinary lane) */
                Val::Const(_) if phi && phis_divergent & (1 << (o.location as usize * 4 + c)) != 0 => {}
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
        let outs = position.iter().flatten().chain(point_size.iter()).chain(varyings.iter().flatten().flatten());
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
                /* a phi of a divergent `if` (`phis_divergent`) whose sides
                 * store one constant: interpolated, its own store of the
                 * constant whether or not another lane holds it
                 * (deqp_varyconst_allfeat_vs_88: `IADD_IMM.i32 r1, 0x0,
                 * #0x0` and `#0x3E800000` stored in place beside `-m`, the
                 * fragment shader's smooth `.v4`) */
                Val::Const(_) if phis_divergent & (1 << (v.location as usize * 4 + c)) != 0 => {
                    vs.prods |= 1 << Prod::VaryingComputed as u32;
                    classes[nclasses] = (v.location, c as u8, false);
                    nclasses += 1;
                    continue;
                }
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
    if vchain_built {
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
    opt_move(&mut vs, scratch)?;
    /* a fragment expression the link moved in (`nir_opt_varyings`) is
     * cloned before the link's own `nir_opt_move` run (bifrost_nir.c:889),
     * so the loads it reads move twice: two attribute loads that share it
     * as their first user swap at each run and keep their order
     * (deqp_mixprec3_hp2_sum's moved `in0 + in1`: `a_in0`'s `.v3` load,
     * then `a_in1`'s, then the `FADD.f32`) */
    if !moved.is_empty() {
        opt_move(&mut vs, scratch)?;
    }
    /* each compare stands before its first user (`nir_move_comparisons`,
     * bifrost_nir.c:375-381, run on every stage): a flattened `if`'s
     * before its first select (vsarith_188_predif's `FCMP_OR.f32.lt.m1`
     * after both sides' arithmetic), `vec4(lessThan(a, b))`'s each before
     * its lane's `CSEL.u32.eq` (deqp_intval_opvs_less_ivec4) */
    let _ = joined;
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
    /* `move_all` has `nir_move_copies` too: a `vec2` of fp16 halves right
     * before the operation that reads it (deqp_intval_opvs_mul_ivec3_mediump:
     * each `MKVEC.v2i16` before its `FMA.v2f16`) */
    move_compares(&mut vs, scratch, true)?;
    /* that run moves the loads too (`nir_move_load_input`), walked
     * backwards: a load read by one compare alone is reached after the
     * compare has moved, and follows it (deqp_ctrlres_vs_nested_bool's
     * `e`: `LD_ATTR_IMM` right before its `FCMP_OR.f32.ne`, after the
     * collapsed condition's `S16_TO_S32`; deqp_vs16ref_lt_mediump_float's
     * two attributes right before their `FCMP_OR.f32.lt.f1`) */
    move_before_users_by(&mut vs, scratch, &|vs, id| {
        let cmp = |u: u16| matches!(vs.nodes[u as usize].kind, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_)));
        vs.nodes[id as usize].kind.movable() && vs.uses(id).count() == 1 && vs.uses(id).all(|(u, _)| cmp(u))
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
