// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h (the
//    swizzle helpers bi_swizzle_to_byte_channels, bi_swizzle_from_byte_channels,
//    bi_try_compose_swizzles, bi_swizzle_from_half, bi_apply_swizzle,
//    bi_swizzle_replicates_8/16; the index helpers bi_null, bi_zero, bi_negzero,
//    bi_swz_16, bi_half, bi_byte, bi_imm_u8, bi_imm_u16, bi_neg, bi_abs,
//    bi_replace_index, bi_replace_src, bi_is_equiv, bi_is_word_equiv,
//    bi_is_value_equiv, bi_is_zero, bi_is_staging_src, bi_set_opcode,
//    bi_is_terminal_block, bi_predecessor_index, bi_num_successors,
//    bi_is_scheduling_barrier)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bir.c (bi_side_effects,
//    bi_writemask)
// Upstream: Mesa 26.2.1 src/util/bitset.h (BITSET_WORDS, the bit set the
//    passes size by ctx->ssa_alloc)
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! compiler.h's inline helpers and the parts of bir.c every pass reads, in
//! one place for the passes before register allocation ([`crate::early`]),
//! the late ones ([`crate::ra`]) and the scheduler ([`crate::schedule`]).

use alloc::vec::Vec;

use crate::{opc, Block, Index, IndexType, Instr, MessageType, Shader, Swizzle, MODIFIERS, OPS};

/* ---- compiler.h's index and swizzle helpers ---- */

/// `bi_null()`: zeroed, so its swizzle is `H00` (printed `_.h00`).
pub const NULL: Index = Index { swizzle: Swizzle::H00, ..Index::NULL };

/// `bi_zero()`.
pub const fn zero() -> Index {
    Index::imm(0)
}

/// `bi_negzero()`.
pub const fn negzero() -> Index {
    Index { neg: true, ..Index::imm(0) }
}

pub fn swizzle_of(v: u8) -> Swizzle {
    Swizzle::ALL[v as usize]
}

/// `bi_swizzle_to_byte_channels`.
pub fn to_byte_channels(s: Swizzle) -> [u8; 4] {
    match s {
        Swizzle::H00 => [0, 1, 0, 1],
        Swizzle::H01 => [0, 1, 2, 3],
        Swizzle::H10 => [2, 3, 0, 1],
        Swizzle::H11 => [2, 3, 2, 3],
        Swizzle::B0000 => [0, 0, 0, 0],
        Swizzle::B1111 => [1, 1, 1, 1],
        Swizzle::B2222 => [2, 2, 2, 2],
        Swizzle::B3333 => [3, 3, 3, 3],
        Swizzle::B0011 => [0, 0, 1, 1],
        Swizzle::B2233 => [2, 2, 3, 3],
        Swizzle::B1032 => [1, 0, 3, 2],
        Swizzle::B3210 => [3, 2, 1, 0],
        Swizzle::B0022 => [0, 0, 2, 2],
        Swizzle::B1100 => [1, 1, 0, 0],
        Swizzle::B2200 => [2, 2, 0, 0],
        Swizzle::B3300 => [3, 3, 0, 0],
        Swizzle::B2211 => [2, 2, 1, 1],
        Swizzle::B3311 => [3, 3, 1, 1],
        Swizzle::B1122 => [1, 1, 2, 2],
        Swizzle::B3322 => [3, 3, 2, 2],
        Swizzle::B0033 => [0, 0, 3, 3],
        Swizzle::B1133 => [1, 1, 3, 3],
    }
}

/// `bi_swizzle_from_byte_channels`.
pub fn from_byte_channels(c: [u8; 4]) -> Option<Swizzle> {
    Swizzle::ALL.iter().copied().find(|&s| to_byte_channels(s) == c)
}

/// `bi_try_compose_swizzles`: `a` applied to the result of `b`.
pub fn try_compose(a: Swizzle, b: Swizzle) -> Option<Swizzle> {
    let (ab, bb) = (to_byte_channels(a), to_byte_channels(b));
    from_byte_channels([bb[ab[0] as usize], bb[ab[1] as usize], bb[ab[2] as usize], bb[ab[3] as usize]])
}

/// `bi_swizzle_from_half`.
pub fn from_half(x: bool, y: bool) -> Swizzle {
    swizzle_of((x as u8) << 1 | y as u8)
}

/// `bi_apply_swizzle`.
pub fn apply_swizzle(value: u32, s: Swizzle) -> u32 {
    let b = value.to_le_bytes();
    let c = to_byte_channels(s);
    u32::from_le_bytes([b[c[0] as usize], b[c[1] as usize], b[c[2] as usize], b[c[3] as usize]])
}

/// `bi_swizzle_replicates_8`.
pub fn replicates_8(s: Swizzle) -> bool {
    matches!(s, Swizzle::B0000 | Swizzle::B1111 | Swizzle::B2222 | Swizzle::B3333)
}

