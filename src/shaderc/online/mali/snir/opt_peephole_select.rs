// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_peephole_select.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_search_helpers.h (is_only_used_by_fadd)
// Upstream-Copyright: Copyright (C) 2014, 2016 Intel Corporation (nir_opt_peephole_select.c,
//    nir_opt_if.c)
// Upstream-Copyright: Copyright (C) 2016 Red Hat (nir_search_helpers.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_peephole_select`: an `if` whose two sides are one block each
//! of few, cheap instructions becomes those instructions before it and a
//! `bcsel` for each phi after it; an `if` alone in the then side of
//! another, with nothing around it, takes the conjunction of the two
//! conditions (`nir_opt_collapse_if`).
//!
//! The GLSL linker runs it twice in `gl_nir_opts` (gl_nir_linker.c:91-104:
//! limit 8 with indirect loads and expensive ALU allowed, then limit 0
//! with discards allowed), panfrost in `bi_optimize_loop`
//! (bifrost_nir.c:236-241: limit 8, expensive ALU allowed).

use super::opt_sink::intrinsic_can_reorder;
use super::{
    metadata, AluSrc, BlockId, Builder, CfId, CfKind, Cursor, DefId, DerefType, InstrId, Kind, NirIndex, NirIntrinsic,
    NirOp, PassError, Shader,
};

const PASS: &str = "nir_opt_peephole_select";

type R<T> = Result<T, PassError>;

/// `nir_opt_peephole_select_options` (nir.h).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub limit: u32,
    pub indirect_load_ok: bool,
    pub expensive_alu_ok: bool,
    pub discard_ok: bool,
}

/// `nir_selection_control_flatten` and `_dont_flatten` (nir.h).
const SELECTION_FLATTEN: u8 = 1;
const SELECTION_DONT_FLATTEN: u8 = 2;

/// `ACCESS_CAN_SPECULATE` (shader_enums.h:1188).
const ACCESS_CAN_SPECULATE: i32 = 1 << 12;

/// `nir_deref_instr_has_indirect` (nir_deref.c): a cast, or an array
/// index that is not a constant, on the way to the variable.
fn deref_has_indirect(sh: &Shader, mut i: InstrId) -> bool {
    loop {
        let Kind::Deref(dr) = sh.instr(i).kind else { return true };
        match dr.deref_type {
            DerefType::Var => return false,
            DerefType::Cast => return true,
            DerefType::Array | DerefType::PtrAsArray => {
                let idx = sh.def_instr(sh.src_def(sh.instr_src(i, 1)));
                if !matches!(sh.instr(idx).kind, Kind::LoadConst { .. }) {
                    return true;
                }
            }
            _ => {}
        }
        i = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
    }
}

/// `nir_instr_can_speculate` (nir.c:2958-2993) of an intrinsic.
fn intrinsic_can_speculate(sh: &Shader, i: InstrId) -> R<bool> {
    if !intrinsic_can_reorder(sh, i)? {
        return Ok(false);
    }
    Ok(match sh.index(i, NirIndex::Access) {
        Some(access) => access & ACCESS_CAN_SPECULATE != 0,
        None => true,
    })
}

