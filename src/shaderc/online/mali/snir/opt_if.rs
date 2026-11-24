// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_if.c (MIT; holder
// from that file's header). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_if` on shaders without loops: inside an `if`, a use of its
//! condition (or of the operands of an `iand`/`ior` condition) becomes a
//! constant; a value compared equal to a constant becomes that constant in
//! the side where it is; a phi source no use reads becomes an undef; two
//! `if`s in a row on one condition become one; an `if` with an empty then
//! side swaps its sides; with `optimize_phi_true_false`, a phi of true and
//! false after an `if` becomes its condition.
//!
//! The GLSL linker runs it in `gl_nir_opts` (gl_nir_linker.c:86, no
//! option), panfrost in `bi_optimize_loop` on v9 and up
//! (bifrost_nir.c:261-264, `optimize_phi_true_false` and
//! `avoid_64bit_phis`).
//!
//! In a loop: an ALU instruction of the header that reads a header phi
//! is split into one before the loop and one at the end of its body
//! (`opt_split_alu_of_phi`); a `bcsel` of header phis on a phi of
//! constants becomes a phi (`opt_simplify_bcsel_of_phi`).
//!
//! Refused by name: an `if` at a loop's top on a phi of two different
//! constants (`opt_peel_loop_initial_if`, not ported), a merge or swap next
//! to a jump, and the uniform-use rewrite of a vector value.

use super::nir_builder::channel;
use super::opt_remove_phis::remove_single_src_phis_block;
use super::{
    metadata, op_is_vec, BlockId, Builder, CfId, CfKind, CfList, Cursor, DefId, InstrId, Kind, NirOp, Parent,
    PassError, Shader, SrcId,
};

const PASS: &str = "nir_opt_if";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `nir_opt_if_optimize_phi_true_false` (nir.h).
pub const OPTIMIZE_PHI_TRUE_FALSE: u32 = 1 << 0;
/// `nir_opt_if_avoid_64bit_phis` (nir.h).
pub const AVOID_64BIT_PHIS: u32 = 1 << 1;

fn ends_in_jump(sh: &Shader, b: BlockId) -> bool {
    let l = sh.block_last_instr(b);
    !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { .. })
}

/// `nir_after_block_before_jump`.
fn after_block_before_jump(sh: &Shader, b: BlockId) -> Cursor {
    let l = sh.block_last_instr(b);
    if !l.is_none() && matches!(sh.instr(l).kind, Kind::Jump { .. }) {
        Cursor::BeforeInstr(l)
    } else {
        Cursor::AfterBlock(b)
    }
}

/// `nir_before_src` (nir.h:4628-4655): an `if` condition before the `if`,
/// a phi source at the end of its predecessor, else before the reader.
fn before_src(sh: &Shader, s: SrcId) -> Cursor {
    match sh.src_parent(s) {
        Parent::If(_) => after_block_before_jump(sh, sh.src_block(s)),
        Parent::Instr(i) if matches!(sh.instr(i).kind, Kind::Phi) => after_block_before_jump(sh, sh.src(s).pred),
        Parent::Instr(i) => Cursor::BeforeInstr(i),
    }
}

/// The block a cursor is in (`nir_cursor_current_block`).
fn cursor_block(sh: &Shader, c: Cursor) -> BlockId {
    match c {
        Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) => b,
        Cursor::BeforeInstr(i) | Cursor::AfterInstr(i) => sh.instr(i).block,
    }
}

/// The ALU instruction that makes `d`, if any (`nir_src_as_alu`).
fn alu_of(sh: &Shader, d: DefId) -> Option<(InstrId, NirOp)> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => Some((i, op)),
        _ => None,
    }
}

/// `nir_imm_bool` at the cursor.
fn imm_bool(sh: &mut Shader, at: Cursor, v: bool) -> R<DefId> {
    Ok(Builder::at(sh, at).imm(1, v as u64)?)
}

// ---- the safe optimisations (block indices and dominance stay) ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum Branch {
    Either,
    Then,
    Else,
}

/// `evaluate_if_condition` (:843-863).
fn evaluate_if_condition(sh: &Shader, nif: CfId, at: Cursor, invert: bool, branch: Branch) -> Option<bool> {
    let use_block = cursor_block(sh, at);
    let ib = sh.if_blocks(nif);
    if sh.block_dominates(ib.first_then, use_block) {
        if branch == Branch::Else {
            return None;
        }
        Some(!invert)
    } else if sh.block_dominates(ib.first_else, use_block) {
        if branch == Branch::Then {
            return None;
        }
        Some(invert)
    } else {
        None
    }
}

/// `clone_alu_and_replace_src_defs` (:865-890).
fn clone_alu_and_replace_src_defs(sh: &mut Shader, at: Cursor, alu: InstrId, defs: &[DefId]) -> R<DefId> {
    let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(alu).kind else { unreachable!() };
    let d = sh.instr(alu).def;
    let (comps, bits) = (sh.def(d).comps, sh.def(d).bits);
    let mut srcs = [super::AluSrc { def: DefId::NONE, swizzle: [0; 16] }; 4];
    for (k, s) in sh.instr_srcs(alu).enumerate() {
        srcs[k] = super::AluSrc { def: defs[k], swizzle: sh.src(s).swizzle };
    }
    let n = op.info().num_inputs as usize;
    let c = sh.alu_create(op, &srcs[..n], comps, bits)?;
    if let Kind::Alu { fp_math_ctrl: ref mut f, .. } = sh.instr_mut(c).kind {
        *f = fp_math_ctrl;
    }
    sh.instr_insert(at, c)?;
    Ok(sh.instr(c).def)
}

