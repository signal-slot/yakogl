// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019 Valve Corporation
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_load_store_vectorize.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_range_analysis.c (nir_def_num_lsb_zero)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (mem_vectorize_cb)
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_load_store_vectorize.c)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_range_analysis.c)
// Upstream-Copyright: Copyright (C) 2020, 2026 Collabora Ltd., Copyright (C) 2022 Alyssa Rosenzweig
//    and Copyright (C) 2025 Arm Ltd. (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_load_store_vectorize` with panfrost's options
//! (bifrost_nir.c:298-310: modes global, shared, UBO and SSBO, the
//! callback `mem_vectorize_cb`, no robust mode) on the accesses a vertex
//! shader of step 1 has: `load_ubo` and `store_global`.
//!
//! Each access's offset is parsed into a constant and terms
//! (`parse_offset`, :406-502), its alignment computed from them
//! (`calc_alignment`, :722-757) and set when it differs (`update_align`,
//! :1661-1671) — a `load_ubo` at a constant offset gets
//! `NIR_ALIGN_MUL_MAX` and the offset. Two accesses with the same
//! resource and terms close enough together are combined when the
//! callback takes the combined size (`try_vectorize`, :1515-1580): two
//! `load_ubo`s of one block become one at the first bit size the
//! callback takes (`vectorize_loads`, :993-1114, with `nir_extract_bits`,
//! which unpacks 16-bit parts of a 32- or 64-bit load and packs two
//! 16-bit parts into a 32-bit one). A load of the predecessors (the last
//! load of the block before a loop, or the one all predecessors agree on)
//! takes part, with `check_for_robustness` when it is the high one.
//! Refused by name: a pair of stores (`vectorize_stores`), access flags,
//! and two groups of
//! one block that both combine (their order is Mesa's hash table's). UBO loads alias nothing, so the aliasing check
//! never stops a pair here.
//!
//! The walk is Mesa's (`process_block`, :1922-1993): each block in
//! order, its accesses per mode, the last load of the predecessors when
//! they agree on it (`add_entries_from_predecessor`, :1877-1920); the
//! groups of one mode in the order they first appear (Mesa walks its hash
//! table, whose order only matters for a combination).

use super::super::arena::AVec;
use super::super::MaliError;
use super::nir_builder::extract_bits;
use super::opt_sink::intrinsic_can_reorder;
use super::range_analysis::{self, RangeHt};
use super::{
    metadata, BlockId, Builder, CfId, CfKind, Cursor, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError,
    Shader,
};

/// `ACCESS_CAN_REORDER` and `ACCESS_CAN_SPECULATE` (shader_enums.h:1144,
/// :1188).
const ACCESS_CAN_REORDER: i32 = 1 << 6;
const ACCESS_CAN_SPECULATE: i32 = 1 << 12;

const PASS: &str = "nir_opt_load_store_vectorize";

type R<T> = Result<T, PassError>;

/// The two mode indices of the accesses here (`mode_to_index`: UBO, and
/// global with SSBO).
const MODE_UBO: usize = 0;
const MODE_GLOBAL: usize = 1;

/// An offset term `s * mul` (`struct offset_term`, :149-162) with its
/// `offset_def_num_lsbz` (`fill_in_offset_defs`, :550-565; at most 64,
/// so a byte in the padding beside `comp`: an `Entry` is kept for every
/// access of a block, so it stays small).
#[derive(Clone, Copy, Debug)]
struct Term {
    def: DefId,
    comp: u8,
    lsbz: u8,
    mul: u64,
}

const _: () = assert!(size_of::<Term>() == 16);

/// The most terms of an address here (Mesa's `terms[32]`): an `Entry` is
/// kept for every access of a block, so its terms stay few; an address of
/// more is refused by name.
const MAX_TERMS: usize = 4;

/// `struct entry` (:181-216), the fields used here.
#[derive(Clone, Copy, Debug)]
struct Entry {
    instr: InstrId,
    /// The index in its block (`instr->index` + 1, :1946-1972); -1 for one
    /// taken from the predecessors.
    index: i32,
    is_store: bool,
    mode: usize,
    resource: DefId,
    terms: [Term; MAX_TERMS],
    nterms: usize,
    offset: i64,
    align_mul: u32,
    align_offset: u32,
    num_components: u32,
    bit_size: u32,
    access: i32,
}

impl Entry {
    /// `entry_key_equals` (:268-291): the resource, then each term's
    /// scalar and multiplier.
    fn same_key(&self, o: &Entry) -> bool {
        self.resource == o.resource
            && self.nterms == o.nterms
            && self.terms[..self.nterms]
                .iter()
                .zip(&o.terms[..o.nterms])
                .all(|(a, b)| a.def == b.def && a.comp == b.comp && a.mul == b.mul)
    }
}

/// `get_info` (:72-136) for the intrinsics here: (mode index, resource
/// source, base source, value source).
fn info(op: NirIntrinsic) -> Option<(usize, i32, i32, i32)> {
    match op {
        NirIntrinsic::LoadUbo => Some((MODE_UBO, 0, 1, -1)),
        NirIntrinsic::StoreGlobal => Some((MODE_GLOBAL, -1, 1, 0)),
        _ => None,
    }
}

/// The constant value of a scalar (`nir_scalar_is_const`,
/// `nir_scalar_as_uint`: masked to its bit size), if it is one.
fn scalar_const(sh: &Shader, def: DefId, comp: u8) -> Option<u64> {
    let i = sh.def_instr(def);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => {
            let v = sh.const_values(i)[comp as usize];
            let bits = sh.def(def).bits as u32;
            Some(if bits >= 64 { v } else { v & ((1u64 << bits) - 1) })
        }
        _ => None,
    }
}

/// `nir_scalar_chase_alu_src` of source `n` of an ALU def's component
/// (the ops chased here have per-component sources).
fn chase(sh: &Shader, def: DefId, comp: u8, n: u32) -> (DefId, u8) {
    let s = sh.instr_src(sh.def_instr(def), n);
    (sh.src_def(s), sh.src(s).swizzle[comp as usize])
}

/// `parse_alu` (:382-404) for `op` (`imul`, `ishl` or `iadd`; no `nuw`
/// needed, as no `u2u64` is taken): the other source and the constant.
/// `amul` is `imul` (`get_effective_alu_op`, :368-379); `ishl` takes its
/// constant from source 1 only.
fn parse_alu(sh: &Shader, def: DefId, comp: u8, op: NirOp) -> Option<(DefId, u8, u64)> {
    let i = sh.def_instr(def);
    let Kind::Alu { op: a, .. } = sh.instr(i).kind else { return None };
    let a = if a == NirOp::Amul { NirOp::Imul } else { a };
    if a != op {
        return None;
    }
    let (d0, c0) = chase(sh, def, comp, 0);
    let (d1, c1) = chase(sh, def, comp, 1);
    match (op != NirOp::Ishl).then(|| scalar_const(sh, d0, c0)).flatten() {
        Some(c) => Some((d1, c1, c)),
        None => scalar_const(sh, d1, c1).map(|c| (d0, c0, c)),
    }
}

/// What [`parse_offset`] makes of a scalar: the term's scalar and
/// multiplier (`None` for a constant), and the constant.
type Parsed = (Option<(DefId, u8, u64)>, u64);

/// `parse_offset` (:406-502): a scalar as `s * mul + offset`, `mul` and
/// the offset made of `imul`, `ishl` and `iadd` by constants and `mov`s;
/// `None` for `s` of a constant. Refused: a `u2u64` (its no-wrap analysis
/// is not ported).
fn parse_offset(sh: &Shader, mut def: DefId, mut comp: u8) -> R<Parsed> {
    if let Some(c) = scalar_const(sh, def, comp) {
        return Ok((None, c));
    }
    let (mut mul, mut add) = (1u64, 0u64);
    loop {
        let mut progress = false;
        if let Some((d, c, k)) = parse_alu(sh, def, comp, NirOp::Imul) {
            (def, comp, mul, progress) = (d, c, mul.wrapping_mul(k), true);
        }
        if let Some((d, c, k)) = parse_alu(sh, def, comp, NirOp::Ishl) {
            let shift = k & u64::from(sh.def(d).bits - 1);
            (def, comp, mul, progress) = (d, c, mul << shift, true);
        }
        if let Some((d, c, k)) = parse_alu(sh, def, comp, NirOp::Iadd) {
            (def, comp, add, progress) = (d, c, add.wrapping_add(k.wrapping_mul(mul)), true);
        }
        match sh.instr(sh.def_instr(def)).kind {
            Kind::Alu { op: NirOp::Mov, .. } => {
                (def, comp) = chase(sh, def, comp, 0);
                progress = true;
            }
            Kind::Alu { op: NirOp::U2u64, .. } => {
                return Err(PassError::Refused { pass: PASS, shape: "an address made by u2u64" })
            }
            _ => {}
        }
        if !progress {
            break;
        }
    }
    Ok((Some((def, comp, mul)), add))
}

