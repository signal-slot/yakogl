// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_mod_props.c
//    (bi_would_impact_abs, bi_takes_fabs, bi_takes_fneg, bi_is_fabsneg,
//    bi_compose_swizzle_16, bi_compose_float_index, bi_fuse_discard_fcmp,
//    bi_small_int_patterns, bi_fuse_small_int_to_f32, bi_opt_mod_prop_forward,
//    bi_takes_clamp, bi_is_fclamp, bi_optimizer_clamp, bi_sized_mux_op,
//    bi_is_fixed_mux, bi_takes_int_result_type, bi_takes_float_result_type,
//    bi_optimizer_result_type, bi_is_var_tex, bi_optimizer_var_tex,
//    bi_opt_mod_prop_backward, bi_lower_opt_instruction_helper,
//    bi_lower_opt_instructions)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h (bi_record_use)
// Upstream-Copyright: Copyright (C) 2021 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Modifier propagation: forwards (an `FABSNEG`'s abs and neg into its
//! readers, an `FCMP` into the `DISCARD.b32` that reads it, a small integer
//! widening into the float conversion that reads it), backwards (a lone
//! reader's `FCLAMP` into the instruction, a lone `MUX` of 0 and 1 into the
//! compare as its result type, a `TEXS_2D` of an `LD_VAR_IMM` into a
//! `VAR_TEX`), and the lowering of the pseudo ops it leaves
//! (`bi_lower_opt_instructions`: `FABSNEG`, `FCLAMP` and `DISCARD.b32`).
//!
//! The backward pass removes a reader after the instruction it visits and
//! may add a `VAR_TEX` after it; neither is visited again in Mesa's
//! reverse walk, so a removal here is a mark and an addition waits for the
//! end of the walk, which keeps every [`Pos`] the walk holds valid.

use alloc::vec::Vec;

use super::build::{new, with};
use super::{
    half, is_value_equiv, is_word_equiv, md, opt, predecessor_index, set_md, set_opcode, ssa_srcs, BitSet, Ctx, Pos,
};
use crate::{modifier, opc, Index, Instr, Size, Swizzle};

fn would_impact_abs(arch: u32, i: &Instr, repl: Index, s: usize) -> bool {
    arch <= 8 && i.src[1 - s].abs && is_word_equiv(i.src[1 - s], repl)
}

fn takes_fabs(arch: u32, i: &Instr, repl: Index, s: usize) -> bool {
    match i.op {
        opc::FCMP_V2F16 | opc::FMAX_V2F16 | opc::FMIN_V2F16 => !would_impact_abs(arch, i, repl, s),
        opc::FADD_V2F16 => !(md(i, modifier::CLAMP) != 0 && would_impact_abs(arch, i, repl, s)),
        opc::V2F32_TO_V2F16 | opc::FLOG_TABLE_F32 => false,
        _ => i.info().abs & (1 << s) != 0,
    }
}

fn takes_fneg(arch: u32, i: &Instr, s: usize) -> bool {
    match i.op {
        opc::CUBE_SSEL | opc::CUBE_TSEL | opc::CUBEFACE => arch >= 9,
        opc::FREXPE_F32 | opc::FREXPE_V2F16 | opc::FLOG_TABLE_F32 => false,
        _ => i.info().neg & (1 << s) != 0,
    }
}

fn is_fabsneg(op: u16, size: Size) -> bool {
    (size == Size::S32 && op == opc::FABSNEG_F32) || (size == Size::S16 && op == opc::FABSNEG_V2F16)
}

/// `bi_compose_swizzle_16`.
pub fn compose_swizzle_16(a: Swizzle, b: Swizzle) -> Swizzle {
    assert!((a as u8) <= Swizzle::H11 as u8 && (b as u8) <= Swizzle::H11 as u8);
    let (a, b) = (a as u8, b as u8);
    let (al, ar) = (a & 2 != 0, a & 1 != 0);
    let (bl, br) = (b & 2 != 0, b & 1 != 0);
    let x = if al { br } else { bl };
    let y = if ar { br } else { bl };
    super::swizzle_of((x as u8) << 1 | y as u8)
}

fn compose_float_index(old: Index, mut repl: Index) -> Index {
    repl.neg = old.neg ^ (repl.neg && !old.abs);
    repl.abs |= old.abs;
    repl.swizzle = compose_swizzle_16(old.swizzle, repl.swizzle);
    repl
}