/// `propagate_condition_eval` (:934-964).
fn propagate_condition_eval(
    sh: &mut Shader,
    nif: CfId,
    use_def: DefId,
    alu_use: SrcId,
    alu: InstrId,
    invert: bool,
    branch: Branch,
) -> R<bool> {
    let at = before_src(sh, alu_use);
    let Some(v) = evaluate_if_condition(sh, nif, at, invert, branch) else { return Ok(false) };
    let mut defs = [DefId::NONE; 4];
    let n = sh.instr_num_srcs(alu) as usize;
    let srcs: [DefId; 4] = {
        let mut a = [DefId::NONE; 4];
        for (k, s) in sh.instr_srcs(alu).enumerate() {
            a[k] = sh.src_def(s);
        }
        a
    };
    let mut at = at;
    for k in 0..n {
        defs[k] = if srcs[k] == use_def {
            let c = imm_bool(sh, at, v)?;
            at = Cursor::AfterInstr(sh.def_instr(c));
            c
        } else {
            srcs[k]
        };
    }
    let nalu = clone_alu_and_replace_src_defs(sh, at, alu, &defs[..n])?;
    sh.src_rewrite(alu_use, nalu);
    Ok(true)
}

/// `can_propagate_through_alu` (:966-984).
fn can_propagate_through_alu(sh: &Shader, s: SrcId, ignore_bcsel: bool) -> Option<InstrId> {
    let Parent::Instr(i) = sh.src_parent(s) else { return None };
    match sh.instr(i).kind {
        Kind::Alu { op: NirOp::Ior | NirOp::Iand | NirOp::Inot | NirOp::B2i32, .. } => Some(i),
        Kind::Alu { op: NirOp::Bcsel, .. } if sh.instr_src(i, 0) == s && !ignore_bcsel => Some(i),
        _ => None,
    }
}

/// `evaluate_condition_use` (:986-1013).
fn evaluate_condition_use(sh: &mut Shader, nif: CfId, use_src: SrcId, invert: bool, branch: Branch) -> R<bool> {
    let mut progress = false;
    let at = before_src(sh, use_src);
    if let Some(v) = evaluate_if_condition(sh, nif, at, invert, branch) {
        let c = imm_bool(sh, at, v)?;
        sh.src_rewrite(use_src, c);
        progress = true;
    }
    let ignore_bcsel = branch != Branch::Either;
    /* the source as it is now, rewritten or not */
    let use_def = sh.src_def(use_src);
    if !sh.src_is_if(use_src) {
        if let Some(alu) = can_propagate_through_alu(sh, use_src, ignore_bcsel) {
            let d = sh.instr(alu).def;
            let mut u = sh.first_use(d);
            while !u.is_none() {
                let next = sh.next_use(u);
                progress |= propagate_condition_eval(sh, nif, use_def, u, alu, invert, branch)?;
                u = next;
            }
        }
    }
    Ok(progress)
}

/// `nir_foreach_use_including_if_safe` over `d` with `f`.
fn each_use_safe(sh: &mut Shader, d: DefId, f: &mut dyn FnMut(&mut Shader, SrcId) -> R<bool>) -> R<bool> {
    let mut progress = false;
    let mut u = sh.first_use(d);
    while !u.is_none() {
        let next = sh.next_use(u);
        progress |= f(sh, u)?;
        u = next;
    }
    Ok(progress)
}

/// `opt_if_evaluate_condition_use` (:1015-1090).
fn opt_if_evaluate_condition_use(sh: &mut Shader, nif: CfId) -> R<bool> {
    let CfKind::If { cond, .. } = sh.cf(nif).kind else { unreachable!() };
    let cdef = sh.src_def(cond);
    let mut progress = each_use_safe(sh, cdef, &mut |sh, u| {
        if matches!(sh.src_parent(u), Parent::If(c) if c == nif) {
            return Ok(false);
        }
        evaluate_condition_use(sh, nif, u, false, Branch::Either)
    })?;
    let mut invert = false;
    let mut alu = alu_of(sh, sh.src_def(cond));
    if let Some((i, NirOp::Inot)) = alu {
        let x = sh.src_def(sh.instr_src(i, 0));
        if sh.def(x).comps == 1 {
            progress |= each_use_safe(sh, x, &mut |sh, u| {
                if !sh.src_is_if(u) && matches!(sh.src_parent(u), Parent::Instr(p) if p == i) {
                    return Ok(false);
                }
                evaluate_condition_use(sh, nif, u, true, Branch::Either)
            })?;
            invert = true;
            alu = alu_of(sh, x);
        }
    }
    if let Some((i, op @ (NirOp::Iand | NirOp::Ior))) = alu {
        let branch = if invert != (op == NirOp::Ior) { Branch::Else } else { Branch::Then };
        for k in 0..2 {
            let d = sh.src_def(sh.instr_src(i, k));
            if sh.def(d).comps != 1 {
                continue;
            }
            progress |= each_use_safe(sh, d, &mut |sh, u| evaluate_condition_use(sh, nif, u, invert, branch))?;
            if let Some((ni, NirOp::Inot)) = alu_of(sh, d) {
                let x = sh.src_def(sh.instr_src(ni, 0));
                if sh.def(x).comps == 1 {
                    progress |= each_use_safe(sh, x, &mut |sh, u| {
                        if !sh.src_is_if(u) && matches!(sh.src_parent(u), Parent::Instr(p) if p == ni) {
                            return Ok(false);
                        }
                        evaluate_condition_use(sh, nif, u, !invert, branch)
                    })?;
                }
            }
        }
    }
    Ok(progress)
}

