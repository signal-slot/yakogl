// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2025 Valve Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_lower_mkvec_swz.c
//    (bi_i8_pair_as_i16, compact_i8_constants, build_swz_v2i16_to,
//    build_mkvec_v4i8_to, lower_mkvec_v4i8, lower_swz_v4i8, lower_mkvec_v2i16,
//    lower_swz_v2i16, bi_lower_mkvec_swz; the Bifrost path)
// Upstream-Copyright: Copyright (C) 2025 Valve Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_lower_mkvec_swz` below arch 9: each `MKVEC.v2i16`, `MKVEC.v4i8`,
//! `SWZ.v2i16` and `SWZ.v4i8` becomes the cheapest Bifrost instruction for
//! the bytes it builds (`MOV`, `SWZ`, `U8_TO_U32`, `U16_TO_U32`,
//! `V2U8_TO_V2U16`, `MKVEC`); an `MKVEC.v2i16` with no cheaper form stays.

use alloc::vec::Vec;

use super::build::new;
use super::{
    apply_swizzle, byte, from_byte_channels, from_half, imm_u16, is_word_equiv, is_zero, op_supports_swizzle,
    swizzle_of, to_byte_channels, Ctx, NULL,
};
use crate::{opc, Index, IndexType, Instr, Swizzle};

fn b0(s: Swizzle) -> u8 {
    (s as u8).wrapping_sub(Swizzle::B0000 as u8)
}

fn i8_pair_as_i16(lo: Index, hi: Index) -> Index {
    if lo.ty == IndexType::Constant && hi.ty == IndexType::Constant {
        let l = apply_swizzle(lo.value, lo.swizzle) & 0xff;
        let h = apply_swizzle(hi.value, hi.swizzle) & 0xff;
        return imm_u16((l | (h << 8)) as u16);
    }
    if !is_word_equiv(lo, hi) {
        return NULL;
    }
    let (lb, hb) = (b0(lo.swizzle), b0(hi.swizzle));
    if lb & 1 == 0 && hb == lb + 1 {
        let mut i16 = lo;
        i16.swizzle = if lb == 0 { Swizzle::H00 } else { Swizzle::H11 };
        return i16;
    }
    NULL
}

fn compact_i8_constants(src: &mut [Index; 4]) {
    let mut values: Vec<u8> = Vec::new();
    for s in src.iter_mut() {
        if s.ty != IndexType::Constant {
            continue;
        }
        if s.value == 0 {
            s.swizzle = Swizzle::B0000;
            continue;
        }
        s.value = apply_swizzle(s.value, s.swizzle) & 0xff;
        if !values.contains(&(s.value as u8)) {
            values.push(s.value as u8);
        }
    }
    if values.is_empty() {
        return;
    }
    for s in src.iter_mut() {
        if s.ty != IndexType::Constant || s.value == 0 {
            continue;
        }
        let v = values.iter().position(|&x| x as u32 == s.value).unwrap();
        let lo = values.get(v & !1).copied().unwrap_or(0) as u32;
        let hi = values.get(v | 1).copied().unwrap_or(0) as u32;
        *s = Index::imm(lo | (hi << 16));
        s.swizzle = if v & 1 != 0 { Swizzle::B2222 } else { Swizzle::B0000 };
    }
}

fn build_swz_v2i16(dst: Index, src: Index) -> Instr {
    if src.swizzle == Swizzle::H01 {
        new(opc::MOV_I32, &[dst], &[src])
    } else {
        new(opc::SWZ_V2I16, &[dst], &[src])
    }
}

