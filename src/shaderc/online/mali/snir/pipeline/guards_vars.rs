// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The guards on variables and derefs: no constant local array, no deref
//! of a block.

use super::super::super::MaliError;
use super::super::lower_vars_to_ssa;
use super::super::mode;
use super::super::{BaseType, BlockId, DefId, DerefType, Kind, NirIntrinsic, Shader, VarId};
use super::guards::each;
use super::{refuse, R};
use crate::shaderc::online::arena::AVec;

/// `nir_lower_const_arrays_to_uniforms` (nir_lower_const_arrays_to_uniforms.c:
/// 237-405; called at gl_nir_linker.c:4141-4144, `GLSLLowerConstArrays`
/// is `prefer_imm_arrays_as_constbuf`, true by default, u_screen.c:121)
/// finds nothing: no function temporary array of 32-bit elements
/// (:144-152) is constant in its sense (:296-357): every store a
/// constant at a constant index, all in one block, before any load, and
/// no complex use of the variable's deref. Such an array becomes a
/// hidden uniform with an initializer (issue #11939, not ported). With
/// more than one block the dominance of its loads (:346-350) is not
/// modelled, so a candidate there is refused under its own name.
///
/// The table of what the walk learnt of each variable (Mesa's `var_infos`,
/// :253-261) is sized from the shader, as Mesa's `ralloc_array(NULL,
/// struct var_info, num_locals)` is, and lives in the scratch arena for
/// the walk only: no count of variables stands in the way of a shader
/// (terrain fs 1637's inlined noise octaves have hundreds of
/// temporaries), and the stack the guard takes does not grow with it.
pub(super) fn no_constant_local_array(sh: &Shader, pass: &'static str) -> R<()> {
    let n = sh.num_vars() as usize;
    let mut table: AVec<Info> = AVec::with_capacity(sh.arena, n).map_err(|_| MaliError::OutOfScratch)?;
    for _ in 0..n {
        table
            .push(sh.arena, Info { constant: true, found_read: false, block: BlockId::NONE })
            .map_err(|_| MaliError::OutOfScratch)?;
    }
    let got = constant_local_array(sh, pass, table.as_mut_slice());
    table.release(sh.arena);
    got
}

/// What the walk knows of one variable (`struct var_info`, :42-52).
#[derive(Clone, Copy)]
struct Info {
    constant: bool,
    found_read: bool,
    block: BlockId,
}

/// The walk of [`no_constant_local_array`] over a table of one entry per
/// variable of `sh`.
fn constant_local_array(sh: &Shader, pass: &'static str, info: &mut [Info]) -> R<()> {
    let mut blocks = 0usize;
    let mut b = sh.start_block();
    while !b.is_none() {
        blocks += 1;
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Deref(dr) => {
                    if dr.deref_type == DerefType::Var
                        && dr.modes == mode::FUNCTION_TEMP
                        && lower_vars_to_ssa::deref_instr_has_complex_use(sh, i)
                    {
                        info[dr.var.0 as usize].constant = false;
                    }
                }
                Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } => {
                    let d = sh.src_def(sh.instr_src(i, 0));
                    let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind else {
                        return refuse(pass, "an access through a non-deref");
                    };
                    if dr.modes != mode::FUNCTION_TEMP {
                        continue;
                    }
                    let v = &mut info[dr.var.0 as usize];
                    if !v.constant {
                        continue;
                    }
                    if op == NirIntrinsic::StoreDeref {
                        if v.block.is_none() {
                            v.block = b;
                        }
                        let value = sh.src_def(sh.instr_src(i, 1));
                        let is_const = matches!(sh.instr(sh.def_instr(value)).kind, Kind::LoadConst { .. });
                        if !is_const || v.found_read || b != v.block || deref_has_indirect(sh, d) {
                            v.constant = false;
                        }
                    } else {
                        /* in one block, the store block dominates the
                         * load's when there is one */
                        if v.block.is_none() {
                            v.constant = false;
                        }
                        v.found_read = true;
                    }
                }
                _ => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    for (k, v) in info.iter().enumerate() {
        let var = sh.var(VarId(k as u32));
        if var.mode != mode::FUNCTION_TEMP || var.ty.array == 0 || !v.constant {
            continue;
        }
        if !matches!(var.ty.base, BaseType::Float | BaseType::Int | BaseType::Uint) {
            continue;
        }
        if blocks > 1 {
            return refuse(pass, "a local array that may be constant, in a shader with control flow");
        }
        return refuse(pass, "a constant local array (it becomes a hidden uniform, issue #11939)");
    }
    Ok(())
}

/// `nir_deref_instr_has_indirect` (nir_deref.c): an array step of the
/// path with an index that is not a `load_const`.
fn deref_has_indirect(sh: &Shader, mut d: DefId) -> bool {
    while let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind {
        let i = sh.def_instr(d);
        match dr.deref_type {
            DerefType::Var => return false,
            DerefType::Array | DerefType::PtrAsArray => {
                let index = sh.src_def(sh.instr_src(i, 1));
                if !matches!(sh.instr(sh.def_instr(index)).kind, Kind::LoadConst { .. }) {
                    return true;
                }
            }
            DerefType::Cast => return true,
            _ => {}
        }
        d = sh.src_def(sh.instr_src(i, 0));
    }
    true
}

/// No deref left but of uniforms and IO (`gl_nir_lower_buffers` acts on
/// UBO and SSBO derefs).
pub(super) fn no_deref_left_but_uniform(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Deref(dr)
            if dr.modes & (mode::UNIFORM | mode::FUNCTION_TEMP | mode::SHADER_TEMP | mode::SYSTEM_VALUE) == 0 =>
        {
            refuse(pass, "a deref of a block or IO variable")
        }
        _ => Ok(()),
    })
}
