// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_loop_unroll.c
// Upstream-Copyright: Copyright (C) 2016 Intel Corporation (nir_loop_analyze.h,
//    nir_opt_loop_unroll.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_loop_unroll` with panfrost's options (`max_unroll_iterations`
//! 32, no aggressive limit, bifrost_compile.h:140-144): a loop whose trip
//! count [`super::loop_analyze`] knows is copied that many times
//! (`simple_unroll`); a loop with two terminators of which one has no
//! known count becomes a ladder of `if`s (`complex_unroll`), as does a
//! loop whose one terminator has only a bound
//! (`complex_unroll_single_terminator`); a `do { } while (false)` loop
//! goes (`wrapper_unroll`); a loop whose one terminator has only a count
//! guessed from an array it indexes is copied that many times and a new
//! loop follows in the innermost continue branch (`partial_unroll`). The
//! loop's phis go through registers while it is copied
//! (`loop_prepare_for_unroll`), and back to SSA at the end.
//!
//! The GLSL linker runs it at the end of `gl_nir_opts`
//! (gl_nir_linker.c:113-117), panfrost in `bi_optimize_loop`
//! (bifrost_nir.c:268).
//!
//! Refused by name, where Mesa would read past an instruction's sources
//! or assert: in `is_access_out_of_bounds`, a terminator whose condition
//! is not an ALU instruction, a one-source `inot` read at its second
//! source, an array deref with no parent deref, and a guessed terminator
//! without an initial value.

use super::clone::Remap;
use super::loop_analyze::{self, Analysis, LoopInfo, Terminator, MAX_UNROLL_ITERATIONS};
use super::opt_loop::{ends_in_break, if_condition, loop_first_block, loop_last_block};
use super::opt_sink::is_comparison;
use super::{
    metadata, BlockId, Builder, CfId, CfKind, CfList, Cursor, DefId, DerefType, InstrId, JumpKind, Kind, NirIntrinsic,
    NirOp, PassError, Shader,
};

const PASS: &str = "nir_opt_loop_unroll";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `LOOP_UNROLL_LIMIT` (:38).
const LOOP_UNROLL_LIMIT: u32 = 26;

/// `nir_loop_control_unroll`, `nir_loop_control_dont_unroll`.
const CONTROL_UNROLL: u8 = 1;
const CONTROL_DONT_UNROLL: u8 = 2;

fn loop_control(sh: &Shader, lp: CfId) -> u8 {
    match sh.cf(lp).kind {
        CfKind::Loop { control, .. } => control,
        _ => 0,
    }
}

fn loop_body(sh: &Shader, lp: CfId) -> CfList {
    super::opt_loop::loop_body(sh, lp)
}

/// `loop_prepare_for_unroll` (:49-70): derefs copied into their use
/// blocks, the loop closed (LCSSA), the phis of its top-level blocks and
/// of the block after it lowered to registers, a jump at its end removed.
fn loop_prepare_for_unroll(sh: &mut Shader, lp: CfId) -> R<()> {
    sh.rematerialize_derefs_in_use_blocks_impl()?;
    sh.convert_loop_to_lcssa(lp)?;
    let mut c = loop_body(sh, lp).first;
    while !c.is_none() {
        let next = super::opt_loop::next_of_safe(sh, c);
        if let CfKind::Block(b) = sh.cf(c).kind {
            sh.lower_phis_to_regs_block(b)?;
        }
        c = next;
    }
    let after = super::opt_loop::cf_node_tree_next(sh, lp);
    sh.lower_phis_to_regs_block(after)?;
    let last = sh.block_last_instr(loop_last_block(sh, lp));
    if !last.is_none() && matches!(sh.instr(last).kind, Kind::Jump { .. }) {
        sh.instr_remove(last);
    }
    Ok(())
}

