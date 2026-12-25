// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2021 Collabora Ltd.
// SPDX-FileCopyrightText: 2025 Valve Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_copy_prop.c
//    (bi_reads_fau, bi_opt_word_prop, select_byte, the byte_prop_entry table,
//    entry_bytes_as_word, entry_as_word, chase_bytes, chase_word,
//    byte_chase_instr_srcs, byte_chase_add_swz_instr, byte_chase_add_vec_instr,
//    bi_opt_byte_prop, bi_opt_copy_prop)
// Upstream-Copyright: Copyright (C) 2019-2021 Collabora Ltd.,
//    Copyright (C) 2025 Valve Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Copy propagation (`bi_opt_copy_prop`): the word pass (a `SPLIT` of a
//! `COLLECT` becomes moves, and each `MOV`'s source replaces its
//! destination's reads) and the byte pass (each byte of a move, a swizzle
//! or a vector build chased back to where it was made, and a read replaced
//! by the word those bytes form when the op takes its swizzle).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::build::new;
use super::{
    apply_swizzle, from_byte_channels, imm_u8, is_staging_src, is_word_equiv, op_supports_swizzle, replace_src,
    replicates_8, set_opcode, swizzle_of, to_byte_channels, try_compose, Ctx, NULL,
};
use crate::{opc, Index, IndexType, Instr, Swizzle};

/// `bi_reads_fau`.
fn reads_fau(i: &Instr) -> bool {
    i.src.iter().any(|s| s.ty == IndexType::Fau)
}

/// `bi_opt_word_prop`.
fn word_prop(ctx: &mut Ctx) {
    let n = ctx.shader.ssa_alloc as usize;
    let mut collects: Vec<Option<Vec<Index>>> = alloc::vec![None; n];
    for b in 0..ctx.shader.blocks.len() {
        let old = core::mem::take(&mut ctx.shader.blocks[b].instrs);
        let mut out = Vec::with_capacity(old.len());
        for mut i in old {
            if i.op == opc::COLLECT_I32 {
                if i.src.len() == 1 {
                    set_opcode(&mut i, opc::MOV_I32);
                }
                if let Some(c) = collects.get_mut(i.dest[0].value as usize) {
                    *c = Some(i.src.clone());
                }
            } else if i.op == opc::SPLIT_I32 {
                if i.dest.len() == 1 {
                    set_opcode(&mut i, opc::MOV_I32);
                }
                if let Some(Some(srcs)) = collects.get(i.src[0].value as usize) {
                    for (d, src) in srcs.iter().enumerate().take(i.dest.len()) {
                        out.push(new(opc::MOV_I32, &[i.dest[d]], &[*src]));
                    }
                    continue;
                }
            }
            out.push(i);
        }
        ctx.shader.blocks[b].instrs = out;
    }
    let mut replacement: Vec<Index> = alloc::vec![Index { ty: IndexType::Null, ..NULL }; n];
    for blk in ctx.shader.blocks.iter_mut() {
        for ins in blk.instrs.iter_mut() {
            if ins.op == opc::MOV_I32 && ins.src[0].ty != IndexType::Register {
                let mut replace = ins.src[0];
                if replace.is_ssa() {
                    let chained = replacement[replace.value as usize];
                    if !chained.is_null() {
                        replace = chained;
                    }
                }
                replacement[ins.dest[0].value as usize] = replace;
            }
            for s in 0..ins.src.len() {
                let u = ins.src[s];
                if u.ty != IndexType::Normal || is_staging_src(ins, s) {
                    continue;
                }
                let repl = replacement[u.value as usize];
                if repl.ty == IndexType::Constant && reads_fau(ins) {
                    continue;
                }
                if !repl.is_null() {
                    replace_src(ins, s, repl);
                }
            }
        }
    }
}

/// `select_byte`.
fn select_byte(mut idx: Index, byte: usize) -> Index {
    let b = to_byte_channels(idx.swizzle);
    idx.swizzle = swizzle_of(Swizzle::B0000 as u8 + b[byte]);
    idx
}

