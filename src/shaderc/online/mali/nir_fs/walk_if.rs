// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk of an `if` and of guarded passes.

use super::*;

/// An `if` of a highp shader (`Node::If`), as `nir_lower_vars_to_ssa` and
/// `emit_cf_list` have it: each side walked in its own block (a side with
/// a nested `if` ends in a later one), the locals and the colour restored
/// between them, and at the join a phi per lane the sides left different
/// ([`Fs::phi`]). The condition is a comparison's mask (its low half is
/// what the branch tests, `emit_if`). A mediump shader's `if` has no
/// reference (the pair path, [`select`]). `exit` is what the sides may end
/// in ([`IfExit`]); the `if`'s own end is returned. The tables of the
/// locals' lanes it keeps ([`Fs::pool`]) are free again when it returns.
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_if(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    cond: Val,
    then_: &[Node],
    else_: &[Node],
    exit: IfExit<'_>,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    join: usize,
) -> Result<Flow, MaliError> {
    let top = f.ptop;
    let r = walk_if_sides(f, m, cond, then_, else_, exit, vals, locals, prec, join);
    f.ptop = top;
    r
}

/// [`walk_if`]'s work.
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_if_sides(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    cond: Val,
    then_: &[Node],
    else_: &[Node],
    exit: IfExit<'_>,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    join: usize,
) -> Result<Flow, MaliError> {
    /* a mediump pass's guard on the loop's one terminator ([`merged_bound`])
     * is a region as a highp one's: the ladder the optimisations flatten
     * afterwards ([`select_highp`]; cflow_71_deadloop), and so is an `if`
     * with a look-up under it, or a pass's guard in a loop with one: the
     * peephole takes no `tex` (`block_check_for_allowed_instrs`,
     * nir_opt_peephole_select.c:319), so the `if` keeps its blocks and its
     * branch ([`kept16`]; cflow_148_texbranch). Another mediump `if` is the
     * pair path's ([`walk_if16`]) */
    let merged = matches!(exit, IfExit::Guard(Unroll { merged: true, .. }));
    let kept = match exit {
        IfExit::Guard(lp) => holds_look_up(m, lp.nodes),
        _ => holds_look_up(m, then_) || holds_look_up(m, else_),
    };
    /* a mediump kept loop's `if` whose side jumps (its head test, a
     * `break`): a region, as a highp shader's ([`loop16`]) */
    let jumps = |r: &[Node]| matches!(r.last(), Some(Node::Break | Node::Continue));
    let jump16 = f.kept.is_some() && f.loops == 0 && (jumps(then_) || jumps(else_));
    if !prec.highp && !merged && !kept && !jump16 {
        return walk_if16(f, m, cond, then_, else_, exit, vals, locals, prec, join);
    }
    let Val::Lane(cn, _) = cond else { return Err(MaliError::IfForm) };
    let kind = |v: Val| match v {
        Val::Lane(n, _) => Some(f.nir.nodes[n as usize].kind),
        _ => None,
    };
    let compare = |v: Val| matches!(kind(v), Some(Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_))));
    /* or a kept loop's head test with its counter's compare OR-ed in
     * ([`loop_cap_limit`]) */
    let src = f.nir.nodes[cn as usize].src;
    let capped = kind(cond) == Some(Kind::Alu(Alu::Ior))
        && compare(src[0])
        && kind(src[1]) == Some(Kind::Alu(Alu::Icmp(Cmpf::Lt)));
    /* or a merged terminator's `ior` of a compare and that
     * ([`merged_break`]) */
    let inner = |v: Val| match v {
        Val::Lane(n, _) => f.nir.nodes[n as usize].src,
        _ => [Val::Undef; 3],
    };
    let and_of_compares =
        |v: Val| kind(v) == Some(Kind::Alu(Alu::Iand)) && compare(inner(v)[0]) && compare(inner(v)[1]);
    let merged_head = kind(cond) == Some(Kind::Alu(Alu::Ior))
        && (compare(src[0]) || and_of_compares(src[0]))
        && kind(src[1]) == Some(Kind::Alu(Alu::Ior))
        && compare(inner(src[1])[0])
        && kind(inner(src[1])[1]) == Some(Kind::Alu(Alu::Icmp(Cmpf::Lt)));
    let capped = capped || merged_head;
    /* or a mediump kept do-while's second exit, `iand(c3, !c0)` of `if
     * (c0) continue; else if (c3) break;` ([`else_break`]: one
     * `ICMP_AND` before its `BRANCHZ`) */
    let second_exit = !prec.highp
        && f.kept.is_some()
        && f.loops == 0
        && then_ == [Node::Break]
        && else_.is_empty()
        && and_of_compares(cond);
    if !compare(cond) && !capped && !second_exit {
        return Err(MaliError::IfForm);
    }
    if f.nir.nifs >= nir::MAX_IFS {
        return Err(MaliError::BlockTableFull);
    }
    let before = f.nir.cur;
    let (saved_locals, saved_colour) = (f.push_locals(locals)?, f.colour);
    /* a nested `if` that ends a side joins where the side's successor
     * begins: the else side's first instruction after a then side, this
     * `if`'s own join after the else side (its phis stand before the
     * outer join's, nir_opt_peephole_select.c:595 keeping the place) */
    let first_instr = |r: &[Node]| {
        r.iter().find_map(|n| match *n {
            Node::Instr(id) => Some(id.0 as usize),
            _ => None,
        })
    };
    let then_first = f.nir.new_block(before)?;
    f.nir.cur = then_first;
    let then_start = f.nir.n;
    let then_flow = walk_nodes(f, m, then_, vals, locals, prec, false, first_instr(else_).unwrap_or(join), None)?;
    let then_end = f.nir.n;
    let then_last = f.nir.cur;
    let (then_locals, then_colour) = (f.push_locals(locals)?, f.colour);
    f.load_locals(saved_locals, locals);
    f.colour = saved_colour;
    let else_first = f.nir.new_block(before)?;
    f.nir.cur = else_first;
    let else_start = f.nir.n;
    let rest = match exit {
        IfExit::Guard(lp) => Some(lp),
        _ => None,
    };
    let past_end = rest.is_some() && core::mem::take(&mut f.past_end);
    let mut else_flow = walk_nodes(f, m, else_, vals, locals, prec, false, join, rest)?;
    /* the guard's continue side: the rest of the pass, then the passes
     * after it, each nested in the one before (`complex_unroll_loop_body`,
     * nir_opt_loop_unroll.c:237-286) */
    if let (Some(lp), Flow::Next | Flow::Continue) = (rest, else_flow) {
        if past_end {
            past_end_lanes(f, m, else_, saved_locals, locals);
        } else {
            walk_passes(f, m, lp, vals, locals, prec)?;
        }
        else_flow = Flow::Break;
    }
    let else_end = f.nir.n;
    let else_last = f.nir.cur;
    /* a `break` or `continue` behind a condition the walk could not fold,
     * in a form `complex_unroll` does not take ([`walk_loop`]) */
    /* `if (c) break;` in a loop Mesa keeps: the then side's last block
     * jumps to the loop's exit, carrying the locals as they stand there
     * ([`walk_kept_loop`]); the join is entered from the else side alone */
    let brk = match (exit, then_flow, else_flow, f.kept) {
        (IfExit::Plain, Flow::Break, Flow::Next, Some(lp)) if f.loops == 0 => Some(lp),
        _ => None,
    };
    if let Some(lp) = brk {
        if f.nbreaks == MAX_BREAKS {
            return Err(MaliError::BlockTableFull);
        }
        let slot = f.nbreaks;
        let nl = f.nl;
        f.pool.copy_within(then_locals * nl..(then_locals + 1) * nl, slot * nl);
        f.breaks[slot] = BreakEdge { lp, block: then_last, slot: slot as u8, colour: then_colour };
        f.nbreaks += 1;
    }
    let flow = match exit {
        IfExit::Plain if brk.is_some() => Flow::Next,
        IfExit::Plain if then_flow == Flow::Next && else_flow == Flow::Next => Flow::Next,
        IfExit::Guard(_) if then_flow == Flow::Break && else_flow == Flow::Break => Flow::Break,
        IfExit::Continue if then_flow != Flow::Break && else_flow != Flow::Break => Flow::Next,
        _ => return Err(MaliError::LoopForm),
    };
    /* a side of nothing but discards (their compares computed before the
     * `if`), the other side empty: the GL front end's third
     * `nir_opt_peephole_select` (limit 0, `discard_ok`, gl_nir_linker.c:
     * 107-111) folds it into a `demote_if` of the two conditions' `iand`
     * (`rewrite_intrinsic_conds`, nir_opt_peephole_select.c:350-376), a
     * form no reference draws */
    let only_discards =
        |start: usize, end: usize| start < end && (start..end).all(|id| f.nir.nodes[id].kind == Kind::Discard);
    if (only_discards(then_start, then_end) && else_start == else_end && else_.is_empty())
        || (only_discards(else_start, else_end) && then_start == then_end && then_.is_empty())
    {
        return Err(MaliError::DiscardForm);
    }
    let after = f.nir.new_block(before)?;
    f.nir.cur = after;
    /* a phi stands at the join: after both sides, where the instruction
     * after the `if` is (the `bcsel` the peephole makes of it keeps the
     * place, nir_opt_peephole_select.c:595); the variables' phis in the
     * reverse of their first-reference order ([`Fs::rank`]), each
     * variable's lanes in order (`nir_lower_phis_to_scalar`, one scalar
     * phi per lane inserted before the vector one). The colour is an
     * output temporary (`nir_lower_io_to_temporaries`): a side that leaves
     * it unwritten leaves it undefined, so the written side's value is the
     * join's (`nir_opt_undef`) */
    let at = join;
    let colour = match (then_colour, f.colour) {
        _ if brk.is_some() => None,
        (Some(a), Some(b)) if a != b => Some((a, b)),
        _ => None,
    };
    /* the variables a side changed and the colour (`MAX_LOCALS`), by
     * (rank, local) from the largest down: a scan per phi set, not a table
     * of every local on this frame ([`Fs::pool`]) */
    let mut prev = None;
    loop {
        let changed = |l: usize| brk.is_none() && f.table(then_locals)[l] != locals[l];
        let colour_key = colour.map(|_| (f.colour_rank, MAX_LOCALS));
        let next = (0..f.nl)
            .filter(|&l| changed(l))
            .map(|l| (f.rank[l], l))
            .chain(colour_key)
            .filter(|k| prev.is_none_or(|p| *k < p))
            .max();
        let Some(key) = next else { break };
        prev = Some(key);
        let l = key.1;
        if l == MAX_LOCALS {
            let Some((a, b)) = colour else { continue };
            let mut c = [Val::Undef; 4];
            for (k, v) in c.iter_mut().enumerate() {
                *v = f.phi(a[k], b[k], at)?;
            }
            f.colour = Some(c);
            continue;
        }
        for c in 0..4 {
            let (a, b) = (f.table(then_locals)[l][c], locals[l][c]);
            if a == b || a == Val::Undef || b == Val::Undef {
                locals[l][c] = f.phi(a, b, at)?;
                continue;
            }
            /* a side's value that is a lane of a vector is copied at the
             * side's end for the phi (`nir_lower_phis_to_scalar`; a texel,
             * cflow_148_texbranch) */
            let a = f.phi_src(a, then_last, at)?;
            let b = f.phi_src(b, else_last, at)?;
            locals[l][c] = f.phi(a, b, at)?;
        }
    }
    if colour.is_none() && brk.is_none() {
        f.colour = then_colour.or(f.colour);
    }
    let guard = matches!(exit, IfExit::Guard(_));
    let seq = f.nir.nseq;
    f.nir.nseq += 1;
    f.nir.ifs[f.nir.nifs] = nir::IfRegion {
        cond,
        before,
        then_first,
        then_last,
        else_first,
        else_last,
        after,
        live: true,
        guard,
        brk,
        seq,
        single: matches!(exit, IfExit::Guard(Unroll { merged: true, .. })),
        inot: false,
    };
    f.nir.nifs += 1;
    Ok(flow)
}