/// `get_first_blocks_in_terminator` (:76-89): (first break block, first
/// continue block).
fn first_blocks(sh: &Shader, t: &Terminator) -> (BlockId, BlockId) {
    let ib = sh.if_blocks(t.nif);
    if t.continue_from_then {
        (ib.first_else, ib.first_then)
    } else {
        (ib.first_then, ib.first_else)
    }
}

/// `simple_unroll` (:104-210).
fn simple_unroll(sh: &mut Shader, an: &Analysis, info: &LoopInfo) -> R<()> {
    let lp = info.lp;
    let limiting = an.terms[info.limiting];
    loop_prepare_for_unroll(sh, lp)?;
    for k in an.terms_of(info).collect_terms() {
        let t = an.terms[k];
        if t.nif == limiting.nif {
            continue;
        }
        let (_, first_continue) = first_blocks(sh, &t);
        let (lst, _) = sh.cf_extract(Cursor::BeforeBlock(first_continue), Cursor::AfterBlock(t.continue_from_block))?;
        let at = sh.after_cf_node(t.nif);
        sh.cf_reinsert(lst, at)?;
        sh.cf_node_remove(t.nif)?;
    }
    let (first_break, first_continue) = first_blocks(sh, &limiting);
    let header = loop_first_block(sh, lp);
    let end = sh.before_cf_node(limiting.nif);
    let (lp_header, _) = sh.cf_extract(Cursor::BeforeBlock(header), end)?;
    let (lst, _) =
        sh.cf_extract(Cursor::BeforeBlock(first_continue), Cursor::AfterBlock(limiting.continue_from_block))?;
    let at = sh.after_cf_node(limiting.nif);
    sh.cf_reinsert(lst, at)?;
    let begin = sh.after_cf_node(limiting.nif);
    let (body, _) = sh.cf_extract(begin, Cursor::AfterBlock(loop_last_block(sh, lp)))?;
    let mut remap = Remap::new();
    let at = sh.before_cf_node(lp);
    sh.cf_list_clone_and_reinsert(lp_header, at, &mut remap)?;
    for _ in 0..info.max_trip_count {
        let at = sh.before_cf_node(lp);
        sh.cf_list_clone_and_reinsert(body, at, &mut remap)?;
        let at = sh.before_cf_node(lp);
        sh.cf_list_clone_and_reinsert(lp_header, at, &mut remap)?;
    }
    let brk = sh.block_last_instr(limiting.break_block);
    sh.instr_remove(brk);
    let (break_list, _) = sh.cf_extract(Cursor::BeforeBlock(first_break), Cursor::AfterBlock(limiting.break_block))?;
    let at = sh.before_cf_node(lp);
    sh.cf_list_clone_and_reinsert(break_list, at, &mut remap)?;
    sh.cf_node_remove(lp)?;
    sh.cf_delete(lp_header)?;
    sh.cf_delete(body)?;
    sh.cf_delete(break_list)?;
    Ok(())
}

/// `move_cf_list_into_loop_term` (:212-219).
fn move_cf_list_into_loop_term(sh: &mut Shader, lst: CfList, t: &Terminator) -> R<()> {
    sh.cf_reinsert(lst, Cursor::AfterBlock(t.continue_from_block))?;
    let brk = sh.block_last_instr(t.break_block);
    sh.instr_remove(brk);
    Ok(())
}

/// `get_complex_unroll_insert_location` (:221-234).
fn complex_unroll_insert_location(sh: &Shader, node: CfId, continue_from_then: bool) -> Cursor {
    match sh.cf(node).kind {
        CfKind::Loop { .. } => sh.before_cf_node(node),
        _ => {
            let ib = sh.if_blocks(node);
            Cursor::AfterBlock(if continue_from_then { ib.last_then } else { ib.last_else })
        }
    }
}