/// `nir_scalar_chase_movs` (nir.c:3152-3167).
fn chase_movs(sh: &Shader, mut d: DefId, mut c: u8) -> (DefId, u8) {
    while let Some((i, op)) = alu_of(sh, d) {
        if op == NirOp::Mov {
            let s = sh.instr_src(i, 0);
            c = sh.src(s).swizzle[c as usize];
            d = sh.src_def(s);
        } else if op_is_vec(op) {
            let s = sh.instr_src(i, c as u32);
            c = sh.src(s).swizzle[0];
            d = sh.src_def(s);
        } else {
            break;
        }
    }
    (d, c)
}

/// `nir_scalar_chase_alu_src` (nir.h:3275-3300).
fn chase_alu_src(sh: &Shader, (d, c): (DefId, u8), k: u32) -> (DefId, u8) {
    let i = sh.def_instr(d);
    let Kind::Alu { op, .. } = sh.instr(i).kind else { unreachable!() };
    let s = sh.instr_src(i, k);
    let comp =
        if op.info().input_sizes[k as usize] == 0 { sh.src(s).swizzle[c as usize] } else { sh.src(s).swizzle[0] };
    (sh.src_def(s), comp)
}

fn scalar_is_const(sh: &Shader, (d, _): (DefId, u8)) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

/// `rewrite_comp_uses_within_if` (:1092-1147).
fn rewrite_comp_uses_within_if(
    sh: &mut Shader,
    nif: CfId,
    invert: bool,
    (sdef, scomp): (DefId, u8),
    new_scalar: (DefId, u8),
) -> R<bool> {
    let ib = sh.if_blocks(nif);
    let (first, last) = if invert { (ib.first_else, ib.last_else) } else { (ib.first_then, ib.last_then) };
    let (fi, li) = (sh.block(first).index, sh.block(last).index);
    let mut progress = false;
    let mut new_ssa = DefId::NONE;
    let mut u = sh.first_use(sdef);
    while !u.is_none() {
        let next = sh.next_use(u);
        let Parent::Instr(user) = sh.src_parent(u) else {
            u = next;
            continue;
        };
        let bi = sh.block(sh.instr(user).block).index;
        if bi < fi || bi > li || sh.src_components_read(u) != 1 << scomp {
            u = next;
            continue;
        }
        if new_ssa.is_none() {
            if sh.def(sdef).comps > 1 {
                return refuse("a uniform-use rewrite of a vector value (nir_vector_insert_imm)");
            }
            let at = sh.before_cf_node(nif);
            let mut b = Builder::at(sh, at);
            new_ssa = channel(&mut b, new_scalar.0, new_scalar.1)?;
        }
        sh.src_rewrite(u, new_ssa);
        progress = true;
        u = next;
    }
    Ok(progress)
}

/// `opt_if_rewrite_uniform_uses` (:1149-1199): a value compared equal
/// with a constant (`ieq`, or `ine` on the else side) is that constant
/// inside the side. The `read_first_invocation` forms read subgroup
/// intrinsics, none of which the core has.
fn opt_if_rewrite_uniform_uses(sh: &mut Shader, nif: CfId, cond: (DefId, u8), iand_depth: u32) -> R<bool> {
    let Some((_, op)) = alu_of(sh, cond.0) else { return Ok(false) };
    if op == NirOp::Iand && iand_depth < 10 {
        let a = chase_alu_src(sh, cond, 0);
        let b = chase_alu_src(sh, cond, 1);
        let p = opt_if_rewrite_uniform_uses(sh, nif, a, iand_depth + 1)?;
        return Ok(p | opt_if_rewrite_uniform_uses(sh, nif, b, iand_depth + 1)?);
    }
    if op != NirOp::Ieq && (op != NirOp::Ine || iand_depth != 0) {
        return Ok(false);
    }
    for k in 0..2 {
        let src_uni = chase_alu_src(sh, cond, k);
        let src_div = chase_alu_src(sh, cond, 1 - k);
        if scalar_is_const(sh, src_div) {
            continue;
        }
        if scalar_is_const(sh, src_uni) {
            return rewrite_comp_uses_within_if(sh, nif, op == NirOp::Ine, src_div, src_uni);
        }
    }
    Ok(false)
}

/// `opt_phi_src_unused` (:1218-1262).
fn opt_phi_src_unused(sh: &mut Shader, phi: InstrId, prev_if: CfId, next_if: CfId) -> R<bool> {
    if sh.instr_srcs(phi).any(|s| matches!(sh.instr(sh.def_instr(sh.src_def(s))).kind, Kind::Undef)) {
        return Ok(false);
    }
    let nib = sh.if_blocks(next_if);
    let (mut then_used, mut else_used) = (false, false);
    for u in sh.foreach_use_including_if(sh.instr(phi).def) {
        let use_block = sh.src_block(u);
        if sh.block_dominates(nib.first_then, use_block) {
            then_used = true;
        } else if sh.block_dominates(nib.first_else, use_block) {
            else_used = true;
        } else {
            return Ok(false);
        }
        if then_used && else_used {
            return Ok(false);
        }
    }
    let pib = sh.if_blocks(prev_if);
    let unused_blk = if then_used { pib.last_else } else { pib.last_then };
    let Some(unused_src) = sh.instr_srcs(phi).find(|&s| sh.src(s).pred == unused_blk) else { return Ok(false) };
    let pdef = sh.instr(phi).def;
    let (comps, bits) = (sh.def(pdef).comps, sh.def(pdef).bits);
    let at = sh.before_cf_node(prev_if);
    let undef = Builder::at(sh, at).undef(comps, bits)?;
    sh.src_rewrite(unused_src, undef);
    Ok(true)
}

