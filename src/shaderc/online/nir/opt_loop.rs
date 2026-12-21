// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2023 Valve Corporation
// SPDX-FileCopyrightText: 2016 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_loop.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_loop_analyze.h (contains_other_jump,
//    nir_is_trivial_loop_if)
// Upstream-Copyright: Copyright 2023 Valve Corporation (nir_opt_loop.c)
// Upstream-Copyright: Copyright (C) 2016 Intel Corporation (nir_loop_analyze.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_loop`: fewer `break`s and `continue`s in loops. Two equal
//! jumps that end both sides of an `if` become one after it
//! (`opt_loop_merge_break_continue`); the code of the side of an `if`
//! that does not break moves after it (`opt_loop_terminator`); a jump at
//! the end of a list where the fall-through goes to the same place goes,
//! and a block's jump joins an earlier `if`'s equal one
//! (`opt_loop_last_block`); a loop's first iteration up to its first
//! `break` is peeled before it (`opt_loop_peel_initial_break`); two `if`s
//! in a row that each only break become one on the `ior` (or `iand`) of
//! their conditions (`opt_loop_merge_terminators`).
//!
//! The GLSL linker runs it in `gl_nir_opts` (gl_nir_linker.c:80-86) and
//! panfrost in `bi_optimize_loop` (bifrost_nir.c:253-265); after progress
//! both run `nir_opt_copy_prop` and `nir_opt_dce`. A continue construct
//! (which the core never makes) is refused by name.

use super::opt_remove_phis::remove_single_src_phis_block;
use super::{
    clone::Remap, op_is_vec, BlockId, Builder, CfId, CfKind, CfList, Cursor, DefId, InstrId, JumpKind, Kind,
    NirIntrinsic, NirOp, Parent, PassError, Shader,
};

const PASS: &str = "nir_opt_loop";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn ends_in_jump_kind(sh: &Shader, b: BlockId, k: Option<JumpKind>) -> bool {
    let l = sh.block_last_instr(b);
    if l.is_none() {
        return false;
    }
    match sh.instr(l).kind {
        Kind::Jump { kind, .. } => k.is_none_or(|k| k == kind),
        _ => false,
    }
}

/// `nir_block_ends_in_jump`.
pub(super) fn ends_in_jump(sh: &Shader, b: BlockId) -> bool {
    ends_in_jump_kind(sh, b, None)
}

/// `nir_block_ends_in_break` (nir.h:3561-3570).
pub(super) fn ends_in_break(sh: &Shader, b: BlockId) -> bool {
    ends_in_jump_kind(sh, b, Some(JumpKind::Break))
}

/// `nir_block_ends_in_continue` (nir_opt_loop.c:26-35).
fn ends_in_continue(sh: &Shader, b: BlockId) -> bool {
    ends_in_jump_kind(sh, b, Some(JumpKind::Continue))
}

/// `nir_cf_node_is_last` of a block.
fn is_last(sh: &Shader, b: BlockId) -> bool {
    sh.cf(sh.block(b).cf).next.is_none()
}

/// `is_block_empty` (:11-16).
pub(super) fn is_block_empty(sh: &Shader, b: BlockId) -> bool {
    is_last(sh, b) && sh.block_first_instr(b).is_none()
}

/// `is_block_singular` (:18-24).
fn is_block_singular(sh: &Shader, b: BlockId) -> bool {
    let first = sh.block_first_instr(b);
    is_last(sh, b) && (first.is_none() || (first == sh.block_last_instr(b) && ends_in_jump(sh, b)))
}

/// `nir_cf_node_cf_tree_next`: the first block after a node.
pub(super) fn cf_node_tree_next(sh: &Shader, c: CfId) -> BlockId {
    sh.cf_tree_first(sh.cf(c).next)
}

/// `nir_cf_node_cf_tree_prev`: the last block before a node.
pub(super) fn cf_node_tree_prev(sh: &Shader, c: CfId) -> BlockId {
    sh.cf_tree_last(sh.cf(c).prev)
}

/// The body of a loop node.
pub(super) fn loop_body(sh: &Shader, lp: CfId) -> CfList {
    match sh.cf(lp).kind {
        CfKind::Loop { body, .. } => body,
        _ => unreachable!("a loop"),
    }
}

/// `nir_loop_first_block`.
pub(super) fn loop_first_block(sh: &Shader, lp: CfId) -> BlockId {
    sh.cf_tree_first(loop_body(sh, lp).first)
}