/// `complex_unroll_loop_body` (:236-294): returns the last copied `if`
/// and the extracted body.
fn complex_unroll_loop_body<'a>(
    sh: &mut Shader<'_, 'a>,
    lp: CfId,
    unlimit: &Terminator,
    lp_header: CfList,
    remap: &mut Remap<'a>,
    num_times_to_clone: u32,
) -> R<(CfId, CfList)> {
    let begin = sh.after_cf_node(unlimit.nif);
    let (loop_end, _) = sh.cf_extract(begin, Cursor::AfterBlock(loop_last_block(sh, lp)))?;
    move_cf_list_into_loop_term(sh, loop_end, unlimit)?;
    let (lp_body, _) =
        sh.cf_extract(Cursor::BeforeBlock(loop_first_block(sh, lp)), Cursor::AfterBlock(loop_last_block(sh, lp)))?;
    let mut unroll_loc = lp;
    for _ in 0..num_times_to_clone {
        let at = complex_unroll_insert_location(sh, unroll_loc, unlimit.continue_from_then);
        sh.cf_list_clone_and_reinsert(lp_header, at, remap)?;
        let at = complex_unroll_insert_location(sh, unroll_loc, unlimit.continue_from_then);
        let (_, last) = sh.cf_list_clone_and_reinsert_last(lp_body, at, remap)?;
        if last.is_none() || !matches!(sh.cf(last).kind, CfKind::If { .. }) {
            return refuse("a copied loop body that does not end in its terminator");
        }
        unroll_loc = last;
    }
    Ok((unroll_loc, lp_body))
}

/// `complex_unroll` (:296-457).
fn complex_unroll(
    sh: &mut Shader,
    an: &Analysis,
    info: &LoopInfo,
    unlimit: &Terminator,
    limiting_term_second: bool,
) -> R<()> {
    let lp = info.lp;
    let limiting = an.terms[info.limiting];
    loop_prepare_for_unroll(sh, lp)?;
    let header = loop_first_block(sh, lp);
    let (lp_header, limit_break_list, num_times_to_clone);
    if limiting_term_second {
        let end = sh.before_cf_node(unlimit.nif);
        lp_header = sh.cf_extract(Cursor::BeforeBlock(header), end)?.0;
        let begin = sh.after_cf_node(limiting.nif);
        let (after_lt, _) = sh.cf_extract(begin, Cursor::AfterBlock(loop_last_block(sh, lp)))?;
        move_cf_list_into_loop_term(sh, after_lt, &limiting)?;
        num_times_to_clone = info.max_trip_count + 1;
        limit_break_list = CfList { first: CfId::NONE, last: CfId::NONE };
    } else {
        let end = sh.before_cf_node(limiting.nif);
        lp_header = sh.cf_extract(Cursor::BeforeBlock(header), end)?.0;
        let (first_break, first_continue) = first_blocks(sh, &limiting);
        let brk = sh.block_last_instr(limiting.break_block);
        sh.instr_remove(brk);
        limit_break_list = sh.cf_extract(Cursor::BeforeBlock(first_break), Cursor::AfterBlock(limiting.break_block))?.0;
        let (cont, _) =
            sh.cf_extract(Cursor::BeforeBlock(first_continue), Cursor::AfterBlock(limiting.continue_from_block))?;
        let at = sh.after_cf_node(limiting.nif);
        sh.cf_reinsert(cont, at)?;
        sh.cf_node_remove(limiting.nif)?;
        num_times_to_clone = info.max_trip_count;
    }
    let mut remap = Remap::new();
    let (unroll_loc, lp_body) = complex_unroll_loop_body(sh, lp, unlimit, lp_header, &mut remap, num_times_to_clone)?;
    if !limiting_term_second {
        let at = complex_unroll_insert_location(sh, unroll_loc, unlimit.continue_from_then);
        sh.cf_list_clone_and_reinsert(lp_header, at, &mut remap)?;
        let at = complex_unroll_insert_location(sh, unroll_loc, unlimit.continue_from_then);
        sh.cf_list_clone_and_reinsert(limit_break_list, at, &mut remap)?;
        sh.cf_delete(limit_break_list)?;
    }
    sh.cf_node_remove(lp)?;
    sh.cf_delete(lp_header)?;
    sh.cf_delete(lp_body)?;
    Ok(())
}

