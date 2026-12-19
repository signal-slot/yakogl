// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_returns.c
// Upstream-Copyright: Copyright (C) 2015 Intel Corporation (nir_lower_returns.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_returns`: a `return` before the end of the function becomes
//! a `return` variable, false at the top of the impl and true where the
//! jump was, with what follows it moved into the other branch of its
//! `if`, or predicated on the variable when the `if` holds a nested
//! return (`predicate_following`).
//!
//! The GLSL linker runs it in `gl_nir_inline_functions`
//! (gl_nir_linker.c:149), after `nir_lower_variable_initializers` and
//! before `nir_inline_functions`: the translation's NIR is the NIR after
//! that (from_ir/mod.rs, the `ssa` point of docs/notes/mali-shader-nir.md
//! section 7.2), so the translation runs it last, on `main`, whose
//! returns glsl_to_nir made `nir_jump_return`s (from_ir/cf.rs). The
//! callees' returns are lowered in the translation itself
//! (from_ir/user_calls.rs).
//!
//! Refused by name: a return in a loop (the `break` with
//! `nir_insert_phi_undef`, not built), and after a change, a def that does
//! not dominate a use (`nir_repair_ssa_impl` would add phis). After a
//! change each deref is copied into the blocks that use it
//! (`nir_rematerialize_derefs_in_use_blocks_impl`).
//!
//! [`front_end_shape`] is the translation's guard on its own input, not
//! Mesa's: where the front end moved the code after an `if` into a branch
//! that Mesa predicates instead.

use super::opt_remove_phis::opt_remove_phis;
use super::{
    metadata, mode, BaseType, BlockId, Builder, CfId, CfKind, CfList, Cursor, Ix, JumpKind, Kind, NirIndex,
    NirIntrinsic, Parent, PassError, Shader, Type, Var, VarId,
};

const PASS: &str = "nir_lower_returns";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn cf_error<E>(_: E) -> PassError {
    PassError::Mali(super::MaliError::ControlFlow)
}

/// `struct lower_returns_state` (:28-42); `cf_list` is the list being
/// walked, read again from its node since a change moves its ends.
struct State {
    cf_list: List,
    in_loop: bool,
    return_flag: VarId,
    has_predicated_return: bool,
    removed_unreachable_code: bool,
}

/// A cf list by the node it belongs to: the impl's body, an `if`'s then
/// or else list, a loop's body.
#[derive(Clone, Copy)]
enum List {
    Body,
    Then(CfId),
    Else(CfId),
    Loop(CfId),
}

impl List {
    fn get(self, sh: &Shader) -> CfList {
        match (self, self.node().map(|c| sh.cf(c).kind)) {
            (List::Body, _) => sh.imp.body,
            (List::Then(_), Some(CfKind::If { then_list, .. })) => then_list,
            (List::Else(_), Some(CfKind::If { else_list, .. })) => else_list,
            (List::Loop(_), Some(CfKind::Loop { body, .. })) => body,
            _ => CfList { first: CfId::NONE, last: CfId::NONE },
        }
    }

    fn node(self) -> Option<CfId> {
        match self {
            List::Body => None,
            List::Then(c) | List::Else(c) | List::Loop(c) => Some(c),
        }
    }
}

fn ends_in_return(sh: &Shader, b: BlockId) -> bool {
    let l = sh.block_last_instr(b);
    !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { kind: JumpKind::Return, .. })
}

/// `nir_after_cf_node_and_phis`.
fn after_cf_node_and_phis(sh: &Shader, node: CfId) -> Cursor {
    let CfKind::Block(b) = sh.cf(sh.cf(node).next).kind else { return sh.after_cf_node(node) };
    let mut last_phi = super::InstrId::NONE;
    for i in sh.block_instrs(b) {
        if !matches!(sh.instr(i).kind, Kind::Phi) {
            break;
        }
        last_phi = i;
    }
    if last_phi.is_none() {
        Cursor::BeforeBlock(b)
    } else {
        Cursor::AfterInstr(last_phi)
    }
}

/// `nir_load_var` of a one-lane bool.
fn load_flag(b: &mut Builder, var: VarId) -> R<super::DefId> {
    let d = b.deref_var(var)?;
    Ok(b.intrinsic(NirIntrinsic::LoadDeref, 1, 1, &[d], &[Ix::Set(NirIndex::Access, 0)])?)
}

/// `nir_store_var(b, var, nir_imm_bool(b, v), 1)`: the immediate first.
fn store_flag(b: &mut Builder, var: VarId, v: bool) -> R<()> {
    let k = b.load_const(1, &[u64::from(v)])?;
    let d = b.deref_var(var)?;
    b.intrinsic(
        NirIntrinsic::StoreDeref,
        1,
        32,
        &[d, k],
        &[Ix::Set(NirIndex::WriteMask, 1), Ix::Set(NirIndex::Access, 0)],
    )?;
    Ok(())
}