/// An `if` of a mediump shader whose sides only assign booleans (case 112:
/// `u_false == sideEffectA && funcB()`, the inlined call's two flags set
/// under the condition): `nir_opt_peephole_select` makes each variable a
/// `bcsel` of the condition at the join, which the boolean rules fold
/// (`bcsel(a, true, false)` is `a`, `bcsel(a, false, true)` `inot(a)`,
/// `bcsel(a, true, a)` `ior(a, a)`, `bcsel(a, a, false)` `iand(a, a)`,
/// nir_opt_algebraic.py), so no select is left (intbig_case112.stderr's
/// final NIR has none). A side that writes the colour or anything but a
/// boolean, or ends in a `break` or `continue`, has no reference.
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_if16(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    cond: Val,
    then_: &[Node],
    else_: &[Node],
    exit: IfExit<'_>,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    join: usize,
) -> Result<Flow, MaliError> {
    /* a pass's run-time `break` or `continue` (intloop_contloops' `for (i <
     * 8)`): Mesa's fp16 ladder, no reference lowered */
    if !matches!(exit, IfExit::Plain) {
        return Err(MaliError::GuardMediump);
    }
    /* a float compare's 16-bit mask (`pan_nir_lower_bool_to_bitsize`):
     * the flattened `if`s below */
    let cmp16 = matches!(cond, Val::Lane(n, 0) if matches!(
        f.nir.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::Iand), bits: 16, width: 1, .. }
    ));
    /* an integer compare's 32-bit mask, or the `ior` / `iand` chain of an
     * `ivec`'s `!=` / `==` ([`Fs::mask32`]): flattened too, its colour
     * joined at 32 bits ([`sel32`]) */
    let int32 = !cmp16 && f.mask32(cond);
    if !f.mask_lane(cond) && !cmp16 && !int32 {
        return Err(MaliError::ControlFlow);
    }
    if let Some(flow) = kept_nested_discard(f, m, cond, then_, else_, vals, locals, prec, join)? {
        return Ok(flow);
    }
    let (saved_locals, saved_colour) = (f.push_locals(locals)?, f.colour);
    let (looks, discards) = (f.nlook, f.discards);
    let then_start = f.nir.n;
    let then_flow = walk_nodes(f, m, then_, vals, locals, prec, false, join, None)?;
    let then_locals = f.push_locals(locals)?;
    f.load_locals(saved_locals, locals);
    let then_colour = core::mem::replace(&mut f.colour, saved_colour);
    let else_start = f.nir.n;
    let else_flow = walk_nodes(f, m, else_, vals, locals, prec, false, join, None)?;
    /* a discard under a flattened `if` of a mediump kept loop: its demote
     * would not take this `if`'s condition (deqp_loops2_fs_disc_dynamic's
     * `if (i > 0) if (..) discard;`), no reference lowered */
    if f.kept.is_some() && f.discards != discards {
        return Err(MaliError::DiscardForm);
    }
    /* the colours agree where one side's lane is an undef (a varying the
     * vertex shader never writes, [`super::super::link::FsConsts::undef`]):
     * `nir_opt_undef` takes the other side's (deqp_varylink_unwritten) */
    let agree = match (then_colour, f.colour) {
        (Some(a), Some(b)) => (0..4).all(|k| a[k] == b[k] || a[k] == Val::Undef || b[k] == Val::Undef),
        (a, b) => a == b,
    };
    if then_flow != Flow::Next || else_flow != Flow::Next || (!agree && !cmp16 && !int32) {
        return Err(MaliError::ControlFlow);
    }
    /* `nir_opt_peephole_select` takes sides of ALU work alone, at most
     * [`nir::PEEPHOLE_LIMIT`] operations each (nir_opt_peephole_select.c:
     * 543-549): a look-up, a discard or a longer side keeps its branch, a
     * form no mediump reference draws (cflow_148_texbranch's). A varying's
     * load at a constant offset is taken and not counted (`load_input`,
     * :145-152; the count is of ALU operations, :291-306): a side that
     * stores a varying's lanes to the colour (deqp_ctrlflow_fs_vec_cond's
     * `gl_FragColor = a.bgra.arbg`) is flattened ([`join32`]) */
    let alu_only = |a: usize, b: usize| {
        let nodes = &f.nir.nodes[a..b];
        nodes.iter().filter(|nd| !matches!(nd.kind, Kind::Input { .. })).count() <= nir::PEEPHOLE_LIMIT as usize
            && nodes.iter().all(|nd| matches!(nd.kind, Kind::Alu(_) | Kind::Uniform { .. } | Kind::Input { .. }))
    };
    if (cmp16 || (int32 && !agree))
        && (f.nlook != looks
            || f.discards != discards
            || !alu_only(then_start, else_start)
            || !alu_only(else_start, f.nir.n))
    {
        return Err(MaliError::ControlFlow);
    }
    let not = |f: &mut Fs<'_>, v: Val| f.int_lane(m, AluOp::Bnot, &[ir::Src::id(ir::ValueId(0)); 3], [v; 3], join);
    /* a lane each side defines its own way: the peephole's `bcsel_pan` of
     * the compare at the join (cflow_68_armselect.stderr's `%8 = bcsel_pan
     * %7.xx, %3.xy, %2.xy`), which [`vectorise`] pairs */
    let sel = |f: &mut Fs<'_>, t: Val, e: Val| match (t, e) {
        _ if t == e => Ok(t),
        (t, Val::Undef) => Ok(t),
        (Val::Undef, e) => Ok(e),
        /* a boolean's 32-bit select under a float compare: no reference */
        _ if cmp16
            && ![t, e].iter().any(|&v| v == Val::Const(u32::MAX) || (f.mask_lane(v) && !f.is_const(v, &[0]))) =>
        {
            f.node(Alu::Bcsel, [cond, t, e], join)
        }
        /* a mediump kept loop's fp16 lanes under an integer compare (a
         * `continue`'s flattened rest, [`walk_nodes`]): `MUX.v2i16` on the
         * mask's low half */
        _ if f.kept.is_some() && f.loops == 0 && f.mask_lane(cond) && f.is_f16(t) && f.is_f16(e) => {
            f.node(Alu::Bcsel, [cond, t, e], join)
        }
        /* a mediump shader's varying lanes under an integer compare, no
         * loop kept (the one pass of a loop `wrapper_unroll` drops,
         * deqp_loops_fs_uncond_break's `res = res.yzwx` under `0 <
         * ui_three`): the lanes converted as `nir_lower_mediump_io` does,
         * then `MUX.v2i16` on the mask's low half ([`loop16`]'s route) */
        _ if f.kept.is_none()
            && f.nir.nloops == 0
            && f.mask_lane(cond)
            && [t, e].iter().all(|&v| f.input_lane(v).is_some()) =>
        {
            f.sel16 = true;
            f.node(Alu::Bcsel, [cond, t, e], join)
        }
        /* an integer local's 32-bit words (an int uniform's, a struct
         * member's) under either mask: a 32-bit `bcsel`, `CSEL.u32.eq` on
         * the mask, a 16-bit one widened once (`S16_TO_S32`;
         * deqp_ctrlflow_fs_struct_select) */
        _ if (cmp16 || int32) && f.int_word(t) && f.int_word(e) => bcsel32(f, cond, t, e, join),
        _ => Err(MaliError::ControlFlow),
    };
    for (l, lanes) in locals.iter_mut().enumerate().take(f.nl) {
        /* a local of float constants the sides set apart in a lane, under
         * an fp16 compare: Mesa's one vector `bcsel` of the phi keeps a
         * lane of equal constants a select too ([`Fs::vsel`]; gm2_fcsel_2's
         * z). A lane an earlier such `if` selected counts as a constant: a
         * chain of `if`s is a chain of vector selects (gm2_fcsel_4). Only
         * under a compare of sums and products of varying lanes
         * ([`plain_cmp`]), the one the references draw. A boolean's lanes
         * (`true` is all ones, [`sel`]'s refusal) and a constant that is no
         * normal fp16 value (an int's) stay as they were, and so does a
         * scalar local, whose `bcsel`s `nir_opt_vectorize` leaves one lane
         * each (cond_sequence's `out0` and `out1`: `MUX.v2i16 r1, 0x0,
         * 0x3C000000.h11, r0.h00`, `MUX.v2i16 r0, 0x3C000000.h11, 0x0,
         * r0^.h00`, then `MKVEC.v2i16`) */
        /* the colour's own local (`gl_FragColor` read back, an `else if`'s
         * `gl_FragColor = gl_FragColor`, layout.rs `ir_colour_local`) under
         * an integer mask: an output temporary, joined at 32 bits as the
         * colour is ([`sel32`]; deqp_cflow2_rnd_cond12's `CSEL.u32.eq` per
         * lane, each narrowed at the store) */
        if int32 && ir_colour_local(m, ir::LocalId(l as u32)) {
            let t = f.table(then_locals)[l];
            *lanes = sel32_lanes(f, cond, &t, lanes, join)?;
            continue;
        }
        let then_lanes = f.table(then_locals)[l];
        let float16 = |v: Val| matches!(v, Val::Const(k) if k != u32::MAX && f16_rtne(k).is_some()) || f.is_vsel(v);
        let whole = cmp16
            && plain_cmp(f, cond)
            && (0..4).all(|c| {
                (float16(then_lanes[c]) && float16(lanes[c])) || (then_lanes[c], lanes[c]) == (Val::Undef, Val::Undef)
            })
            && (0..4).any(|c| then_lanes[c] != lanes[c])
            && (0..4).filter(|&c| lanes[c] != Val::Undef).count() > 1;
        for (c, e) in lanes.iter_mut().enumerate() {
            let t = f.table(then_locals)[l][c];
            if whole && t != Val::Undef && !(t == *e && f.is_vsel(t)) {
                /* a lane of the vector `bcsel`, not CSE'd with another
                 * lane of it: `nir_opt_cse` sees the vector, and the lanes
                 * of the operations that read it stay apart (gm2_fcsel_5's
                 * x and z blends, each its own `FMA.v2f16`) */
                let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [cond, t, *e], bits: 16, width: 1 };
                let id = f.nir.push_node(nd)?;
                f.origin[id as usize] = join as u16;
                let v = Val::Lane(id, 0);
                if !f.is_vsel(v) {
                    if f.nvsel == f.vsel.len() {
                        return Err(MaliError::ControlFlow);
                    }
                    f.vsel[f.nvsel] = v;
                    f.nvsel += 1;
                }
                *e = v;
                continue;
            }
            *e = match (t, *e) {
                _ if t == *e => t,
                /* a side that leaves it undefined (`nir_opt_undef`) */
                (t, Val::Undef) => t,
                (Val::Undef, e) => e,
                (Val::Const(u32::MAX), Val::Const(0)) if !cmp16 => cond,
                (Val::Const(0), Val::Const(u32::MAX)) if !cmp16 => not(f, cond)?,
                (Val::Const(u32::MAX), e) if e == cond && !cmp16 => cond,
                (t, Val::Const(0)) if t == cond && !cmp16 => cond,
                /* `a && b` of two fp16 compares' masks, the front end's
                 * `if (a) t = b;` over `t = a`: `bcsel(a, b, a)` is `iand(a,
                 * b)` (nir_opt_algebraic.py; deqp_fsint3_seqstmt's `RES = RES
                 * && isOk(out1, ..)`, `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00,
                 * r1^`), and `a || b`'s `bcsel(a, a, b)` `ior(a, b)` */
                (t, e) if cmp16 && e == cond && f.mask16(t) => f.logic_masks(Alu::Iand, cond, t, join)?,
                (t, e) if cmp16 && t == cond && f.mask16(e) => f.logic_masks(Alu::Ior, cond, e, join)?,
                (t, e) => {
                    let v = sel(f, t, e)?;
                    /* an inlined call's return slot (a compiler temporary
                     * of a module with inlined calls): [`Fs::retsel`] */
                    if let (true, Val::Lane(n, 0)) = (cmp16 && m.inlined_calls && m.locals[l].name.is_empty(), v) {
                        if !f.is_retsel(v) && f.nretsel < f.retsel.len() {
                            f.retsel[f.nretsel] = n;
                            f.nretsel += 1;
                        }
                    }
                    v
                }
            };
        }
    }
    /* the colour is an output temporary: written on one side alone it is
     * undefined on the other ([`walk_if`]), else a select per lane
     * (cflow_74_ifoutput: `%6 = bcsel_pan %4, 0x3c00, 0x0`) */
    let nested = match (then_colour, f.colour) {
        (Some(a), Some(b)) if !agree => nested_colour(f, m, cond, &a, &b, then_start, join)?,
        _ => None,
    };
    f.colour = match (then_colour, f.colour) {
        _ if nested.is_some() => nested,
        (Some(a), Some(b)) if int32 && !agree => Some(sel32_lanes(f, cond, &a, &b, join)?),
        (Some(a), Some(b)) if cmp16 && join32(f, &a, &b) => {
            let cond = match lanes_cond32(f, cond, join)? {
                Some(wide) => wide,
                None => {
                    cond32(f, cond)?;
                    cond
                }
            };
            let mut c = [Val::Undef; 4];
            for (k, v) in c.iter_mut().enumerate() {
                *v = sel32(f, cond, a[k], b[k], join)?;
            }
            Some(c)
        }
        (Some(a), Some(b)) => {
            let mut c = [Val::Undef; 4];
            for (k, v) in c.iter_mut().enumerate() {
                *v = sel(f, a[k], b[k])?;
            }
            Some(c)
        }
        (a, b) => a.or(b),
    };
    Ok(Flow::Next)
}

