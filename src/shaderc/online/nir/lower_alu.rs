// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2010 Intel Corporation
// SPDX-FileCopyrightText: 2018 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu.c (lower_alu_instr's mul_high case, the pass)
// Upstream-Copyright: Copyright (C) 2010 Intel Corporation and Copyright (C) 2018 Broadcom (nir_lower_alu.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_alu(shader)`, which panfrost runs in `bifrost_postprocess_nir`
//! after `nir_lower_flrp` (bifrost_nir.c:1084, "Lower [iu]mul_high").
//!
//! Of the cases of `lower_alu_instr` (nir_lower_alu.c:40-229) panfrost's
//! options (bifrost_compile.h:80-161) turn on only `lower_mul_high`: the
//! `bitfield_reverse`, `bit_count` and signed-zero `fmin`/`fmax` cases are
//! off and leave their operations as they are (the pipeline's guard of the
//! same name still refuses the bit operations the selection lacks). Ported:
//! a 32-bit `umul_high` or `imul_high` becomes the 16-bit halves of
//! Hacker's Delight, Figure 8-2 (:119-161), built before the instruction
//! in Mesa's order, and replaces it (`nir_def_replace`). Refused by name: a
//! multiply-high narrower than 32 bits (panfrost has no 16-bit integers,
//! pan_screen.c:591) and one of 64 bits (`nir_lower_int64` came first).
//!
//! The walk is `nir_shader_alu_pass` (nir_builder.h:201-225): every block
//! in order, the next instruction saved before the callback.

use super::super::MaliError;
use super::nir_builder::{instructions_pass, mov_alu};
use super::{metadata, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, Shader};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_lower_alu";

/// `nir_ssa_for_alu_src` (nir_builder.c:461-470): the source's def when
/// its swizzle is trivial, else `nir_mov_alu` of it.
fn ssa_for_alu_src(b: &mut Builder, alu: InstrId, n: u32) -> Result<DefId, MaliError> {
    let s = *b.sh.src(b.sh.instr_src(alu, n));
    let d = b.sh.src_def(b.sh.instr_src(alu, n));
    let comps = b.sh.ssa_alu_instr_src_components(alu, n) as u8;
    mov_alu(b, AluSrc { def: d, swizzle: s.swizzle }, comps)
}

/// `nir_shr` (nir_builder.h:1280-1283).
fn shr(b: &mut Builder, is_signed: bool, x: DefId, y: DefId) -> Result<DefId, MaliError> {
    let op = if is_signed { NirOp::Ishr } else { NirOp::Ushr };
    b.alu(op, &[x.into(), y.into()])
}

/// The `[iu]mul_high` case of `lower_alu_instr` (:119-161), 32 bits.
fn lower_mul_high(b: &mut Builder, alu: InstrId, is_signed: bool) -> R<DefId> {
    let src0 = ssa_for_alu_src(b, alu, 0)?;
    let src1 = ssa_for_alu_src(b, alu, 1)?;
    let bits = b.sh.def(src0).bits;
    if bits != 32 {
        return Err(PassError::Refused { pass: PASS, shape: "a multiply-high other than of 32 bits" });
    }
    let cshift = b.imm(32, (bits / 2) as u64)?;
    let cmask = b.imm(bits, (1u64 << (bits / 2)) - 1)?;

    let src0l = b.alu(NirOp::Iand, &[src0.into(), cmask.into()])?;
    let src1l = b.alu(NirOp::Iand, &[src1.into(), cmask.into()])?;
    let src0h = shr(b, is_signed, src0, cshift)?;
    let src1h = shr(b, is_signed, src1, cshift)?;

    let lo = b.alu(NirOp::Imul, &[src0l.into(), src1l.into()])?;
    let m1 = b.alu(NirOp::Imul, &[src0l.into(), src1h.into()])?;
    let m2 = b.alu(NirOp::Imul, &[src0h.into(), src1l.into()])?;
    let hi = b.alu(NirOp::Imul, &[src0h.into(), src1h.into()])?;

    let lo_hi = b.alu(NirOp::Ushr, &[lo.into(), cshift.into()])?;
    let t = b.alu(NirOp::Iadd, &[m2.into(), lo_hi.into()])?;
    let w1 = b.alu(NirOp::Iand, &[t.into(), cmask.into()])?;
    let w2 = shr(b, is_signed, t, cshift)?;
    let w1 = b.alu(NirOp::Iadd, &[m1.into(), w1.into()])?;
    let w1_hi = shr(b, is_signed, w1, cshift)?;
    let sum = b.alu(NirOp::Iadd, &[w1_hi.into(), w2.into()])?;
    Ok(b.alu(NirOp::Iadd, &[hi.into(), sum.into()])?)
}

/// `lower_alu_instr` (:40-229) with panfrost's options.
fn lower_alu_instr(sh: &mut Shader, alu: InstrId) -> R<bool> {
    let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(alu).kind else { return Ok(false) };
    if !matches!(op, NirOp::UmulHigh | NirOp::ImulHigh) {
        return Ok(false);
    }
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    b.fp_math_ctrl = fp_math_ctrl;
    let lowered = lower_mul_high(&mut b, alu, op == NirOp::ImulHigh)?;
    /* nir_def_replace */
    let def = sh.instr(alu).def;
    sh.def_rewrite_uses(def, lowered);
    sh.instr_remove(alu);
    Ok(true)
}

/// `nir_lower_alu` (:231-246): true when a multiply-high was lowered.
pub fn lower_alu(sh: &mut Shader) -> R<bool> {
    /* Every refusal before the first change. */
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            if let Kind::Alu { op: NirOp::UmulHigh | NirOp::ImulHigh, .. } = sh.instr(i).kind {
                if sh.def(sh.instr(i).def).bits != 32 {
                    return Err(PassError::Refused { pass: PASS, shape: "a multiply-high other than of 32 bits" });
                }
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    instructions_pass(sh, metadata::CONTROL_FLOW, &mut lower_alu_instr)
}