/// `nir_loop_last_block`.
pub(super) fn loop_last_block(sh: &Shader, lp: CfId) -> BlockId {
    sh.cf_tree_last(loop_body(sh, lp).last)
}

/// An `if`'s condition def.
pub(super) fn if_condition(sh: &Shader, nif: CfId) -> DefId {
    match sh.cf(nif).kind {
        CfKind::If { cond, .. } => sh.src_def(cond),
        _ => unreachable!("an if"),
    }
}

/// Whether a cf node is in a list still (Mesa's removed node has no
/// neighbours, `exec_node_remove`); a list's first node has no `prev`.
pub(super) fn cf_is_linked(sh: &Shader, c: CfId) -> bool {
    if !sh.cf(c).prev.is_none() {
        return true;
    }
    let parent = sh.cf(c).parent;
    if parent.is_none() {
        return sh.imp.body.first == c;
    }
    match sh.cf(parent).kind {
        CfKind::If { then_list, else_list, .. } => then_list.first == c || else_list.first == c,
        CfKind::Loop { body, cont, .. } => body.first == c || cont.first == c,
        CfKind::Block(_) => false,
    }
}

/// `foreach_list_typed_safe` (list.h:394-400): the node after each is
/// read before that node is visited and after the one before it; a node
/// removed meanwhile is still visited, and the walk then stops.
pub(super) fn next_of_safe(sh: &Shader, c: CfId) -> CfId {
    if cf_is_linked(sh, c) {
        sh.cf(c).next
    } else {
        CfId::NONE
    }
}

/// `opt_loop_merge_break_continue` (:69-98).
fn opt_loop_merge_break_continue(sh: &mut Shader, nif: CfId) -> R<bool> {
    let after_if = cf_node_tree_next(sh, nif);
    if !sh.block_preds(after_if).is_empty() || !is_block_empty(sh, after_if) {
        return Ok(false);
    }
    let ib = sh.if_blocks(nif);
    let (then_break, else_break) = (ends_in_break(sh, ib.last_then), ends_in_break(sh, ib.last_else));
    let (then_cont, else_cont) = (ends_in_continue(sh, ib.last_then), ends_in_continue(sh, ib.last_else));
    if (then_break && else_break) || (then_cont && else_cont) {
        let succ = sh.block(ib.last_then).succ[0];
        sh.lower_phis_to_regs_block(succ)?;
        sh.instr_remove(sh.block_last_instr(ib.last_then));
        let jump = sh.block_last_instr(ib.last_else);
        sh.instr_remove(jump);
        sh.instr_insert(Cursor::AfterBlock(after_if), jump)?;
        return Ok(true);
    }
    Ok(false)
}

/// `opt_loop_terminator` (:121-174).
fn opt_loop_terminator(sh: &mut Shader, nif: CfId) -> R<bool> {
    let ib = sh.if_blocks(nif);
    let (continue_from, first_continue_from) = if ends_in_break(sh, ib.last_then) {
        (ib.last_else, ib.first_else)
    } else if ends_in_break(sh, ib.last_else) {
        (ib.last_then, ib.first_then)
    } else {
        return Ok(false);
    };
    if is_block_empty(sh, first_continue_from) {
        return Ok(false);
    }
    if ends_in_jump(sh, continue_from) {
        if !is_block_empty(sh, cf_node_tree_next(sh, nif)) {
            return Ok(false);
        }
        let succ = sh.block(continue_from).succ[0];
        sh.lower_phis_to_regs_block(succ)?;
    }
    let after = sh.cf_tree_first(sh.cf(nif).next);
    remove_single_src_phis_block(sh, after)?;
    let (tmp, _) = sh.cf_extract(Cursor::BeforeBlock(first_continue_from), Cursor::AfterBlock(continue_from))?;
    let at = sh.after_cf_node(nif);
    sh.cf_reinsert(tmp, at)?;
    Ok(true)
}