/// The colour of an `if` on `cond` whose one side's colour `t` or `e` is
/// the select of an `if` nested in that side (an `else if` too), flattened
/// from the inside out: `nir_opt_peephole_select` makes the inner `if` a
/// `bcsel` first, then the outer one a `bcsel` that reads it, and
/// nir_opt_algebraic.py:2486-2489 combines the two where the inner one is
/// read once and shares an arm with the outer one's other side:
///
/// - `bcsel(a, bcsel(b, c, d), d)` is `bcsel(iand(a, b), c, d)`,
/// - `bcsel(a, bcsel(b, d, c), d)` is `bcsel(iand(a, inot(b)), c, d)`,
/// - `bcsel(a, b, bcsel(c, b, d))` is `bcsel(ior(a, c), b, d)`,
/// - `bcsel(a, b, bcsel(c, d, b))` is `bcsel(iand(c, inot(a)), d, b)`.
///
/// One select per lane is left, on the combined mask, whose width is its
/// first source's (`make_sources_canonical`,
/// pan_nir_lower_bool_to_bitsize.c). The fourth rule is the one with a
/// reference, an `else if` that writes the colour:
/// deqp_ctrlflow_fs_int_cond_colour's `if (l <= int(k)) .. else if (h > g *
/// float(f)) gl_FragColor = ..` is `ICMP_OR.s32.lt.m1` (the `inot` of the
/// outer compare, its dual), `LSHIFT_AND.v2i16 r1, r1^.h00, 0x0.b00, r2^`
/// on the inner fp16 compare's mask, `S16_TO_S32` and a `CSEL.u32.eq` per
/// lane. None when the sides are no such pair in every lane that differs
/// (the same inner mask), or a pair of one of the other three rules, which
/// no reference draws: the `if` is joined as a flat one, as before. The
/// inner selects are nodes the sides made (`first` and later).
fn nested_colour(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    cond: Val,
    t: &[Val; 4],
    e: &[Val; 4],
    first: usize,
    at: usize,
) -> Result<Option<[Val; 4]>, MaliError> {
    let inner = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, 0) if n as usize >= first => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, x, y], bits, width: 1 } => Some((c, x, y, bits)),
            _ => None,
        },
        _ => None,
    };
    /* the other side's lane as the inner select reads it ([`side32`]) */
    let same = |f: &mut Fs<'_>, raw: Val, arm: Val, bits: u8| {
        raw == arm || (bits == 32 && side32(f, raw, at).is_ok_and(|w| w == arm))
    };
    /* the inner mask and the select's width, the same in every lane */
    let mut form: Option<(Val, u8)> = None;
    let mut arms = [(Val::Undef, Val::Undef); 4];
    for k in 0..4 {
        if t[k] == e[k] || t[k] == Val::Undef || e[k] == Val::Undef {
            continue;
        }
        /* the fourth rule alone: the other three have no reference */
        let (None, Some((c, x, y, bits))) = (inner(f, t[k]), inner(f, e[k])) else { return Ok(None) };
        if !same(f, t[k], y, bits) {
            return Ok(None);
        }
        /* `is_used_once`: the colour's lane alone reads the inner select */
        if f.nir.nodes[..f.nir.n].iter().any(|nd| nd.src.contains(&e[k])) {
            return Ok(None);
        }
        match form {
            None => form = Some((c, bits)),
            Some(g) if g == (c, bits) => {}
            Some(_) => return Ok(None),
        }
        arms[k] = (x, y);
    }
    let Some((ic, bits)) = form else { return Ok(None) };
    let (u, srcs) = (Val::Undef, [ir::Src::id(ir::ValueId(0)); 3]);
    /* a mask the walk does not build stays the walk's `if` refusal, which
     * the retry with the varyings as undefs takes ([`cond32`]) */
    let n = f.int_lane(m, AluOp::Bnot, &srcs, [cond, u, u], at).map_err(|_| MaliError::ControlFlow)?;
    let mask = f.int_lane(m, AluOp::Iand, &srcs, [ic, n, u], at).map_err(|_| MaliError::ControlFlow)?;
    let mut c = [Val::Undef; 4];
    for (k, v) in c.iter_mut().enumerate() {
        *v = match (t[k], e[k]) {
            (a, b) if a == b => a,
            (a, Val::Undef) => a,
            (Val::Undef, b) => b,
            _ if bits == 32 => bcsel32(f, mask, arms[k].0, arms[k].1, at)?,
            _ => f.node(Alu::Bcsel, [mask, arms[k].0, arms[k].1], at)?,
        };
    }
    Ok(Some(c))
}