/// `complex_unroll_single_terminator` (:466-539).
fn complex_unroll_single_terminator(sh: &mut Shader, an: &Analysis, info: &LoopInfo) -> R<()> {
    let lp = info.lp;
    let term = an.terms[info.limiting];
    loop_prepare_for_unroll(sh, lp)?;
    let end = sh.before_cf_node(term.nif);
    let (lp_header, _) = sh.cf_extract(Cursor::BeforeBlock(loop_first_block(sh, lp)), end)?;
    let mut remap = Remap::new();
    let (unroll_loc, lp_body) =
        complex_unroll_loop_body(sh, lp, &term, lp_header, &mut remap, info.max_trip_count + 1)?;
    let cursor = complex_unroll_insert_location(sh, unroll_loc, term.continue_from_then);
    let ib = sh.if_blocks(unroll_loc);
    let (start, end) = if term.continue_from_then {
        (Cursor::BeforeBlock(ib.first_else), Cursor::AfterBlock(ib.last_else))
    } else {
        (Cursor::BeforeBlock(ib.first_then), Cursor::AfterBlock(ib.last_then))
    };
    let (lcssa_list, _) = sh.cf_extract(start, end)?;
    sh.cf_list_clone_and_reinsert(lcssa_list, cursor, &mut remap)?;
    let ib = sh.if_blocks(unroll_loc);
    let start = Cursor::BeforeBlock(if term.continue_from_then { ib.first_else } else { ib.first_then });
    sh.cf_reinsert(lcssa_list, start)?;
    sh.cf_delete(lp_header)?;
    sh.cf_delete(lp_body)?;
    sh.cf_node_remove(lp)?;
    Ok(())
}

/// `wrapper_unroll` (:546-608).
fn wrapper_unroll(sh: &mut Shader, an: &Analysis, info: &LoopInfo) -> R<bool> {
    let lp = info.lp;
    let terms = an.terms_of(info).collect_terms();
    if !terms.is_empty() {
        if terms.len() > 3 {
            return Ok(false);
        }
        loop_prepare_for_unroll(sh, lp)?;
        let mut loop_end = Cursor::AfterBlock(loop_last_block(sh, lp));
        for k in terms {
            let t = an.terms[k];
            let brk = sh.block_last_instr(t.break_block);
            sh.instr_remove(brk);
            let begin = sh.after_cf_node(t.nif);
            let (body, _) = sh.cf_extract(begin, loop_end)?;
            sh.cf_reinsert(body, Cursor::AfterBlock(t.continue_from_block))?;
            let ib = sh.if_blocks(t.nif);
            loop_end = Cursor::AfterBlock(if t.continue_from_then { ib.last_then } else { ib.last_else });
        }
    } else {
        loop_prepare_for_unroll(sh, lp)?;
    }
    let (body, _) =
        sh.cf_extract(Cursor::BeforeBlock(loop_first_block(sh, lp)), Cursor::AfterBlock(loop_last_block(sh, lp)))?;
    let at = sh.after_cf_node(lp);
    sh.cf_reinsert(body, at)?;
    sh.cf_node_remove(lp)?;
    Ok(true)
}

/// The deref an intrinsic's source `k` reads (`nir_src_as_deref`), if it
/// is one.
fn deref_src(sh: &Shader, i: InstrId, k: u32) -> Option<InstrId> {
    let d = sh.def_instr(sh.src_def(sh.instr_src(i, k)));
    matches!(sh.instr(d).kind, Kind::Deref(_)).then_some(d)
}

