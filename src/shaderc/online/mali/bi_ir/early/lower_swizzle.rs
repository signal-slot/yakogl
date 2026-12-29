// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_lower_swizzle.c
//    (lower_swizzle, bi_instr_replicates, bi_lower_swizzle; the Bifrost path)
// Upstream-Copyright: Copyright (C) 2020 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_lower_swizzle` below arch 9: a source swizzle the op cannot encode
//! ([`super::op_supports_swizzle`]) is applied to a constant, dropped for a
//! 16-bit scalar, or moved into a `SWZ.v4i8` before the instruction; an
//! `FCLAMP.v2f16`'s swizzle moves after it into a `SWZ.v2i16`. Then the
//! `SWZ.v2i16` of a value that replicates its halves becomes a `MOV`, and
//! every destination's swizzle (a 16-bit scalar's `h00` from selection)
//! goes back to the identity.

use alloc::vec::Vec;

use super::build::new;
use super::{apply_swizzle, is_value_equiv, op_supports_swizzle, replace_index, replicates_16, BitSet, Ctx, NULL};
use crate::{opc, IndexType, Instr, MessageType, Size, Swizzle};

/// `lower_swizzle` of source `src` of the instruction at `k` of block
/// `b`; returns how many instructions it put before it and after it.
fn lower_one(ctx: &mut Ctx, ins: &mut Instr, src: usize, before: &mut Vec<Instr>, after: &mut Vec<Instr>) {
    if ins.op == opc::FCLAMP_V2F16 {
        let dest = ins.dest[0];
        let tmp = ctx.temp();
        let swizzled_src = replace_index(ins.src[0], tmp);
        ins.src[0].swizzle = Swizzle::H01;
        ins.dest[0] = tmp;
        after.push(new(opc::SWZ_V2I16, &[dest], &[swizzled_src]));
        return;
    }
    if op_supports_swizzle(ins.op, src, ins.src[src].swizzle) {
        return;
    }
    if ins.src[src].ty == IndexType::Constant {
        ins.src[src].value = apply_swizzle(ins.src[src].value, ins.src[src].swizzle);
        ins.src[src].swizzle = Swizzle::H01;
        return;
    }
    if ins.dest[0].swizzle == Swizzle::H00 && ins.src[src].swizzle == Swizzle::H00 {
        ins.src[src].swizzle = Swizzle::H01;
        return;
    }
    let orig = ins.src[src];
    let mut stripped = replace_index(NULL, orig);
    stripped.swizzle = orig.swizzle;
    let swz = ctx.temp();
    before.push(new(opc::SWZ_V4I8, &[swz], &[stripped]));
    super::replace_src(ins, src, swz);
    ins.src[src].swizzle = Swizzle::H01;
}

/// `bi_instr_replicates`.
fn instr_replicates(i: &Instr, replicates: &BitSet) -> bool {
    match i.op {
        opc::MKVEC_V2I16 | opc::V2F32_TO_V2F16 => return is_value_equiv(i.src[0], i.src[1]),
        opc::FRCP_F16 | opc::FRSQ_F16 => return false,
        opc::VN_ASST1_F16 | opc::FPCLASS_F16 | opc::FPOW_SC_DET_F16 => return false,
        _ => {}
    }
    if i.info().message != MessageType::None {
        return false;
    }
    if i.info().size != Size::S16 {
        return false;
    }
    i.src.iter().all(|s| {
        s.is_null()
            || replicates_16(s.swizzle)
            || (s.is_ssa() && replicates.get(s.value))
            || (s.ty == IndexType::Constant && (s.value & 0xFFFF) == (s.value >> 16))
    })
}

/// `bi_lower_swizzle`.
pub fn lower_swizzle(ctx: &mut Ctx) {
    for b in 0..ctx.shader.blocks.len() {
        let old = core::mem::take(&mut ctx.shader.blocks[b].instrs);
        let mut out = Vec::with_capacity(old.len());
        for mut ins in old {
            let (mut before, mut after) = (Vec::new(), Vec::new());
            if !matches!(ins.op, opc::MKVEC_V2I16 | opc::MKVEC_V4I8 | opc::SWZ_V2I16 | opc::SWZ_V4I8) {
                for s in 0..ins.src.len() {
                    if ins.src[s].is_null() || ins.src[s].swizzle == Swizzle::H01 {
                        continue;
                    }
                    let mut a = Vec::new();
                    lower_one(ctx, &mut ins, s, &mut before, &mut a);
                    /* each insertion after the instruction goes right after it */
                    a.append(&mut after);
                    after = a;
                }
            }
            out.append(&mut before);
            out.push(ins);
            out.append(&mut after);
        }
        ctx.shader.blocks[b].instrs = out;
    }
    let mut replicates = BitSet::new(ctx.shader.ssa_alloc);
    for blk in ctx.shader.blocks.iter_mut() {
        for ins in blk.instrs.iter_mut() {
            if !ins.dest.is_empty() && instr_replicates(ins, &replicates) {
                replicates.set(ins.dest[0].value);
            }
            if ins.op == opc::SWZ_V2I16 && ins.src[0].is_ssa() && replicates.get(ins.src[0].value) {
                super::set_opcode(ins, opc::MOV_I32);
                ins.src[0].swizzle = Swizzle::H01;
            }
            if !ins.dest.is_empty() {
                ins.dest[0].swizzle = Swizzle::H01;
            }
        }
    }
}
