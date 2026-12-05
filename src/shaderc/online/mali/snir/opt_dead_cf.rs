// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_dead_cf.c (MIT; holder
// from that file's header). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_dead_cf`: an `if` of a constant (or undefined) condition
//! becomes the side it takes, and an `if` or loop that has no effect and
//! whose values nothing after it reads goes.
//!
//! The GLSL linker runs it in `gl_nir_opts` (gl_nir_linker.c:87), panfrost
//! in `bi_optimize_loop` (bifrost_nir.c:251) and in the IDVS variant loop
//! (bifrost_compile.c:4396).
//!
//! Refused by name, where Mesa edits around a jump (none of the `if`s
//! here holds one yet): code after a jump (`nir_remove_after_cf_node`), a
//! taken side that ends in a jump, a loop whose exit has no predecessor,
//! a function that ends in a jump (`delete_final_return`); and after a
//! change, a deref used in another block than its own
//! (`nir_rematerialize_derefs_in_use_blocks_impl` would copy it) or a def
//! that does not dominate a use (`nir_repair_ssa_impl` would add phis).

use super::intrinsics::flags;
use super::{metadata, mode, BlockId, CfId, CfKind, CfList, DefId, Kind, NirIntrinsic, PassError, Shader};

const PASS: &str = "nir_opt_dead_cf";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `ACCESS_CAN_REORDER` (shader_enums.h:1144).
const ACCESS_CAN_REORDER: i32 = 1 << 6;

/// `opt_constant_if` (:71-112): the phis after the `if` take their source
/// from the taken side, the taken side is pasted after the `if`, and the
/// `if` goes with the other side.
fn opt_constant_if(sh: &mut Shader, nif: CfId, condition: bool) -> R<()> {
    let ib = sh.if_blocks(nif);
    let last_block = if condition { ib.last_then } else { ib.last_else };
    let ends_in_jump = {
        let l = sh.block_last_instr(last_block);
        !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { .. })
    };
    if ends_in_jump {
        return refuse("a constant if whose taken side ends in a jump (nir_remove_after_cf_node)");
    }
    let CfKind::Block(after) = sh.cf(sh.cf(nif).next).kind else {
        return Err(PassError::Mali(super::MaliError::ControlFlow));
    };
    let mut phi = sh.block_first_instr(after);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let next = sh.instr_next(phi);
        let mut def = DefId::NONE;
        for s in sh.instr_srcs(phi) {
            if sh.src(s).pred == last_block {
                def = sh.src_def(s);
            }
        }
        if def.is_none() {
            return Err(PassError::Mali(super::MaliError::ControlFlow));
        }
        /* nir_def_replace */
        let pdef = sh.instr(phi).def;
        sh.def_rewrite_uses(pdef, def);
        sh.instr_remove(phi);
        phi = next;
    }
    let CfKind::If { then_list, else_list, .. } = sh.cf(nif).kind else { unreachable!() };
    let l = if condition { then_list } else { else_list };
    let (begin, end) = (sh.before_cf_list(l), sh.after_cf_list(l));
    let (list, _) = sh.cf_extract(begin, end)?;
    let at = sh.after_cf_node(nif);
    sh.cf_reinsert(list, at)?;
    sh.cf_node_remove(nif)?;
    Ok(())
}

/// `block_in_cf_node` (:114-125).
fn block_in_cf_node(sh: &Shader, block: BlockId, node: CfId) -> bool {
    let stop = sh.cf(node).parent;
    let mut cur = sh.cf(sh.block(block).cf).parent;
    while !cur.is_none() && cur != stop {
        if cur == node {
            return true;
        }
        cur = sh.cf(cur).parent;
    }
    false
}

/// `def_only_used_in_cf_node` (:126-158).
fn def_only_used_in_cf_node(sh: &Shader, def: DefId, node: CfId) -> bool {
    let def_block = sh.instr(sh.def_instr(def)).block;
    for s in sh.foreach_use_including_if(def) {
        /* a phi's use is in the phi's own block, not its predecessor's
         * (:140-149: the value escapes through the phi) */
        let block = match sh.src_parent(s) {
            super::Parent::Instr(u) => sh.instr(u).block,
            super::Parent::If(_) => sh.src_block(s),
        };
        if block != def_block && !block_in_cf_node(sh, block, node) {
            return false;
        }
    }
    true
}

