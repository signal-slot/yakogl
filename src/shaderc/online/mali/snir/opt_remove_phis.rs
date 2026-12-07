// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_remove_phis.c
// Upstream-Copyright: Copyright (C) 2015 Connor Abbott (nir_opt_remove_phis.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_remove_phis`: a phi whose sources are all one value (undefs
//! and the phi itself aside) becomes that value.
//!
//! The GLSL linker runs it in `gl_nir_opts` (gl_nir_linker.c:79),
//! panfrost in `bi_optimize_loop` (bifrost_nir.c:268).

use super::super::{Defect, MaliError};
use super::opt_cse::instrs_equal;
use super::{metadata, BlockId, Builder, Cursor, DefId, InstrId, Kind, PassError, Shader};

type R<T> = Result<T, PassError>;

/// `phi_srcs_equal` (:31-60): one def, or two ALU or constant
/// instructions `nir_instrs_equal` finds equal with one `fp_math_ctrl`.
fn phi_srcs_equal(sh: &Shader, a: DefId, b: DefId) -> bool {
    if a == b {
        return true;
    }
    let (ai, bi) = (sh.def_instr(a), sh.def_instr(b));
    match (sh.instr(ai).kind, sh.instr(bi).kind) {
        (Kind::Alu { fp_math_ctrl: fa, .. }, Kind::Alu { fp_math_ctrl: fb, .. }) => {
            instrs_equal(sh, ai, bi) && fa == fb
        }
        (Kind::LoadConst { .. }, Kind::LoadConst { .. }) => instrs_equal(sh, ai, bi),
        _ => false,
    }
}

/// `can_rematerialize_phi_src` (:68-78): a constant, or an ALU
/// instruction whose sources all dominate `imm_dom`.
fn can_rematerialize_phi_src(sh: &Shader, imm_dom: BlockId, d: DefId) -> bool {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::Alu { .. } => {
            sh.instr_srcs(i).all(|s| sh.block_dominates(sh.instr(sh.def_instr(sh.src_def(s))).block, imm_dom))
        }
        Kind::LoadConst { .. } => true,
        _ => false,
    }
}

/// `nir_instr_clone` of an ALU or constant instruction (nir_clone.c):
/// the same operation, flags, sources and swizzles, or the same values.
fn clone_alu_or_const(sh: &mut Shader, i: InstrId) -> Result<InstrId, MaliError> {
    let d = sh.instr(i).def;
    let (comps, bits) = (sh.def(d).comps, sh.def(d).bits);
    match sh.instr(i).kind {
        Kind::Alu { op, fp_math_ctrl, nsw, nuw } => {
            let mut srcs = [super::AluSrc { def: DefId::NONE, swizzle: [0; 16] }; 16];
            let n = sh.instr_num_srcs(i) as usize;
            for (k, s) in sh.instr_srcs(i).enumerate() {
                srcs[k] = super::AluSrc { def: sh.src_def(s), swizzle: sh.src(s).swizzle };
            }
            let c = sh.alu_create(op, &srcs[..n], comps, bits)?;
            sh.instr_mut(c).kind = Kind::Alu { op, fp_math_ctrl, nsw, nuw };
            Ok(c)
        }
        Kind::LoadConst { .. } => {
            let mut v = [0u64; 16];
            let vals = sh.const_values(i);
            v[..vals.len()].copy_from_slice(vals);
            let n = vals.len();
            sh.load_const_create(bits, &v[..n])
        }
        _ => Err(MaliError::Defect(Defect::IrIndex)),
    }
}

