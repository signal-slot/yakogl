// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Red Hat
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_idiv.c (emit_udiv, emit_idiv, the pass)
// Upstream-Copyright: Copyright (C) 2015 Red Hat (nir_lower_idiv.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_idiv(shader, &lower_idiv_opts)` with bifrost's options
//! (`allow_fp16 = true`, bifrost_nir.c:1078-1081), which panfrost runs in
//! `bifrost_postprocess_nir` after `nir_lower_int64`: every integer
//! division or remainder of at most 32 bits that `nir_opt_idiv_const`
//! left (its divisor is no constant) becomes LLVM's reciprocal estimate
//! with two refinement steps.
//!
//! Ported: `emit_udiv` (:31-64, `udiv` and `umod`) and `emit_idiv`
//! (:67-94, `idiv`, `imod` and `irem`), built at the same cursor and in
//! the same order as Mesa's builder calls, with `nir_fp_exact` added to
//! the builder's float controls (:154). The `umul_high`s they make are
//! lowered later by `nir_lower_alu` ([`super::lower_alu`]). Refused by
//! name: a division narrower than 32 bits (`convert_instr_small`, :96-140,
//! is not ported; panfrost has no 16-bit integers, pan_screen.c:591
//! `caps->int16 = false`).
//!
//! The walk is `nir_shader_lower_instructions` (nir.c:2309-2380): the
//! replacement goes after the division, its uses move to it, the division
//! goes ([`Shader::instr_free_and_dce`]), and the walk goes on with the
//! first new instruction (none of which is a division).

use super::super::MaliError;
use super::nir_builder::{iadd_imm, mov_alu};
use super::opcodes::fp;
use super::{metadata, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, Shader};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_lower_idiv";

/// `nir_ssa_for_alu_src` (nir_builder.c:461-470): the source's def when
/// its swizzle is trivial, else `nir_mov_alu` of it.
fn ssa_for_alu_src(b: &mut Builder, alu: InstrId, n: u32) -> Result<DefId, MaliError> {
    let s = *b.sh.src(b.sh.instr_src(alu, n));
    let d = b.sh.src_def(b.sh.instr_src(alu, n));
    let comps = b.sh.ssa_alu_instr_src_components(alu, n) as u8;
    mov_alu(b, AluSrc { def: d, swizzle: s.swizzle }, comps)
}

/// `nir_<op>_imm` of a compare (nir_builder_opcodes_h.py:206-209): `op`
/// of `x` and a constant of `x`'s size.
fn cmp_imm(b: &mut Builder, op: NirOp, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let c = b.imm(bits, y)?;
    b.alu(op, &[x.into(), c.into()])
}

/// `emit_udiv` (nir_lower_idiv.c:31-64), ported from LLVM's
/// `AMDGPUTargetLowering::LowerUDIVREM`.
fn emit_udiv(b: &mut Builder, numer: DefId, denom: DefId, modulo: bool) -> Result<DefId, MaliError> {
    let f = b.alu(NirOp::U2f32, &[denom.into()])?;
    let rcp = b.alu(NirOp::Frcp, &[f.into()])?;
    /* nir_fmul_imm: the constant, then the fmul */
    let scale = b.imm_f32(4294966784.0)?;
    let scaled = b.alu(NirOp::Fmul, &[rcp.into(), scale.into()])?;
    let rcp = b.alu(NirOp::F2u32, &[scaled.into()])?;

    let neg_denom = b.alu(NirOp::Ineg, &[denom.into()])?;
    let neg_rcp_times_denom = b.alu(NirOp::Imul, &[rcp.into(), neg_denom.into()])?;
    let hi = b.alu(NirOp::UmulHigh, &[rcp.into(), neg_rcp_times_denom.into()])?;
    let rcp = b.alu(NirOp::Iadd, &[rcp.into(), hi.into()])?;

    /* Get initial estimate for quotient/remainder, then refine the
     * estimate in two iterations after */
    let mut quotient = b.alu(NirOp::UmulHigh, &[numer.into(), rcp.into()])?;
    let num_s_remainder = b.alu(NirOp::Imul, &[quotient.into(), denom.into()])?;
    let mut remainder = b.alu(NirOp::Isub, &[numer.into(), num_s_remainder.into()])?;

    /* First refinement step */
    let remainder_ge_den = b.alu(NirOp::Uge, &[remainder.into(), denom.into()])?;
    if !modulo {
        let q1 = iadd_imm(b, quotient, 1)?;
        quotient = b.alu(NirOp::Bcsel, &[remainder_ge_den.into(), q1.into(), quotient.into()])?;
    }
    let r1 = b.alu(NirOp::Isub, &[remainder.into(), denom.into()])?;
    remainder = b.alu(NirOp::Bcsel, &[remainder_ge_den.into(), r1.into(), remainder.into()])?;

    /* Second refinement step */
    let remainder_ge_den = b.alu(NirOp::Uge, &[remainder.into(), denom.into()])?;
    if modulo {
        let r1 = b.alu(NirOp::Isub, &[remainder.into(), denom.into()])?;
        b.alu(NirOp::Bcsel, &[remainder_ge_den.into(), r1.into(), remainder.into()])
    } else {
        let q1 = iadd_imm(b, quotient, 1)?;
        b.alu(NirOp::Bcsel, &[remainder_ge_den.into(), q1.into(), quotient.into()])
    }
}