/// `is_access_out_of_bounds` (:610-640): the first array deref of the
/// chain indexed by the terminator's induction source decides; the access
/// is out of bounds when the array is no longer than the initial value
/// plus the trip count (a non-constant initial value counts as 0).
fn is_access_out_of_bounds(sh: &Shader, term: &Terminator, deref: Option<InstrId>, trip_count: u32) -> R<bool> {
    let mut d = deref;
    while let Some(di) = d {
        let Kind::Deref(dr) = sh.instr(di).kind else { break };
        /* nir_deref_instr_parent: none past a variable */
        let parent = if dr.deref_type == DerefType::Var { None } else { deref_src(sh, di, 0) };
        if dr.deref_type != DerefType::Array {
            d = parent;
            continue;
        }
        let Kind::Alu { op, .. } = sh.instr(term.conditional_instr).kind else {
            return refuse("a terminator whose condition is not an ALU instruction (is_access_out_of_bounds)");
        };
        let k = if term.induction_rhs { 1 } else { 0 };
        if k >= op.info().num_inputs as u32 {
            /* Mesa reads alu->src[1] of a one-source inot here */
            return refuse("an inverted terminator with the induction variable on the right (is_access_out_of_bounds)");
        }
        let src = sh.src_def(sh.instr_src(term.conditional_instr, k));
        if sh.src_def(sh.instr_src(di, 1)) != src {
            d = parent;
            continue;
        }
        let Some(p) = parent else { return refuse("an array deref of no parent deref (is_access_out_of_bounds)") };
        let Kind::Deref(pd) = sh.instr(p).kind else { unreachable!("a deref") };
        let length = loop_analyze::type_length(pd.ty);
        if term.init.is_none() {
            return refuse("a guessed terminator without an initial value (is_access_out_of_bounds)");
        }
        let ii = sh.def_instr(term.init);
        let init_value = if matches!(sh.instr(ii).kind, Kind::LoadConst { .. }) {
            /* nir_src_as_uint */
            let bits = sh.def(term.init).bits as u32;
            let v = sh.const_values(ii)[0];
            (if bits >= 64 { v } else { v & ((1u64 << bits) - 1) }) as u32
        } else {
            0
        };
        return Ok(length <= init_value.wrapping_add(trip_count));
    }
    Ok(false)
}

/// `comparison_contains_instr` (:642-653).
fn comparison_contains_instr(sh: &Shader, cond: DefId, instr: InstrId) -> bool {
    let ci = sh.def_instr(cond);
    /* nir_is_terminator_condition_with_two_inputs */
    let Kind::Alu { op, .. } = sh.instr(ci).kind else { return false };
    if !(is_comparison(op) && op.info().num_inputs == 2) {
        return false;
    }
    sh.def_instr(sh.src_def(sh.instr_src(ci, 0))) == instr || sh.def_instr(sh.src_def(sh.instr_src(ci, 1))) == instr
}