#[derive(Clone, Copy)]
struct Entry {
    word: Index,
    bytes: [Index; 4],
}

const EMPTY: Entry = Entry { word: NULL, bytes: [NULL; 4] };

type Table = BTreeMap<(u32, u8), Entry>;

fn get(ht: &Table, idx: Index) -> Option<&Entry> {
    if !idx.is_ssa() {
        return None;
    }
    ht.get(&(idx.value, idx.offset))
}

fn byte_of(i: Index) -> u8 {
    (i.swizzle as u8).wrapping_sub(Swizzle::B0000 as u8)
}

/// `entry_bytes_as_word`.
fn entry_bytes_as_word(e: &Entry, swizzle: Swizzle) -> Index {
    let mut bytes = to_byte_channels(swizzle);
    let mut word = e.bytes[bytes[0] as usize];
    if word.ty == IndexType::Constant {
        let mut value = 0u32;
        for (i, &b) in bytes.iter().enumerate() {
            let bi = e.bytes[b as usize];
            if bi.ty != IndexType::Constant {
                return NULL;
            }
            let byte = apply_swizzle(bi.value, bi.swizzle) as u8;
            value |= (byte as u32) << (i * 8);
        }
        Index::imm(value)
    } else {
        if word.is_null() {
            return NULL;
        }
        bytes[0] = byte_of(word);
        for slot in bytes.iter_mut().skip(1) {
            if !is_word_equiv(e.bytes[*slot as usize], word) {
                return NULL;
            }
            *slot = byte_of(e.bytes[*slot as usize]);
        }
        if bytes.iter().any(|&b| b > 3) {
            return NULL;
        }
        match from_byte_channels(bytes) {
            Some(s) => {
                word.swizzle = s;
                word
            }
            None => NULL,
        }
    }
}

/// `entry_as_word`.
fn entry_as_word(e: &Entry, swizzle: Swizzle) -> Index {
    let word = entry_bytes_as_word(e, swizzle);
    if !word.is_null() {
        return word;
    }
    let mut word = e.word;
    if word.is_null() {
        return NULL;
    }
    match try_compose(swizzle, word.swizzle) {
        Some(s) => {
            word.swizzle = s;
            word
        }
        None => NULL,
    }
}

/// `chase_bytes`.
fn chase_bytes(dst: &mut Entry, ht: &Table) -> bool {
    let mut progress = false;
    for b in dst.bytes.iter_mut() {
        while let Some(src) = get(ht, *b) {
            debug_assert!(replicates_8(b.swizzle));
            let byte = byte_of(*b) as usize;
            if byte > 3 || src.bytes[byte].is_null() {
                break;
            }
            progress = true;
            *b = src.bytes[byte];
        }
    }
    dst.word = entry_bytes_as_word(dst, Swizzle::H01);
    progress
}

/// `chase_word`.
fn chase_word(dst: &mut Entry, ht: &Table) -> bool {
    let mut src = dst.word;
    let mut src_bytes = to_byte_channels(src.swizzle);
    let mut progress = false;
    loop {
        let Some(e) = get(ht, src) else { return progress };
        if e.word.is_null() {
            return progress;
        }
        if e.word.ty == IndexType::Constant {
            let v = e.word.value;
            let mut value = 0u32;
            for (i, &b) in src_bytes.iter().enumerate() {
                value |= ((v >> (b as u32 * 8)) & 0xff) << (i * 8);
            }
            dst.word = Index::imm(value);
            return true;
        }
        let eb = to_byte_channels(e.word.swizzle);
        for b in src_bytes.iter_mut() {
            *b = eb[*b as usize];
        }
        if let Some(s) = from_byte_channels(src_bytes) {
            progress = true;
            dst.word = e.word;
            dst.word.swizzle = s;
        }
        src = e.word;
    }
}