/// A lane the colour holds at 32 bits: a varying's lane as loaded, or an
/// fp32 value of a mediump shader (an integer's float, [`Fs::fp32_lane`]).
/// Stored to `gl_FragColor` as it is, it is narrowed at the store alone
/// (`nir_lower_mediump_io`), so an `if` whose side writes one joins the
/// colour at 32 bits ([`sel32`]); a local takes such a lane narrowed
/// (lower_precision), and joins at 16 (vbranch_1's `MUX.v2i16`).
fn raw32(f: &Fs<'_>, v: Val) -> bool {
    (f.alu_of(v).is_none() && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)) || f.fp32_lane(v)
}

/// The two sides' colours `a` and `b` of a flattened `if` join at 32 bits
/// ([`sel32`]): a lane that differs holds a [`raw32`] lane on a side.
fn join32(f: &Fs<'_>, a: &[Val; 4], b: &[Val; 4]) -> bool {
    (0..4).any(|k| a[k] != b[k] && a[k] != Val::Undef && b[k] != Val::Undef && (raw32(f, a[k]) || raw32(f, b[k])))
}

/// The condition `cond` of an `if` whose colour joins at 32 bits
/// ([`join32`]) in the one form the references draw: one fp16 compare
/// (`FCMP_OR.v2f16.ge.m1 r2, r2^.h00, u4.w0, 0x0`, then `S16_TO_S32 r2,
/// r2^.h0`, deqp_ctrlflow_fs_float_cond_varying). A boolean operator of
/// compares (a vector's `==`) is Mesa's chain of 32-bit `LSHIFT_AND.i32` on
/// widened masks, with a lone lane's compare folded back to fp32
/// (deqp_ctrlflow_fs_vec_cond's `FCMP_OR.f32.eq.m1 r2, r2^, r2^`), which
/// the walk does not build: refused as the walk's `if` refusal
/// ([`MaliError::ControlFlow`]), which the fragment shader's retry with its
/// varyings as undefs takes (mod.rs `compile_linked_blocks_old`), so that a
/// vertex shader that writes those varyings as constants folds the `if` at
/// the link (deqp_ctrlflow_fs_cond28_link, Mesa's seven words), and one
/// that writes them otherwise is refused there
/// ([`MaliError::ControlFlowAtLink`]). A compare of a sum with
/// a constant against a constant is folded by nir_opt_algebraic.py (:866-
/// 871, `fge(fadd(a, #b), #c)` is `fge(a, c - b)`) before the join, which
/// the GLSL rules (glsl.rs `sum_compares`) leave to a highp shader
/// ([`MaliError::AlgebraicForm`]).
fn cond32(f: &Fs<'_>, cond: Val) -> Result<(), MaliError> {
    if f.mask32(cond) {
        return Ok(());
    }
    let Some((Alu::Fcmp(_), [x, y, _])) = f.alu_of(cond) else { return Err(MaliError::ControlFlow) };
    let sum_const = |v: Val| {
        matches!(f.alu_of(v), Some((Alu::Fadd, [a, b, _]))
            if matches!(a, Val::Const(_)) != matches!(b, Val::Const(_)))
    };
    let konst = |v: Val| matches!(v, Val::Const(_));
    if (sum_const(x) && konst(y)) || (konst(x) && sum_const(y)) {
        return Err(MaliError::AlgebraicForm);
    }
    Ok(())
}

