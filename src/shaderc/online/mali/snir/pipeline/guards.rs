// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk the guards share, and the guards of the shader's form: no
//! operation outside the tables, no halt or return, no copy or local
//! variable left.

use super::super::mode;
use super::super::opt_remove_phis;
use super::super::{InstrId, JumpKind, Kind, NirIntrinsic, NirOp, PassError, Shader, VarId};
use super::{refuse, R};

/// Every ALU operation is one of `REACHABLE` (opcodes.rs): the generated
/// rule tables of `nir_opt_algebraic` and its late twins hold only the
/// transforms whose patterns can match such operations
/// (tools/mali/gen_nir_tables.py), so an operation outside the set
/// (`bit_count`) could meet a transform the tables left out.
pub(super) fn reachable_only(sh: &Shader) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Alu { op, .. } if !op.is_reachable() => {
            refuse("nir_opt_algebraic", "an operation outside REACHABLE (its transforms are not in the tables)")
        }
        _ => Ok(()),
    })
}

/// Every instruction in program order.
pub(super) fn each(sh: &Shader, f: &mut dyn FnMut(InstrId) -> R<()>) -> R<()> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            f(i)?;
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

pub(super) fn has_intrinsic(sh: &Shader, op: NirIntrinsic) -> bool {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: o, .. } if o == op => Err(PassError::Refused { pass: "", shape: "" }),
        _ => Ok(()),
    })
    .is_err()
}

pub(super) fn has_local_variables(sh: &Shader) -> bool {
    (0..sh.num_vars()).any(|v| sh.var(VarId(v)).mode == mode::FUNCTION_TEMP)
}

pub(super) fn alu_op(sh: &Shader, i: InstrId) -> Option<NirOp> {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => Some(op),
        _ => None,
    }
}

/// No `halt`: `nir_lower_halt_to_return` turns only those into returns
/// (nir_lower_halt_to_return.c:9-22).
pub(super) fn no_halt(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Jump { kind: JumpKind::Halt, .. } => refuse(pass, "a halt"),
        _ => Ok(()),
    })
}

/// `nir_lower_returns` (nir_lower_returns.c:298-311): `nir_opt_remove_phis`
/// first, then the impl's returns. Without a `return` and without code
/// after an unreachable block (`lower_returns_in_block`, :163-183), the
/// impl's part does nothing; either is refused by name.
pub(super) fn lower_returns(sh: &mut Shader) -> R<bool> {
    let progress = opt_remove_phis::opt_remove_phis(sh)?;
    let start = sh.start_block();
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Jump { kind: JumpKind::Return, .. } => refuse("nir_lower_returns", "a return"),
        _ => Ok(()),
    })?;
    let mut b = start;
    while !b.is_none() {
        if b != start && sh.block_preds(b).is_empty() {
            let c = sh.block(b).cf;
            if !sh.cf(c).next.is_none() || !sh.block_first_instr(b).is_none() {
                return refuse("nir_lower_returns", "code after an unreachable block");
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(progress)
}

/// A pass whose triggers are intrinsics outside the generated table
/// (atomics, images, SSBO, scratch, subgroup and the intrinsics
/// `nir_opt_intrinsics` rewrites; `bi_lower_subgroups` is the
/// `nir_shader_intrinsics_pass` of bifrost_nir.c:1068): the core cannot
/// make one ([`NirIntrinsic`] has 26), so no shader here holds one, and
/// the pass finds nothing. A widened table must give each such pass a
/// real guard.
pub(super) fn not_in_the_table(_sh: &Shader, _pass: &'static str) -> R<()> {
    Ok(())
}

/// The copy passes find nothing: no `copy_deref` is left.
pub(super) fn no_copy_deref(sh: &Shader, pass: &'static str) -> R<()> {
    if has_intrinsic(sh, NirIntrinsic::CopyDeref) {
        return refuse(pass, "a copy_deref");
    }
    Ok(())
}

pub(super) fn no_local_variables(sh: &Shader, pass: &'static str) -> R<()> {
    if has_local_variables(sh) {
        return refuse(pass, "a local variable left after nir_lower_vars_to_ssa");
    }
    Ok(())
}
