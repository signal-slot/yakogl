// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A loop whose body ends in a jump (#11251, item snir-loopbrk): its
//! continue construct as glsl_to_nir builds it and what
//! `nir_lower_continue_constructs` (run at the end of glsl_to_nir,
//! glsl_to_nir.cpp:192) does to it (paths under `src/compiler/nir/` of
//! Mesa 26.2.1 unless named).
//!
//! glsl_to_nir gives every loop a continue construct and builds the loop's
//! continue instructions in it (glsl_to_nir.cpp:790-799): a `for` loop's
//! step, a `do`-`while` loop's test. The pass then visits the loops of
//! each list in order, a loop's inner loops first
//! (nir_lower_continue_constructs.c:292-328), and for each
//! (`lower_loop_continue_block`, :264-290):
//!
//! - `simplify_loop_continues` (:247-262): when the last block of the body
//!   ends in a jump (after GLSL's `do_lower_jumps` a `break`; the IR keeps
//!   no `continue` there, cf.rs), `nir_simplify_loop` of `continue`
//!   (:224-245): a 1-bit register, `nir_decl_reg` at the top of the impl,
//!   and `store_reg` of `nir_imm_false` at the head of the body. No
//!   `continue` is left for it to lower (lower_jumps.cpp lowered them to
//!   the execute flag), so the register is never read.
//! - The continue block then has no predecessor, so the continue construct
//!   is deleted (:280-282): each def of its instructions leaves an
//!   `undefined` at the top of the impl (nir_control_flow.c
//!   `replace_ssa_def_uses`, :628-640). Its variables stay: a `const_temp`
//!   of the step's `1` keeps its initializer, which
//!   `nir_lower_variable_initializers` stores at the top of main later.
//!   Otherwise the construct goes at the end of the body (:283-286), where
//!   the translation's walk puts the instructions already (cf.rs); only a
//!   body that ends in a jump gets a continue construct of its own here
//!   ([`Tx::continue_construct`]).
//! - On progress (every loop has a continue construct, so a shader with a
//!   loop) `nir_lower_reg_intrinsics_to_ssa_impl` (:341): the register's
//!   one store is its value, and the `load_const false` stays in the body,
//!   dead; the later passes remove it.
//!
//! The translation builds the initializers after the walk
//! ([`Tx::initializers`] reads the walk's derefs for their order), so the
//! pass runs after them ([`continue_constructs`]) and puts its `undefined`s
//! where Mesa's are once the initializers are stored: after them, before
//! what glsl_to_nir made.
//!
//! The dEQP-GLES2 `shaders.loops.*.unconditional_break_*` and
//! `*.infinite_with_unconditional_break_{first,last}_*` programs are of
//! this shape (`for`, `while` and `do`-`while`, at constant, uniform and
//! dynamic iteration counts): tests/mali_snir_loopbrk.rs.

use super::super::{
    CfId, CfKind, CfList, Cursor, InstrId, Kind, MaliError, NirIndex, NirIntrinsic, Parent, PassError, Shader,
};
use super::Tx;

impl<'a> Tx<'_, '_, '_, 'a> {
    /// After the walk of the loop `lp`'s body: when the body ends in a
    /// jump, its continue construct, with the builder in it for the
    /// continue instructions (glsl_to_nir.cpp:794-797); else the builder
    /// stays at the end of the body, where the pass would move them.
    pub(super) fn continue_construct(&mut self, lp: CfId) -> Result<(), PassError> {
        let sh = &*self.b.sh;
        let block = match self.b.cursor {
            Cursor::BeforeInstr(i) | Cursor::AfterInstr(i) => sh.instr(i).block,
            Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) => b,
        };
        if !ends_in_jump(sh, block) {
            return Ok(());
        }
        let cont = self.b.sh.loop_add_continue_construct(lp)?;
        self.b.cursor = Cursor::AfterBlock(cont);
        self.enter();
        Ok(())
    }
}