/// `cmp_term` (:520-530) without `add32` (always 0 here): whether `a`
/// goes before `b`, by the def's index from the highest. A [`DefId`]
/// orders defs as uniquely; the order only places a term in the key,
/// whose equality and alignment do not depend on it.
fn term_before(a: &Term, b: &Term) -> bool {
    if a.def != b.def {
        return a.def.0 > b.def.0;
    }
    a.comp > b.comp
}

/// `add_to_entry_key` (:532-548): the term inserted in order, or merged
/// with the same scalar's (its multiplier added); the number of terms it
/// added.
fn add_to_entry_key(terms: &mut [Term; MAX_TERMS], count: usize, term: Term) -> R<usize> {
    for i in 0..=count {
        if i == count || term_before(&term, &terms[i]) {
            if count == MAX_TERMS {
                return Err(PassError::Refused { pass: PASS, shape: "an address of more than 4 terms" });
            }
            terms.copy_within(i..count, i + 1);
            terms[i] = term;
            return Ok(1);
        }
        if term.def == terms[i].def && term.comp == terms[i].comp {
            terms[i].mul = terms[i].mul.wrapping_add(term.mul);
            return Ok(0);
        }
    }
    unreachable!("add_to_entry_key inserts at the end at the latest")
}

/// `parse_entry_key_from_offset` (:636-662): the terms of `def` times
/// `base_mul` added to `terms[size..]`, an `iadd` of two terms split
/// while `left` allows; the constant parts added to `offset`.
fn parse_entry_key_from_offset(
    sh: &Shader,
    terms: &mut [Term; MAX_TERMS],
    size: usize,
    left: usize,
    (def, comp): (DefId, u8),
    base_mul: u64,
    offset: &mut u64,
) -> R<usize> {
    let (term, new_offset) = parse_offset(sh, def, comp)?;
    *offset = offset.wrapping_add(new_offset.wrapping_mul(base_mul));
    let Some((tdef, tcomp, tmul)) = term else { return Ok(0) };
    let mul = tmul.wrapping_mul(base_mul);
    let bits = sh.def(def).bits as u32;
    if left >= 2
        && bits == sh.def(tdef).bits as u32
        && matches!(sh.instr(sh.def_instr(tdef)).kind, Kind::Alu { op: NirOp::Iadd, .. })
    {
        let src0 = chase(sh, tdef, tcomp, 0);
        let src1 = chase(sh, tdef, tcomp, 1);
        let mut amount = parse_entry_key_from_offset(sh, terms, size, left - 1, src0, mul, offset)?;
        amount += parse_entry_key_from_offset(sh, terms, size + amount, left - amount, src1, mul, offset)?;
        return Ok(amount);
    }
    let t = Term { def: tdef, comp: tcomp, mul: sign_extend(mul, bits) as u64, lsbz: 0 };
    add_to_entry_key(terms, size, t)
}

/// `parse_entry_offset` (:759-785) with `create_entry_key_from_offset`
/// (:665-688) and `fill_in_offset_defs` (:550-565): the address as a sum
/// of terms and a constant, each term's known low zero bits from the
/// pass's `numlsb_ht` (a phi's the least of its sources', a loop header's
/// cycle resolved as Mesa does: range_analysis.rs).
fn parse_entry_offset<'a>(sh: &Shader<'_, 'a>, ht: &mut RangeHt<'a>, e: &mut Entry, base_src: i32) -> R<()> {
    e.offset = 0;
    e.nterms = 0;
    let s = sh.instr_src(e.instr, base_src as u32);
    let def = sh.src_def(s);
    let base_bits = sh.def(def).bits as u32;
    let mut offset = 0u64;
    e.nterms = parse_entry_key_from_offset(sh, &mut e.terms, 0, 32, (def, 0), 1, &mut offset)?;
    e.offset = sign_extend(offset, base_bits);
    for t in &mut e.terms[..e.nterms] {
        t.lsbz = range_analysis::num_lsb_zero(sh, ht, (t.def, t.comp))?.min(64) as u8;
    }
    Ok(())
}

fn sign_extend(v: u64, bits: u32) -> i64 {
    if bits >= 64 {
        v as i64
    } else {
        ((v << (64 - bits)) as i64) >> (64 - bits)
    }
}

/// `calc_alignment` (:722-757).
fn calc_alignment(sh: &Shader, e: &mut Entry) {
    let mut align_mul = 31u32;
    for t in &e.terms[..e.nterms] {
        let lsb_zero = u32::from(t.lsbz);
        if lsb_zero == 64 {
            continue;
        }
        let stride = t.mul << lsb_zero;
        if stride != 0 {
            align_mul = align_mul.min(stride.trailing_zeros() + 1);
        }
    }
    e.align_mul = 1u32 << (align_mul - 1);
    let mul = sh.index(e.instr, NirIndex::AlignMul).unwrap_or(0) as u32;
    if e.align_mul >= mul {
        e.align_offset = (e.offset as u64 % e.align_mul as u64) as u32;
    } else {
        e.align_mul = mul;
        e.align_offset = sh.index(e.instr, NirIndex::AlignOffset).unwrap_or(0) as u32;
    }
}

/// `create_entry` (:787-833).
fn create_entry<'a>(sh: &Shader<'_, 'a>, ht: &mut RangeHt<'a>, i: InstrId, index: i32) -> R<Option<Entry>> {
    let Kind::Intrinsic { op, num_components, .. } = sh.instr(i).kind else { return Ok(None) };
    let Some((mode, resource_src, base_src, value_src)) = info(op) else { return Ok(None) };
    let is_store = value_src >= 0;
    let bit_size = if is_store {
        sh.def(sh.src_def(sh.instr_src(i, value_src as u32))).bits as u32
    } else {
        sh.def(sh.instr(i).def).bits as u32
    };
    let num = if is_store {
        num_components as u32
    } else {
        /* nir_def_last_component_read + 1, 1 at least */
        let read = sh.def_components_read(sh.instr(i).def);
        (32 - read.leading_zeros()).max(1)
    };
    let mut e = Entry {
        instr: i,
        index,
        is_store,
        mode,
        resource: if resource_src >= 0 { sh.src_def(sh.instr_src(i, resource_src as u32)) } else { DefId::NONE },
        terms: [Term { def: DefId::NONE, comp: 0, mul: 0, lsbz: 0 }; MAX_TERMS],
        nterms: 0,
        offset: 0,
        align_mul: 0,
        align_offset: 0,
        num_components: num,
        bit_size: if bit_size == 1 { 32 } else { bit_size },
        access: sh.index(i, NirIndex::Access).unwrap_or(0),
    };
    parse_entry_offset(sh, ht, &mut e, base_src)?;
    calc_alignment(sh, &mut e);
    Ok(Some(e))
}

/// `nir_round_up_components`.
fn round_up_components(n: u32) -> u32 {
    match n {
        0..=4 => n,
        5..=8 => 8,
        9..=16 => 16,
        _ => n,
    }
}

/// `nir_num_components_valid`.
fn num_components_valid(n: u32) -> bool {
    matches!(n, 1..=4 | 8 | 16)
}

/// `nir_combined_align`.
fn combined_align(align_mul: u32, align_offset: u32) -> u32 {
    if align_offset == 0 {
        align_mul
    } else {
        align_mul.min(1 << align_offset.trailing_zeros())
    }
}

/// `mem_vectorize_cb` (bifrost_nir.c:180-198).
fn mem_vectorize_cb(align_mul: u32, align_offset: u32, bit_size: u32, num_components: u32, hole_size: i64) -> bool {
    if hole_size > 0 || num_components > 4 {
        return false;
    }
    let bytes = num_components * (bit_size / 8);
    bytes <= combined_align(align_mul, align_offset) && bytes <= 16
}

/// `new_bitsize_acceptable` (:876-933) up to the callback, the store
/// checks included.
fn new_bitsize_acceptable(new_bit_size: u32, low: &Entry, high: &Entry, size: u32, low_ncomps: u32) -> bool {
    if !size.is_multiple_of(new_bit_size) {
        return false;
    }
    let mut n = (size / new_bit_size).max(1);
    if !low.is_store {
        n = round_up_components(n);
    }
    if !num_components_valid(n) {
        return false;
    }
    let high_offset = high.offset - low.offset;
    if low.is_store && high_offset % (new_bit_size as i64 / 8) != 0 {
        return false;
    }
    let low_size = (low_ncomps * low.bit_size / 8) as i64;
    let hole_size = high_offset - low_size;
    if !mem_vectorize_cb(low.align_mul, low.align_offset, new_bit_size, size / new_bit_size, hole_size) {
        return false;
    }
    if low.is_store
        && (!(low.num_components * low.bit_size).is_multiple_of(new_bit_size)
            || !(high.num_components * high.bit_size).is_multiple_of(new_bit_size))
    {
        return false;
    }
    true
}