/// `opt_loop_last_block` (:208-299).
fn opt_loop_last_block(sh: &mut Shader, mut block: BlockId, trivial_continue: bool, trivial_break: bool) -> R<bool> {
    if sh.block_preds(block).is_empty() {
        return Ok(false);
    }
    let mut progress = false;
    let mut has_break = ends_in_break(sh, block);
    let mut has_continue = ends_in_continue(sh, block);
    if (has_break && trivial_break) || (has_continue && trivial_continue) {
        let succ = sh.block(block).succ[0];
        sh.lower_phis_to_regs_block(succ)?;
        sh.instr_remove(sh.block_last_instr(block));
        return Ok(true);
    }
    if !ends_in_jump(sh, block) {
        has_break = trivial_break;
        has_continue = trivial_continue;
    } else if trivial_continue || trivial_break {
        return Ok(false);
    }
    if !has_continue && !has_break {
        return Ok(false);
    }
    let mut prev = sh.cf(sh.block(block).cf).prev;
    while !prev.is_none() {
        if !matches!(sh.cf(prev).kind, CfKind::If { .. }) {
            prev = sh.cf(prev).prev;
            continue;
        }
        let ib = sh.if_blocks(prev);
        let (then_block, else_block) = (ib.last_then, ib.last_else);
        if !ends_in_jump(sh, then_block) && !ends_in_jump(sh, else_block) {
            prev = sh.cf(prev).prev;
            continue;
        }
        let merge_into_then =
            (has_continue && ends_in_continue(sh, else_block)) || (has_break && ends_in_break(sh, else_block));
        let merge_into_else =
            (has_continue && ends_in_continue(sh, then_block)) || (has_break && ends_in_break(sh, then_block));
        if !merge_into_then && !merge_into_else {
            prev = sh.cf(prev).prev;
            continue;
        }
        let after = cf_node_tree_next(sh, prev);
        remove_single_src_phis_block(sh, after)?;
        let succ = sh.block(block).succ[0];
        sh.lower_phis_to_regs_block(succ)?;
        let begin = sh.after_cf_node(prev);
        let end = sh.after_block_before_jump(block);
        let (tmp, _) = sh.cf_extract(begin, end)?;
        let at = Cursor::AfterBlock(if merge_into_then { then_block } else { else_block });
        sh.cf_reinsert(tmp, at)?;
        block = cf_node_tree_next(sh, prev);
        progress = true;
        prev = sh.cf(prev).prev;
    }
    if is_block_singular(sh, block) {
        let prev = sh.cf(sh.block(block).cf).prev;
        if !prev.is_none() && matches!(sh.cf(prev).kind, CfKind::If { .. }) {
            let ib = sh.if_blocks(prev);
            progress |= opt_loop_last_block(sh, ib.last_then, has_continue, has_break)?;
            let ib = sh.if_blocks(prev);
            progress |= opt_loop_last_block(sh, ib.last_else, has_continue, has_break)?;
        }
    }
    Ok(progress)
}

/// `can_constant_fold` (:301-328) of the scalar `(def, comp)`.
fn can_constant_fold(sh: &Shader, (d, c): (DefId, u8), header: BlockId) -> bool {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => true,
        Kind::Alu { op, .. } => {
            let info = op.info();
            for k in 0..info.num_inputs as u32 {
                if info.input_sizes[k as usize] > 1 {
                    return false;
                }
                let s = sh.instr_src(i, k);
                let comp = if info.input_sizes[k as usize] == 0 {
                    sh.src(s).swizzle[c as usize]
                } else {
                    sh.src(s).swizzle[0]
                };
                if !can_constant_fold(sh, (sh.src_def(s), comp), header) {
                    return false;
                }
            }
            true
        }
        Kind::Phi => {
            if sh.instr(i).block != header {
                return false;
            }
            let preheader = block_cf_tree_prev(sh, header);
            match phi_src_from(sh, i, preheader) {
                Some(src) => matches!(sh.instr(sh.def_instr(src)).kind, Kind::LoadConst { .. }),
                None => false,
            }
        }
        _ => false,
    }
}

/// `nir_block_cf_tree_prev` (nir.c:1994-2034) of a loop's first block:
/// the block before the loop; else the block before in program order.
pub(super) fn block_cf_tree_prev(sh: &Shader, b: BlockId) -> BlockId {
    let c = sh.block(b).cf;
    let prev = sh.cf(c).prev;
    if !prev.is_none() {
        return sh.cf_tree_last(prev);
    }
    let parent = sh.cf(c).parent;
    if parent.is_none() {
        return BlockId::NONE;
    }
    match sh.cf(parent).kind {
        CfKind::If { then_list, .. } if then_list.first != c => sh.cf_tree_last(then_list.last),
        _ => sh.cf_tree_last(sh.cf(parent).prev),
    }
}

/// `nir_phi_get_src_from_block`: the def a phi reads from `pred`.
pub(super) fn phi_src_from(sh: &Shader, phi: InstrId, pred: BlockId) -> Option<DefId> {
    sh.instr_srcs(phi).find(|&s| sh.src(s).pred == pred).map(|s| sh.src_def(s))
}