/// `node_is_dead` (:171-272) of an `if` or a loop.
fn node_is_dead(sh: &Shader, node: CfId) -> R<bool> {
    let CfKind::Block(after) = sh.cf(sh.cf(node).next).kind else { return Ok(false) };
    let first = sh.block_first_instr(after);
    if !first.is_none() && matches!(sh.instr(first).kind, Kind::Phi) {
        return Ok(false);
    }
    let is_loop = matches!(sh.cf(node).kind, CfKind::Loop { .. });
    let end = sh.block_cf_tree_next(sh.cf_tree_last(node));
    let mut block = sh.cf_tree_first(node);
    while block != end {
        let mut inside_loop = is_loop;
        let mut n = sh.block(block).cf;
        while !inside_loop && n != node {
            if matches!(sh.cf(n).kind, CfKind::Loop { .. }) {
                inside_loop = true;
            }
            n = sh.cf(n).parent;
        }
        for i in sh.block_instrs(block) {
            match sh.instr(i).kind {
                Kind::Jump { kind, .. } => {
                    use super::JumpKind::*;
                    if !inside_loop || matches!(kind, Return | Halt | Abort) {
                        return Ok(false);
                    }
                }
                Kind::Intrinsic { op, .. } => {
                    if op.info().flags & flags::CAN_ELIMINATE == 0 {
                        return Ok(false);
                    }
                    if op == NirIntrinsic::LoadDeref {
                        let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                        let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(false) };
                        /* nir_var_mem_ssbo, _shared and _global are not
                         * modes here: an output is the one that may be */
                        if dr.modes & mode::SHADER_OUT != 0
                            && sh.index(i, super::NirIndex::Access).unwrap_or(0) & ACCESS_CAN_REORDER == 0
                        {
                            return Ok(false);
                        }
                    }
                }
                _ => {}
            }
            let d = sh.instr(i).def;
            if !d.is_none() && !def_only_used_in_cf_node(sh, d, node) {
                return Ok(false);
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(true)
}

fn ends_in_jump(sh: &Shader, b: BlockId) -> bool {
    let l = sh.block_last_instr(b);
    !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { .. })
}

/// `dead_cf_block` (:273-309).
fn dead_cf_block(sh: &mut Shader, block: BlockId) -> R<bool> {
    if ends_in_jump(sh, block) && !sh.cf(sh.block(block).cf).next.is_none() {
        return refuse("code after a jump (nir_remove_after_cf_node)");
    }
    let nif = sh.block_following_if(block);
    if !nif.is_none() {
        let CfKind::If { cond, .. } = sh.cf(nif).kind else { unreachable!() };
        let ci = sh.def_instr(sh.src_def(cond));
        match sh.instr(ci).kind {
            Kind::LoadConst { .. } => {
                let v = sh.const_values(ci)[0] != 0;
                opt_constant_if(sh, nif, v)?;
                return Ok(true);
            }
            Kind::Undef => {
                opt_constant_if(sh, nif, false)?;
                return Ok(true);
            }
            _ => {}
        }
        if node_is_dead(sh, nif)? {
            sh.cf_node_remove(nif)?;
            return Ok(true);
        }
    }
    let next = sh.cf(sh.block(block).cf).next;
    if next.is_none() || !matches!(sh.cf(next).kind, CfKind::Loop { .. }) {
        return Ok(false);
    }
    if !node_is_dead(sh, next)? {
        return Ok(false);
    }
    sh.cf_node_remove(next)?;
    Ok(true)
}

/// `dead_cf_list` (:310-400): true in `.1` when the list ends in a jump.
fn dead_cf_list(sh: &mut Shader, list_of: &dyn Fn(&Shader) -> CfList) -> R<(bool, bool)> {
    let mut progress = false;
    let mut prev = CfId::NONE;
    let mut cur = list_of(sh).first;
    while !cur.is_none() {
        match sh.cf(cur).kind {
            CfKind::Block(mut block) => {
                while dead_cf_block(sh, block)? {
                    cur = if prev.is_none() { list_of(sh).first } else { sh.cf(prev).next };
                    let CfKind::Block(b) = sh.cf(cur).kind else {
                        return Err(PassError::Mali(super::MaliError::ControlFlow));
                    };
                    block = b;
                    progress = true;
                }
                if ends_in_jump(sh, block) {
                    return Ok((progress, true));
                }
            }
            CfKind::If { .. } => {
                let node = cur;
                let then_of = move |sh: &Shader| match sh.cf(node).kind {
                    CfKind::If { then_list, .. } => then_list,
                    _ => unreachable!(),
                };
                let else_of = move |sh: &Shader| match sh.cf(node).kind {
                    CfKind::If { else_list, .. } => else_list,
                    _ => unreachable!(),
                };
                let (p1, then_jump) = dead_cf_list(sh, &then_of)?;
                let (p2, else_jump) = dead_cf_list(sh, &else_of)?;
                progress |= p1 | p2;
                if then_jump && else_jump {
                    return refuse("an if whose two sides end in a jump");
                }
            }
            CfKind::Loop { .. } => {
                let node = cur;
                let body_of = move |sh: &Shader| match sh.cf(node).kind {
                    CfKind::Loop { body, .. } => body,
                    _ => unreachable!(),
                };
                let (p, _) = dead_cf_list(sh, &body_of)?;
                progress |= p;
                let CfKind::Block(next) = sh.cf(sh.cf(cur).next).kind else {
                    return Err(PassError::Mali(super::MaliError::ControlFlow));
                };
                if sh.block_preds(next).is_empty() {
                    return refuse("a loop without an exit (nir_remove_after_cf_node)");
                }
            }
        }
        prev = cur;
        cur = sh.cf(cur).next;
    }
    Ok((progress, false))
}

/// Whether every def dominates its uses (a phi source: its predecessor),
/// so that `nir_repair_ssa_impl` has nothing to do, and every deref is
/// used in its own block only, so that
/// `nir_rematerialize_derefs_in_use_blocks_impl` has nothing to do.
fn repair_has_nothing_to_do(sh: &mut Shader) -> R<()> {
    sh.calc_dominance();
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let d = sh.instr(i).def;
            if d.is_none() {
                continue;
            }
            let is_deref = matches!(sh.instr(i).kind, Kind::Deref(_));
            for s in sh.foreach_use_including_if(d) {
                let use_block = match sh.src_parent(s) {
                    super::Parent::Instr(u) if matches!(sh.instr(u).kind, Kind::Phi) => sh.src(s).pred,
                    _ => sh.src_block(s),
                };
                if !sh.block_dominates(b, use_block) {
                    return Err(PassError::Refused {
                        pass: "nir_repair_ssa",
                        shape: "a def that does not dominate a use after nir_opt_dead_cf",
                    });
                }
                if is_deref && use_block != b {
                    return Err(PassError::Refused {
                        pass: "nir_rematerialize_derefs_in_use_blocks",
                        shape: "a deref used in another block",
                    });
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// `nir_opt_dead_cf` (:422-459).
pub fn opt_dead_cf(sh: &mut Shader) -> R<bool> {
    let body = |sh: &Shader| sh.imp.body;
    let (progress, _) = dead_cf_list(sh, &body)?;
    /* delete_final_return */
    let CfKind::Block(last) = sh.cf(sh.imp.body.last).kind else {
        return Err(PassError::Mali(super::MaliError::ControlFlow));
    };
    if ends_in_jump(sh, last) {
        return refuse("a function that ends in a jump (delete_final_return)");
    }
    if progress {
        sh.metadata_preserve(metadata::NONE);
        repair_has_nothing_to_do(sh)?;
    }
    Ok(progress)
}