/// `bi_fuse_discard_fcmp`: the `DISCARD.f32` to put in place of `i`.
fn fuse_discard_fcmp(arch: u32, i: &Instr, m: Option<&Instr>) -> Option<Instr> {
    let m = m?;
    if i.op != opc::DISCARD_B32 {
        return None;
    }
    if m.op != opc::FCMP_F32 && m.op != opc::FCMP_V2F16 {
        return None;
    }
    let cmpf = md(m, modifier::CMPF);
    if cmpf >= opt(modifier::CMPF, "gtlt") {
        return None;
    }
    let absneg = m.src[0].neg || m.src[0].abs || m.src[1].neg || m.src[1].abs;
    if arch <= 8 && absneg {
        return None;
    }
    let r = i.src[0].swizzle;
    let mut d = new(opc::DISCARD_F32, &[], &[m.src[0], m.src[1]]);
    set_md(&mut d, modifier::CMPF, cmpf);
    if m.op == opc::FCMP_V2F16 {
        d.src[0].swizzle = compose_swizzle_16(r, d.src[0].swizzle);
        d.src[1].swizzle = compose_swizzle_16(r, d.src[1].swizzle);
    }
    Some(d)
}

/// `bi_small_int_patterns`: (inner, outer, small replacement).
const SMALL_INT: [(u16, u16, u16); 6] = [
    (opc::S8_TO_S32, opc::S32_TO_F32, opc::S8_TO_F32),
    (opc::U8_TO_U32, opc::U32_TO_F32, opc::U8_TO_F32),
    (opc::U8_TO_U32, opc::S32_TO_F32, opc::U8_TO_F32),
    (opc::S16_TO_S32, opc::S32_TO_F32, opc::S16_TO_F32),
    (opc::U16_TO_U32, opc::U32_TO_F32, opc::U16_TO_F32),
    (opc::U16_TO_U32, opc::S32_TO_F32, opc::U16_TO_F32),
];

fn fuse_small_int_to_f32(i: &mut Instr, m: &Instr) {
    for &(inner, outer, small) in &SMALL_INT {
        if i.op != outer || m.op != inner {
            continue;
        }
        i.src[0] = m.src[0];
        set_md(i, modifier::ROUND, 0);
        set_opcode(i, small);
    }
}

/// `bi_opt_mod_prop_forward`.
pub fn opt_mod_prop_forward(ctx: &mut Ctx) {
    let arch = ctx.arch();
    let mut lut: Vec<Option<Instr>> = alloc::vec![None; ctx.shader.ssa_alloc as usize];
    for blk in ctx.shader.blocks.iter_mut() {
        let old = core::mem::take(&mut blk.instrs);
        let mut out = Vec::with_capacity(old.len());
        for mut i in old {
            if i.op == opc::DISCARD_B32 {
                if i.src[0].is_ssa() {
                    if let Some(d) = fuse_discard_fcmp(arch, &i, lut[i.src[0].value as usize].as_ref()) {
                        out.push(d);
                        continue;
                    }
                }
                out.push(i);
                continue;
            }
            for s in ssa_srcs(&i.clone()) {
                let Some(m) = lut[i.src[s].value as usize].clone() else { continue };
                let size = i.info().size;
                fuse_small_int_to_f32(&mut i, &m);
                if is_fabsneg(m.op, size) {
                    if m.src[0].abs && !takes_fabs(arch, &i, m.src[0], s) {
                        continue;
                    }
                    if m.src[0].neg && !takes_fneg(arch, &i, s) {
                        continue;
                    }
                    i.src[s] = compose_float_index(i.src[s], m.src[0]);
                }
            }
            for d in &i.dest {
                if let Some(l) = lut.get_mut(d.value as usize) {
                    *l = Some(i.clone());
                }
            }
            out.push(i);
        }
        blk.instrs = out;
    }
}

fn takes_clamp(i: &Instr) -> bool {
    match i.op {
        opc::FMA_RSCALE_F32 | opc::FMA_RSCALE_V2F16 | opc::FADD_RSCALE_F32 => false,
        opc::FADD_V2F16 => !(i.src[0].abs && i.src[1].abs && is_word_equiv(i.src[0], i.src[1])),
        _ => i.info().clamp,
    }
}

fn is_fclamp(op: u16, size: Size) -> bool {
    (size == Size::S32 && op == opc::FCLAMP_F32) || (size == Size::S16 && op == opc::FCLAMP_V2F16)
}

fn optimizer_clamp(i: &mut Instr, u: &Instr) -> bool {
    if !is_fclamp(u.op, i.info().size) {
        return false;
    }
    if !takes_clamp(i) {
        return false;
    }
    let c = md(i, modifier::CLAMP) | md(u, modifier::CLAMP);
    set_md(i, modifier::CLAMP, c);
    i.dest[0] = u.dest[0];
    true
}