/// `remove_out_of_bounds_induction_use` (:655-752): the header and the
/// body go back into the emptied loop; a `load_deref` known out of bounds
/// becomes an `undef` (or, when the terminator's `ior` compares it, that
/// comparison becomes `true`), a `store_deref` or `copy_deref` goes; then
/// the header and the body are taken out again.
fn remove_out_of_bounds_induction_use(
    sh: &mut Shader,
    info: &LoopInfo,
    term: &Terminator,
    lp_header: CfList,
    lp_body: CfList,
    trip_count: u32,
) -> R<(CfList, CfList)> {
    let lp = info.lp;
    if info.guessed_trip_count == 0 {
        return Ok((lp_header, lp_body));
    }
    /* Temporarily recreate the original loop so we can alter it */
    let at = Cursor::AfterBlock(loop_last_block(sh, lp));
    sh.cf_reinsert(lp_header, at)?;
    let at = Cursor::AfterBlock(loop_last_block(sh, lp));
    sh.cf_reinsert(lp_body, at)?;

    /* nir_foreach_block_in_cf_node, nir_foreach_instr_safe */
    let last = sh.cf_tree_last(lp);
    let mut b = sh.cf_tree_first(lp);
    loop {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            let Kind::Intrinsic { op, .. } = sh.instr(i).kind else {
                i = next;
                continue;
            };
            if !matches!(op, NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref | NirIntrinsic::CopyDeref) {
                i = next;
                continue;
            }
            if is_access_out_of_bounds(sh, term, deref_src(sh, i, 0), trip_count)? {
                if op == NirIntrinsic::LoadDeref {
                    let cond = if_condition(sh, term.nif);
                    let ci = sh.def_instr(cond);
                    let Kind::Alu { op: term_op, .. } = sh.instr(ci).kind else {
                        return refuse("a terminator whose condition is not an ALU instruction (remove_out_of_bounds_induction_use)");
                    };
                    let mut bld = Builder::at(sh, Cursor::BeforeInstr(ci));
                    /* If the out of bounds load is used in the comparison of
                     * the loop terminator replace the condition with true so
                     * that the loop can be removed.
                     */
                    let exit_on_true = !term.continue_from_then;
                    if term_op == NirOp::Ior && exit_on_true {
                        let mut replaced_comparison = false;
                        for k in 0..2 {
                            let s = bld.sh.src_def(bld.sh.instr_src(ci, k));
                            if comparison_contains_instr(bld.sh, s, i) {
                                /* nir_imm_true */
                                let t = bld.imm(1, 1)?;
                                bld.sh.def_rewrite_uses(s, t);
                                replaced_comparison = true;
                            }
                        }
                        if replaced_comparison {
                            i = next;
                            continue;
                        }
                    }
                    let d = bld.sh.instr(i).def;
                    let (comps, bits) = (bld.sh.def(d).comps, bld.sh.def(d).bits);
                    let undef = bld.undef(comps, bits)?;
                    sh.def_rewrite_uses(d, undef);
                } else {
                    sh.instr_remove(i);
                    i = next;
                    continue;
                }
            }
            if op == NirIntrinsic::CopyDeref && is_access_out_of_bounds(sh, term, deref_src(sh, i, 1), trip_count)? {
                sh.instr_remove(i);
            }
            i = next;
        }
        if b == last {
            break;
        }
        b = sh.block_cf_tree_next(b);
    }

    /* Now that we are done extract the loop header and body again */
    let end = sh.before_cf_node(term.nif);
    let (lp_header, _) = sh.cf_extract(Cursor::BeforeBlock(loop_first_block(sh, lp)), end)?;
    let (lp_body, _) =
        sh.cf_extract(Cursor::BeforeBlock(loop_first_block(sh, lp)), Cursor::AfterBlock(loop_last_block(sh, lp)))?;
    Ok((lp_header, lp_body))
}

/// `partial_unroll` (:754-819): the loop's single terminator has only a
/// guessed trip count; the body is copied that many times as a ladder of
/// `if`s (`complex_unroll_loop_body`), and a new loop marked
/// `partially_unrolled`, holding the header and the body, goes into the
/// innermost continue branch with the terminator's `break` put back.
fn partial_unroll(sh: &mut Shader, an: &Analysis, info: &LoopInfo, trip_count: u32) -> R<()> {
    let lp = info.lp;
    let Some(k) = an.terms_of(info).next() else { unreachable!("one terminator") };
    let term = an.terms[k];
    loop_prepare_for_unroll(sh, lp)?;
    /* Pluck out the loop header */
    let end = sh.before_cf_node(term.nif);
    let (lp_header, _) = sh.cf_extract(Cursor::BeforeBlock(loop_first_block(sh, lp)), end)?;
    let mut remap = Remap::new();
    let (unroll_loc, lp_body) = complex_unroll_loop_body(sh, lp, &term, lp_header, &mut remap, trip_count)?;
    /* Attempt to remove out of bounds array access */
    let (lp_header, lp_body) = remove_out_of_bounds_induction_use(sh, info, &term, lp_header, lp_body, trip_count)?;
    let cursor = complex_unroll_insert_location(sh, unroll_loc, term.continue_from_then);
    /* Reinsert the loop in the innermost nested continue branch of the
     * unrolled loop.
     */
    let new_loop = sh.loop_create()?;
    sh.cf_node_insert(cursor, new_loop)?;
    if let Some((_, _, pu)) = sh.loop_flags_mut(new_loop) {
        *pu = true;
    }
    let at = Cursor::AfterBlock(loop_last_block(sh, new_loop));
    sh.cf_list_clone_and_reinsert(lp_header, at, &mut remap)?;
    let at = Cursor::AfterBlock(loop_last_block(sh, new_loop));
    sh.cf_list_clone_and_reinsert(lp_body, at, &mut remap)?;
    /* Insert break back into terminator */
    let brk = sh.jump_create(JumpKind::Break)?;
    sh.instr_insert(Cursor::AfterBlock(remap.block(term.break_block)), brk)?;
    sh.cf_delete(lp_header)?;
    sh.cf_delete(lp_body)?;
    sh.cf_node_remove(lp)?;
    Ok(())
}