/// `emit_idiv` (nir_lower_idiv.c:67-94), ported from LLVM's
/// `AMDGPUTargetLowering::LowerSDIVREM`.
fn emit_idiv(b: &mut Builder, numer: DefId, denom: DefId, op: NirOp) -> Result<DefId, MaliError> {
    let lhs = b.alu(NirOp::Iabs, &[numer.into()])?;
    let rhs = b.alu(NirOp::Iabs, &[denom.into()])?;

    if op == NirOp::Idiv {
        /* (numer < 0) ^ (denom < 0): the sign bit of the XOR */
        let x = b.alu(NirOp::Ixor, &[numer.into(), denom.into()])?;
        let d_sign = cmp_imm(b, NirOp::Ilt, x, 0)?;
        let res = emit_udiv(b, lhs, rhs, false)?;
        let neg = b.alu(NirOp::Ineg, &[res.into()])?;
        b.alu(NirOp::Bcsel, &[d_sign.into(), neg.into(), res.into()])
    } else {
        let lh_sign = cmp_imm(b, NirOp::Ilt, numer, 0)?;
        let rh_sign = cmp_imm(b, NirOp::Ilt, denom, 0)?;

        let res = emit_udiv(b, lhs, rhs, true)?;
        let neg = b.alu(NirOp::Ineg, &[res.into()])?;
        let mut res = b.alu(NirOp::Bcsel, &[lh_sign.into(), neg.into(), res.into()])?;
        if op == NirOp::Imod {
            let cond = cmp_imm(b, NirOp::Ieq, res, 0)?;
            let same = b.alu(NirOp::Ieq, &[lh_sign.into(), rh_sign.into()])?;
            let cond = b.alu(NirOp::Ior, &[same.into(), cond.into()])?;
            let sum = b.alu(NirOp::Iadd, &[res.into(), denom.into()])?;
            res = b.alu(NirOp::Bcsel, &[cond.into(), res.into(), sum.into()])?;
        }
        Ok(res)
    }
}

/// `inst_is_idiv` (nir_lower_idiv.c:160-181): a division or remainder of
/// at most 32 bits.
fn inst_is_idiv(sh: &Shader, i: InstrId) -> Option<NirOp> {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return None };
    if sh.def(sh.instr(i).def).bits > 32 {
        return None;
    }
    matches!(op, NirOp::Idiv | NirOp::Udiv | NirOp::Imod | NirOp::Umod | NirOp::Irem).then_some(op)
}

/// `lower_idiv` (nir_lower_idiv.c:142-158) at the cursor after `alu`.
fn lower(sh: &mut Shader, alu: InstrId, op: NirOp) -> R<DefId> {
    let mut b = Builder::at(sh, Cursor::AfterInstr(alu));
    let numer = ssa_for_alu_src(&mut b, alu, 0)?;
    let denom = ssa_for_alu_src(&mut b, alu, 1)?;
    b.fp_math_ctrl |= fp::EXACT;
    if b.sh.def(numer).bits < 32 {
        return Err(PassError::Refused {
            pass: PASS,
            shape: "an integer division narrower than 32 bits (convert_instr_small is not ported)",
        });
    }
    Ok(match op {
        NirOp::Udiv | NirOp::Umod => emit_udiv(&mut b, numer, denom, op == NirOp::Umod)?,
        _ => emit_idiv(&mut b, numer, denom, op)?,
    })
}

/// `nir_lower_idiv` (nir_lower_idiv.c:183-190): true when a division
/// was lowered.
pub fn lower_idiv(sh: &mut Shader) -> R<bool> {
    /* Every refusal before the first change. */
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            if inst_is_idiv(sh, i).is_some() && sh.def(sh.instr(i).def).bits < 32 {
                return Err(PassError::Refused {
                    pass: PASS,
                    shape: "an integer division narrower than 32 bits (convert_instr_small is not ported)",
                });
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let next_block = sh.block_cf_tree_next(block);
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let Some(op) = inst_is_idiv(sh, i) else {
                i = sh.instr_next(i);
                continue;
            };
            let new_def = lower(sh, i, op)?;
            let old = sh.instr(i).def;
            sh.def_rewrite_uses(old, new_def);
            /* The walk goes on with the first new instruction. */
            let next = sh.instr_next(i);
            sh.instr_free_and_dce(i);
            progress = true;
            i = next;
        }
        block = next_block;
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}