/// `bi_swizzle_replicates_16`.
pub fn replicates_16(s: Swizzle) -> bool {
    matches!(s, Swizzle::H00 | Swizzle::H11) || replicates_8(s)
}

/// `bi_swz_16`; `None` for a swizzle that is not of halves (Mesa's
/// `UNREACHABLE`).
pub fn swz_16(mut idx: Index, x: bool, y: bool) -> Index {
    let halves = match idx.swizzle {
        Swizzle::H00 => [false, false],
        Swizzle::H01 => [false, true],
        Swizzle::H10 => [true, false],
        Swizzle::H11 => [true, true],
        s => panic!("bi_swz_16 of {s:?}: not a half swizzle"),
    };
    idx.swizzle = from_half(halves[x as usize], halves[y as usize]);
    idx
}

/// `bi_half`.
pub fn half(idx: Index, upper: bool) -> Index {
    swz_16(idx, upper, upper)
}

/// `bi_byte`.
pub fn byte(mut idx: Index, lane: usize) -> Index {
    let b = to_byte_channels(idx.swizzle);
    idx.swizzle = swizzle_of(Swizzle::B0000 as u8 + b[lane]);
    idx
}

/// `bi_imm_u8`.
pub fn imm_u8(v: u8) -> Index {
    byte(Index::imm(v as u32), 0)
}

/// `bi_imm_u16`.
pub fn imm_u16(v: u16) -> Index {
    half(Index::imm(v as u32), false)
}

/// `bi_neg` (toggles).
pub fn neg(mut idx: Index) -> Index {
    idx.neg = !idx.neg;
    idx
}

/// `bi_abs`.
pub fn abs(mut idx: Index) -> Index {
    idx.abs = true;
    idx
}

/// `bi_replace_index`: `replacement` with `old`'s modifiers and swizzle.
pub fn replace_index(old: Index, mut replacement: Index) -> Index {
    replacement.abs = old.abs;
    replacement.neg = old.neg;
    replacement.swizzle = old.swizzle;
    replacement.discard = false;
    replacement
}

/// `bi_replace_src`.
pub fn replace_src(i: &mut Instr, s: usize, replacement: Index) {
    i.src[s] = replace_index(i.src[s], replacement);
}

/// `bi_is_equiv`.
pub fn is_equiv(a: Index, b: Index) -> bool {
    a.ty == b.ty && a.value == b.value
}

/// `bi_is_word_equiv`.
pub fn is_word_equiv(a: Index, b: Index) -> bool {
    is_equiv(a, b) && a.offset == b.offset
}

/// `bi_is_value_equiv`.
pub fn is_value_equiv(a: Index, b: Index) -> bool {
    if a.ty == IndexType::Constant && b.ty == IndexType::Constant {
        apply_swizzle(a.value, a.swizzle) == apply_swizzle(b.value, b.swizzle) && a.abs == b.abs && a.neg == b.neg
    } else {
        a.value == b.value
            && a.abs == b.abs
            && a.neg == b.neg
            && a.swizzle == b.swizzle
            && a.offset == b.offset
            && a.ty == b.ty
    }
}

/// `bi_is_zero`.
pub fn is_zero(i: Index) -> bool {
    i.ty == IndexType::Constant && i.value == 0
}

/* ---- instruction helpers ---- */

/// The value of a modifier (`I-><name>`): zero when the op has none.
pub fn md(i: &Instr, m: u8) -> u8 {
    i.mod_value(m, None)
}

/// Set a modifier (`I-><name> = v`); an op without it keeps nothing, as a
/// field Mesa's printer and packer never read.
pub fn set_md(i: &mut Instr, m: u8, v: u8) {
    i.set_mod(m, None, v);
}

/// `bi_set_opcode`: the op changes, its modifiers stay by name (Mesa's
/// `bi_instr` keeps them in named fields).
pub fn set_opcode(i: &mut Instr, op: u16) {
    let old = i.clone();
    i.op = op;
    i.mods = [0; crate::MAX_OP_MODS];
    for m in OPS[op as usize].mods.iter().filter(|m| !m.table) {
        let v = old.mod_value(m.modifier, m.src);
        i.set_mod(m.modifier, m.src, v);
    }
    /* the register format is a field of every bi_instr */
    i.set_mod(crate::modifier::REGISTER_FORMAT, None, old.mod_value(crate::modifier::REGISTER_FORMAT, None));
    if OPS[op as usize].imms != OPS[old.op as usize].imms {
        let mut imms = [0; crate::MAX_OP_IMMS];
        for (k, name) in OPS[op as usize].imms.iter().enumerate() {
            imms[k] = old.imm(name);
        }
        i.imms = imms;
    }
}

/// `bi_is_staging_src`.
pub fn is_staging_src(i: &Instr, s: usize) -> bool {
    (s == 0 || s == 4) && i.info().sr_read
}