/// `predicate_following` (:46-80).
fn predicate_following(sh: &mut Shader, node: CfId, st: &mut State) -> R<()> {
    let cursor = after_cf_node_and_phis(sh, node);
    let list = st.cf_list.get(sh);
    if !st.in_loop && sh.cursors_equal(cursor, sh.after_cf_list(list)) {
        /* nothing to predicate */
        return Ok(());
    }
    if st.return_flag.is_none() {
        return Err(cf_error(()));
    }
    if st.in_loop {
        return refuse("a return in a loop (a break and nir_insert_phi_undef; not built)");
    }
    let mut b = Builder::at(sh, cursor);
    let c = load_flag(&mut b, st.return_flag)?;
    let nif = b.push_if(c)?;
    /* everything after the if into its else list */
    let begin = sh.after_cf_node(nif);
    let end = sh.after_cf_list(st.cf_list.get(sh));
    let (moved, _) = sh.cf_extract(begin, end)?;
    if moved.first.is_none() {
        return Err(cf_error(()));
    }
    let CfKind::If { else_list, .. } = sh.cf(nif).kind else { return Err(cf_error(())) };
    let at = sh.before_cf_list(else_list);
    sh.cf_reinsert(moved, at)?;
    Ok(())
}

/// `lower_returns_in_loop` (:82-105).
fn lower_returns_in_loop(sh: &mut Shader, lp: CfId, st: &mut State) -> R<bool> {
    let parent = st.in_loop;
    st.in_loop = true;
    let progress = lower_returns_in_cf_list(sh, List::Loop(lp), st)?;
    st.in_loop = parent;
    if progress {
        predicate_following(sh, lp, st)?;
        st.has_predicated_return = true;
    }
    Ok(progress)
}

/// `lower_returns_in_if` (:107-167).
fn lower_returns_in_if(sh: &mut Shader, nif: CfId, st: &mut State) -> R<bool> {
    let has_predicated_return = st.has_predicated_return;
    st.has_predicated_return = false;
    let then_progress = lower_returns_in_cf_list(sh, List::Then(nif), st)?;
    let else_progress = lower_returns_in_cf_list(sh, List::Else(nif), st)?;
    let progress = then_progress || else_progress;
    if progress && !st.in_loop {
        if st.has_predicated_return {
            predicate_following(sh, nif, st)?;
        } else {
            /* the code after the if into the branch that does not return;
             * opt_remove_phis ran first, so no phi starts the block after
             * it */
            let begin = sh.after_cf_node(nif);
            if let Cursor::BeforeBlock(succ) = begin {
                let first = sh.block_first_instr(succ);
                if !first.is_none() && matches!(sh.instr(first).kind, Kind::Phi) {
                    return Err(cf_error(()));
                }
            }
            let end = sh.after_cf_list(st.cf_list.get(sh));
            let (list, _) = sh.cf_extract(begin, end)?;
            let CfKind::If { then_list, else_list, .. } = sh.cf(nif).kind else { return Err(cf_error(())) };
            if then_progress && else_progress {
                /* both branches return: what follows the if goes */
                sh.cf_delete(list)?;
            } else if then_progress {
                let at = sh.after_cf_list(else_list);
                sh.cf_reinsert(list, at)?;
            } else {
                let at = sh.after_cf_list(then_list);
                sh.cf_reinsert(list, at)?;
            }
        }
    }
    st.has_predicated_return = progress || has_predicated_return;
    Ok(progress)
}

/// `lower_returns_in_block` (:169-237).
fn lower_returns_in_block(sh: &mut Shader, block: BlockId, st: &mut State) -> R<bool> {
    if sh.block_preds(block).is_empty() && block != sh.start_block() {
        /* unreachable: it goes with everything after it */
        let begin = sh.before_cf_node(sh.block(block).cf);
        let end = sh.after_cf_list(st.cf_list.get(sh));
        let (list, _) = sh.cf_extract(begin, end)?;
        if !list.first.is_none() {
            st.removed_unreachable_code = true;
            sh.cf_delete(list)?;
        }
        return Ok(false);
    }
    if !ends_in_return(sh, block) {
        return Ok(false);
    }
    let jump = sh.block_last_instr(block);
    sh.instr_remove(jump);
    /* a return in the function's last block: nothing more to do */
    if block == sh.cf_tree_last(sh.imp.body.last) {
        return Ok(true);
    }
    if st.return_flag.is_none() {
        st.return_flag = sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type { base: BaseType::Bool, vec: 1, cols: 1, unsized_array: false, array: 0 },
            precision: 0,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            driver_location: 0,
            name: "return",
        })?;
        let top = sh.before_impl();
        store_flag(&mut Builder::at(sh, top), st.return_flag, false)?;
    }
    let at = Cursor::AfterBlock(block);
    store_flag(&mut Builder::at(sh, at), st.return_flag, true)?;
    if st.in_loop {
        return refuse("a return in a loop (a break and nir_insert_phi_undef; not built)");
    }
    /* not in a loop: predicated later, and the block ends its list */
    if !sh.cf(sh.block(block).cf).next.is_none() {
        return Err(cf_error(()));
    }
    Ok(true)
}