/// `has_phi_with_constant_src` (:330-340).
fn has_phi_with_constant_src(sh: &Shader, block: BlockId, pred: BlockId) -> bool {
    let mut phi = sh.block_first_instr(block);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        if let Some(d) = phi_src_from(sh, phi, pred) {
            if matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. }) {
                return true;
            }
        }
        phi = sh.instr_next(phi);
    }
    false
}

/// `nir_block_contains_work` (nir.c:4012-4027).
pub(super) fn block_contains_work(sh: &Shader, b: BlockId) -> bool {
    if !is_last(sh, b) {
        return true;
    }
    sh.block_instrs(b).any(|i| match sh.instr(i).kind {
        Kind::Phi => false,
        Kind::Alu { op, .. } => !(op == NirOp::Mov || op_is_vec(op)),
        _ => true,
    })
}

/// `nir_loop_control_unroll` (nir.h:3748-3752).
pub const LOOP_CONTROL_UNROLL: u8 = 1;

/// `should_peel_initial_break` (:352-378).
fn should_peel_initial_break(sh: &Shader, lp: CfId) -> bool {
    let header = loop_first_block(sh, lp);
    let if_node = sh.cf(sh.block(header).cf).next;
    let cond = (if_condition(sh, if_node), 0);
    let CfKind::Loop { control, do_while, .. } = sh.cf(lp).kind else { unreachable!("a loop") };
    if control & LOOP_CONTROL_UNROLL != 0 {
        return can_constant_fold(sh, cond, header);
    }
    if do_while {
        return false;
    }
    if has_phi_with_constant_src(sh, header, loop_last_block(sh, lp)) {
        return true;
    }
    block_contains_work(sh, cf_node_tree_next(sh, if_node)) && can_constant_fold(sh, cond, header)
}

/// `contains_other_jump` (nir_loop_analyze.h:30-73).
pub(super) fn contains_other_jump(sh: &Shader, node: CfId, expected: InstrId) -> bool {
    match sh.cf(node).kind {
        CfKind::Block(b) => {
            let l = sh.block_last_instr(b);
            !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { .. }) && l != expected
        }
        CfKind::If { then_list, else_list, .. } => {
            for l in [then_list, else_list] {
                let mut c = l.first;
                while !c.is_none() {
                    if contains_other_jump(sh, c, expected) {
                        return true;
                    }
                    c = sh.cf(c).next;
                }
            }
            false
        }
        CfKind::Loop { .. } => false,
    }
}

/// `nir_is_trivial_loop_if` (nir_loop_analyze.h:79-94).
pub(super) fn is_trivial_loop_if(sh: &Shader, nif: CfId, break_block: BlockId) -> bool {
    let last = if break_block.is_none() { InstrId::NONE } else { sh.block_last_instr(break_block) };
    !contains_other_jump(sh, nif, last)
}

/// `opt_loop_peel_initial_break` (:412-495).
fn opt_loop_peel_initial_break(sh: &mut Shader, lp: CfId) -> R<bool> {
    let header = loop_first_block(sh, lp);
    let prev_block = cf_node_tree_prev(sh, lp);
    let exit_block = cf_node_tree_next(sh, lp);
    if ends_in_jump(sh, header) {
        return Ok(false);
    }
    if sh.block_preds(header).len() != 2 {
        return Ok(false);
    }
    let if_node = sh.cf(sh.block(header).cf).next;
    if if_node.is_none() || !matches!(sh.cf(if_node).kind, CfKind::If { .. }) {
        return Ok(false);
    }
    let ib = sh.if_blocks(if_node);
    let last_then = ib.last_then;
    if !ends_in_break(sh, last_then)
        || !is_block_empty(sh, ib.first_else)
        || !is_trivial_loop_if(sh, if_node, last_then)
    {
        return Ok(false);
    }
    if ends_in_jump(sh, loop_last_block(sh, lp)) {
        return Ok(false);
    }
    if !should_peel_initial_break(sh, lp) {
        return Ok(false);
    }
    let after_if = cf_node_tree_next(sh, if_node);
    remove_single_src_phis_block(sh, after_if)?;
    sh.convert_loop_to_lcssa(lp)?;
    let mut i = sh.block_first_instr(header);
    while !i.is_none() {
        let next = sh.instr_next(i);
        if matches!(sh.instr(i).kind, Kind::Deref(_)) {
            sh.rematerialize_deref_in_use_blocks(i)?;
        }
        i = next;
    }
    sh.lower_phis_to_regs_block(header)?;
    sh.lower_ssa_defs_to_regs_block(header)?;
    sh.lower_phis_to_regs_block(exit_block)?;
    let begin = Cursor::BeforeBlock(header);
    let end = sh.after_cf_node(if_node);
    let (tmp, _) = sh.cf_extract(begin, end)?;
    let cont_block = loop_last_block(sh, lp);
    let mut remap = Remap::new();
    sh.cf_list_clone_and_reinsert(tmp, Cursor::AfterBlock(cont_block), &mut remap)?;
    sh.cf_reinsert(tmp, Cursor::AfterBlock(prev_block))?;
    sh.instr_remove(sh.block_last_instr(last_then));
    let (begin, end) = (sh.before_cf_node(lp), sh.after_cf_node(lp));
    let (whole, _) = sh.cf_extract(begin, end)?;
    let first_else = sh.if_blocks(if_node).first_else;
    sh.cf_reinsert(whole, Cursor::AfterBlock(first_else))?;
    if let Some((_, do_while, _)) = sh.loop_flags_mut(lp) {
        *do_while = true;
    }
    Ok(true)
}