/// `opt_if_phi_src_unused` (:1264-1279).
fn opt_if_phi_src_unused(sh: &mut Shader, nif: CfId) -> R<bool> {
    let CfKind::Block(next_blk) = sh.cf(sh.cf(nif).next).kind else { return Ok(false) };
    let next_if = sh.block_following_if(next_blk);
    if next_if.is_none() {
        return Ok(false);
    }
    let (CfKind::If { cond: c1, .. }, CfKind::If { cond: c2, .. }) = (sh.cf(nif).kind, sh.cf(next_if).kind) else {
        unreachable!()
    };
    if sh.src_def(c1) != sh.src_def(c2) {
        return Ok(false);
    }
    let mut progress = false;
    let mut phi = sh.block_first_instr(next_blk);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        progress |= opt_phi_src_unused(sh, phi, nif, next_if)?;
        phi = sh.instr_next(phi);
    }
    Ok(progress)
}

/// `opt_if_safe_cf_list` (:1524-1558).
fn opt_if_safe_cf_list(sh: &mut Shader, list_of: &dyn Fn(&Shader) -> CfList, options: u32) -> R<bool> {
    let mut progress = false;
    let mut c = list_of(sh).first;
    while !c.is_none() {
        let node = c;
        match sh.cf(c).kind {
            CfKind::If { .. } => {
                progress |= opt_if_safe_cf_list(sh, &move |sh: &Shader| then_list(sh, node), options)?;
                progress |= opt_if_safe_cf_list(sh, &move |sh: &Shader| else_list(sh, node), options)?;
                progress |= opt_if_evaluate_condition_use(sh, node)?;
                let CfKind::If { cond, .. } = sh.cf(node).kind else { unreachable!() };
                let scalar = chase_movs(sh, sh.src_def(cond), 0);
                progress |= opt_if_rewrite_uniform_uses(sh, node, scalar, 0)?;
                progress |= opt_if_phi_src_unused(sh, node)?;
            }
            CfKind::Loop { cont, .. } => {
                if !cont.first.is_none() {
                    return refuse("a loop with a continue construct");
                }
                progress |= opt_if_safe_cf_list(sh, &move |sh: &Shader| loop_body(sh, node), options)?;
                progress |= opt_split_alu_of_phi(sh, node, options)?;
            }
            CfKind::Block(_) => {}
        }
        c = sh.cf(c).next;
    }
    Ok(progress)
}

fn then_list(sh: &Shader, nif: CfId) -> CfList {
    match sh.cf(nif).kind {
        CfKind::If { then_list, .. } => then_list,
        _ => unreachable!(),
    }
}

fn else_list(sh: &Shader, nif: CfId) -> CfList {
    match sh.cf(nif).kind {
        CfKind::If { else_list, .. } => else_list,
        _ => unreachable!(),
    }
}

// ---- the optimisations that change control flow ----

/// `is_block_empty_or_constant` (:686-700).
fn is_block_empty_or_constant(sh: &Shader, b: BlockId) -> bool {
    if !sh.cf(sh.block(b).cf).next.is_none() {
        return false;
    }
    sh.block_instrs(b).all(|i| matches!(sh.instr(i).kind, Kind::LoadConst { .. } | Kind::Undef))
}

/// `rewrite_phi_predecessor_blocks` (:702-722).
fn rewrite_phi_predecessor_blocks(
    sh: &mut Shader,
    nif: CfId,
    old_then: BlockId,
    old_else: BlockId,
    new_then: BlockId,
    new_else: BlockId,
) {
    let CfKind::Block(after) = sh.cf(sh.cf(nif).next).kind else { return };
    let mut phi = sh.block_first_instr(after);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let mut next_src = sh.instr_srcs(phi).next();
        while let Some(s) = next_src {
            next_src = sh.instr_srcs_after(s);
            let p = sh.src(s).pred;
            if p == old_then {
                sh.src_mut(s).pred = new_then;
            } else if p == old_else {
                sh.src_mut(s).pred = new_else;
            }
        }
        phi = sh.instr_next(phi);
    }
}

/// `opt_if_simplification` (:740-785).
fn opt_if_simplification(sh: &mut Shader, nif: CfId) -> R<bool> {
    let ib = sh.if_blocks(nif);
    if !is_block_empty_or_constant(sh, ib.first_then) || is_block_empty_or_constant(sh, ib.first_else) {
        return Ok(false);
    }
    let CfKind::If { cond, .. } = sh.cf(nif).kind else { unreachable!() };
    let at = before_src(sh, cond);
    let c = sh.src_def(cond);
    let inv = Builder::at(sh, at).alu(NirOp::Inot, &[c.into()])?;
    sh.src_rewrite(cond, inv);
    let (then_block, else_block) = (ib.last_then, ib.last_else);
    if ends_in_jump(sh, else_block) {
        let CfKind::Block(next) = sh.cf(sh.cf(nif).next).kind else { unreachable!() };
        remove_single_src_phis_block(sh, next)?;
    }
    rewrite_phi_predecessor_blocks(sh, nif, then_block, else_block, else_block, then_block);
    /* the then side's constants before the if */
    let tl = then_list(sh, nif);
    let (b, e) = (sh.before_cf_list(tl), sh.after_cf_list(tl));
    let (tmp, _) = sh.cf_extract(b, e)?;
    let at = sh.before_cf_node(nif);
    sh.cf_reinsert(tmp, at)?;
    /* the else side into the then side */
    let el = else_list(sh, nif);
    let (b, e) = (sh.before_cf_list(el), sh.after_cf_list(el));
    let (tmp, _) = sh.cf_extract(b, e)?;
    let at = sh.before_cf_list(then_list(sh, nif));
    sh.cf_reinsert(tmp, at)?;
    Ok(true)
}