/// `byte_chase_instr_srcs`.
fn chase_instr_srcs(i: &mut Instr, ht: &Table) {
    for s in 0..i.src.len() {
        if i.count_read(s) != 1 {
            continue;
        }
        let Some(e) = get(ht, i.src[s]) else { continue };
        let mut repl = entry_as_word(e, i.src[s].swizzle);
        if repl.is_null() {
            continue;
        }
        if !op_supports_swizzle(i.op, s, repl.swizzle) {
            continue;
        }
        if is_staging_src(i, s) && repl.ty != IndexType::Normal {
            continue;
        }
        if repl.ty == IndexType::Constant && reads_fau(i) {
            continue;
        }
        i.src[s].swizzle = repl.swizzle;
        repl.swizzle = Swizzle::H01;
        replace_src(i, s, repl);
    }
}

/// `byte_chase_add_swz_instr`.
fn chase_add_swz(i: &mut Instr, ht: &mut Table) {
    if i.src[0].ty == IndexType::Register {
        return;
    }
    let mut e = EMPTY;
    for (b, eb) in e.bytes.iter_mut().enumerate() {
        *eb = select_byte(i.src[0], b);
    }
    let mut progress = chase_bytes(&mut e, ht);
    if e.word.is_null() {
        e.word = i.src[0];
        progress = chase_word(&mut e, ht);
    }
    ht.insert((i.dest[0].value, i.dest[0].offset), e);
    if !progress || e.word.is_null() {
        return;
    }
    i.src[0] = e.word;
    i.op = match e.word.swizzle {
        Swizzle::H01 => opc::MOV_I32,
        Swizzle::H00 | Swizzle::H10 | Swizzle::H11 => opc::SWZ_V2I16,
        _ => opc::SWZ_V4I8,
    };
}

/// `byte_chase_add_vec_instr`: the replacing `MKVEC.v4i8`, if any.
fn chase_add_vec(i: &Instr, ht: &mut Table) -> Option<Instr> {
    let z = imm_u8(0);
    let bytes = match i.op {
        opc::MKVEC_V2I16 => {
            [select_byte(i.src[0], 0), select_byte(i.src[0], 1), select_byte(i.src[1], 0), select_byte(i.src[1], 1)]
        }
        opc::MKVEC_V2I8 => [i.src[0], i.src[1], select_byte(i.src[2], 0), select_byte(i.src[2], 1)],
        opc::MKVEC_V4I8 => [i.src[0], i.src[1], i.src[2], i.src[3]],
        opc::U8_TO_U32 => [i.src[0], z, z, z],
        opc::U16_TO_U32 => [select_byte(i.src[0], 0), select_byte(i.src[0], 1), z, z],
        opc::V2U8_TO_V2U16 => [select_byte(i.src[0], 0), z, select_byte(i.src[0], 2), z],
        _ => unreachable!(),
    };
    let mut e = EMPTY;
    for (b, byte) in bytes.iter().enumerate() {
        if byte.ty != IndexType::Register {
            e.bytes[b] = *byte;
        }
    }
    let progress = chase_bytes(&mut e, ht);
    ht.insert((i.dest[0].value, i.dest[0].offset), e);
    if !progress {
        return None;
    }
    Some(new(opc::MKVEC_V4I8, &[i.dest[0]], &e.bytes))
}

/// `bi_opt_byte_prop`.
fn byte_prop(ctx: &mut Ctx) {
    let mut ht = Table::new();
    for blk in ctx.shader.blocks.iter_mut() {
        for i in blk.instrs.iter_mut() {
            match i.op {
                opc::MKVEC_V2I16
                | opc::MKVEC_V2I8
                | opc::MKVEC_V4I8
                | opc::U8_TO_U32
                | opc::U16_TO_U32
                | opc::V2U8_TO_V2U16 => {
                    if let Some(r) = chase_add_vec(i, &mut ht) {
                        *i = r;
                    }
                }
                opc::MOV_I32 | opc::SWZ_V2I16 | opc::SWZ_V4I8 => chase_add_swz(i, &mut ht),
                _ => chase_instr_srcs(i, &ht),
            }
        }
    }
}

/// `bi_opt_copy_prop`.
pub fn opt_copy_prop(ctx: &mut Ctx) {
    word_prop(ctx);
    byte_prop(ctx);
}
