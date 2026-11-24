// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_loop_unroll.c (MIT;
// holder from that file's header). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_loop_unroll` with panfrost's options (`max_unroll_iterations`
//! 32, no aggressive limit, bifrost_compile.h:140-144): a loop whose trip
//! count [`super::loop_analyze`] knows is copied that many times
//! (`simple_unroll`); a loop with two terminators of which one has no
//! known count becomes a ladder of `if`s (`complex_unroll`), as does a
//! loop whose one terminator has only a bound
//! (`complex_unroll_single_terminator`); a `do { } while (false)` loop
//! goes (`wrapper_unroll`). The loop's phis go through registers while it
//! is copied (`loop_prepare_for_unroll`), and back to SSA at the end.
//!
//! The GLSL linker runs it at the end of `gl_nir_opts`
//! (gl_nir_linker.c:113-117), panfrost in `bi_optimize_loop`
//! (bifrost_nir.c:268).
//!
//! Refused by name: a partial unroll of a loop whose count is only
//! guessed from an array it indexes (`partial_unroll`, not ported).

use super::clone::Remap;
use super::loop_analyze::{self, Analysis, LoopInfo, Terminator, MAX_UNROLL_ITERATIONS};
use super::opt_loop::{ends_in_break, loop_first_block, loop_last_block};
use super::{metadata, BlockId, CfId, CfKind, CfList, Cursor, Kind, PassError, Shader};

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
                return refuse("a loop whose trip count is guessed from an array it indexes (partial_unroll)");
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