/// The bit size `try_vectorize` (:1515-1580) finds for combining `low`
/// and `high`, in its order: `low`'s, `high`'s, then 64 down to 8; `None`
/// when the callback takes none (the checks before it that can only say
/// no are left out, see the file's comment).
fn new_bit_size(sh: &Shader, low: &Entry, high: &Entry) -> Option<u32> {
    if low.access != high.access || low.is_store != high.is_store {
        return None;
    }
    let (Kind::Intrinsic { op: a, .. }, Kind::Intrinsic { op: b, .. }) =
        (sh.instr(low.instr).kind, sh.instr(high.instr).kind)
    else {
        return None;
    };
    if a != b {
        return None;
    }
    let diff = (high.offset - low.offset) as u64;
    let low_size = low.num_components * low.bit_size;
    let high_size = high.num_components * high.bit_size;
    let new_size = (diff as u32 * 8 + high_size).max(low_size);
    let low_ncomps = match sh.instr(low.instr).kind {
        Kind::Intrinsic { num_components, .. } => num_components as u32,
        _ => 0,
    };
    if new_bitsize_acceptable(low.bit_size, low, high, new_size, low_ncomps) {
        return Some(low.bit_size);
    }
    if low.bit_size != high.bit_size && new_bitsize_acceptable(high.bit_size, low, high, new_size, low_ncomps) {
        return Some(high.bit_size);
    }
    /* no access here is ACCESS_ATOMIC (a load_ubo or a store_global) */
    let mut bits = 64;
    while bits >= 8 {
        if bits != low.bit_size
            && bits != high.bit_size
            && new_bitsize_acceptable(bits, low, high, new_size, low_ncomps)
        {
            return Some(bits);
        }
        bits /= 2;
    }
    None
}

/// `vectorize_entries` (:1743-1771) on one group: sorted by offset, then
/// by index (`sort_entries`, :300-318), combined while a round combines
/// (`vectorize_sorted_entries`), then `update_align` of what is left.
/// Returns (progress, whether a pair was combined).
fn vectorize_group<'a>(sh: &mut Shader<'_, 'a>, group: &mut [Entry]) -> R<(bool, bool)> {
    /* the index breaks every tie: a total order, which any sort gives
     * alike */
    group.sort_unstable_by(|a, b| a.offset.cmp(&b.offset).then(a.index.cmp(&b.index)));
    /* the sorted util_dynarray (:1747-1751), its combined entries NULL */
    let arena = sh.arena;
    let mut slots = AVec::<Option<Entry>>::with_capacity(arena, group.len()).map_err(|_| MaliError::OutOfScratch)?;
    for e in group.iter() {
        slots.push(arena, Some(*e)).map_err(|_| MaliError::OutOfScratch)?;
    }
    let mut combined = false;
    while vectorize_sorted_entries(sh, slots.as_mut_slice())? {
        combined = true;
    }
    let mut progress = combined;
    for e in slots.as_slice().iter().flatten() {
        let mul = sh.index(e.instr, NirIndex::AlignMul).unwrap_or(0) as u32;
        let off = sh.index(e.instr, NirIndex::AlignOffset).unwrap_or(0) as u32;
        if e.align_mul != mul || e.align_offset != off {
            sh.set_index(e.instr, NirIndex::AlignMul, e.align_mul as i32);
            sh.set_index(e.instr, NirIndex::AlignOffset, e.align_offset as i32);
            progress = true;
        }
    }
    slots.release(arena);
    Ok((progress, combined))
}

/// `vectorize_sorted_entries` (:1673-1741), the first pass (no
/// `has_shared2_amd`): each entry with each later one close enough; a
/// combined pair leaves the earlier instruction's entry in the low slot.
fn vectorize_sorted_entries(sh: &mut Shader, slots: &mut [Option<Entry>]) -> R<bool> {
    let mut progress = false;
    for fi in 0..slots.len() {
        let Some(mut low) = slots[fi] else { continue };
        for si in fi + 1..slots.len() {
            let Some(high) = slots[si] else { continue };
            let (first, second) = if low.index < high.index { (low, high) } else { (high, low) };
            let diff = (high.offset - low.offset) as u64;
            let max_hole = if first.is_store { 0 } else { 28 };
            let low_size = (low.bit_size / 8 * low.num_components) as u64;
            if diff > max_hole + low_size {
                continue;
            }
            if let Some(merged) = try_vectorize(sh, &low, &high, &first, &second)? {
                low = merged;
                slots[si] = None;
                progress = true;
            }
        }
        slots[fi] = Some(low);
    }
    Ok(progress)
}

/// `try_vectorize` (:1515-1580) for loads, returning the combined entry.
/// UBO loads alias nothing (`check_for_aliasing`, :1357-1361). Refused by
/// name when the callback takes a pair this port does not combine: stores
/// (`vectorize_stores`), access flags (`can_vectorize`'s checks of them)
/// and an entry of a predecessor block (the robustness and speculation
/// checks, :1479-1486, :1525-1530).
fn try_vectorize(sh: &mut Shader, low: &Entry, high: &Entry, first: &Entry, second: &Entry) -> R<Option<Entry>> {
    /* can_vectorize (:1466-1513): panfrost's bounds_checked_modes is
     * empty, so an entry of the predecessors pairs only with one that can
     * speculate (:1479-1486). */
    if first.index == -1 && !instr_can_speculate(sh, second.instr)? {
        return Ok(None);
    }
    let Some(new_bit_size) = new_bit_size(sh, low, high) else {
        return Ok(None);
    };
    let refused = |shape| Err(PassError::Refused { pass: PASS, shape });
    if first.is_store {
        return refused("two stores the callback lets it combine (vectorize_stores is not ported)");
    }
    if first.access != 0 || second.access != 0 {
        /* ACCESS_KEEP_SCALAR and ACCESS_VOLATILE stop it (:1469-1491) */
        return refused("a load with access flags the callback lets it combine");
    }
    /* get_offset_diff (:1381-1389) */
    let diff = (high.offset - low.offset) as u32;
    /* No robust mode here: only a high entry from the predecessors, which
     * hoists the low load, needs the check (:1523-1527). */
    if high.index == -1 && check_for_robustness(sh, low, diff as u64) {
        return Ok(None);
    }
    let new_size = (diff * 8 + high.num_components * high.bit_size).max(low.num_components * low.bit_size);
    /* calc_new_num_components (:855-872) */
    let new_num_components = round_up_components((new_size / new_bit_size).max(1));
    vectorize_loads(sh, low, high, first, second, (new_bit_size, new_num_components), diff * 8).map(Some)
}

/// `nir_instr_can_speculate` (nir.c:2958-2993) of an access here (an
/// intrinsic with an access index).
fn instr_can_speculate(sh: &Shader, i: InstrId) -> R<bool> {
    if !intrinsic_can_reorder(sh, i)? {
        return Ok(false);
    }
    Ok(match sh.index(i, NirIndex::Access) {
        Some(access) => access & ACCESS_CAN_SPECULATE != 0,
        None => true,
    })
}

/// `calc_gcd` (:1390-1399), with its `int` temporary.
fn calc_gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let tmp_a = a as i32;
        a = b;
        b = (tmp_a as i64 as u64) % b;
    }
    a
}

/// `addition_wraps` (:1407-1412).
fn addition_wraps(a: u64, b: u64, bits: u32) -> bool {
    let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
    (a.wrapping_add(b) & mask) < (a & mask)
}

/// `check_for_robustness` (:1414-1452): whether the low access's offset
/// plus `high_offset` could wrap around, from the alignment, then from
/// the strides of the offset's terms.
fn check_for_robustness(sh: &Shader, low: &Entry, high_offset: u64) -> bool {
    let align_mul = low.align_mul as u64;
    let max_low = (u64::MAX / align_mul * align_mul).wrapping_add(low.align_offset as u64);
    if !addition_wraps(max_low, high_offset, 64) {
        return false;
    }
    /* base_src is set for both intrinsics here (:1433-1434) */
    let mut stride = 0u64;
    for t in &low.terms[..low.nterms] {
        let lsb_zero = u32::from(t.lsbz);
        if lsb_zero != 64 {
            stride = calc_gcd(t.mul << lsb_zero, stride);
        }
    }
    let base_src = info_base_src(sh, low.instr);
    let addition_bits = sh.def(sh.src_def(sh.instr_src(low.instr, base_src))).bits as u32;
    let mut max_low = low.offset as u64;
    let mask = if addition_bits >= 64 { u64::MAX } else { (1u64 << addition_bits) - 1 };
    /* a stride of 0 keeps the offset */
    if let Some(q) = mask.checked_div(stride) {
        max_low = (q * stride).wrapping_add((low.offset as u64) % stride);
    }
    addition_wraps(max_low, high_offset, addition_bits)
}

/// The base (offset) source of an access here (`info->base_src`).
fn info_base_src(sh: &Shader, i: InstrId) -> u32 {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return 0 };
    info(op).map_or(0, |x| x.2 as u32)
}