/// `opt_if_phi_is_condition` (:787-841).
fn opt_if_phi_is_condition(sh: &mut Shader, nif: CfId) -> R<bool> {
    let ib = sh.if_blocks(nif);
    let then_block = ib.last_then;
    let CfKind::If { cond, .. } = sh.cf(nif).kind else { unreachable!() };
    let c = sh.src_def(cond);
    let CfKind::Block(after) = sh.cf(sh.cf(nif).next).kind else { return Ok(false) };
    let mut progress = false;
    let mut phi = sh.block_first_instr(after);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let next = sh.instr_next(phi);
        let pdef = sh.instr(phi).def;
        if sh.def(pdef).bits != sh.def(c).bits || sh.def(pdef).comps != 1 {
            phi = next;
            continue;
        }
        /* None unknown, Some(v) true or false */
        let (mut then_val, mut else_val) = (None, None);
        for s in sh.instr_srcs(phi) {
            let (d, comp) = chase_movs(sh, sh.src_def(s), 0);
            let di = sh.def_instr(d);
            if !matches!(sh.instr(di).kind, Kind::LoadConst { .. }) {
                break;
            }
            let bits = sh.def(d).bits;
            let v = sh.const_values(di)[comp as usize];
            let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
            let val = if v & mask == mask {
                true
            } else if v & mask == 0 {
                false
            } else {
                break;
            };
            if sh.src(s).pred == then_block {
                then_val = Some(val);
            } else {
                else_val = Some(val);
            }
        }
        match (then_val, else_val) {
            (Some(true), Some(false)) => {
                sh.def_rewrite_uses(pdef, c);
                sh.instr_remove(phi);
                progress = true;
            }
            (Some(false), Some(true)) => {
                let at = sh.before_cf_node(nif);
                let inv = Builder::at(sh, at).alu(NirOp::Inot, &[c.into()])?;
                sh.def_rewrite_uses(pdef, inv);
                sh.instr_remove(phi);
                progress = true;
            }
            _ => {}
        }
        phi = next;
    }
    Ok(progress)
}

/// `rewrite_phi_uses` (:1281-1318).
fn rewrite_phi_uses(sh: &mut Shader, phi: InstrId, prev_if: CfId, next_if: CfId, inverse: bool) {
    let pib = sh.if_blocks(prev_if);
    let src_from = |sh: &Shader, b: BlockId| {
        sh.instr_srcs(phi).find(|&s| sh.src(s).pred == b).map(|s| sh.src_def(s)).unwrap_or(DefId::NONE)
    };
    let (mut then_src, mut else_src) = (src_from(sh, pib.last_then), src_from(sh, pib.last_else));
    if inverse {
        std::mem::swap(&mut then_src, &mut else_src);
    }
    let stop = sh.cf(prev_if).parent;
    let nib = sh.if_blocks(next_if);
    let pdef = sh.instr(phi).def;
    let mut u = sh.first_use(pdef);
    while !u.is_none() {
        let next = sh.next_use(u);
        let mut node = sh.block(sh.src_block(u)).cf;
        /* inside the if-stmt? */
        loop {
            if node.is_none() || sh.cf(node).parent == next_if {
                break;
            }
            node = sh.cf(node).parent;
            if node == stop {
                node = CfId::NONE;
            }
        }
        if !node.is_none() {
            while !sh.cf(node).prev.is_none() {
                node = sh.cf(node).prev;
            }
            let CfKind::Block(block) = sh.cf(node).kind else { unreachable!() };
            sh.src_rewrite(u, if block == nib.first_then { then_src } else { else_src });
        }
        u = next;
    }
}

/// `srcs_equal_or_logical_inverse` (:1320-1342).
fn srcs_equal_or_logical_inverse(sh: &Shader, d1: DefId, d2: DefId) -> Option<bool> {
    if d1 == d2 {
        return Some(false);
    }
    if let Some((i, NirOp::Inot)) = alu_of(sh, d1) {
        return (sh.src_def(sh.instr_src(i, 0)) == d2).then_some(true);
    }
    if let Some((i, NirOp::Inot)) = alu_of(sh, d2) {
        return (sh.src_def(sh.instr_src(i, 0)) == d1).then_some(true);
    }
    None
}

/// `simple_merge_if` (:1201-1216).
fn simple_merge_if(sh: &mut Shader, dest_if: CfId, src_if: CfId, dest_then: bool, src_then: bool) -> R<()> {
    let ib = sh.if_blocks(dest_if);
    let dest_blk = if dest_then { ib.last_then } else { ib.last_else };
    let l = if src_then { then_list(sh, src_if) } else { else_list(sh, src_if) };
    let (b, e) = (sh.before_cf_list(l), sh.after_cf_list(l));
    let (tmp, _) = sh.cf_extract(b, e)?;
    sh.cf_reinsert(tmp, Cursor::AfterBlock(dest_blk))?;
    Ok(())
}