/// The condition `cond` of an `if` whose colour joins at 32 bits
/// ([`join32`]) when it is the `all()` of a vector `==` of varying
/// lanes as loaded: a left-deep 16-bit `iand` chain whose leaves compare
/// lane `c` of one varying with lane `c` of another ([`Fs::varying_cmp16`]).
/// Mesa's `nir_opt_vectorize` pairs the compares of a slot's lane pair
/// (`FCMP_OR.v2f16`), and the late rule `feq(f2fmp(a), f2fmp(b))` ->
/// `feq(a, b)` (nir_opt_algebraic.py:4185-4186) takes a lone lane's back to
/// the fp32 words; `pan_nir_lower_bool_to_bitsize` gives each `iand` its
/// first source's width, so with the lone lane first the chain is 32 bits,
/// each 16-bit mask widened (`i2i32`, `S16_TO_S32`) before its `iand`
/// (deqp_cfatlink_cond28: `FCMP_OR.f32.eq.m1 r2, r2^, r2^`, then
/// `LSHIFT_AND.i32` of the lanes' `S16_TO_S32`). Some(the 32-bit chain), or
/// None for another condition, which [`cond32`] judges.
fn lanes_cond32(f: &mut Fs<'_>, cond: Val, at: usize) -> Result<Option<Val>, MaliError> {
    const MAX: usize = 4;
    let iand16 = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, 0) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Iand), bits: 16, width: 1, src: [a, b, _] } => Some((a, b)),
            _ => None,
        },
        _ => None,
    };
    /* the leaves, first to last */
    let mut leaves = [Val::Undef; MAX];
    let mut n = 0;
    let mut v = cond;
    while let Some((a, b)) = iand16(f, v) {
        if n + 1 >= MAX {
            return Ok(None);
        }
        leaves[n] = b;
        n += 1;
        v = a;
    }
    if n == 0 {
        return Ok(None);
    }
    leaves[n] = v;
    n += 1;
    leaves[..n].reverse();
    let mut lanes = [(Cmpf::Eq, Val::Undef, Val::Undef, 0u8, 0u8, 0u8); MAX];
    for (l, &leaf) in lanes.iter_mut().zip(&leaves[..n]) {
        let Some((c, a, b)) = f.varying_cmp16(leaf) else { return Ok(None) };
        let (Some((la, ca)), Some((lb, cb))) = (f.input_lane(a), f.input_lane(b)) else { return Ok(None) };
        if ca != cb {
            return Ok(None);
        }
        *l = (c, a, b, la, lb, ca);
    }
    let lanes = &lanes[..n];
    let (c0, _, _, la0, lb0, _) = lanes[0];
    if lanes.iter().any(|&(c, _, _, la, lb, _)| c != c0 || la != la0 || lb != lb0) {
        return Ok(None);
    }
    /* a lane whose pair mate is compared too is in a vectorised pair */
    let lone = |k: usize| !lanes.iter().any(|l| l.5 == lanes[k].5 ^ 1);
    /* the 32-bit chain needs its one lone lane first */
    if !lone(0) || (1..n).any(lone) {
        return Ok(None);
    }
    let u = Val::Undef;
    let (_, a, b, ..) = lanes[0];
    let mut acc = f.int32(Alu::Fcmp(c0), [a, b, u], at)?;
    for &leaf in &leaves[1..n] {
        let w = f.int32(Alu::I2i32, [leaf, u, u], at)?;
        acc = f.int32(Alu::Iand, [acc, w, u], at)?;
    }
    Ok(Some(acc))
}