/// Whether block `b` ends in a jump (`nir_block_ends_in_jump`).
fn ends_in_jump(sh: &Shader<'_, '_>, b: super::super::BlockId) -> bool {
    let l = sh.block_last_instr(b);
    !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { .. })
}

/// `nir_lower_continue_constructs` on the translated shader, after its
/// initializers: `top` is the first instruction of main before they were
/// stored (`NONE` for none), where the `undefined`s of a deleted continue
/// construct go. Then `nir_lower_reg_intrinsics_to_ssa_impl` when the
/// shader has a loop.
pub(super) fn continue_constructs(sh: &mut Shader<'_, '_>, top: InstrId) -> Result<(), PassError> {
    let start = sh.start_block();
    let mut undefs = Undefs { start, top, first: InstrId::NONE };
    let body = sh.imp.body;
    if visit_cf_list(sh, body, &mut undefs, 0)? {
        sh.lower_reg_intrinsics_to_ssa()?;
    }
    Ok(())
}

/// Where the deleted constructs' `undefined`s go: before `top` (at the end
/// of the start block when `NONE`); `first` is the one put there last, so
/// that each new one goes before it, as at the top of the impl.
struct Undefs {
    start: super::super::BlockId,
    top: InstrId,
    first: InstrId,
}

/// The depth the loops are followed to (cf.rs follows the same).
const MAX_DEPTH: u32 = 64;

/// `visit_cf_list` (nir_lower_continue_constructs.c:292-328): whether the
/// list holds a loop (`progress`: every loop of glsl_to_nir has a
/// continue construct).
fn visit_cf_list(sh: &mut Shader<'_, '_>, list: CfList, u: &mut Undefs, depth: u32) -> Result<bool, PassError> {
    if depth > MAX_DEPTH {
        return Err(PassError::Refused {
            pass: "nir_lower_continue_constructs",
            shape: "control flow nested deeper than 64",
        });
    }
    let mut progress = false;
    let mut cur = list.first;
    while !cur.is_none() {
        match sh.cf(cur).kind {
            CfKind::Block(_) => {}
            CfKind::If { .. } => {
                /* each list read when it is visited: a loop in the first
                 * edits its own lists only */
                let CfKind::If { then_list, .. } = sh.cf(cur).kind else { unreachable!() };
                progress |= visit_cf_list(sh, then_list, u, depth + 1)?;
                let CfKind::If { else_list, .. } = sh.cf(cur).kind else { unreachable!() };
                progress |= visit_cf_list(sh, else_list, u, depth + 1)?;
            }
            CfKind::Loop { body, .. } => {
                visit_cf_list(sh, body, u, depth + 1)?;
                let CfKind::Loop { cont, .. } = sh.cf(cur).kind else { unreachable!() };
                visit_cf_list(sh, cont, u, depth + 1)?;
                lower_loop_continue_block(sh, cur, u)?;
                progress = true;
            }
        }
        cur = sh.cf(cur).next;
    }
    Ok(progress)
}