/// `insert_phis_after_terminator_merge` (:504-551) of one def.
fn insert_phis_after_terminator_merge(
    sh: &mut Shader,
    def: DefId,
    after_src_if: BlockId,
    old_break_block: BlockId,
    continue_block: BlockId,
) -> R<()> {
    let mut phi = InstrId::NONE;
    let def_block = sh.def_block(def);
    let mut u = sh.first_use(def);
    while !u.is_none() {
        let next = sh.next_use(u);
        let (is_if, user) = match sh.src_parent(u) {
            Parent::If(_) => (true, InstrId::NONE),
            Parent::Instr(i) => (false, i),
        };
        if !is_if && !phi.is_none() && user == phi {
            u = next;
            continue;
        }
        if is_if || sh.instr(user).block != def_block {
            if phi.is_none() {
                let (comps, bits) = (sh.def(def).comps, sh.def(def).bits);
                phi = sh.phi_create(comps, bits)?;
                sh.instr_insert(Cursor::AfterBlock(after_src_if), phi)?;
                sh.phi_add_src(phi, continue_block, def)?;
                let un = sh.undef_create(comps, bits)?;
                sh.instr_insert(Cursor::AfterBlock(old_break_block), un)?;
                let ud = sh.instr(un).def;
                sh.phi_add_src(phi, old_break_block, ud)?;
            }
            let pd = sh.instr(phi).def;
            sh.src_rewrite(u, pd);
        }
        u = next;
    }
    Ok(())
}

/// `merge_terminators` (:553-598): the code between the two `if`s goes to
/// the side of `src_if` that does not break, `src_if` loses its break,
/// and `dest_if` breaks on both conditions.
fn merge_terminators(sh: &mut Shader, dest_if: CfId, src_if: CfId) -> R<()> {
    let ib = sh.if_blocks(src_if);
    let then_break = ends_in_break(sh, ib.last_then);
    let continue_blk = if then_break { ib.last_else } else { ib.last_then };
    let begin = sh.after_cf_node(src_if);
    let end = sh.before_cf_node(dest_if);
    let (tmp, _) = sh.cf_extract(begin, end)?;
    sh.cf_reinsert(tmp, Cursor::AfterBlock(continue_blk))?;
    let ib = sh.if_blocks(src_if);
    let break_blk = if then_break { ib.last_then } else { ib.last_else };
    sh.instr_remove(sh.block_last_instr(break_blk));
    let after_src_if = cf_node_tree_next(sh, src_if);
    let mut i = sh.block_last_instr(continue_blk);
    while !i.is_none() {
        let prev = sh.instr_prev(i);
        if matches!(sh.instr(i).kind, Kind::Deref(_)) {
            sh.rematerialize_deref_in_use_blocks(i)?;
        } else {
            let d = sh.instr(i).def;
            if !d.is_none() {
                insert_phis_after_terminator_merge(sh, d, after_src_if, break_blk, continue_blk)?;
            }
        }
        i = prev;
    }
    let at = Cursor::AfterBlock(cf_node_tree_prev(sh, dest_if));
    let (dc, sc) = (if_condition(sh, dest_if), if_condition(sh, src_if));
    let op = if then_break { NirOp::Ior } else { NirOp::Iand };
    let new_c = Builder::at(sh, at).alu(op, &[dc.into(), sc.into()])?;
    let CfKind::If { cond, .. } = sh.cf(dest_if).kind else { unreachable!("an if") };
    sh.src_rewrite(cond, new_c);
    Ok(())
}