/// `m` is a mask [`lanes_cond32`] builds: a 32-bit `iand` chain whose
/// first leaf is an fp32 compare of varying lanes as loaded
/// ([`Fs::varying_fcmp32`]) and whose other leaves are 16-bit masks
/// widened by `i2i32`, so the colour's 32-bit selects read it whole
/// (select_highp.rs `select32`).
pub(super) fn lanes_mask32(f: &Fs<'_>, m: Val) -> bool {
    let node = |v: Val| match v {
        Val::Lane(n, 0) => Some(f.nir.nodes[n as usize]),
        _ => None,
    };
    let mut v = m;
    let mut depth = 0;
    while let Some(NirNode { kind: Kind::Alu(Alu::Iand), bits: 32, width: 1, src: [a, b, _] }) = node(v) {
        let wide = matches!(node(b), Some(NirNode { kind: Kind::Alu(Alu::I2i32), bits: 32, width: 1, src: [w, ..] })
            if f.mask16(w));
        if !wide || depth == 4 {
            return false;
        }
        depth += 1;
        v = a;
    }
    depth > 0 && f.varying_fcmp32(v)
}

/// A colour lane of `f` is a 32-bit select on a [`lanes_mask32`] mask.
/// Its paired lane compares are scalars in Mesa's NIR, which the link's
/// `nir_opt_move` (bifrost_nir.c:889-890) puts right before their first
/// users, the chain's `i2i32`s, before `nir_opt_vectorize` pairs them in
/// that order (deqp_cfatlink_cond28: the `iand` of `.z` and `.y` first,
/// so `FCMP_OR.v2f16.eq.m1 r0, r0^.h10, r0^.h10`; select_highp.rs).
pub(super) fn lanes_mask_colour(f: &Fs<'_>) -> bool {
    let Some(c) = f.colour else { return false };
    c.iter().any(|&v| {
        matches!(v, Val::Lane(n, _) if matches!(
            f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, width: 1, src: [m, ..] } if lanes_mask32(f, m)
        ))
    })
}

/// Lane `t` / `e` of the colour of an `if` on fp16 compare `cond`, joined
/// at 32 bits ([`join32`]): no branch is left (`nir_opt_peephole_select`),
/// the phi is a 32-bit `bcsel` of the raw lanes on the 16-bit mask, which
/// `pan_nir_lower_bool_to_bitsize` widens (`S16_TO_S32`, then `CSEL.u32.eq`;
/// [`select_highp`]), an fp16 side widened (`F16_TO_F32`), a constant as
/// its fp32 word; each lane is narrowed at the colour store (`FADD.f32
/// r.h0, r, 0x0.neg`, deqp_ctrlflow_fs_vec_cond, _fs_float_cond_varying).
fn sel32(f: &mut Fs<'_>, cond: Val, t: Val, e: Val, at: usize) -> Result<Val, MaliError> {
    match (t, e) {
        _ if t == e => return Ok(t),
        (t, Val::Undef) => return Ok(t),
        (Val::Undef, e) => return Ok(e),
        _ => {}
    }
    let (t, e) = (side32(f, t, at)?, side32(f, e, at)?);
    bcsel32(f, cond, t, e, at)
}

/// [`sel32`] of the four lanes of `t` and `e` under an integer mask
/// ([`Fs::mask32`]), in Mesa's order: the `f2f32` of each side is one
/// vector operation, scalarised in lane order (`nir_lower_alu_width`), the
/// then side's before the else side's, and the `bcsel`s of the join's
/// phis follow (deqp_ctrlres_fs_ivec_uniform_eq).
fn sel32_lanes(f: &mut Fs<'_>, cond: Val, t: &[Val; 4], e: &[Val; 4], at: usize) -> Result<[Val; 4], MaliError> {
    let joined = |k: usize| t[k] != e[k] && t[k] != Val::Undef && e[k] != Val::Undef;
    /* each conversion stands at the store of the colour it converts, right
     * after the value (comb23's `f2f32` of the else side's uniform lanes,
     * stored before the `if`, ahead of the condition) */
    let at_of = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, _) => usize::from(f.origin[n as usize]),
        _ => at,
    };
    let (mut tw, mut ew) = (*t, *e);
    for (k, v) in tw.iter_mut().enumerate() {
        if joined(k) {
            *v = side32(f, *v, at_of(f, *v))?;
        }
    }
    for (k, v) in ew.iter_mut().enumerate() {
        if joined(k) {
            *v = side32(f, *v, at_of(f, *v))?;
        }
    }
    let mut c = [Val::Undef; 4];
    for (k, v) in c.iter_mut().enumerate() {
        *v = match (t[k], e[k]) {
            (a, b) if a == b => a,
            (a, Val::Undef) => a,
            (Val::Undef, b) => b,
            _ => bcsel32(f, cond, tw[k], ew[k], at)?,
        };
    }
    Ok(c)
}