fn sized_mux_op(size: u32) -> u16 {
    match size {
        8 => opc::MUX_V4I8,
        16 => opc::MUX_V2I16,
        _ => opc::MUX_I32,
    }
}

fn is_fixed_mux(i: &Instr, size: u32, v1: Index) -> bool {
    i.op == sized_mux_op(size) && is_value_equiv(i.src[0], super::zero()) && is_value_equiv(i.src[1], v1)
}

fn takes_int_result_type(op: u16) -> bool {
    matches!(
        op,
        opc::ICMP_I32
            | opc::ICMP_S32
            | opc::ICMP_U32
            | opc::ICMP_V2I16
            | opc::ICMP_V2S16
            | opc::ICMP_V2U16
            | opc::ICMP_V4I8
            | opc::ICMP_V4S8
            | opc::ICMP_V4U8
            | opc::FCMP_F32
            | opc::FCMP_V2F16
    )
}

fn optimizer_result_type(i: &mut Instr, mux: &Instr) -> bool {
    if i.info().size != mux.info().size {
        return false;
    }
    let rt = if is_fixed_mux(mux, 32, Index::imm(1.0f32.to_bits())) || is_fixed_mux(mux, 16, super::imm_u16(0x3C00)) {
        if !(i.op == opc::FCMP_F32 || i.op == opc::FCMP_V2F16) {
            return false;
        }
        "f1"
    } else if is_fixed_mux(mux, 32, Index::imm(1))
        || is_fixed_mux(mux, 16, super::imm_u16(1))
        || is_fixed_mux(mux, 8, super::imm_u8(1))
    {
        if !takes_int_result_type(i.op) {
            return false;
        }
        "i1"
    } else {
        return false;
    };
    let swizzle = mux.src[2].swizzle;
    if swizzle != Swizzle::H01 {
        if i.info().size != Size::S16 {
            return false;
        }
        if swizzle as u8 > Swizzle::H11 as u8 {
            return false;
        }
        i.src[0].swizzle = compose_swizzle_16(swizzle, i.src[0].swizzle);
        i.src[1].swizzle = compose_swizzle_16(swizzle, i.src[1].swizzle);
    }
    set_md(i, modifier::RESULT_TYPE, opt(modifier::RESULT_TYPE, rt));
    i.dest[0] = mux.dest[0];
    true
}

fn is_var_tex(var: &Instr, tex: &Instr) -> bool {
    let sample = md(var, modifier::SAMPLE);
    let update = md(var, modifier::UPDATE);
    var.op == opc::LD_VAR_IMM
        && (tex.op == opc::TEXS_2D_F16 || tex.op == opc::TEXS_2D_F32)
        && md(var, modifier::REGISTER_FORMAT) == opt(modifier::REGISTER_FORMAT, "f32")
        && ((sample == opt(modifier::SAMPLE, "center") && update == opt(modifier::UPDATE, "store"))
            || (sample == opt(modifier::SAMPLE, "none") && update == opt(modifier::UPDATE, "retrieve")))
        && tex.imm("texture_index") == tex.imm("sampler_index")
        && tex.imm("texture_index") < 4
        && var.imm("index") < 8
}

fn optimizer_var_tex(var: &Instr, tex: &Instr) -> Option<Instr> {
    if !is_var_tex(var, tex) {
        return None;
    }
    let mut i = new(opc::VAR_TEX_F32, &[tex.dest[0]], &[]);
    set_md(&mut i, modifier::LOD_MODE, md(tex, modifier::LOD_MODE));
    set_md(&mut i, modifier::SAMPLE, md(var, modifier::SAMPLE));
    set_md(&mut i, modifier::UPDATE, md(var, modifier::UPDATE));
    let k = i.info().imm_slot("texture_index").unwrap();
    i.imms[k] = tex.imm("texture_index");
    let k = i.info().imm_slot("varying_index").unwrap();
    i.imms[k] = var.imm("index");
    set_md(&mut i, modifier::SKIP, md(tex, modifier::SKIP));
    if tex.op == opc::TEXS_2D_F16 {
        set_opcode(&mut i, opc::VAR_TEX_F16);
    }
    Some(i)
}

fn record_use(uses: &mut [Option<Pos>], multiple: &mut BitSet, v: u32, at: Pos) {
    match uses[v as usize] {
        Some(u) if u != at => multiple.set(v),
        _ => uses[v as usize] = Some(at),
    }
}