/// `check_unrolling_restrictions` (:906-944) with panfrost's options (no
/// `max_unroll_iterations_aggressive`, no soft fp64).
fn check_unrolling_restrictions(sh: &Shader, info: &LoopInfo) -> bool {
    let control = loop_control(sh, info.lp);
    if control == CONTROL_UNROLL {
        return true;
    }
    if control == CONTROL_DONT_UNROLL {
        return false;
    }
    let max_iter = MAX_UNROLL_ITERATIONS;
    let trip_count = if info.max_trip_count != 0 { info.max_trip_count } else { info.guessed_trip_count };
    if info.force_unroll && info.guessed_trip_count == 0 && trip_count <= max_iter {
        return true;
    }
    let cost_limit = max_iter * LOOP_UNROLL_LIMIT;
    let cost = info.instr_cost.saturating_mul(trip_count);
    cost <= cost_limit && trip_count <= max_iter
}

/// A small fixed list of terminator indices.
struct Terms {
    k: [usize; 16],
    n: usize,
}

impl Terms {
    fn is_empty(&self) -> bool {
        self.n == 0
    }

    fn len(&self) -> usize {
        self.n
    }
}

impl IntoIterator for Terms {
    type Item = usize;
    type IntoIter = core::iter::Take<core::array::IntoIter<usize, 16>>;

    fn into_iter(self) -> Self::IntoIter {
        self.k.into_iter().take(self.n)
    }
}

trait CollectTerms {
    fn collect_terms(self) -> Terms;
}

impl<I: Iterator<Item = usize>> CollectTerms for I {
    /// At most 16 terminators: a loop with more keeps the rest out of the
    /// list, which `process_loops` refuses before it gets here.
    fn collect_terms(self) -> Terms {
        let mut t = Terms { k: [0; 16], n: 0 };
        for k in self {
            if t.n < 16 {
                t.k[t.n] = k;
                t.n += 1;
            }
        }
        t
    }
}

/// `process_loops_in_block` (:946-990).
fn process_loops_in_block(sh: &mut Shader, an: &mut Analysis, list: CfList, has_nested_loop_out: &mut bool) -> R<bool> {
    let mut progress = false;
    let mut unrolled_this_block = false;
    let mut c = list.first;
    while !c.is_none() {
        if process_loops(sh, an, c, has_nested_loop_out, &mut unrolled_this_block)? {
            progress = true;
            if unrolled_this_block {
                break;
            }
        }
        c = sh.cf(c).next;
    }
    Ok(progress)
}