/// `build_mkvec_v4i8_to`: the instructions, the last writing `dst`.
fn build_mkvec_v4i8(ctx: &mut Ctx, dst: Index, src: [Index; 4], out: &mut Vec<Instr>) {
    let bytes: [u8; 4] = [b0(src[0].swizzle), b0(src[1].swizzle), b0(src[2].swizzle), b0(src[3].swizzle)];
    if src.iter().all(|s| s.ty == IndexType::Constant) {
        let mut v32 = 0u32;
        for (i, s) in src.iter().enumerate() {
            v32 |= (apply_swizzle(s.value, s.swizzle) & 0xff) << (i * 8);
        }
        out.push(new(opc::MOV_I32, &[dst], &[Index::imm(v32)]));
        return;
    }
    if is_zero(src[1]) && is_zero(src[2]) && is_zero(src[3]) {
        out.push(new(opc::U8_TO_U32, &[dst], &[src[0]]));
        return;
    }
    if is_word_equiv(src[0], src[2]) && is_zero(src[1]) && is_zero(src[3]) {
        let s = from_byte_channels([bytes[0], bytes[0], bytes[2], bytes[2]]).expect("V2U8_TO_V2U16 swizzle");
        let mut v = src[0];
        v.swizzle = s;
        out.push(new(opc::V2U8_TO_V2U16, &[dst], &[v]));
        return;
    }
    if is_word_equiv(src[0], src[1]) && is_word_equiv(src[0], src[2]) && is_word_equiv(src[0], src[3]) {
        if let Some(s) = from_byte_channels(bytes) {
            let mut swz = src[0];
            swz.swizzle = s;
            if matches!(s, Swizzle::H00 | Swizzle::H01 | Swizzle::H10 | Swizzle::H11) {
                out.push(build_swz_v2i16(dst, swz));
                return;
            }
            if op_supports_swizzle(opc::SWZ_V4I8, 0, s) {
                out.push(new(opc::SWZ_V4I8, &[dst], &[swz]));
                return;
            }
        }
    }
    let lo = i8_pair_as_i16(src[0], src[1]);
    let hi = i8_pair_as_i16(src[2], src[3]);
    if !lo.is_null() && !hi.is_null() {
        if is_zero(hi) {
            out.push(new(opc::U16_TO_U32, &[dst], &[lo]));
        } else {
            out.push(new(opc::MKVEC_V2I16, &[dst], &[lo, hi]));
        }
        return;
    }
    let mut v4 = src;
    for i in 0..4 {
        if src[i].ty != IndexType::Constant && bytes[i] & 1 != 0 {
            let t = ctx.temp();
            out.push(new(opc::SWZ_V4I8, &[t], &[v4[i]]));
            v4[i] = byte(t, 0);
        }
    }
    compact_i8_constants(&mut v4);
    out.push(new(opc::MKVEC_V4I8, &[dst], &v4));
}

/// `lower`: the replacement of one instruction, `None` to keep it.
fn lower(ctx: &mut Ctx, i: &Instr) -> Option<Vec<Instr>> {
    let mut out = Vec::new();
    match i.op {
        opc::MKVEC_V2I16 => {
            if is_word_equiv(i.src[0], i.src[1]) {
                let mut s = i.src[0];
                s.swizzle = from_half(i.src[0].swizzle == Swizzle::H11, i.src[1].swizzle == Swizzle::H11);
                out.push(build_swz_v2i16(i.dest[0], s));
            } else if is_zero(i.src[1]) {
                out.push(new(opc::U16_TO_U32, &[i.dest[0]], &[i.src[0]]));
            } else {
                return None;
            }
        }
        opc::MKVEC_V4I8 => build_mkvec_v4i8(ctx, i.dest[0], [i.src[0], i.src[1], i.src[2], i.src[3]], &mut out),
        opc::SWZ_V2I16 => out.push(build_swz_v2i16(i.dest[0], i.src[0])),
        opc::SWZ_V4I8 => {
            let bytes = to_byte_channels(i.src[0].swizzle);
            let mut src = [i.src[0]; 4];
            for k in 0..4 {
                src[k].swizzle = swizzle_of(Swizzle::B0000 as u8 + bytes[k]);
            }
            build_mkvec_v4i8(ctx, i.dest[0], src, &mut out);
        }
        _ => return None,
    }
    Some(out)
}

/// `bi_lower_mkvec_swz`.
pub fn lower_mkvec_swz(ctx: &mut Ctx) {
    for b in 0..ctx.shader.blocks.len() {
        let old = core::mem::take(&mut ctx.shader.blocks[b].instrs);
        let mut out = Vec::with_capacity(old.len());
        for i in old {
            match lower(ctx, &i) {
                Some(mut r) => out.append(&mut r),
                None => out.push(i),
            }
        }
        ctx.shader.blocks[b].instrs = out;
    }
}