/// One side's lane `v` of a [`sel32`] join, as the 32-bit `bcsel` reads it.
fn side32(f: &mut Fs<'_>, v: Val, at: usize) -> Result<Val, MaliError> {
    match v {
        Val::Const(k) if k != u32::MAX => Ok(v),
        /* an fp16 lane's product by 0.0 or -0.0: each side's lanes are
         * scalars at the 32-bit join (`nir_lower_alu_width`), so
         * `fmul(a, ±0.0)` is 0.0 (nir_opt_algebraic.py:277-278) where
         * the walk's pair rule kept it beside a computed lane
         * (deqp_ctrlres_fs_ivec_uniform_eq's `-0.0 * d.x`:
         * `CSEL.u32.eq r0, r0^, 0x0, r4^, 0x0`) */
        _ if f.is_f16(v)
            && matches!(f.alu_of(v), Some((Alu::Fmul, [a, b, _]))
                if [a, b].iter().any(|&x| matches!(x, Val::Const(0 | F32_NEG_ZERO)))) =>
        {
            Ok(Val::Const(0))
        }
        _ if raw32(f, v) => Ok(v),
        _ if f.is_f16(v) && !consts16(f, v, 0) => f.widen_store(v, at),
        /* an fp16 uniform's lane: `F16_TO_F32 r, u.wN.hM`
         * (deqp_ctrlres_fs_ivec_uniform_eq's else side `l.bgra`) */
        Val::Lane(n, _) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }) => {
            f.widen_any(v, at)
        }
        /* an fp16 side with an operation of constants alone (a
         * varying lane the link made constant, `vec4(..) - d` of
         * deqp_cflow2_fo_basic10): Mesa keeps it an fp16 operation on a
         * `MKVEC.v2i16` of the varying's narrowed lane and the
         * constant, which the pairing does not build */
        _ if f.is_f16(v) => Err(MaliError::FsOperandForm),
        _ => Err(MaliError::ControlFlow),
    }
}

/// The 32-bit `bcsel` of [`sel32`] over sides already as it reads them
/// ([`side32`]), CSE'd.
fn bcsel32(f: &mut Fs<'_>, cond: Val, t: Val, e: Val, at: usize) -> Result<Val, MaliError> {
    /* `bcsel(a, 1.0, 0.0)` is `b2f(a)` and `bcsel(a, 0.0, 1.0)`
     * `b2f(inot(a))` (nir_opt_algebraic.py), and nir_search matches a
     * float constant by value: a -0.0 beside the 1.0 is taken too, and the
     * select gives +0.0 (random.conditionals.combined.20's `MUX.v2i16 r0,
     * 0x0, 0x3C000000.h11` of a link constant 1.0 and the shader's -0.0) */
    let (t, e) = match (t, e) {
        (Val::Const(F32_ONE), Val::Const(F32_NEG_ZERO)) => (t, Val::Const(0)),
        (Val::Const(F32_NEG_ZERO), Val::Const(F32_ONE)) => (Val::Const(0), e),
        _ => (t, e),
    };
    let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [cond, t, e], bits: 32, width: 1 };
    if let Some(i) = f.cse_node(&nd) {
        return Ok(Val::Lane(i as u16, 0));
    }
    let id = f.nir.push_node(nd)?;
    f.origin[id as usize] = at as u16;
    Ok(Val::Lane(id, 0))
}

/// Lane `v`'s fp16 tree holds an operation whose operands are all
/// constants ([`sel32`]).
fn consts16(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    let Some((op, s)) = f.alu_of(v) else { return false };
    let s = &s[..op.arity()];
    depth < 8
        && f.is_f16(v)
        && (s.iter().all(|x| matches!(x, Val::Const(_))) || s.iter().any(|&x| consts16(f, x, depth + 1)))
}

/// `if (a) { ..; if (b) discard; }` with no else in a mediump shader's
/// kept loop (dEQP `shaders.discard.dynamic_loop_{uniform,dynamic}`,
/// deqp_discard_dynloop_*): the inner `if` is one `demote_if(b)`, and the
/// GL front end's third `nir_opt_peephole_select` (`discard_ok`,
/// gl_nir_linker.c:107-111) flattens the outer one into the loop's block,
/// one `demote_if(iand(a, b))` (`rewrite_intrinsic_conds`,
/// nir_opt_peephole_select.c:350-376). The algebraic rules then make two
/// `0 < x` compares one of the minimum (`iand(ilt(a, b), ilt(a, c))` is
/// `ilt(a, imin(b, c))`, nir_opt_algebraic.py; deqp_loops2_fs_disc_dyn's
/// `CSEL.s32.lt r1, r0, u2.w0, r0, u2.w0`), and a 16-bit float compare
/// is widened for the 32-bit `iand` ([`Fs::mask_op`]; deqp_loops2_fs_disc_
/// dynamic's `S16_TO_S32`, `LSHIFT_AND.i32`). `None` for any other `if`:
/// the side before the inner `if` holds ALU work and loads alone.
#[allow(clippy::too_many_arguments)]
fn kept_nested_discard(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    cond: Val,
    then_: &[Node],
    else_: &[Node],
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    join: usize,
) -> Result<Option<Flow>, MaliError> {
    if f.kept.is_none() || f.loops > 0 || prec.highp || !else_.is_empty() || !f.mask_lane(cond) {
        return Ok(None);
    }
    let Some((Node::If { cond: inner, then_: t, else_: e }, head)) = then_.split_last() else {
        return Ok(None);
    };
    let at = match m.nodes_of(*t) {
        [Node::Instr(id)] if e.is_empty() && matches!(m.instr(*id), Some(ir::Op::Discard)) => id.0 as usize,
        _ => return Ok(None),
    };
    /* ALU work and loads alone: a look-up keeps its branch
     * (`nir_opt_peephole_select` takes no texture instruction,
     * deqp_loops2_fs_disc_texture's `BRANCHZ` around its `TEX_SINGLE`) */
    let plain = |n: &Node| {
        matches!(n, Node::Instr(id) if matches!(
            m.instr(*id),
            Some(
                ir::Op::ConstF32(_)
                    | ir::Op::ConstI32(_)
                    | ir::Op::ConstBool(_)
                    | ir::Op::Alu(..)
                    | ir::Op::LoadUniform { .. }
                    | ir::Op::LoadInput { .. }
                    | ir::Op::LoadLocal { .. }
            )
        ))
    };
    if !head.iter().all(plain) {
        return Ok(None);
    }
    if walk_nodes(f, m, head, vals, locals, prec, false, join, None)? != Flow::Next {
        return Err(MaliError::DiscardForm);
    }
    let b = vals.get(inner.val.0 as usize).map_or(Val::Undef, |v| v[inner.swizzle[0] as usize & 3]);
    let u = Val::Undef;
    let bits32 = |f: &Fs<'_>, v: Val| matches!(v, Val::Lane(n, _) if f.nir.nodes[n as usize].bits == 32);
    let lt0 = |f: &Fs<'_>, v: Val| match f.alu_of(v) {
        Some((Alu::Icmp(Cmpf::Lt), [Val::Const(0), x, _])) if bits32(f, v) => Some(x),
        _ => None,
    };
    let c = match b {
        Val::Const(0) => return Ok(Some(Flow::Next)),
        Val::Const(u32::MAX) => cond,
        _ => match (lt0(f, cond), lt0(f, b)) {
            (Some(x), Some(y)) => {
                let min = f.int32(Alu::Imin, [x, y, u], at)?;
                f.int32(Alu::Icmp(Cmpf::Lt), [Val::Const(0), min, u], at)?
            }
            _ if f.mask16(b) && bits32(f, cond) => f.mask_op(Alu::Iand, cond, b, at)?,
            _ => return Err(MaliError::DiscardForm),
        },
    };
    f.discard(c, at)?;
    Ok(Some(Flow::Next))
}