/// `opt_if_merge` (:1344-1442).
fn opt_if_merge(sh: &mut Shader, nif: CfId) -> R<bool> {
    let next = sh.cf(nif).next;
    let CfKind::Block(next_blk) = sh.cf(next).kind else { return Ok(false) };
    let next_if = sh.block_following_if(next_blk);
    if next_if.is_none() {
        return Ok(false);
    }
    let (CfKind::If { cond: c1, .. }, CfKind::If { cond: c2, .. }) = (sh.cf(nif).kind, sh.cf(next_if).kind) else {
        unreachable!()
    };
    let Some(inverse) = srcs_equal_or_logical_inverse(sh, sh.src_def(c1), sh.src_def(c2)) else { return Ok(false) };
    let ib = sh.if_blocks(nif);
    let nib = sh.if_blocks(next_if);
    if ends_in_jump(sh, ib.last_then)
        || ends_in_jump(sh, ib.last_else)
        || ends_in_jump(sh, nib.last_then)
        || ends_in_jump(sh, nib.last_else)
    {
        return Ok(false);
    }
    let last = sh.block_last_instr(next_blk);
    if !last.is_none() {
        if !matches!(sh.instr(last).kind, Kind::Phi) {
            return Ok(false);
        }
        let end = sh.block_cf_tree_next(sh.cf_tree_last(next_if));
        let mut b = sh.cf_tree_first(next_if);
        while b != end {
            if ends_in_jump(sh, b) {
                return Ok(false);
            }
            b = sh.block_cf_tree_next(b);
        }
    }
    let mut phi = sh.block_first_instr(next_blk);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        rewrite_phi_uses(sh, phi, nif, next_if, inverse);
        phi = sh.instr_next(phi);
    }
    simple_merge_if(sh, nif, next_if, true, !inverse)?;
    simple_merge_if(sh, nif, next_if, false, inverse)?;
    let ib = sh.if_blocks(nif);
    let (mut new_then, mut new_else) = (ib.last_then, ib.last_else);
    let nib = sh.if_blocks(next_if);
    if inverse {
        std::mem::swap(&mut new_then, &mut new_else);
    }
    rewrite_phi_predecessor_blocks(sh, next_if, nib.last_then, nib.last_else, new_then, new_else);
    /* the phis after the merged if move to the block between */
    let CfKind::Block(after) = sh.cf(sh.cf(next_if).next).kind else { unreachable!() };
    let mut phi = sh.block_first_instr(after);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let n = sh.instr_next(phi);
        sh.instr_push_tail(next_blk, phi);
        phi = n;
    }
    sh.cf_node_remove(next_if)?;
    Ok(true)
}

/// `opt_if_cf_list` (:1444-1486).
fn opt_if_cf_list(sh: &mut Shader, list_of: &dyn Fn(&Shader) -> CfList, options: u32) -> R<bool> {
    let mut progress = false;
    let mut c = list_of(sh).first;
    while !c.is_none() {
        let node = c;
        match sh.cf(c).kind {
            CfKind::If { .. } => {
                progress |= opt_if_cf_list(sh, &move |sh: &Shader| then_list(sh, node), options)?;
                progress |= opt_if_cf_list(sh, &move |sh: &Shader| else_list(sh, node), options)?;
                progress |= opt_if_merge(sh, node)?;
                progress |= opt_if_simplification(sh, node)?;
                if options & OPTIMIZE_PHI_TRUE_FALSE != 0 {
                    progress |= opt_if_phi_is_condition(sh, node)?;
                }
            }
            CfKind::Loop { .. } => {
                progress |= opt_if_cf_list(sh, &move |sh: &Shader| loop_body(sh, node), options)?;
                progress |= opt_simplify_bcsel_of_phi(sh, node)?;
            }
            CfKind::Block(_) => {}
        }
        c = sh.cf(c).next;
    }
    Ok(progress)
}

/// `opt_if_regs_cf_list` (:1488-1522): the optimisation that makes
/// registers, after the others.
fn opt_if_regs_cf_list(sh: &mut Shader, list_of: &dyn Fn(&Shader) -> CfList) -> R<bool> {
    let mut progress = false;
    let mut c = list_of(sh).first;
    while !c.is_none() {
        let node = c;
        match sh.cf(c).kind {
            CfKind::If { .. } => {
                progress |= opt_if_regs_cf_list(sh, &move |sh: &Shader| then_list(sh, node))?;
                progress |= opt_if_regs_cf_list(sh, &move |sh: &Shader| else_list(sh, node))?;
            }
            CfKind::Loop { .. } => {
                progress |= opt_if_regs_cf_list(sh, &move |sh: &Shader| loop_body(sh, node))?;
                progress |= opt_peel_loop_initial_if(sh, node)?;
            }
            CfKind::Block(_) => {}
        }
        c = sh.cf(c).next;
    }
    Ok(progress)
}

// ---- the loop optimisations ----

fn loop_body(sh: &Shader, lp: CfId) -> CfList {
    match sh.cf(lp).kind {
        CfKind::Loop { body, .. } => body,
        _ => unreachable!(),
    }
}

/// `find_continue_block` (:38-55) of a header with two predecessors.
fn find_continue_block(sh: &Shader, lp: CfId) -> BlockId {
    let header = sh.cf_tree_first(loop_body(sh, lp).first);
    let prev_block = sh.cf_tree_last(sh.cf(lp).prev);
    sh.block_preds(header).iter().copied().find(|&p| p != prev_block).unwrap_or(BlockId::NONE)
}