/// `is_only_used_by_fadd` (nir_search_helpers.h:593-613); the recursion
/// through `fneg` and `fabs` stops at a depth of 64 with a refusal.
fn is_only_used_by_fadd(sh: &Shader, i: InstrId, depth: u32) -> R<bool> {
    if depth > 64 {
        return Err(PassError::Refused { pass: PASS, shape: "is_only_used_by_fadd past 64 fneg or fabs" });
    }
    for s in sh.foreach_use(sh.instr(i).def) {
        let super::Parent::Instr(user) = sh.src_parent(s) else { return Ok(false) };
        match sh.instr(user).kind {
            Kind::Alu { op: NirOp::Fneg | NirOp::Fabs, .. } => {
                if !is_only_used_by_fadd(sh, user, depth + 1)? {
                    return Ok(false);
                }
            }
            Kind::Alu { op: NirOp::Fadd, .. } => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// `block_check_for_allowed_instrs` (:59-325), with the count of the
/// instructions that cost. The `limit == ~0` branch is for hardware
/// without control flow and is not taken here.
fn block_check_for_allowed_instrs(sh: &Shader, block: BlockId, count: &mut u32, o: &Options) -> R<bool> {
    let alu_ok = o.limit != 0;
    if o.limit == u32::MAX {
        return Err(PassError::Refused { pass: PASS, shape: "a limit of ~0 (hardware without control flow)" });
    }
    for i in sh.block_instrs(block) {
        match sh.instr(i).kind {
            Kind::Intrinsic { op, .. } => match op {
                NirIntrinsic::LoadDeref => {
                    let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                    let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(false) };
                    if dr.modes != super::mode::SHADER_IN && dr.modes != super::mode::UNIFORM {
                        return Ok(false);
                    }
                    if !o.indirect_load_ok && deref_has_indirect(sh, d) {
                        return Ok(false);
                    }
                }
                NirIntrinsic::LoadUbo | NirIntrinsic::LoadInterpolatedInput => {
                    let offset = sh.def_instr(sh.src_def(sh.instr_src(i, 1)));
                    if !o.indirect_load_ok && !matches!(sh.instr(offset).kind, Kind::LoadConst { .. }) {
                        return Ok(false);
                    }
                    if !intrinsic_can_speculate(sh, i)? {
                        return Ok(false);
                    }
                }
                NirIntrinsic::LoadInput => {
                    let offset = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                    if !o.indirect_load_ok && !matches!(sh.instr(offset).kind, Kind::LoadConst { .. }) {
                        return Ok(false);
                    }
                    if !intrinsic_can_speculate(sh, i)? {
                        return Ok(false);
                    }
                }
                NirIntrinsic::LoadFrontFace
                | NirIntrinsic::LoadFragCoord
                | NirIntrinsic::LoadPixelCoord
                | NirIntrinsic::LoadSampleId
                | NirIntrinsic::LoadInstanceId
                | NirIntrinsic::Ddx
                | NirIntrinsic::Ddy => {
                    if !alu_ok {
                        return Ok(false);
                    }
                }
                NirIntrinsic::Demote | NirIntrinsic::DemoteIf => {
                    if !o.discard_ok {
                        return Ok(false);
                    }
                }
                _ => return Ok(false),
            },
            Kind::Deref(_) | Kind::LoadConst { .. } | Kind::Undef => {}
            Kind::Alu { op, .. } => {
                let name = op.info().name;
                let movelike = op == NirOp::Mov
                    || op == NirOp::Fneg
                    || op == NirOp::Fabs
                    || super::op_is_vec(op)
                    || matches!(name, "ineg" | "iabs");
                let expensive = matches!(
                    name,
                    "fcos"
                        | "fdiv"
                        | "fexp2"
                        | "flog2"
                        | "fmod"
                        | "fpow"
                        | "frcp"
                        | "frem"
                        | "frsq"
                        | "fsin"
                        | "idiv"
                        | "irem"
                        | "udiv"
                );
                if expensive && (!alu_ok || !o.expensive_alu_ok) {
                    return Ok(false);
                }
                if !movelike && !alu_ok {
                    /* It must be a move-like operation. */
                    return Ok(false);
                }
                if alu_ok {
                    /* an fsat or a move-like operation does not count, nor
                     * an fmul only used by fadd */
                    if op != NirOp::Fsat
                        && !movelike
                        && ((op != NirOp::Fmul && name != "fmulz") || !is_only_used_by_fadd(sh, i, 0)?)
                    {
                        *count += 1;
                    }
                } else {
                    /* The only uses of this definition must be phis in
                     * the successor */
                    let succ = sh.block(block).succ[0];
                    for s in sh.foreach_use_including_if(sh.instr(i).def) {
                        let super::Parent::Instr(user) = sh.src_parent(s) else { return Ok(false) };
                        if !matches!(sh.instr(user).kind, Kind::Phi) || sh.instr(user).block != succ {
                            return Ok(false);
                        }
                    }
                }
            }
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// `get_options_for_if` (:327-347).
fn get_options_for_if(control: u8, o: &Options) -> Options {
    let mut r = *o;
    if control == SELECTION_FLATTEN {
        r.limit = u32::MAX - 1;
        r.indirect_load_ok = true;
        r.expensive_alu_ok = true;
    } else if control == SELECTION_DONT_FLATTEN {
        r.limit = 0;
        r.indirect_load_ok = false;
    }
    r
}

/// `rewrite_intrinsic_conds` (:349-382): a discard moved out of the `if`
/// takes its condition (`is_else` inverted).
fn rewrite_intrinsic_conds(sh: &mut Shader, i: InstrId, if_cond: DefId, is_else: bool) -> R<()> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(()) };
    match op {
        NirIntrinsic::DemoteIf => {
            let src = sh.instr_src(i, 0);
            let old = sh.src_def(src);
            if sh.def(old).bits != sh.def(if_cond).bits {
                return Err(PassError::Refused { pass: PASS, shape: "a demote_if condition of another bit size" });
            }
            let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
            /* nir_b2bN of a condition of the same size is the condition */
            let mut cond = if_cond;
            if is_else {
                cond = b.alu(NirOp::Inot, &[cond.into()])?;
            }
            let new = b.alu(NirOp::Iand, &[old.into(), cond.into()])?;
            sh.src_rewrite(src, new);
        }
        NirIntrinsic::Demote => {
            let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
            let mut cond = if_cond;
            if is_else {
                cond = b.alu(NirOp::Inot, &[cond.into()])?;
            }
            b.intrinsic(NirIntrinsic::DemoteIf, 0, 0, &[cond], &[])?;
            sh.instr_remove(i);
        }
        _ => {}
    }
    Ok(())
}

/// `nir_cf_list_is_empty_block`: one block with no instruction.
fn list_is_empty_block(sh: &Shader, l: super::CfList) -> bool {
    l.first == l.last
        && match sh.cf(l.first).kind {
            CfKind::Block(b) => sh.block_first_instr(b).is_none(),
            _ => false,
        }
}

/// `nir_opt_collapse_if` (:408-503).
fn collapse_if(sh: &mut Shader, nif: CfId, o: &Options) -> R<bool> {
    let parent = sh.cf(nif).parent;
    if parent.is_none() {
        return Ok(false);
    }
    let CfKind::If { then_list: pthen, else_list: pelse, cond: pcond, control: pcontrol } = sh.cf(parent).kind else {
        return Ok(false);
    };
    let CfKind::If { then_list, else_list, cond, .. } = sh.cf(nif).kind else { return Ok(false) };
    if !list_is_empty_block(sh, else_list) || list_is_empty_block(sh, then_list) {
        return Ok(false);
    }
    /* the nested if has to be the only cf node: <block> <if> <block> */
    let mut n = 0;
    let mut c = pthen.first;
    while !c.is_none() {
        n += 1;
        c = sh.cf(c).next;
    }
    if n != 3 || !list_is_empty_block(sh, pelse) {
        return Ok(false);
    }
    let pib = sh.if_blocks(parent);
    let ib = sh.if_blocks(nif);
    let last = pib.last_then;
    let last_instr = sh.block_last_instr(last);
    if !last_instr.is_none() && !matches!(sh.instr(last_instr).kind, Kind::Phi) {
        return Ok(false);
    }
    /* all outer phis become trivial after merging the ifs */
    if pcontrol != SELECTION_FLATTEN {
        for phi in sh.block_instrs(last) {
            let Some(else_src) = sh.phi_get_src_from_block(phi, ib.first_else) else { return Ok(false) };
            let else_def = sh.src_def(else_src);
            for u in sh.foreach_use(sh.instr(phi).def) {
                let super::Parent::Instr(user) = sh.src_parent(u) else { return Ok(false) };
                let Some(ps) = sh.phi_get_src_from_block(user, pib.first_else) else { return Ok(false) };
                if sh.src_def(ps) != else_def {
                    return Ok(false);
                }
            }
        }
    }
    let first = pib.first_then;
    let if_options = get_options_for_if(pcontrol, o);
    let mut count = 0;
    if !block_check_for_allowed_instrs(sh, first, &mut count, &if_options)? || count > if_options.limit {
        return Ok(false);
    }
    /* trivialize succeeding phis */
    let mut phi = sh.block_first_instr(last);
    while !phi.is_none() {
        let next_phi = sh.instr_next(phi);
        let pdef = sh.instr(phi).def;
        let else_def = sh.src_def(sh.phi_get_src_from_block(phi, ib.first_else).expect("checked above"));
        let mut u = sh.first_use(pdef);
        while !u.is_none() {
            let next = sh.next_use(u);
            if let super::Parent::Instr(user) = sh.src_parent(u) {
                if let Some(ps) = sh.phi_get_src_from_block(user, pib.first_else) {
                    if sh.src_def(ps) == else_def {
                        sh.src_rewrite(ps, pdef);
                    }
                }
            }
            u = next;
        }
        phi = next_phi;
    }
    /* combine condition with potential demote/terminate */
    let pcond_def = sh.src_def(pcond);
    let mut i = sh.block_first_instr(first);
    while !i.is_none() {
        let next = sh.instr_next(i);
        rewrite_intrinsic_conds(sh, i, pcond_def, false)?;
        i = next;
    }
    /* combine the if conditions */
    let at = sh.before_cf_node(nif);
    let cond_def = sh.src_def(cond);
    let new = Builder::at(sh, at).alu(NirOp::Iand, &[cond_def.into(), pcond_def.into()])?;
    sh.src_rewrite(cond, new);
    /* move the whole inner if before the parent if */
    let (tmp, _) = sh.cf_extract(Cursor::BeforeBlock(first), Cursor::AfterBlock(last))?;
    let at = sh.before_cf_node(parent);
    sh.cf_reinsert(tmp, at)?;
    Ok(true)
}

/// `nir_opt_peephole_select_block` (:504-602).
fn peephole_select_block(sh: &mut Shader, block: BlockId, o: &Options) -> R<bool> {
    let c = sh.block(block).cf;
    let prev_node = sh.cf(c).prev;
    if prev_node.is_none() {
        return Ok(false);
    }
    let CfKind::If { cond, control, .. } = sh.cf(prev_node).kind else { return Ok(false) };
    let CfKind::Block(prev_block) = sh.cf(sh.cf(prev_node).prev).kind else { return Ok(false) };
    /* nir_block_ends_in_return_or_halt */
    let last = sh.block_last_instr(prev_block);
    if !last.is_none() && matches!(sh.instr(last).kind, Kind::Jump { .. }) {
        if let Kind::Jump { kind: super::JumpKind::Return | super::JumpKind::Halt, .. } = sh.instr(last).kind {
            return Ok(false);
        }
    }
    let nif = prev_node;
    if collapse_if(sh, nif, o)? {
        return Ok(true);
    }
    let ib = sh.if_blocks(nif);
    let (then_block, else_block) = (ib.first_then, ib.first_else);
    if ib.last_then != then_block || ib.last_else != else_block {
        return Ok(false);
    }
    let if_options = get_options_for_if(control, o);
    let mut count = 0;
    if !block_check_for_allowed_instrs(sh, then_block, &mut count, &if_options)?
        || !block_check_for_allowed_instrs(sh, else_block, &mut count, &if_options)?
    {
        return Ok(false);
    }
    if count > if_options.limit {
        return Ok(false);
    }
    let cond_def = sh.src_def(cond);
    /* the instructions of both sides to the end of the block before */
    for (side, is_else) in [(then_block, false), (else_block, true)] {
        let mut i = sh.block_first_instr(side);
        while !i.is_none() {
            let next = sh.instr_next(i);
            sh.instr_push_tail(prev_block, i);
            rewrite_intrinsic_conds(sh, i, cond_def, is_else)?;
            i = next;
        }
    }
    /* each phi becomes a bcsel */
    let mut phi = sh.block_first_instr(block);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let next = sh.instr_next(phi);
        let mut srcs = [AluSrc { def: cond_def, swizzle: [0; 16] }; 3];
        if sh.instr_num_srcs(phi) != 2 {
            return Err(PassError::Refused { pass: PASS, shape: "a phi of other than two sources" });
        }
        for s in sh.instr_srcs(phi) {
            let idx = if sh.src(s).pred == then_block { 1 } else { 2 };
            srcs[idx] = AluSrc::from(sh.src_def(s));
        }
        let pdef = sh.instr(phi).def;
        let (comps, bits) = (sh.def(pdef).comps, sh.def(pdef).bits);
        let sel = sh.alu_create(NirOp::Bcsel, &srcs, comps, bits)?;
        let sdef = sh.instr(sel).def;
        sh.def_rewrite_uses(pdef, sdef);
        sh.instr_insert(Cursor::BeforeInstr(phi), sel)?;
        sh.instr_remove(phi);
        phi = next;
    }
    sh.cf_node_remove(nif)?;
    Ok(true)
}

/// `nir_opt_peephole_select` (:603-628): every block in order
/// (`nir_foreach_block_safe`).
pub fn opt_peephole_select(sh: &mut Shader, o: &Options) -> R<bool> {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next = sh.block_cf_tree_next(b);
        progress |= peephole_select_block(sh, b, o)?;
        b = next;
    }
    Ok(sh.progress(progress, metadata::NONE))
}