/// What the sides of an `if` may end in ([`walk_if`]).
#[derive(Clone, Copy)]
pub(super) enum IfExit<'a> {
    /// Both fall through: an `if` of the source.
    Plain,
    /// The guard of a pass `complex_unroll` unrolls ([`walk_guard`]): the
    /// then side is the `break`, the else side the rest of the pass and
    /// then the loop's later passes; the `if` ends the loop.
    Guard(Unroll<'a>),
    /// `if (c) { ...; continue; }` in a pass: the else side the rest of the
    /// pass, either side ending in the `continue` or falling through; the
    /// `if` ends the pass.
    Continue,
}

/// A loop being unrolled ([`walk_loop`]): its body, the IR instruction its
/// nodes stand at, and the pass being walked (from 1).
#[derive(Clone, Copy)]
pub(super) struct Unroll<'a> {
    pub(super) nodes: &'a [Node],
    pub(super) last: usize,
    pub(super) pass: usize,
    /// The guard's `if` is the loop's one terminator ([`merged_bound`]).
    pub(super) merged: bool,
}

/// The passes of loop `lp` after its pass `lp.pass`, each walked until a
/// `break` ends the loop: a folded one, or a guard that took the passes
/// after it into its continue side ([`walk_guard`]). A loop that runs past
/// [`MAX_UNROLL_ITERATIONS`] passes has no limiting terminator Mesa
/// unrolls by ([`MaliError::LoopForm`]).
pub(super) fn walk_passes(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    lp: Unroll<'_>,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
) -> Result<(), MaliError> {
    let mut pass = lp.pass;
    loop {
        if pass >= MAX_UNROLL_ITERATIONS {
            return Err(MaliError::LoopForm);
        }
        pass += 1;
        let next = Unroll { pass, ..lp };
        let first = f.nir.n;
        let flow = walk_nodes(f, m, lp.nodes, vals, locals, prec, false, lp.last, Some(next))?;
        /* a later pass a guard nests in this one ([`walk_guard`]) keeps its own */
        for id in first..f.nir.n {
            if f.pass[id] == 0 {
                f.pass[id] = pass as u8;
            }
        }
        /* the lanes of this pass's vector instructions, while the nodes
         * still name their instruction */
        for id in first..f.nir.n {
            let at = usize::from(f.origin[id]);
            let lanes = vals
                .get(at)
                .map_or(0, |l| (0..4).filter(|&i| l[i] == Val::Lane(id as u16, 0)).fold(0u8, |m, i| m | 1 << i));
            if f.loop_lane[id].0 == u16::MAX {
                f.loop_lane[id] = (at as u16, lanes);
            }
        }
        if flow == Flow::Break {
            return Ok(());
        }
    }
}

/// `if (c) break;` in pass `lp.pass` of a loop, `c` a run-time value: the
/// loop's other terminator, the one `complex_unroll` (nir_opt_loop_unroll.c:
/// 338-455) takes besides the limiting one, its counter's test folded in
/// every pass ([`walk_passes`]). Each pass's copy is nested in the continue
/// side of the previous one's guard (`get_complex_unroll_insert_location`,
/// :222): an `if` whose then side is the `break` (the locals as they stand,
/// at the loop's exit) and whose else side is `rest`, the rest of the pass,
/// then the later passes; the join's phis are the values the loop leaves.
/// Mesa takes a loop with exactly two terminators, one of them limiting
/// (:1129-1150): a second run-time `break` keeps the loop, which no
/// reference draws. What the optimisations make of the nest
/// ([`nir::Nir::inverted_guards`], `peephole_select`): measured on gl_test's
/// databreak, case 87 (docs/notes/mali-loop-break.md).
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_guard(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    c: Val,
    at: ir::ValueId,
    rest: &[Node],
    lp: Unroll<'_>,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
) -> Result<Flow, MaliError> {
    if f.guard != u32::MAX && f.guard != at.0 {
        return Err(MaliError::LoopForm);
    }
    f.guard = at.0;
    /* a mediump float counter's test and the guard on it are one
     * terminator, `fge(i, fmin(x, C))` (see [`merged_bound`]) */
    let (c, merged) = match (prec.highp, merged_bound(m, lp.nodes, at), f.alu_of(c)) {
        (false, Some(bound), Some((Alu::Fcmp(Cmpf::Ge), [i @ Val::Const(_), x, _]))) => {
            let fm = f.node(Alu::Fmin, [x, Val::Const(bound), Val::Undef], at.0 as usize)?;
            (f.node(Alu::Fcmp(Cmpf::Ge), [i, fm, Val::Undef], at.0 as usize)?, true)
        }
        _ => (c, false),
    };
    /* a mediump pass of a loop unrolled by the array it reads: the ladder
     * of its one terminator, as a merged one's ([`read_trips`]) */
    let merged = merged || (!prec.highp && read_trips(m, lp.nodes).is_some());
    let exit = IfExit::Guard(Unroll { merged, ..lp });
    walk_if(f, m, c, &[Node::Break], rest, exit, vals, locals, prec, lp.last)
}

/// The pass past the end of the array a mediump loop reads ([`read_trips`]),
/// walked as `rest`: its read is out of bounds, an undefined value that
/// Mesa's `nir_opt_undef` carries through the sum it feeds and
/// `nir_lower_undef_to_zero` leaves alone, so the float lanes that pass
/// stores from that read are the fp16 NaN (`0x7E00`, [`super::super::select::PAST_END_NAN`]; the `u3.w0` side of
/// deqp_loops2_fs_idx_tmp_float_dldl's innermost `MUX.v2i16`). A lane the
/// pass stores from no array element keeps the value it computes.
pub(super) fn past_end_lanes(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    rest: &[Node],
    before: usize,
    locals: &mut [[Val; 4]; MAX_LOCALS],
) {
    let arrays = array_element_locals(m);
    for (l, lanes) in locals.iter_mut().enumerate().take(f.nl) {
        let float = m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
        if !float || !stores_from_array(m, rest, l, &arrays) {
            continue;
        }
        for (c, v) in lanes.iter_mut().enumerate() {
            if *v != f.table(before)[l][c] {
                *v = Val::Const(super::super::select::PAST_END_NAN);
            }
        }
    }
}