/// `lower_returns_in_cf_list` (:239-280): backwards, so that what follows
/// a node is lowered before the node takes it.
fn lower_returns_in_cf_list(sh: &mut Shader, list: List, st: &mut State) -> R<bool> {
    let mut progress = false;
    let parent = core::mem::replace(&mut st.cf_list, list);
    let mut node = list.get(sh).last;
    while !node.is_none() {
        /* foreach_list_typed_reverse_safe: the previous node before this
         * one changes */
        let prev = sh.cf(node).prev;
        progress |= match sh.cf(node).kind {
            CfKind::Block(b) => lower_returns_in_block(sh, b, st)?,
            CfKind::If { .. } => lower_returns_in_if(sh, node, st)?,
            CfKind::Loop { .. } => lower_returns_in_loop(sh, node, st)?,
        };
        node = prev;
    }
    st.cf_list = parent;
    Ok(progress)
}

/// Whether every def dominates its uses (a phi source: its predecessor),
/// so that `nir_repair_ssa_impl` has nothing to do.
fn repair_has_nothing_to_do(sh: &mut Shader) -> R<()> {
    sh.calc_dominance();
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let d = sh.instr(i).def;
            if d.is_none() {
                continue;
            }
            for s in sh.foreach_use_including_if(d) {
                let use_block = match sh.src_parent(s) {
                    Parent::Instr(u) if matches!(sh.instr(u).kind, Kind::Phi) => sh.src(s).pred,
                    _ => sh.src_block(s),
                };
                if !sh.block_dominates(b, use_block) {
                    return Err(PassError::Refused {
                        pass: "nir_repair_ssa",
                        shape: "a def that does not dominate a use after nir_lower_returns",
                    });
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// `nir_lower_returns` (:305-317) of the one impl: `nir_opt_remove_phis`
/// first, then `nir_lower_returns_impl` (:282-303).
pub fn lower_returns(sh: &mut Shader) -> R<bool> {
    let mut progress = opt_remove_phis(sh)?;
    let mut st = State {
        cf_list: List::Body,
        in_loop: false,
        return_flag: VarId::NONE,
        has_predicated_return: false,
        removed_unreachable_code: false,
    };
    let lowered = lower_returns_in_cf_list(sh, List::Body, &mut st)? || st.removed_unreachable_code;
    if lowered {
        sh.metadata_preserve(metadata::NONE);
        sh.rematerialize_derefs_in_use_blocks_impl()?;
        repair_has_nothing_to_do(sh)?;
    }
    progress |= lowered;
    Ok(progress)
}

/// The returns under the list `l`, and whether its last block ends in one.
fn returns_in(sh: &Shader, l: CfList) -> (u32, bool) {
    let mut n = 0;
    let mut c = l.first;
    while !c.is_none() {
        n += match sh.cf(c).kind {
            CfKind::Block(b) => u32::from(ends_in_return(sh, b)),
            CfKind::If { then_list, else_list, .. } => returns_in(sh, then_list).0 + returns_in(sh, else_list).0,
            CfKind::Loop { body, .. } => returns_in(sh, body).0,
        };
        c = sh.cf(c).next;
    }
    let last = !l.last.is_none() && matches!(sh.cf(l.last).kind, CfKind::Block(b) if ends_in_return(sh, b));
    (n, last)
}

/// The translation's guard on its input (from_ir/cf.rs), before
/// [`lower_returns`]: the front end moves what follows an `if` whose
/// branch returns into its other branch (lower.rs `lower_run`), which is
/// what `nir_lower_returns` does to an `if` that holds no nested return;
/// for one that does, Mesa predicates what follows it on the `return`
/// variable instead (:133-136). So an `if` that holds a return needs a
/// branch that is the source's own and ends in its only return; the other
/// branch is then the one the front end moved the rest into, whose `if`s
/// were after this one in the source.
pub fn front_end_shape(sh: &Shader) -> R<()> {
    fn walk(sh: &Shader, l: CfList) -> R<()> {
        let mut c = l.first;
        while !c.is_none() {
            match sh.cf(c).kind {
                CfKind::Block(_) => {}
                CfKind::If { then_list, else_list, .. } => {
                    let (t, e) = (returns_in(sh, then_list), returns_in(sh, else_list));
                    let plain = |r: (u32, bool)| r == (1, true);
                    if t.0 + e.0 > 0 && !plain(t) && !plain(e) {
                        return refuse(
                            "an if whose branch returns after a nested return (Mesa predicates what follows it on \
                             the return flag; the front end moved it into the other branch)",
                        );
                    }
                    walk(sh, then_list)?;
                    walk(sh, else_list)?;
                }
                CfKind::Loop { body, .. } => {
                    if returns_in(sh, body).0 > 0 {
                        return refuse("a return in a loop (a break and nir_insert_phi_undef; not built)");
                    }
                }
            }
            c = sh.cf(c).next;
        }
        Ok(())
    }
    walk(sh, sh.imp.body)
}