/// `is_basic_terminator_if` (:604-631).
fn is_basic_terminator_if(sh: &Shader, nif: CfId) -> bool {
    let ib = sh.if_blocks(nif);
    if ib.first_then != ib.last_then || ib.first_else != ib.last_else {
        return false;
    }
    let one = |b: BlockId| {
        let f = sh.block_first_instr(b);
        !f.is_none() && f == sh.block_last_instr(b)
    };
    if ends_in_break(sh, ib.last_then) {
        sh.block_first_instr(ib.last_else).is_none() && one(ib.last_then)
    } else if ends_in_break(sh, ib.last_else) {
        sh.block_first_instr(ib.last_then).is_none() && one(ib.last_else)
    } else {
        false
    }
}

/// `opt_loop_merge_terminators` (:648-713).
fn opt_loop_merge_terminators(sh: &mut Shader, nif: CfId, lp: CfId) -> R<bool> {
    if lp.is_none() {
        return Ok(false);
    }
    let after_lp = cf_node_tree_next(sh, lp);
    let first = sh.block_first_instr(after_lp);
    if !first.is_none() && matches!(sh.instr(first).kind, Kind::Phi) {
        return Ok(false);
    }
    if !is_basic_terminator_if(sh, nif) {
        return Ok(false);
    }
    let next_blk = cf_node_tree_next(sh, nif);
    let next_if = sh.block_following_if(next_blk);
    if next_if.is_none() || !is_basic_terminator_if(sh, next_if) {
        return Ok(false);
    }
    let (ib, nib) = (sh.if_blocks(nif), sh.if_blocks(next_if));
    if ends_in_break(sh, ib.last_then) != ends_in_break(sh, nib.last_then) {
        return Ok(false);
    }
    for i in sh.block_instrs(next_blk) {
        match sh.instr(i).kind {
            Kind::Alu { .. } | Kind::LoadConst { .. } | Kind::Deref(_) => {}
            Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {}
            _ => return Ok(false),
        }
    }
    let after = cf_node_tree_next(sh, next_if);
    if sh.block_instrs(after).any(|i| matches!(sh.instr(i).kind, Kind::Phi)) {
        return Ok(false);
    }
    merge_terminators(sh, next_if, nif)?;
    Ok(true)
}

/// `opt_loop_cf_list` (:715-753).
fn opt_loop_cf_list(sh: &mut Shader, list: CfList, current_loop: CfId) -> R<bool> {
    let mut progress = false;
    let mut c = list.first;
    let mut next = if c.is_none() { CfId::NONE } else { sh.cf(c).next };
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(b) => progress |= opt_loop_last_block(sh, b, false, false)?,
            CfKind::If { then_list, .. } => {
                progress |= opt_loop_cf_list(sh, then_list, current_loop)?;
                let CfKind::If { else_list, .. } = sh.cf(c).kind else { unreachable!("an if") };
                progress |= opt_loop_cf_list(sh, else_list, current_loop)?;
                progress |= opt_loop_merge_break_continue(sh, c)?;
                progress |= opt_loop_terminator(sh, c)?;
                progress |= opt_loop_merge_terminators(sh, c, current_loop)?;
            }
            CfKind::Loop { body, cont, .. } => {
                if !cont.first.is_none() {
                    return refuse("a loop with a continue construct");
                }
                progress |= opt_loop_cf_list(sh, body, c)?;
                let last = loop_last_block(sh, c);
                progress |= opt_loop_last_block(sh, last, true, false)?;
                progress |= opt_loop_peel_initial_break(sh, c)?;
            }
        }
        c = next;
        next = if c.is_none() { CfId::NONE } else { next_of_safe(sh, c) };
    }
    Ok(progress)
}

/// `nir_opt_loop` (:759-780): after progress, the registers the
/// transforms made go back to SSA (`nir_lower_reg_intrinsics_to_ssa_impl`).
pub fn opt_loop(sh: &mut Shader) -> R<bool> {
    let body = sh.imp.body;
    if opt_loop_cf_list(sh, body, CfId::NONE)? {
        sh.progress(true, super::metadata::NONE);
        sh.lower_reg_intrinsics_to_ssa()?;
        Ok(true)
    } else {
        Ok(sh.progress(false, super::metadata::NONE))
    }
}