/// Whether `a` is `b` or before it in program order (`hoist_base_addr`'s
/// block and instruction indices, :968-972).
fn at_or_before(sh: &Shader, a: InstrId, b: InstrId) -> bool {
    let (ba, bb) = (sh.instr(a).block, sh.instr(b).block);
    if ba != bb {
        return sh.block(ba).index < sh.block(bb).index;
    }
    let mut i = a;
    while !i.is_none() {
        if i == b {
            return true;
        }
        i = sh.instr_next(i);
    }
    false
}

/// `hoist_base_addr` (:965-990): the offset computation (load_const and
/// ALU) moved before `instr`, sources first.
fn hoist_base_addr(sh: &mut Shader, instr: InstrId, to_hoist: InstrId) -> R<()> {
    if at_or_before(sh, to_hoist, instr) {
        return Ok(());
    }
    match sh.instr(to_hoist).kind {
        Kind::LoadConst { .. } => {}
        Kind::Alu { .. } => {
            for n in 0..sh.instr_num_srcs(to_hoist) {
                let d = sh.src_def(sh.instr_src(to_hoist, n));
                hoist_base_addr(sh, instr, sh.def_instr(d))?;
            }
        }
        _ => return Err(PassError::Refused { pass: PASS, shape: "an offset made by other than ALU and constants" }),
    }
    sh.instr_move(Cursor::BeforeInstr(instr), to_hoist)?;
    Ok(())
}

/// `vectorize_loads` (:993-1114) of two `load_ubo`s: `first`'s def
/// becomes the combined load of `new_bit_size` bits, each old load's
/// value is extracted from it with `nir_extract_bits` (padded by undefs
/// at the top of the shader, which `nir_opt_dce` removes), `first` takes
/// `low`'s offset (hoisted before it) and the combined range, and
/// `second` is removed. `new` is (`new_bit_size`, `new_num_components`).
fn vectorize_loads(
    sh: &mut Shader,
    low: &Entry,
    high: &Entry,
    first: &Entry,
    second: &Entry,
    (new_bit_size, new_num_components): (u32, u32),
    high_start: u32,
) -> R<Entry> {
    let old_low_n = intrinsic_ncomps(sh, low.instr);
    let old_high_n = intrinsic_ncomps(sh, high.instr);
    let low_def = sh.instr(low.instr).def;
    let high_def = sh.instr(high.instr).def;
    let data = sh.instr(first.instr).def;
    let first_is_low = first.instr == low.instr;

    let mut b = Builder::at(sh, Cursor::AfterInstr(first.instr));
    b.sh.def_mut(data).comps = new_num_components as u8;
    b.sh.def_mut(data).bits = new_bit_size as u8;
    let low_undef = b.undef(old_low_n as u8, low.bit_size as u8)?;
    let high_undef = b.undef(old_high_n as u8, high.bit_size as u8)?;
    let low_value = extract_bits(&mut b, &[data, low_undef], 0, old_low_n, low.bit_size, PASS)?;
    let high_value = extract_bits(&mut b, &[data, high_undef], high_start, old_high_n, high.bit_size, PASS)?;
    /* not booleans (a boolean uniform is a 32-bit load and a b2b1):
     * nir_mov */
    let low_value = b.alu(NirOp::Mov, &[low_value.into()])?;
    let high_value = b.alu(NirOp::Mov, &[high_value.into()])?;

    if first_is_low {
        let after = sh.def_instr(high_value);
        sh.def_rewrite_uses_after_instr(low_def, low_value, after);
        sh.def_rewrite_uses(high_def, high_value);
    } else {
        sh.def_rewrite_uses(low_def, low_value);
        sh.def_rewrite_uses_after(high_def, high_value);
    }

    /* update the intrinsic */
    if let Kind::Intrinsic { ref mut num_components, .. } = sh.instr_mut(first.instr).kind {
        *num_components = new_num_components as u8;
    }
    let read = sh.def_components_read(data);
    let mut merged = *first;
    merged.num_components = 32 - read.leading_zeros();
    merged.bit_size = new_bit_size;

    /* the offset (base_src 1) */
    if !first_is_low {
        let base = sh.src_def(sh.instr_src(low.instr, 1));
        hoist_base_addr(sh, first.instr, sh.def_instr(base))?;
        let s = sh.instr_src(first.instr, 1);
        sh.src_rewrite(s, base);
    }

    /* the range */
    let range_base = |i| sh.index(i, NirIndex::RangeBase).unwrap_or(0) as u32;
    let range = |i| sh.index(i, NirIndex::Range).unwrap_or(0) as u32;
    let old_low_range_base = range_base(low.instr);
    let old_high_range_base = range_base(high.instr);
    let old_low_range_end = old_low_range_base + range(low.instr);
    let old_high_range_end = old_high_range_base + range(high.instr);
    let old_low_size = old_low_n * low.bit_size / 8;
    let old_high_size = old_high_n * high.bit_size / 8;
    let old_combined_size = old_low_size.max(high_start / 8 + old_high_size);
    let old_combined_range = old_low_range_end.max(old_high_range_end) - old_low_range_base;
    let new_size = new_num_components * new_bit_size / 8;
    let new_range = (old_combined_range as i64 + new_size as i64 - old_combined_size as i64) as i32;
    sh.set_index(first.instr, NirIndex::RangeBase, old_low_range_base as i32);
    sh.set_index(first.instr, NirIndex::Range, new_range);

    merged.terms = low.terms;
    merged.nterms = low.nterms;
    merged.offset = low.offset;
    merged.align_mul = low.align_mul;
    merged.align_offset = low.align_offset;
    sh.instr_remove(second.instr);
    Ok(merged)
}

fn intrinsic_ncomps(sh: &Shader, i: InstrId) -> u32 {
    match sh.instr(i).kind {
        Kind::Intrinsic { num_components, .. } => num_components as u32,
        _ => 0,
    }
}

/// `nir_opt_load_store_vectorize` with panfrost's options
/// (bifrost_nir.c:298-310): the alignment of each access updated; refused
/// when two accesses would be combined.
pub fn opt_load_store_vectorize<'a>(sh: &mut Shader<'_, 'a>) -> R<bool> {
    sh.index_blocks();
    let mut nblocks = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        nblocks += 1;
        b = sh.block_cf_tree_next(b);
    }
    /* per block: the last load entry of each mode (`struct block_ctx`) */
    let last = sh.arena.alloc_filled(nblocks + 1, [None::<InstrId>; 2]).map_err(|_| MaliError::OutOfScratch)?;
    /* the pass's numlsb_ht, kept across its blocks (:2011) */
    let mut ht = RangeHt::new();
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        match process_block(sh, &mut ht, block, last) {
            Ok(p) => progress |= p,
            Err(e) => {
                ht.release(sh);
                return Err(e);
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    ht.release(sh);
    /* nir_progress(true, impl, control_flow | live_defs) */
    sh.metadata_preserve(metadata::CONTROL_FLOW | metadata::LIVE_DEFS);
    Ok(progress)
}

/// `process_block` (:1922-1993).
fn process_block<'a>(
    sh: &mut Shader<'_, 'a>,
    ht: &mut RangeHt<'a>,
    block: BlockId,
    last: &mut [[Option<InstrId>; 2]],
) -> R<bool> {
    let oom = |_| PassError::from(MaliError::OutOfScratch);
    let arena = sh.arena;
    /* the block's entries in the order they are made (Mesa's linear
     * allocator, :1830, and the util_dynarray of each key, :1843-1868) */
    let mut entries = AVec::<Entry>::new();
    /* add_entries_from_predecessor (:1871-1920) */
    let parent = sh.cf(sh.block(block).cf).parent;
    let lp = if !parent.is_none()
        && matches!(sh.cf(parent).kind, CfKind::Loop { .. })
        && sh.cf_tree_first(parent) == block
    {
        parent
    } else {
        CfId::NONE
    };
    for mode in [MODE_UBO, MODE_GLOBAL] {
        let mut entry: Option<InstrId> = None;
        if !lp.is_none() {
            /* A loop header: the last entry of the preheader, unless it
             * may not be reordered and a store in the loop could reach it
             * by the back edge. */
            let preheader = super::opt_loop::block_cf_tree_prev(sh, block);
            entry = last[sh.block(preheader).index as usize][mode];
            if let Some(i) = entry {
                let can_reorder = sh.index(i, NirIndex::Access).unwrap_or(0) & ACCESS_CAN_REORDER != 0
                    || intrinsic_can_reorder(sh, i)?;
                if !can_reorder && sh.loop_has_back_edge(lp) {
                    entry = None;
                }
            }
        } else {
            /* the predecessors' last load, if they all have the same one */
            let mut first = true;
            for &p in sh.block_preds(block) {
                let pe = last[sh.block(p).index as usize][mode];
                if !first && entry != pe {
                    entry = None;
                    break;
                }
                entry = pe;
                first = false;
            }
        }
        if let Some(i) = entry {
            if let Some(e) = create_entry(sh, ht, i, -1)? {
                entries.push(arena, e).map_err(oom)?;
            }
        }
    }
    /* handle_barrier (:1773-1838): of its intrinsics only demote and
     * demote_if are in the table; they release (the stores before them
     * pair apart, and a store pair is refused) and do not acquire, so the
     * loads here do not see them. */
    let mut index = 0;
    for i in sh.block_instrs(block) {
        index += 1;
        if let Kind::Intrinsic { op, .. } = sh.instr(i).kind {
            if matches!(op, NirIntrinsic::StoreDeref | NirIntrinsic::LoadDeref) {
                continue;
            }
        }
        if let Some(e) = create_entry(sh, ht, i, index)? {
            entries.push(arena, e).map_err(oom)?;
        }
    }
    let mut progress = false;
    let made_before = sh.num_instrs();
    let mut several_combined = false;
    let n = entries.len();
    let done = arena.alloc_filled(n, false).map_err(oom)?;
    let mut group = AVec::<Entry>::new();
    for mode in [MODE_UBO, MODE_GLOBAL] {
        let mut groups_combined = false;
        for is_store in [false, true] {
            /* the groups by key, in the order they first appear */
            done.fill(false);
            for k in 0..n {
                let e = entries[k];
                if done[k] || e.mode != mode || e.is_store != is_store {
                    continue;
                }
                group.truncate(0);
                for (j, d) in done.iter_mut().enumerate().skip(k) {
                    let o = entries[j];
                    if o.mode == mode && o.is_store == is_store && o.same_key(&e) {
                        group.push(arena, o).map_err(oom)?;
                        *d = true;
                    }
                }
                let (p, combined) = vectorize_group(sh, group.as_mut_slice())?;
                progress |= p;
                if combined {
                    /* Mesa walks its hash table of groups, whose order
                     * decides where each group's undefs go: checked below */
                    several_combined |= groups_combined;
                    groups_combined = true;
                }
            }
        }
        /* the block's last load entry of the mode, after the loads */
        /* (a load a combination removed has left the list) */
        if let Some(e) = entries.as_slice().iter().rev().find(|e| e.mode == mode && sh.instr(e.instr).linked) {
            if !e.is_store {
                last[sh.block(block).index as usize][mode] = Some(e.instr);
            }
        }
    }
    group.release(arena);
    // SAFETY: `done` is not read after this; nothing else refers to it.
    unsafe { arena.give_back(done) };
    entries.release(arena);
    if several_combined {
        order_free(sh, made_before)?;
    }
    Ok(progress)
}