/// `bi_is_terminal_block` (compiler.h:1719-1725) of block `b` (by place):
/// empty, and so are its successors, transitively.
pub fn is_terminal_block(sh: &Shader, b: Option<u32>) -> bool {
    match b {
        None => true,
        Some(b) => {
            let blk: &Block = &sh.blocks[b as usize];
            blk.instrs.is_empty()
                && is_terminal_block(sh, blk.successors[0])
                && is_terminal_block(sh, blk.successors[1])
        }
    }
}

/// `bi_predecessor_index`.
pub fn predecessor_index(sh: &Shader, succ: usize, pred: usize) -> usize {
    sh.blocks[succ]
        .predecessors
        .iter()
        .position(|&p| p as usize == pred)
        .expect("bi_predecessor_index: not a predecessor")
}

/// The SSA sources of an instruction (`bi_foreach_ssa_src`).
pub fn ssa_srcs(i: &Instr) -> impl Iterator<Item = usize> + '_ {
    (0..i.src.len()).filter(|&s| i.src[s].is_ssa())
}

/// The value of a modifier as its option's name (`""` when the op has no
/// such modifier and the value is not an option).
pub fn mod_name(i: &Instr, m: u8) -> &'static str {
    MODIFIERS[m as usize].opts.get(i.mod_value(m, None) as usize).copied().unwrap_or("")
}

/// compiler.h `bi_is_scheduling_barrier`.
pub fn is_scheduling_barrier(i: &Instr) -> bool {
    i.op == opc::NOP && i.scheduling_barrier
}

/// `bi_side_effects` (bir.c:179-221).
pub fn side_effects(i: &Instr) -> bool {
    if i.info().last {
        return true;
    }
    if is_scheduling_barrier(i) {
        return true;
    }
    if i.op == opc::DISCARD_F32 || i.op == opc::DISCARD_B32 {
        return true;
    }
    match i.info().message {
        MessageType::None
        | MessageType::Varying
        | MessageType::Attribute
        | MessageType::Tex
        | MessageType::Vartex
        | MessageType::Load
        | MessageType::Bit64 => false,
        MessageType::Tile => i.op != opc::LD_TILE,
        _ => true,
    }
}

/// bir.c `bi_writemask`.
pub fn writemask(i: &Instr, d: usize) -> u32 {
    let n = i.count_write(d);
    let mask = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
    mask << i.dest[d].offset
}

/// `bi_num_successors`.
pub fn num_successors(b: &Block) -> usize {
    if b.successors[1].is_some() {
        2
    } else if b.successors[0].is_some() {
        1
    } else {
        0
    }
}

/// `BITFIELD64_BIT`, zero past bit 63.
pub fn bit64(b: u32) -> u64 {
    1u64.checked_shl(b).unwrap_or(0)
}

/// `BITFIELD64_MASK(n) << shift`, zero bits shifted past 63.
pub fn mask64(n: u32, shift: u32) -> u64 {
    let m = if n >= 64 { !0 } else { (1u64 << n) - 1 };
    m.checked_shl(shift).unwrap_or(0)
}

/// A bit set as the passes allocate it (`BITSET_WORDS(n)` words of 32 bits,
/// n mostly `ctx->ssa_alloc`), indexed by an operand's `value` whatever its
/// kind, as Mesa indexes it. A bit past the set reads as clear and is not
/// set, where Mesa would read and write out of bounds (a register's value
/// in a set sized by a small `ssa_alloc`, bi_pressure_schedule.c:128-131).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitSet {
    words: Vec<u64>,
    bits: u32,
}

impl BitSet {
    pub fn new(n: u32) -> BitSet {
        let bits = n.div_ceil(32) * 32;
        BitSet { words: alloc::vec![0; bits.div_ceil(64) as usize], bits }
    }

    pub fn get(&self, v: u32) -> bool {
        v < self.bits && self.words[v as usize / 64] >> (v % 64) & 1 != 0
    }

    pub fn set(&mut self, v: u32) {
        if v < self.bits {
            self.words[v as usize / 64] |= 1 << (v % 64);
        }
    }

    pub fn clear(&mut self, v: u32) {
        if v < self.bits {
            self.words[v as usize / 64] &= !(1 << (v % 64));
        }
    }

    /// `self |= other`; true when a bit was added.
    pub fn union_with(&mut self, other: &BitSet) -> bool {
        let mut progress = false;
        for (o, &l) in self.words.iter_mut().zip(&other.words) {
            progress |= l & !*o != 0;
            *o |= l;
        }
        progress
    }
}

/// The modifier `m` of the op as a named option.
pub fn md_is(i: &Instr, m: u8, opt: &str) -> bool {
    MODIFIERS[m as usize].opts.get(md(i, m) as usize) == Some(&opt)
}

/// The value of option `opt` of modifier `m` (`BI_<M>_<OPT>`).
pub fn opt(m: u8, opt: &str) -> u8 {
    MODIFIERS[m as usize].value(opt).unwrap_or_else(|| panic!("no option {opt} of modifier {m}"))
}