fn is_const_def(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

/// `phi_has_constant_from_outside_and_one_from_inside_loop` (:58-83): the
/// entry and continue values when both sources are constants
/// (`nir_src_as_bool`).
fn phi_constants(sh: &Shader, phi: InstrId, entry_block: BlockId) -> Option<(bool, bool)> {
    let (mut entry, mut cont) = (false, false);
    for s in sh.instr_srcs(phi) {
        let d = sh.src_def(s);
        if !is_const_def(sh, d) {
            return None;
        }
        let v = sh.const_values(sh.def_instr(d))[0] != 0;
        if sh.src(s).pred != entry_block {
            cont = v;
        } else {
            entry = v;
        }
    }
    Some((entry, cont))
}

/// `opt_peel_loop_initial_if` (:138-267): only its conditions are
/// ported; a loop it would change is refused.
fn opt_peel_loop_initial_if(sh: &mut Shader, lp: CfId) -> R<bool> {
    let header = sh.cf_tree_first(loop_body(sh, lp).first);
    let prev_block = sh.cf_tree_last(sh.cf(lp).prev);
    if sh.block_preds(header).len() != 2 {
        return Ok(false);
    }
    let if_node = sh.cf(sh.block(header).cf).next;
    if if_node.is_none() {
        return Ok(false);
    }
    let CfKind::If { cond, then_list, else_list, .. } = sh.cf(if_node).kind else { return Ok(false) };
    let c = sh.src_def(cond);
    let ci = sh.def_instr(c);
    if !matches!(sh.instr(ci).kind, Kind::Phi) || sh.instr(ci).block != header {
        return Ok(false);
    }
    let Some((entry_val, continue_val)) = phi_constants(sh, ci, prev_block) else { return Ok(false) };
    if entry_val == continue_val {
        return Ok(false);
    }
    let entry_list = if continue_val { else_list } else { then_list };
    let mut n = entry_list.first;
    while !n.is_none() {
        let last = sh.cf_tree_last(n);
        let mut b = sh.cf_tree_first(n);
        loop {
            if ends_in_jump(sh, b) {
                return Ok(false);
            }
            if b == last {
                break;
            }
            b = sh.block_cf_tree_next(b);
        }
        n = sh.cf(n).next;
    }
    refuse("an if at a loop's top on a phi of two constants (opt_peel_loop_initial_if)")
}

/// `alu_instr_is_type_conversion` (:269-274).
fn is_type_conversion(op: NirOp) -> bool {
    let info = op.info();
    info.num_inputs == 1 && info.output_type != info.input_types[0]
}

/// `nir_alu_has_trivial_src` (nir.c:662-668): the whole def, in order.
fn has_trivial_src(sh: &Shader, alu: InstrId, k: u32) -> bool {
    let s = sh.instr_src(alu, k);
    let n = sh.ssa_alu_instr_src_components(alu, k);
    sh.def(sh.src_def(s)).comps as u32 == n && (0..n as usize).all(|c| sh.src(s).swizzle[c] as usize == c)
}

/// `is_trivial_bcsel` (:276-307).
fn is_trivial_bcsel(sh: &Shader, i: InstrId, mut allow_non_phi_src: bool) -> bool {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return false };
    if op.info().algebraic_properties & super::opcodes::op_is::SELECTION == 0 {
        return false;
    }
    let block = sh.instr(i).block;
    for k in 0..3 {
        let d = sh.src_def(sh.instr_src(i, k));
        if !has_trivial_src(sh, i, k) || sh.def_block(d) != block {
            return false;
        }
        if !matches!(sh.instr(sh.def_instr(d)).kind, Kind::Phi) {
            if k == 0 || !allow_non_phi_src {
                return false;
            }
            allow_non_phi_src = false;
        }
    }
    let phi = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
    sh.instr_srcs(phi).all(|s| is_const_def(sh, sh.src_def(s)))
}

/// `clone_alu_and_replace_src_defs` (:865-885) at `at`.
fn clone_alu_with_srcs(sh: &mut Shader, alu: InstrId, defs: &[DefId], at: Cursor) -> R<DefId> {
    let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(alu).kind else { unreachable!() };
    let d = sh.instr(alu).def;
    let mut srcs = [super::AluSrc::from(DefId::NONE); 4];
    for (k, &def) in defs.iter().enumerate() {
        srcs[k] = super::AluSrc { def, swizzle: sh.src(sh.instr_src(alu, k as u32)).swizzle };
    }
    let n = sh.alu_create(op, &srcs[..defs.len()], sh.def(d).comps, sh.def(d).bits)?;
    if let Kind::Alu { fp_math_ctrl: ref mut f, .. } = sh.instr_mut(n).kind {
        *f = fp_math_ctrl;
    }
    sh.instr_insert(at, n)?;
    Ok(sh.instr(n).def)
}

/// `nir_after_phis` (nir.h:4675-4683).
fn after_phis(sh: &Shader, b: BlockId) -> Cursor {
    for i in sh.block_instrs(b) {
        if !matches!(sh.instr(i).kind, Kind::Phi) {
            return Cursor::BeforeInstr(i);
        }
    }
    Cursor::AfterBlock(b)
}