/// Two groups of one block combined: Mesa combines them in the order of
/// its hash table of groups (`vectorize_entries`, :1743-1771), which only
/// decides the order of their padding undefs at the top of the impl
/// (`vectorize_loads`, :1015-1020; each combination's other instructions
/// go after its own loads, and Mesa numbers the defs again before the
/// selection, bifrost_compile.c:4419-4423). Undefs nothing reads are
/// removed by `nir_opt_dce` whatever their order, so the combination is
/// taken when every undef this block's combinations made is unread; else
/// it is refused (the hash table's order is not ported).
fn order_free(sh: &Shader, made_before: usize) -> R<()> {
    for k in made_before..sh.num_instrs() {
        let i = InstrId(k as u32);
        let ins = sh.instr(i);
        if ins.linked && matches!(ins.kind, Kind::Undef) && !sh.def_is_unused(ins.def) {
            return Err(PassError::Refused {
                pass: PASS,
                shape: "two groups of one block combined with a padding undef read (the hash table order is not \
                        ported)",
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::opt_load_store_vectorize;

    /// The viewport's two `load_ubo`s of UBO 1 at constant offsets take
    /// `NIR_ALIGN_MUL_MAX` and the offset; they are too far apart to join
    /// (a hole of 4 bytes, `mem_vectorize_cb`), and the position's stores
    /// in the IDVS `if` keep their alignment (their base is an address of
    /// unknown low bits). algfold_189_half (vertex), the
    /// nir_opt_load_store_vectorize of bi_optimize_late (bifrost_nir.c:310).
    #[test]
    fn constant_offsets_give_the_alignment() {
        check(Stage::Vertex, BEFORE, Some(AFTER), &mut opt_load_store_vectorize);
    }

    const BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = load_const (0x00000001)
    32x3   %3 = @load_ubo (%2 (0x1), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32     %4 = load_const (0x00000010 = 16)
    32x3   %5 = @load_ubo (%2 (0x1), %4 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32     %6 = frcp %1.w
    32     %7 = load_const (0x47000000 = 32768.000000)
    32     %8 = load_const (0xc7000000 = -32768.000000)
    32     %9 = fmax %6, %8 (-32768.000000)
    32    %10 = fmin %9, %7 (32768.000000)
    32    %11 = fmul %1.x, %10
    32    %12 = fmul %1.y, %10
    32    %13 = fmul %1.z, %10
    32    %14 = fmul %11, %3.x
    32    %15 = fmul %12, %3.y
    32    %16 = fmul %13, %3.z
    32    %17 = fadd %14, %5.x
    32    %18 = fadd %15, %5.y
    32    %19 = fadd %16, %5.z
    32    %20 = @load_shader_output_pan
    32    %21 = iand %20, %2 (0x1)
    1     %22 = ine %21, %0 (0x0)
                // succs: b1 b2
    if %22 {
        block b1:   // preds: b0
        32    %23 = @load_idvs_output_buf_index_pan
        32    %24 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %25 = @lea_buf_pan (%24 (0x3d000000), %23)
        64    %26 = pack_64_2x32 %25
                    @store_global (%17, %26) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %27 = load_const (0x0000000000000004)
        64    %28 = iadd %27 (0x4), %26
                    @store_global (%18, %28) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %29 = load_const (0x0000000000000008)
        64    %30 = iadd %29 (0x8), %26
                    @store_global (%19, %30) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %31 = load_const (0x000000000000000c = 12)
        64    %32 = iadd %31 (0xc), %26
                    @store_global (%10, %32) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = load_const (0x00000001)
    32x3   %3 = @load_ubo (%2 (0x1), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %4 = load_const (0x00000010 = 16)
    32x3   %5 = @load_ubo (%2 (0x1), %4 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=0, range=4)
    32     %6 = frcp %1.w
    32     %7 = load_const (0x47000000 = 32768.000000)
    32     %8 = load_const (0xc7000000 = -32768.000000)
    32     %9 = fmax %6, %8 (-32768.000000)
    32    %10 = fmin %9, %7 (32768.000000)
    32    %11 = fmul %1.x, %10
    32    %12 = fmul %1.y, %10
    32    %13 = fmul %1.z, %10
    32    %14 = fmul %11, %3.x
    32    %15 = fmul %12, %3.y
    32    %16 = fmul %13, %3.z
    32    %17 = fadd %14, %5.x
    32    %18 = fadd %15, %5.y
    32    %19 = fadd %16, %5.z
    32    %20 = @load_shader_output_pan
    32    %21 = iand %20, %2 (0x1)
    1     %22 = ine %21, %0 (0x0)
                // succs: b1 b2
    if %22 {
        block b1:   // preds: b0
        32    %23 = @load_idvs_output_buf_index_pan
        32    %24 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %25 = @lea_buf_pan (%24 (0x3d000000), %23)
        64    %26 = pack_64_2x32 %25
                    @store_global (%17, %26) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %27 = load_const (0x0000000000000004)
        64    %28 = iadd %27 (0x4), %26
                    @store_global (%18, %28) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %29 = load_const (0x0000000000000008)
        64    %30 = iadd %29 (0x8), %26
                    @store_global (%19, %30) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %31 = load_const (0x000000000000000c = 12)
        64    %32 = iadd %31 (0xc), %26
                    @store_global (%10, %32) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    /// Four scalar loads of one matrix column join into one `load_ubo`
    /// of four components, three combinations deep: each one's values
    /// extracted after it (`nir_extract_bits` and `nir_mov`), its undefs
    /// at the top, its range the column's. uniload_vs_mat4col (vertex),
    /// Mesa's prints around the nir_opt_load_store_vectorize of
    /// bi_optimize_late (`NIR_DEBUG=print_vs` on the drm-shim).
    #[test]
    fn scalar_loads_of_a_column_combine() {
        check(Stage::Vertex, COLUMN_BEFORE, Some(COLUMN_AFTER), &mut opt_load_store_vectorize);
    }

    const COLUMN_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %2 = load_const (0x00000020 = 32)
    32     %3 = @load_ubo (%0 (0x0), %2 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %4 = load_const (0x00000024 = 36)
    32     %5 = @load_ubo (%0 (0x0), %4 (0x24)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = load_const (0x00000028 = 40)
    32     %7 = @load_ubo (%0 (0x0), %6 (0x28)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %8 = load_const (0x0000002c = 44)
    32     %9 = @load_ubo (%0 (0x0), %8 (0x2c)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %10 = fmul %3, %1
    32    %11 = fmul %5, %1
    32    %12 = fmul %7, %1
    32    %13 = fmul %9, %1
    32    %14 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %15 = fadd %10, %14
    32    %16 = fadd %11, %14
    32    %17 = fadd %12, %14
    32    %18 = fadd %13, %14
    32    %19 = load_const (0x00000001)
    32x3  %20 = @load_ubo (%19 (0x1), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %21 = load_const (0x00000010 = 16)
    32x3  %22 = @load_ubo (%19 (0x1), %21 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %23 = frcp %18
    32    %24 = load_const (0x47000000 = 32768.000000)
    32    %25 = load_const (0xc7000000 = -32768.000000)
    32    %26 = fmax %23, %25 (-32768.000000)
    32    %27 = fmin %26, %24 (32768.000000)
    32    %28 = fmul %15, %27
    32    %29 = fmul %16, %27
    32    %30 = fmul %17, %27
    32    %31 = fmul %28, %20.x
    32    %32 = fmul %29, %20.y
    32    %33 = fmul %30, %20.z
    32    %34 = fadd %31, %22.x
    32    %35 = fadd %32, %22.y
    32    %36 = fadd %33, %22.z
    32    %37 = @load_shader_output_pan
    32    %38 = iand %37, %19 (0x1)
    1     %39 = ine %38, %0 (0x0)
                // succs: b1 b2
    if %39 {
        block b1:   // preds: b0
        32    %40 = @load_idvs_output_buf_index_pan
        32    %41 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %42 = @lea_buf_pan (%41 (0x3d000000), %40)
        64    %43 = pack_64_2x32 %42
                    @store_global (%34, %43) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %44 = load_const (0x0000000000000004)
        64    %45 = iadd %44 (0x4), %43
                    @store_global (%35, %45) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %46 = load_const (0x0000000000000008)
        64    %47 = iadd %46 (0x8), %43
                    @store_global (%36, %47) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %48 = load_const (0x000000000000000c = 12)
        64    %49 = iadd %48 (0xc), %43
                    @store_global (%27, %49) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const COLUMN_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = undefined
    32x3   %1 = undefined
    32     %2 = undefined
    32x2   %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = load_const (0x00000000)
    32     %7 = @load_input (%6 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %8 = load_const (0x00000020 = 32)
    32x4   %9 = @load_ubo (%6 (0x0), %8 (0x20)) (access=none, align_mul=1073741824, align_offset=32, range_base=0, range=64)
    32    %10 = mov %9.x
    32    %11 = mov %9.y
    32    %12 = mov %9.z
    32x3  %13 = vec3 %10, %11, %12
    32    %14 = mov %9.w
    32    %15 = mov %14
    32x3  %16 = mov %13
    32    %17 = mov %15
    32    %18 = mov %16.x
    32    %19 = mov %16.y
    32x2  %20 = vec2 %18, %19
    32    %21 = mov %16.z
    32    %22 = mov %21
    32x2  %23 = mov %20
    32    %24 = mov %22
    32    %25 = mov %23.x
    32    %26 = mov %25
    32    %27 = mov %23.y
    32    %28 = mov %27
    32    %29 = mov %26
    32    %30 = mov %28
    32    %31 = load_const (0x00000024 = 0.000000 = 36)
    32    %32 = load_const (0x00000028 = 0.000000 = 40)
    32    %33 = load_const (0x0000002c = 0.000000 = 44)
    32    %34 = fmul %29, %7
    32    %35 = fmul %30, %7
    32    %36 = fmul %24, %7
    32    %37 = fmul %17, %7
    32    %38 = @load_ubo (%6 (0x0), %6 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=64)
    32    %39 = fadd %34, %38
    32    %40 = fadd %35, %38
    32    %41 = fadd %36, %38
    32    %42 = fadd %37, %38
    32    %43 = load_const (0x00000001)
    32x3  %44 = @load_ubo (%43 (0x1), %6 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %45 = load_const (0x00000010 = 16)
    32x3  %46 = @load_ubo (%43 (0x1), %45 (0x10)) (access=none, align_mul=1073741824, align_offset=16, range_base=0, range=4)
    32    %47 = frcp %42
    32    %48 = load_const (0x47000000 = 32768.000000)
    32    %49 = load_const (0xc7000000 = -32768.000000)
    32    %50 = fmax %47, %49 (-32768.000000)
    32    %51 = fmin %50, %48 (32768.000000)
    32    %52 = fmul %39, %51
    32    %53 = fmul %40, %51
    32    %54 = fmul %41, %51
    32    %55 = fmul %52, %44.x
    32    %56 = fmul %53, %44.y
    32    %57 = fmul %54, %44.z
    32    %58 = fadd %55, %46.x
    32    %59 = fadd %56, %46.y
    32    %60 = fadd %57, %46.z
    32    %61 = @load_shader_output_pan
    32    %62 = iand %61, %43 (0x1)
    1     %63 = ine %62, %6 (0x0)
                // succs: b1 b2
    if %63 {
        block b1:   // preds: b0
        32    %64 = @load_idvs_output_buf_index_pan
        32    %65 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %66 = @lea_buf_pan (%65 (0x3d000000), %64)
        64    %67 = pack_64_2x32 %66
                    @store_global (%58, %67) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %68 = load_const (0x0000000000000004)
        64    %69 = iadd %68 (0x4), %67
                    @store_global (%59, %69) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %70 = load_const (0x0000000000000008)
        64    %71 = iadd %70 (0x8), %67
                    @store_global (%60, %71) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %72 = load_const (0x000000000000000c = 12)
        64    %73 = iadd %72 (0xc), %67
                    @store_global (%51, %73) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    /// The blend shader's four scalar loads of the blend constants (as
    /// `nir_lower_mem_access_bit_sizes` split them) join into one vec4 load,
    /// three joins of the first load with the next (`vectorize_loads`): the
    /// load widened, each old value taken out of it by `nir_extract_bits` and
    /// a `mov`, the padding undefs at the top. tools/mali/testdata/
    /// blend_stream_c_ic.txt (`pan_shc --blend`, a constant colour against
    /// its inverse), the nir_opt_load_store_vectorize of bi_optimize_late.
    #[test]
    fn the_blend_constants_join_into_one_load() {
        check(Stage::Fragment, BLEND_BEFORE, Some(BLEND_AFTER), &mut opt_load_store_vectorize);
    }

    const BLEND_BEFORE: &str = r"impl main {
    block b0:   // preds:
    16x4   %0 = @load_blend_input_pan (io location=FRAG_RESULT_DATA0 slots=1, dest_type=float16)
    32     %1 = @load_cumulative_coverage_pan
    32     %2 = load_const (0x0000001f = 31)
    32     %3 = iand %1, %2 (0x1f)
    32     %4 = load_const (0xff000000 = -1.701412e+38 = -16777216 = 4278190080)
    32     %5 = load_const (0x000ed000 = 0.000000 = 970752)
    16x4   %6 = @load_tile_pan (%4 (0xff000000), %3, %5 (0xed000)) (access=none, dest_type=float16, io location=FRAG_RESULT_DATA0 slots=1)
    32     %7 = load_const (0x00000001 = 0.000000)
    32     %8 = load_const (0x00000000)
    32     %9 = @load_ubo (%7 (0x1), %8 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %10 = load_const (0x00000004)
    32    %11 = @load_ubo (%7 (0x1), %10 (0x4)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %12 = load_const (0x00000008)
    32    %13 = @load_ubo (%7 (0x1), %12 (0x8)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %14 = load_const (0x0000000c = 12)
    32    %15 = @load_ubo (%7 (0x1), %14 (0xc)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32x2  %16 = vec2 %9, %11
    32x2  %17 = vec2 %13, %15
    32x4  %18 = vec4 %9, %11, %13, %15
    16x2  %19 = f2f16 %16
    16x2  %20 = f2f16 %17
    16x2  %21 = fsat %0.xy
    16x2  %22 = fsat %0.zw
    16x2  %23 = fsat %19
    16x2  %24 = fsat %20
    16x2  %25 = fmul %21, %23
    16x2  %26 = fneg %23
    16    %27 = load_const (0x3c00 = 1.000000)
    16x2  %28 = fadd %26, %27 (1.000000).xx
    16x2  %29 = fmul %6.xy, %28
    16x2  %30 = fadd %25, %29
    16x2  %31 = fmul %22, %24
    16x2  %32 = fneg %24
    16x2  %33 = fadd %32, %27 (1.000000).xx
    16x2  %34 = fmul %6.zw, %33
    16x2  %35 = fadd %31, %34
    64    %36 = load_const (0x000ed00000000019 = 0.000000 = 4169348092526617)
    16x4  %37 = vec4 %30.x, %30.y, %35.x, %35.y
                @blend_pan (%1, %36 (0xed00000000019), %37) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                @blend_return_pan
                // succs: b1
    block b1:
}
";

    const BLEND_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = undefined
    32x3   %1 = undefined
    32     %2 = undefined
    32x2   %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    16x4   %6 = @load_blend_input_pan (io location=FRAG_RESULT_DATA0 slots=1, dest_type=float16)
    32     %7 = @load_cumulative_coverage_pan
    32     %8 = load_const (0x0000001f = 31)
    32     %9 = iand %7, %8 (0x1f)
    32    %10 = load_const (0xff000000 = -1.701412e+38 = -16777216 = 4278190080)
    32    %11 = load_const (0x000ed000 = 0.000000 = 970752)
    16x4  %12 = @load_tile_pan (%10 (0xff000000), %9, %11 (0xed000)) (access=none, dest_type=float16, io location=FRAG_RESULT_DATA0 slots=1)
    32    %13 = load_const (0x00000001 = 0.000000)
    32    %14 = load_const (0x00000000)
    32x4  %15 = @load_ubo (%13 (0x1), %14 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %16 = mov %15.x
    32    %17 = mov %15.y
    32    %18 = mov %15.z
    32x3  %19 = vec3 %16, %17, %18
    32    %20 = mov %15.w
    32    %21 = mov %20
    32x3  %22 = mov %19
    32    %23 = mov %21
    32    %24 = mov %22.x
    32    %25 = mov %22.y
    32x2  %26 = vec2 %24, %25
    32    %27 = mov %22.z
    32    %28 = mov %27
    32x2  %29 = mov %26
    32    %30 = mov %28
    32    %31 = mov %29.x
    32    %32 = mov %31
    32    %33 = mov %29.y
    32    %34 = mov %33
    32    %35 = mov %32
    32    %36 = mov %34
    32    %37 = load_const (0x00000004 = 0.000000)
    32    %38 = load_const (0x00000008 = 0.000000)
    32    %39 = load_const (0x0000000c = 0.000000 = 12)
    32x2  %40 = vec2 %35, %36
    32x2  %41 = vec2 %30, %23
    32x4  %42 = vec4 %35, %36, %30, %23
    16x2  %43 = f2f16 %40
    16x2  %44 = f2f16 %41
    16x2  %45 = fsat %6.xy
    16x2  %46 = fsat %6.zw
    16x2  %47 = fsat %43
    16x2  %48 = fsat %44
    16x2  %49 = fmul %45, %47
    16x2  %50 = fneg %47
    16    %51 = load_const (0x3c00 = 1.000000)
    16x2  %52 = fadd %50, %51 (1.000000).xx
    16x2  %53 = fmul %12.xy, %52
    16x2  %54 = fadd %49, %53
    16x2  %55 = fmul %46, %48
    16x2  %56 = fneg %48
    16x2  %57 = fadd %56, %51 (1.000000).xx
    16x2  %58 = fmul %12.zw, %57
    16x2  %59 = fadd %55, %58
    64    %60 = load_const (0x000ed00000000019 = 0.000000 = 4169348092526617)
    16x4  %61 = vec4 %54.x, %54.y, %59.x, %59.y
                @blend_pan (%7, %60 (0xed00000000019), %61) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                @blend_return_pan
                // succs: b1
    block b1:
}
";

    /// A highp `float u_a` (32 bits) and a mediump `float u_b` (16 bits)
    /// at the next dword join at 16 bits: 48 bits are no multiple of 32,
    /// and three 16-bit components fit the callback (`try_vectorize`,
    /// :1546-1566). `nir_extract_bits` takes `u_a` back as two 16-bit
    /// channels packed by `pack_32_2x16` (nir_builder.h:1580-1588,
    /// :1444-1447), `u_b` as the third channel. The fragment shader
    /// `precision mediump float; uniform highp float u_a; uniform float
    /// u_b; void main() { gl_FragColor = vec4(u_a, u_b, 0.0, 1.0); }`
    /// drawn on Mesa 26.2.1's drm-shim with `NIR_DEBUG=print_fs`, the
    /// nir_opt_load_store_vectorize of bi_optimize_late.
    #[test]
    fn a_32_bit_and_a_16_bit_uniform_join_at_16_bits() {
        check(Stage::Fragment, PACK_BEFORE, Some(PACK_AFTER), &mut opt_load_store_vectorize);
    }

    const PACK_BEFORE: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000004)
    32     %1 = load_const (0x00000000)
    16     %2 = @load_ubo (%1 (0x0), %0 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
    32     %3 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    16     %4 = f2fmp %3
    16     %5 = load_const (0x0000 = 0.000000)
    16     %6 = load_const (0x3c00 = 1.000000)
    32     %7 = @load_cumulative_coverage_pan
    32     %8 = @atest_pan (%7, %6 (1.000000))
    16x4   %9 = vec4 %4, %2, %5 (0x0), %6 (0x3c00)
    64    %10 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%8, %10, %9) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";

    const PACK_AFTER: &str = r"impl main {
    block b0:   // preds:
    16     %0 = undefined
    32     %1 = undefined
    32     %2 = load_const (0x00000004 = 0.000000)
    32     %3 = load_const (0x00000000)
    16x3   %4 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16     %5 = mov %4.x
    16     %6 = mov %4.y
    16x2   %7 = vec2 %5, %6
    32     %8 = pack_32_2x16 %7
    32     %9 = mov %8
    16    %10 = mov %4.z
    16    %11 = mov %10
    32    %12 = mov %9
    16    %13 = mov %11
    16    %14 = f2fmp %12
    16    %15 = load_const (0x0000 = 0.000000)
    16    %16 = load_const (0x3c00 = 1.000000 = 15360)
    32    %17 = @load_cumulative_coverage_pan
    32    %18 = @atest_pan (%17, %16 (0x3c00))
    16x4  %19 = vec4 %14, %13, %15 (0x0), %16 (0x3c00)
    64    %20 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%18, %20, %19) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    /// A UBO load before a loop and one at the next word in the loop's
    /// header: the header takes the preheader's last load as an entry
    /// (`add_entries_from_predecessor`, :1871-1920; the load may be
    /// reordered), but the pair needs the second load to speculate
    /// (`can_vectorize`, :1479-1486; panfrost checks no bounds), which a
    /// load without `ACCESS_CAN_SPECULATE` may not. Only the alignments
    /// change. Traced by hand through Mesa 26.2.1's source.
    #[test]
    fn a_load_in_a_loop_does_not_join_the_one_before_it() {
        check(Stage::Fragment, LOOP_BEFORE, Some(LOOP_AFTER), &mut opt_load_store_vectorize);
    }

    const LOOP_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000004)
    32    %2 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=8)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %3 = @load_ubo (%0 (0x0), %1 (0x4)) (access=none, align_mul=4, align_offset=0, range_base=0, range=8)
        1     %4 = flt %2, %3
                   // succs: b2 b3
        if %4 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3, succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";

    const LOOP_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000004)
    32    %2 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %3 = @load_ubo (%0 (0x0), %1 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=0, range=8)
        1     %4 = flt %2, %3
                   // succs: b2 b3
        if %4 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3, succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";

    /// dlnsa (`dynamic_loop_nested_struct_array_*`, deqp_snir_sdyn_dlnsa_*):
    /// a `load_ubo` whose address is a phi. Its low zero bits come from
    /// range_analysis.rs `num_lsb_zero`, Mesa's `get_phi_num_lsb`: the
    /// fewest of the sources' (here `x << 4` and `x << 5`, so 4 bits), and
    /// the load takes `align_mul` 16.
    #[test]
    fn dlnsa_a_phi_address_takes_the_fewest_low_zero_bits_of_its_sources() {
        check(Stage::Fragment, DLNSA_IF_BEFORE, Some(DLNSA_IF_AFTER), &mut opt_load_store_vectorize);
    }

    /// dlnsa: the loop counter of a uniform-bound loop scaled by the
    /// structure's stride (48 bytes). In its cycle a loop header phi has
    /// Mesa's safe value, no low zero bit, so the alignment is the
    /// stride's: `align_mul` 16.
    #[test]
    fn dlnsa_a_loop_counter_address_takes_the_stride_s_alignment() {
        check(Stage::Fragment, DLNSA_LOOP_BEFORE, Some(DLNSA_LOOP_AFTER), &mut opt_load_store_vectorize);
    }

    const DLNSA_IF_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
    32    %2 = load_const (0x00000004)
    32    %3 = ishl %1, %2 (0x4)
    32    %4 = load_const (0x00000005)
    32    %5 = ishl %1, %4 (0x5)
    1     %6 = ine %1, %0 (0x0)
               // succs: b1 b2
    if %6 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %7 = phi b1: %3, b2: %5
    32    %8 = @load_ubo (%0 (0x0), %7) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
               // succs: b4
    block b4:
}
";

    const DLNSA_IF_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=256)
    32    %2 = load_const (0x00000004)
    32    %3 = ishl %1, %2 (0x4)
    32    %4 = load_const (0x00000005)
    32    %5 = ishl %1, %4 (0x5)
    1     %6 = ine %1, %0 (0x0)
               // succs: b1 b2
    if %6 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %7 = phi b1: %3, b2: %5
    32    %8 = @load_ubo (%0 (0x0), %7) (access=none, align_mul=16, align_offset=0, range_base=0, range=256)
               // succs: b4
    block b4:
}
";

    const DLNSA_LOOP_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
    32    %2 = load_const (0x00000030 = 48)
    32    %3 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %4 = phi b0: %0 (0x0), b4: %8
        32    %5 = ige %4, %3
                   // succs: b2 b3
        if %5 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %6 = imul %4, %2 (0x30)
        32    %7 = @load_ubo (%0 (0x0), %6) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
        32    %8 = iadd %4, %1 (0x1)
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";

    const DLNSA_LOOP_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
    32    %2 = load_const (0x00000030 = 48)
    32    %3 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=256)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %4 = phi b0: %0 (0x0), b4: %8
        32    %5 = ige %4, %3
                   // succs: b2 b3
        if %5 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %6 = imul %4, %2 (0x30)
        32    %7 = @load_ubo (%0 (0x0), %6) (access=none, align_mul=16, align_offset=0, range_base=0, range=256)
        32    %8 = iadd %4, %1 (0x1)
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";

    /// nsadi (`nested_struct_array_dynamic_index_*`,
    /// deqp_snir_sdyn_nsadi_*): the nested uniform indices make addresses
    /// of several scaled terms. `a * 48 + (b << 3)` and
    /// `(b << 3) + a * 48 + 4` are two different `iadd`s; as Mesa's
    /// `parse_entry_key_from_offset` and `add_to_entry_key` do, each is
    /// split into the terms `a * 48` and `b * 8`, kept in one order, so the
    /// two loads have one key at offsets 0 and 4 and join into one `vec2`
    /// load. Its alignment is the least stride's, `align_mul` 8. Without
    /// the split each key would be its own `iadd` and nothing would join.
    #[test]
    fn nsadi_addresses_of_the_same_terms_in_two_orders_join() {
        check(Stage::Fragment, NSADI_BEFORE, Some(NSADI_AFTER), &mut opt_load_store_vectorize);
    }

    const NSADI_BEFORE: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000008)
    32     %2 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
    32     %3 = @load_ubo (%0 (0x0), %1 (0x8)) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
    32     %4 = load_const (0x00000030 = 48)
    32     %5 = imul %2, %4 (0x30)
    32     %6 = load_const (0x00000003)
    32     %7 = ishl %3, %6 (0x3)
    32     %8 = iadd %5, %7
    32     %9 = @load_ubo (%0 (0x0), %8) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
    32    %10 = iadd %7, %5
    32    %11 = load_const (0x00000004)
    32    %12 = iadd %10, %11 (0x4)
    32    %13 = @load_ubo (%0 (0x0), %12) (access=none, align_mul=4, align_offset=0, range_base=0, range=256)
    32    %14 = fadd %9, %13
                // succs: b1
    block b1:
}
";

    const NSADI_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = load_const (0x00000000)
    32     %3 = load_const (0x00000008)
    32     %4 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=256)
    32     %5 = @load_ubo (%2 (0x0), %3 (0x8)) (access=none, align_mul=1073741824, align_offset=8, range_base=0, range=256)
    32     %6 = load_const (0x00000030 = 48)
    32     %7 = imul %4, %6 (0x30)
    32     %8 = load_const (0x00000003)
    32     %9 = ishl %5, %8 (0x3)
    32    %10 = iadd %7, %9
    32x2  %11 = @load_ubo (%2 (0x0), %10) (access=none, align_mul=8, align_offset=0, range_base=0, range=256)
    32    %12 = mov %11.x
    32    %13 = mov %12
    32    %14 = mov %11.y
    32    %15 = mov %14
    32    %16 = mov %13
    32    %17 = mov %15
    32    %18 = iadd %9, %7
    32    %19 = load_const (0x00000004)
    32    %20 = iadd %18, %19 (0x4)
    32    %21 = fadd %16, %17
                // succs: b1
    block b1:
}
";

    /// A block of `far` scalar `load_ubo`s of UBO 1, 64 bytes apart (too
    /// far to join), then two of UBO 0 at offsets 0 and 4: before and after
    /// the pass. Each far load takes `NIR_ALIGN_MUL_MAX` and its offset; the
    /// pair joins into one vec2 load, its values taken out by `mov`s and
    /// its padding undefs at the top (as in `scalar_loads_of_a_column_combine`).
    fn many_loads(far: usize) -> (std::string::String, std::string::String) {
        use std::fmt::Write;
        let ubo = "access=none, align_mul=4, align_offset=0, range_base=0, range=4";
        let mut b = std::string::String::from("impl main {\n    block b0:   // preds:\n");
        let mut a = b.clone();
        b += "    32 %0 = load_const (0x00000000)\n    32 %1 = load_const (0x00000001)\n";
        a += "    32 %0 = undefined\n    32 %1 = undefined\n";
        a += "    32 %2 = load_const (0x00000000)\n    32 %3 = load_const (0x00000001)\n";
        for j in 0..far {
            let (c, o) = (2 + 2 * j, 64 * j);
            writeln!(b, "    32 %{c} = load_const (0x{o:08x})").unwrap();
            writeln!(b, "    32 %{} = @load_ubo (%1 (0x1), %{c} (0x{o:x})) ({ubo})", c + 1).unwrap();
            writeln!(a, "    32 %{} = load_const (0x{o:08x})", c + 2).unwrap();
            writeln!(
                a,
                "    32 %{} = @load_ubo (%3 (0x1), %{} (0x{o:x})) (access=none, align_mul=1073741824, \
                 align_offset={o}, range_base=0, range=4)",
                c + 3,
                c + 2
            )
            .unwrap();
        }
        let p = 2 + 2 * far;
        writeln!(b, "    32 %{p} = @load_ubo (%0 (0x0), %0 (0x0)) ({ubo})").unwrap();
        writeln!(b, "    32 %{} = load_const (0x00000004)", p + 1).unwrap();
        writeln!(b, "    32 %{} = @load_ubo (%0 (0x0), %{} (0x4)) ({ubo})", p + 2, p + 1).unwrap();
        writeln!(b, "    32 %{} = fadd %{p}, %{}", p + 3, p + 2).unwrap();
        let q = p + 2;
        writeln!(
            a,
            "    32x2 %{q} = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, \
             range_base=0, range=4)"
        )
        .unwrap();
        writeln!(a, "    32 %{} = mov %{q}.x", q + 1).unwrap();
        writeln!(a, "    32 %{} = mov %{}", q + 2, q + 1).unwrap();
        writeln!(a, "    32 %{} = mov %{q}.y", q + 3).unwrap();
        writeln!(a, "    32 %{} = mov %{}", q + 4, q + 3).unwrap();
        writeln!(a, "    32 %{} = mov %{}", q + 5, q + 2).unwrap();
        writeln!(a, "    32 %{} = mov %{}", q + 6, q + 4).unwrap();
        writeln!(a, "    32 %{} = load_const (0x00000004)", q + 7).unwrap();
        writeln!(a, "    32 %{} = fadd %{}, %{}", q + 8, q + 5, q + 6).unwrap();
        let end = "                // succs: b1\n    block b1:\n}\n";
        (b + end, a + end)
    }

    /// The pass on `many_loads(far)`, printed, and the expected text read
    /// and printed the same way.
    fn run_many_loads(far: usize) -> (std::string::String, std::string::String) {
        use super::super::parse::{printed, shader};
        use crate::shaderc::online::arena::Arena;
        let (before, after) = many_loads(far);
        let before: &'static str = std::boxed::Box::leak(before.into_boxed_str());
        let after: &'static str = std::boxed::Box::leak(after.into_boxed_str());
        let mut buf = std::vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = shader(&arena, Stage::Vertex, before);
        assert!(opt_load_store_vectorize(&mut sh).unwrap(), "progress");
        let got = printed(&mut sh);
        let mut buf = std::vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let want = printed(&mut shader(&arena, Stage::Vertex, after));
        (got, want)
    }

    /// A block of more than 256 accesses (Mesa keeps a block's entries in
    /// its linear allocator and a dynarray per key, with no bound): every
    /// load gets its alignment and the pair after the 256th access joins,
    /// as in the same block with three far loads.
    #[test]
    fn a_block_of_more_than_256_loads_vectorizes_as_a_small_one() {
        for far in [3, 300] {
            let (got, want) = run_many_loads(far);
            for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
                assert_eq!(g, w, "{far} far loads, line {k}:\n{got}");
            }
            assert_eq!(got, want, "{far} far loads");
        }
    }
}