/// `process_loops` (:992-1158).
fn process_loops(
    sh: &mut Shader,
    an: &mut Analysis,
    c: CfId,
    has_nested_loop_out: &mut bool,
    unrolled_this_block: &mut bool,
) -> R<bool> {
    let mut progress = false;
    let mut has_nested_loop = false;
    match sh.cf(c).kind {
        CfKind::Block(_) => return Ok(false),
        CfKind::If { then_list, .. } => {
            progress |= process_loops_in_block(sh, an, then_list, has_nested_loop_out)?;
            let CfKind::If { else_list, .. } = sh.cf(c).kind else { unreachable!("an if") };
            progress |= process_loops_in_block(sh, an, else_list, has_nested_loop_out)?;
            return Ok(progress);
        }
        CfKind::Loop { body, .. } => {
            progress |= process_loops_in_block(sh, an, body, &mut has_nested_loop)?;
        }
    }
    let unrolled_child_block = progress;
    let Some(info) = an.info(c) else { return refuse("a loop the analysis did not see") };
    if an.terms_of(&info).count() > 16 {
        return refuse("a loop of more than 16 terminators");
    }
    'body: {
        if progress || loop_control(sh, c) == CONTROL_DONT_UNROLL {
            break 'body;
        }
        if info.limiting != usize::MAX {
            for k in an.terms_of(&info).collect_terms() {
                let t = an.terms[k];
                if t.exact_trip_count_unknown || k == info.limiting {
                    continue;
                }
                let (_, first_continue) = first_blocks(sh, &t);
                if !(sh.cf(sh.block(first_continue).cf).next.is_none()
                    && sh.block_first_instr(first_continue).is_none())
                {
                    continue;
                }
                sh.cf_node_remove(t.nif)?;
                an.terms.as_mut_slice()[k].removed = true;
                progress = true;
            }
        }
        if info.limiting == usize::MAX && !info.complex_loop {
            if ends_in_break(sh, loop_last_block(sh, c)) {
                progress = wrapper_unroll(sh, an, &info)?;
                break 'body;
            }
            let one_lt = an.terms_of(&info).count() == 1;
            let CfKind::Loop { partially_unrolled, .. } = sh.cf(c).kind else { unreachable!("a loop") };
            if !has_nested_loop
                && one_lt
                && !partially_unrolled
                && info.guessed_trip_count != 0
                && check_unrolling_restrictions(sh, &info)
            {
                partial_unroll(sh, an, &info, info.guessed_trip_count)?;
                progress = true;
            }
        }
        let breaks_after_first_iteration =
            info.max_trip_count == 1 || (info.exact_trip_count_known && info.max_trip_count <= 1);
        if info.limiting == usize::MAX || (!breaks_after_first_iteration && has_nested_loop) {
            break 'body;
        }
        if !check_unrolling_restrictions(sh, &info) {
            break 'body;
        }
        if info.exact_trip_count_known {
            simple_unroll(sh, an, &info)?;
            progress = true;
        } else {
            let terms = an.terms_of(&info).collect_terms();
            let num_lt = terms.len();
            let limiting = an.terms[info.limiting];
            if num_lt == 2 && !limiting.exact_trip_count_unknown {
                /* list_first_entry and list_last_entry of the two */
                let (first, last) = (terms.k[0], terms.k[1]);
                let mut limiting_term_second = true;
                let mut terminator = an.terms[first];
                if terminator.nif == limiting.nif {
                    limiting_term_second = false;
                    terminator = an.terms[last];
                }
                if info.max_trip_count == 0 && !limiting_term_second {
                    simple_unroll(sh, an, &info)?;
                } else {
                    complex_unroll(sh, an, &info, &terminator, limiting_term_second)?;
                }
                progress = true;
            }
            if num_lt == 1 {
                complex_unroll_single_terminator(sh, an, &info)?;
                progress = true;
            }
        }
    }
    *has_nested_loop_out = true;
    if progress && !unrolled_child_block {
        *unrolled_this_block = true;
    }
    Ok(progress)
}

/// `nir_opt_loop_unroll` (:1160-1207): the loops analysed, then each
/// walked inner first; after progress the registers go back to SSA.
pub fn opt_loop_unroll(sh: &mut Shader) -> R<bool> {
    let mut an = loop_analyze::loop_analyze(sh)?;
    let mut has_nested_loop = false;
    let body = sh.imp.body;
    let progress = process_loops_in_block(sh, &mut an, body, &mut has_nested_loop)?;
    if progress {
        sh.progress(true, metadata::NONE);
        sh.lower_reg_intrinsics_to_ssa()?;
    } else {
        sh.progress(false, metadata::NONE);
    }
    Ok(progress)
}