/// `opt_split_alu_of_phi` (:369-597).
fn opt_split_alu_of_phi(sh: &mut Shader, lp: CfId, options: u32) -> R<bool> {
    let mut progress = false;
    let header = sh.cf_tree_first(loop_body(sh, lp).first);
    let prev_block = sh.cf_tree_last(sh.cf(lp).prev);
    if sh.block_preds(header).len() != 2 {
        return Ok(false);
    }
    let continue_block = find_continue_block(sh, lp);
    if continue_block == header {
        return Ok(false);
    }
    if !super::opt_loop::block_contains_work(sh, continue_block) {
        return Ok(false);
    }
    let mut i = sh.block_first_instr(header);
    while !i.is_none() {
        let next = sh.instr_next(i);
        let Kind::Alu { op, .. } = sh.instr(i).kind else {
            i = next;
            continue;
        };
        let d = sh.instr(i).def;
        if op == NirOp::Mov
            || op_is_vec(op)
            || super::opt_sink::is_comparison(op)
            || is_type_conversion(op)
            || (sh.def(d).bits == 64 && options & AVOID_64BIT_PHIS != 0)
        {
            i = next;
            continue;
        }
        let mut has_phi_src_from_prev = false;
        let mut all_non_phi_in_prev = true;
        let mut prev_undef = true;
        let mut prev_const = true;
        let n = op.info().num_inputs as u32;
        let mut prev_srcs = [DefId::NONE; 4];
        let mut cont_srcs = [DefId::NONE; 4];
        for k in 0..n {
            let sd = sh.src_def(sh.instr_src(i, k));
            let si = sh.def_instr(sd);
            if matches!(sh.instr(si).kind, Kind::Phi) && sh.instr(si).block == header {
                for ps in sh.instr_srcs(si) {
                    let pd = sh.src_def(ps);
                    if sh.src(ps).pred == prev_block {
                        if !matches!(sh.instr(sh.def_instr(pd)).kind, Kind::Undef) {
                            prev_undef = false;
                        }
                        if !is_const_def(sh, pd) {
                            prev_const = false;
                        }
                        prev_srcs[k as usize] = pd;
                        has_phi_src_from_prev = true;
                    } else {
                        cont_srcs[k as usize] = pd;
                    }
                }
            } else {
                if !sh.block_dominates(sh.instr(si).block, prev_block) {
                    all_non_phi_in_prev = false;
                    break;
                }
                prev_srcs[k as usize] = sd;
                cont_srcs[k as usize] = sd;
            }
        }
        if !has_phi_src_from_prev || !all_non_phi_in_prev {
            i = next;
            continue;
        }
        if !prev_undef && !prev_const {
            let u = sh.first_use(d);
            if u.is_none() || !sh.next_use(u).is_none() {
                i = next;
                continue;
            }
            let Parent::Instr(user) = sh.src_parent(u) else {
                i = next;
                continue;
            };
            if !is_trivial_bcsel(sh, user, true) {
                i = next;
                continue;
            }
        }
        let prev_value = clone_alu_with_srcs(sh, i, &prev_srcs[..n as usize], Cursor::AfterBlock(prev_block))?;
        let at = sh.after_block_before_jump(continue_block);
        let alu_copy = clone_alu_with_srcs(sh, i, &cont_srcs[..n as usize], at)?;
        let phi = sh.phi_create(sh.def(alu_copy).comps, sh.def(alu_copy).bits)?;
        sh.phi_add_src(phi, prev_block, prev_value)?;
        sh.phi_add_src(phi, continue_block, alu_copy)?;
        let at = after_phis(sh, header);
        sh.instr_insert(at, phi)?;
        let pd = sh.instr(phi).def;
        sh.def_rewrite_uses(d, pd);
        sh.instr_remove(i);
        progress = true;
        i = next;
    }
    Ok(progress)
}

/// `opt_simplify_bcsel_of_phi` (:599-684).
fn opt_simplify_bcsel_of_phi(sh: &mut Shader, lp: CfId) -> R<bool> {
    let mut progress = false;
    let header = sh.cf_tree_first(loop_body(sh, lp).first);
    let prev_block = sh.cf_tree_last(sh.cf(lp).prev);
    if sh.block_preds(header).len() != 2 {
        return Ok(false);
    }
    let mut i = sh.block_first_instr(header);
    while !i.is_none() {
        let next = sh.instr_next(i);
        if !is_trivial_bcsel(sh, i, false) {
            i = next;
            continue;
        }
        let src_phi = |sh: &Shader, k: u32| sh.def_instr(sh.src_def(sh.instr_src(i, k)));
        let Some((entry_val, continue_val)) = phi_constants(sh, src_phi(sh, 0), prev_block) else {
            i = next;
            continue;
        };
        if entry_val == continue_val {
            i = next;
            continue;
        }
        let (entry_src, continue_src) = if entry_val { (1, 2) } else { (2, 1) };
        let continue_block = find_continue_block(sh, lp);
        let from = |sh: &Shader, phi: InstrId, b: BlockId| {
            sh.instr_srcs(phi).find(|&s| sh.src(s).pred == b).map(|s| sh.src_def(s)).unwrap_or(DefId::NONE)
        };
        let e = from(sh, src_phi(sh, entry_src), prev_block);
        let c = from(sh, src_phi(sh, continue_src), continue_block);
        let d = sh.instr(i).def;
        let phi = sh.phi_create(sh.def(d).comps, sh.def(d).bits)?;
        sh.phi_add_src(phi, prev_block, e)?;
        sh.phi_add_src(phi, continue_block, c)?;
        let at = after_phis(sh, header);
        sh.instr_insert(at, phi)?;
        let pd = sh.instr(phi).def;
        sh.def_rewrite_uses(d, pd);
        sh.instr_remove(i);
        progress = true;
        i = next;
    }
    Ok(progress)
}

/// `nir_opt_if` (:1560-1594).
pub fn opt_if(sh: &mut Shader, options: u32) -> R<bool> {
    sh.calc_dominance();
    let body = |sh: &Shader| sh.imp.body;
    let progress_safe = opt_if_safe_cf_list(sh, &body, options)?;
    sh.progress(progress_safe, metadata::CONTROL_FLOW);
    let progress = opt_if_cf_list(sh, &body, options)?;
    let progress_regs = opt_if_regs_cf_list(sh, &body)?;
    sh.progress(progress || progress_regs, metadata::NONE);
    if progress_regs {
        sh.lower_reg_intrinsics_to_ssa()?;
    }
    Ok(progress_safe || progress || progress_regs)
}