/// `bi_opt_mod_prop_backward`.
pub fn opt_mod_prop_backward(ctx: &mut Ctx) {
    let n = ctx.shader.ssa_alloc as usize;
    let mut uses: Vec<Option<Pos>> = alloc::vec![None; n];
    let mut multiple = BitSet::new(ctx.shader.ssa_alloc);
    let nb = ctx.shader.blocks.len();
    let mut removed: Vec<Vec<bool>> = ctx.shader.blocks.iter().map(|b| alloc::vec![false; b.instrs.len()]).collect();
    let mut added: Vec<(Pos, Instr)> = Vec::new();
    for b in (0..nb).rev() {
        for succ in ctx.shader.blocks[b].successors.iter().flatten() {
            let succ = *succ as usize;
            let s = predecessor_index(&ctx.shader, succ, b);
            for (k, phi) in ctx.shader.blocks[succ].instrs.iter().enumerate() {
                if phi.op != opc::PHI {
                    break;
                }
                if phi.src[s].is_ssa() {
                    record_use(&mut uses, &mut multiple, phi.src[s].value, Pos { block: succ, ins: k });
                }
            }
        }
        for k in (0..ctx.shader.blocks[b].instrs.len()).rev() {
            if removed[b][k] {
                continue;
            }
            let at = Pos { block: b, ins: k };
            let i = &ctx.shader.blocks[b].instrs[k];
            if i.op == opc::PHI {
                continue;
            }
            for s in ssa_srcs(i) {
                record_use(&mut uses, &mut multiple, i.src[s].value, at);
            }
            if i.dest.len() != 1 {
                continue;
            }
            let v = i.dest[0].value;
            let Some(Some(u)) = uses.get(v as usize).copied() else { continue };
            if multiple.get(v) {
                continue;
            }
            let use_i = ctx.shader.blocks[u.block].instrs[u.ins].clone();
            let mut i = ctx.shader.blocks[b].instrs[k].clone();
            let mut propagated = optimizer_clamp(&mut i, &use_i) || optimizer_result_type(&mut i, &use_i);
            let mut use_at = u;
            if !propagated && i.op == opc::LD_VAR_IMM && use_i.op == opc::SPLIT_I32 {
                let w = use_i.dest[0].value;
                let Some(Some(t)) = uses.get(w as usize).copied() else { continue };
                if multiple.get(w) {
                    continue;
                }
                use_at = t;
                let tex = ctx.shader.blocks[t.block].instrs[t.ins].clone();
                if let Some(vt) = optimizer_var_tex(&i, &tex) {
                    added.push((at, vt));
                    propagated = true;
                }
            }
            ctx.shader.blocks[b].instrs[k] = i;
            if propagated {
                removed[use_at.block][use_at.ins] = true;
            }
        }
    }
    for (b, blk) in ctx.shader.blocks.iter_mut().enumerate() {
        let old = core::mem::take(&mut blk.instrs);
        for (k, i) in old.into_iter().enumerate() {
            if !removed[b][k] {
                blk.instrs.push(i);
            }
            /* a VAR_TEX added after its LD_VAR_IMM, which stays */
            for (p, a) in added.iter() {
                if p.block == b && p.ins == k {
                    blk.instrs.push(a.clone());
                }
            }
        }
    }
}

/// `bi_lower_opt_instruction_helper`: the replacement of a pseudo op.
fn lower_opt(i: &Instr) -> Option<Instr> {
    match i.op {
        opc::FABSNEG_F32 | opc::FCLAMP_F32 => {
            let mut r = new(opc::FADD_F32, &[i.dest[0]], &[i.src[0], super::negzero()]);
            set_md(&mut r, modifier::CLAMP, md(i, modifier::CLAMP));
            Some(r)
        }
        opc::FABSNEG_V2F16 | opc::FCLAMP_V2F16 => {
            let mut r = new(opc::FADD_V2F16, &[i.dest[0]], &[i.src[0], super::negzero()]);
            set_md(&mut r, modifier::CLAMP, md(i, modifier::CLAMP));
            Some(r)
        }
        opc::DISCARD_B32 => {
            let mut src1 = super::zero();
            if i.src[0].swizzle != Swizzle::H01 {
                src1 = half(src1, false);
            }
            Some(with(new(opc::DISCARD_F32, &[], &[i.src[0], src1]), &[(modifier::CMPF, "ne")]))
        }
        _ => None,
    }
}

/// `bi_lower_opt_instructions`.
pub fn lower_opt_instructions(ctx: &mut Ctx) {
    for blk in ctx.shader.blocks.iter_mut() {
        for i in blk.instrs.iter_mut() {
            if let Some(r) = lower_opt(i) {
                *i = r;
            }
        }
    }
}