/// `lower_loop_continue_block` (:264-290) of the loop `lp`: the jump flag
/// when its body ends in a jump (`simplify_loop_continues`, :247-262, and
/// `nir_simplify_loop`, :224-245; it finds no `continue` to lower), then
/// the continue construct deleted (it has no predecessor then).
fn lower_loop_continue_block(sh: &mut Shader<'_, '_>, lp: CfId, u: &mut Undefs) -> Result<(), PassError> {
    let CfKind::Loop { body, cont, .. } = sh.cf(lp).kind else { return Err(PassError::Mali(MaliError::ControlFlow)) };
    let last = sh.cf_tree_last(body.last);
    if !ends_in_jump(sh, last) {
        /* the walk built no construct of its own (Tx::continue_construct) */
        return if cont.first.is_none() { Ok(()) } else { Err(PassError::Mali(MaliError::ControlFlow)) };
    }
    let first = sh.cf_tree_first(body.first);
    let at = sh.before_block_after_phis(first);
    /* nir_decl_reg (1 component, 1 bit) at the top of the impl, then
     * nir_imm_false at the builder's cursor and the store after it */
    let reg = sh.decl_reg(1, 1)?;
    let i = sh.load_const_create(1, &[0])?;
    sh.instr_insert(at, i)?;
    let f = sh.instr(i).def;
    sh.store_reg(Cursor::AfterInstr(i), f, reg)?;
    if cont.first.is_none() {
        return Err(PassError::Mali(MaliError::ControlFlow));
    }
    /* cf_delete puts each undef at the top of the impl; they go where the
     * top was before the initializers, each before the last one */
    let before = sh.block_first_instr(sh.start_block());
    copies(sh, cont);
    sh.loop_delete_continue_construct(lp)?;
    /* the new undefs are the start block's instructions before `before`,
     * the last one made first: moved, in that order, to before the ones
     * already moved (or `top`) */
    let start = sh.start_block();
    let mut x = if before.is_none() { sh.block_last_instr(start) } else { sh.instr_prev(before) };
    let mut dest = u.first;
    while !x.is_none() {
        let prev = sh.instr_prev(x);
        sh.instr_remove(x);
        let to = if !dest.is_none() {
            Cursor::BeforeInstr(dest)
        } else if !u.top.is_none() {
            Cursor::BeforeInstr(u.top)
        } else {
            Cursor::AfterBlock(u.start)
        };
        sh.instr_insert(to, x)?;
        dest = x;
        x = prev;
    }
    u.first = dest;
    Ok(())
}

/// The copies glsl_to_nir built in the continue list `cont`: a whole
/// variable assigned a variable's value is `nir_copy_deref`
/// (glsl_to_nir.cpp visit(ir_assignment), its right-hand side a
/// dereference and every component written), which has no def; the
/// translation builds it as `nir_lower_var_copies` leaves it, a
/// `load_deref` stored whole right after. The two go before the list is
/// deleted, so that the load leaves no `undefined` (the construct's
/// instructions are deleted all the same).
fn copies(sh: &mut Shader<'_, '_>, cont: CfList) {
    let (first, last) = (sh.cf_tree_first(cont.first), sh.cf_tree_last(cont.last));
    let mut b = first;
    loop {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let mut next = sh.instr_next(i);
            if let Some(store) = copy_store(sh, i) {
                next = sh.instr_next(store);
                sh.instr_remove(store);
                sh.instr_remove(i);
            }
            i = next;
        }
        if b == last {
            break;
        }
        b = sh.block_cf_tree_next(b);
    }
}

/// The `store_deref` right after the `load_deref` `i` of a variable's
/// deref that stores its value whole, the load's one use.
fn copy_store(sh: &Shader<'_, '_>, i: InstrId) -> Option<InstrId> {
    let is = |x: InstrId, op: NirIntrinsic| matches!(sh.instr(x).kind, Kind::Intrinsic { op: o, .. } if o == op);
    if !is(i, NirIntrinsic::LoadDeref) {
        return None;
    }
    let src = sh.src_def(sh.instr_src(i, 0));
    if !matches!(sh.instr(sh.def_instr(src)).kind, Kind::Deref(_)) {
        return None;
    }
    let def = sh.instr(i).def;
    let u = sh.first_use(def);
    if u.is_none() || !sh.next_use(u).is_none() {
        return None;
    }
    let store = sh.instr_next(i);
    if store.is_none() || !is(store, NirIntrinsic::StoreDeref) || sh.src_parent(u) != Parent::Instr(store) {
        return None;
    }
    if sh.instr_src(store, 1) != u {
        return None;
    }
    let comps = sh.def(def).comps;
    (sh.index(store, NirIndex::WriteMask) == Some((1i32 << comps) - 1)).then_some(store)
}