/// `remove_phis_instr` (:94-177).
fn remove_phis_instr(sh: &mut Shader, phi: InstrId) -> R<bool> {
    let block = sh.instr(phi).block;
    /* Skip unreachable phis, they should be removed by nir_opt_dead_cf. */
    if sh.block_is_unreachable(block) {
        return Ok(false);
    }
    let phi_def = sh.instr(phi).def;
    let imm_dom = sh.block(block).idom;
    let mut def = DefId::NONE;
    let mut needs_remat = false;
    let mut nested_phi = InstrId::NONE;
    let srcs: [Option<(DefId, BlockId)>; 64] = {
        let mut a = [None; 64];
        if sh.instr_num_srcs(phi) as usize > a.len() {
            return Err(PassError::Refused { pass: "nir_opt_remove_phis", shape: "a phi of more than 64 sources" });
        }
        for (k, s) in sh.instr_srcs(phi).enumerate() {
            a[k] = Some((sh.src_def(s), sh.src(s).pred));
        }
        a
    };
    for &(d, pred) in srcs.iter().flatten() {
        if d == phi_def {
            continue;
        }
        let di = sh.def_instr(d);
        if matches!(sh.instr(di).kind, Kind::Undef) {
            continue;
        }
        /* a source from a loop back-edge that is itself a phi */
        if sh.block(pred).index > sh.block(block).index && matches!(sh.instr(di).kind, Kind::Phi) {
            if !nested_phi.is_none() {
                return Ok(false);
            }
            nested_phi = di;
            continue;
        }
        if def.is_none() {
            def = d;
            if !sh.block_dominates(sh.instr(di).block, imm_dom) {
                if !can_rematerialize_phi_src(sh, imm_dom, def) {
                    return Ok(false);
                }
                needs_remat = true;
            }
        } else if !phi_srcs_equal(sh, d, def) {
            return Ok(false);
        }
    }
    if !nested_phi.is_none() {
        if def.is_none() {
            return Ok(false);
        }
        for s in sh.instr_srcs(nested_phi) {
            let d = sh.src_def(s);
            if d != phi_def && !phi_srcs_equal(sh, d, def) {
                return Ok(false);
            }
        }
    }
    if def.is_none() {
        /* no source but undefs: an undef (nir_undef inserts at the top of
         * the impl whatever the cursor) */
        let (comps, bits) = (sh.def(phi_def).comps, sh.def(phi_def).bits);
        let at = Cursor::BeforeBlock(block);
        def = Builder::at(sh, at).undef(comps, bits)?;
    } else if needs_remat {
        /* nir_after_block_before_jump(block->imm_dom) */
        let last = sh.block_last_instr(imm_dom);
        let at = if !last.is_none() && matches!(sh.instr(last).kind, Kind::Jump { .. }) {
            Cursor::BeforeInstr(last)
        } else {
            Cursor::AfterBlock(imm_dom)
        };
        let remat = clone_alu_or_const(sh, sh.def_instr(def))?;
        sh.instr_insert(at, remat)?;
        def = sh.instr(remat).def;
    }
    /* nir_def_replace */
    sh.def_rewrite_uses(phi_def, def);
    sh.instr_remove(phi);
    Ok(true)
}

/// `nir_opt_remove_phis` (:179-187): every phi of every block, in order
/// (`nir_shader_phi_pass`), with the dominance computed first.
pub fn opt_remove_phis(sh: &mut Shader) -> R<bool> {
    sh.calc_dominance();
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_block = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() && matches!(sh.instr(i).kind, Kind::Phi) {
            let next = sh.instr_next(i);
            progress |= remove_phis_instr(sh, i)?;
            i = next;
        }
        b = next_block;
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

/// `nir_remove_single_src_phis_block` (:189-211): in a block of at most
/// one predecessor, each phi becomes its source (an undef without one).
pub fn remove_single_src_phis_block(sh: &mut Shader, block: BlockId) -> R<bool> {
    let mut progress = false;
    let mut phi = sh.block_first_instr(block);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let next = sh.instr_next(phi);
        let pdef = sh.instr(phi).def;
        let def = match sh.instr_srcs(phi).next() {
            Some(s) => sh.src_def(s),
            None => {
                let (comps, bits) = (sh.def(pdef).comps, sh.def(pdef).bits);
                Builder::at(sh, Cursor::BeforeBlock(block)).undef(comps, bits)?
            }
        };
        sh.def_rewrite_uses(pdef, def);
        sh.instr_remove(phi);
        progress = true;
        phi = next;
    }
    Ok(progress)
}
