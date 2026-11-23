// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019 Valve Corporation
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_load_store_vectorize.c,
// nir_range_analysis.c (`nir_def_num_lsb_zero`) and
// src/panfrost/compiler/bifrost/bifrost_nir.c (`mem_vectorize_cb`) (MIT;
// holders from those files' headers). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_load_store_vectorize` with panfrost's options
//! (bifrost_nir.c:298-310: modes global, shared, UBO and SSBO, the
//! callback `mem_vectorize_cb`, no robust mode) on the accesses a vertex
//! shader of step 1 has: `load_ubo` and `store_global`.
//!
//! What it does to such a shader is the alignment update: each access's
//! offset is parsed into a constant and terms (`parse_offset`, :406-502),
//! its alignment computed from them (`calc_alignment`, :722-757) and set
//! when it differs (`update_align`, :1661-1671) — a `load_ubo` at a
//! constant offset gets `NIR_ALIGN_MUL_MAX` and the offset. Two accesses
//! with the same resource and terms close enough together are combined
//! when the callback takes the combined size (`try_vectorize`,
//! :1515-1580); that combination (`vectorize_loads`, `vectorize_stores`,
//! with `nir_extract_bits`) is not ported: a pair the callback takes is
//! refused by name. The checks that can only stop a combination
//! (aliasing, speculation, robustness) are not made, so a refusal may
//! name a pair Mesa leaves apart; it never hides one Mesa combines.
//!
//! The walk is Mesa's (`process_block`, :1922-1993): each block in
//! order, its accesses per mode, the last load of the predecessors when
//! they agree on it (`add_entries_from_predecessor`, :1877-1920); the
//! groups of one mode in the order they first appear (Mesa walks its hash
//! table, whose order only matters for a combination).

use super::super::MaliError;
use super::{metadata, BlockId, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader};

const PASS: &str = "nir_opt_load_store_vectorize";

type R<T> = Result<T, PassError>;

/// The two mode indices of the accesses here (`mode_to_index`: UBO, and
/// global with SSBO).
const MODE_UBO: usize = 0;
const MODE_GLOBAL: usize = 1;

/// An offset term `s * mul` (`struct offset_term`, :149-162).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Term {
    def: DefId,
    comp: u8,
    mul: u64,
}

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
    terms: [Term; 4],
    nterms: usize,
    offset: i64,
    align_mul: u32,
    align_offset: u32,
    num_components: u32,
    bit_size: u32,
    access: i32,
}

impl Entry {
    fn same_key(&self, o: &Entry) -> bool {
        self.resource == o.resource && self.terms[..self.nterms] == o.terms[..o.nterms]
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

/// `nir_def_num_lsb_zero` (nir_range_analysis.c:2615-2653) for the defs an
/// address is made of here: a constant's trailing zeros; any other def 0,
/// as Mesa has it for an op outside `get_alu_num_lsb`'s list and an
/// intrinsic outside `get_intrinsic_num_lsb`'s. The ops of those lists
/// are refused (their analysis is not ported).
fn num_lsb_zero(sh: &Shader, def: DefId, comp: u8) -> R<u32> {
    let i = sh.def_instr(def);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => {
            let v = sh.const_values(i)[comp as usize];
            Ok(if v == 0 { sh.def(def).bits as u32 } else { v.trailing_zeros() })
        }
        Kind::Alu {
            op:
                NirOp::Ior
                | NirOp::Ixor
                | NirOp::Iadd
                | NirOp::Iand
                | NirOp::Imul
                | NirOp::Pack64_2x32Split
                | NirOp::Ishl
                | NirOp::U2u64
                | NirOp::Ushr
                | NirOp::Bcsel,
            ..
        } => Err(PassError::Refused { pass: PASS, shape: "an address computed by an op nir_def_num_lsb_zero reads" }),
        _ => Ok(0),
    }
}

/// The constant value of a scalar (`nir_scalar_is_const`), if it is one.
fn scalar_const(sh: &Shader, def: DefId, comp: u8) -> Option<u64> {
    let i = sh.def_instr(def);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => Some(sh.const_values(i)[comp as usize]),
        _ => None,
    }
}

/// `parse_alu` (:382-404) for `iadd` (no `nuw` needed): the other source
/// and the constant.
fn parse_iadd(sh: &Shader, def: DefId, comp: u8) -> Option<(DefId, u8, u64)> {
    let i = sh.def_instr(def);
    let Kind::Alu { op: NirOp::Iadd, .. } = sh.instr(i).kind else { return None };
    let chase = |n| {
        let s = sh.instr_src(i, n);
        (sh.src_def(s), sh.src(s).swizzle[comp as usize])
    };
    let (d0, c0) = chase(0);
    let (d1, c1) = chase(1);
    if let Some(c) = scalar_const(sh, d0, c0) {
        Some((d1, c1, c))
    } else {
        scalar_const(sh, d1, c1).map(|c| (d0, c0, c))
    }
}

/// `parse_entry_offset` (:759-785) with `parse_offset` and
/// `create_entry_key_from_offset` for the addresses here: a constant, or
/// a def plus constants added by `iadd`. Refused: any other arithmetic of
/// the address (`imul`, `ishl`, `mov`, `u2u64` chains, several terms).
fn parse_entry_offset(sh: &Shader, e: &mut Entry, base_src: i32) -> R<()> {
    e.offset = 0;
    e.nterms = 0;
    let s = sh.instr_src(e.instr, base_src as u32);
    let (mut def, mut comp) = (sh.src_def(s), 0u8);
    if let Some(c) = scalar_const(sh, def, comp) {
        e.offset = sign_extend(c, sh.def(def).bits as u32);
        return Ok(());
    }
    let mut add = 0u64;
    while let Some((d, c, k)) = parse_iadd(sh, def, comp) {
        add = add.wrapping_add(k);
        def = d;
        comp = c;
    }
    let i = sh.def_instr(def);
    if let Kind::Alu { op, .. } = sh.instr(i).kind {
        if matches!(op, NirOp::Imul | NirOp::Ishl | NirOp::Mov | NirOp::U2u64 | NirOp::Iadd) {
            return Err(PassError::Refused { pass: PASS, shape: "an address made by imul, ishl, mov or u2u64" });
        }
    }
    e.terms[0] = Term { def, comp, mul: 1 };
    e.nterms = 1;
    e.offset = sign_extend(add, sh.def(sh.src_def(s)).bits as u32);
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
fn calc_alignment(sh: &Shader, e: &mut Entry) -> R<()> {
    let mut align_mul = 31u32;
    for t in &e.terms[..e.nterms] {
        let lsb_zero = num_lsb_zero(sh, t.def, t.comp)?;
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
    Ok(())
}

/// `create_entry` (:787-833).
fn create_entry(sh: &Shader, i: InstrId, index: i32) -> R<Option<Entry>> {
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
        terms: [Term { def: DefId::NONE, comp: 0, mul: 0 }; 4],
        nterms: 0,
        offset: 0,
        align_mul: 0,
        align_offset: 0,
        num_components: num,
        bit_size: if bit_size == 1 { 32 } else { bit_size },
        access: sh.index(i, NirIndex::Access).unwrap_or(0),
    };
    parse_entry_offset(sh, &mut e, base_src)?;
    calc_alignment(sh, &mut e)?;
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

/// Whether `try_vectorize` (:1515-1580) would find a bit size the
/// callback takes for `low` and `high` (the checks before it that can only
/// say no are left out, see the file's comment).
fn would_combine(sh: &Shader, low: &Entry, high: &Entry) -> bool {
    if low.access != high.access || low.is_store != high.is_store {
        return false;
    }
    let (Kind::Intrinsic { op: a, .. }, Kind::Intrinsic { op: b, .. }) =
        (sh.instr(low.instr).kind, sh.instr(high.instr).kind)
    else {
        return false;
    };
    if a != b {
        return false;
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
        return true;
    }
    if low.bit_size != high.bit_size && new_bitsize_acceptable(high.bit_size, low, high, new_size, low_ncomps) {
        return true;
    }
    let mut bits = 64;
    while bits >= 8 {
        if bits != low.bit_size
            && bits != high.bit_size
            && new_bitsize_acceptable(bits, low, high, new_size, low_ncomps)
        {
            return true;
        }
        bits /= 2;
    }
    false
}

/// `vectorize_entries` (:1743-1771) on one group: sorted by offset, then
/// by index (`sort_entries`, :300-318), each pair close enough checked
/// (`vectorize_sorted_entries`, :1673-1741), then `update_align`.
fn vectorize_group(sh: &mut Shader, group: &mut [Entry]) -> R<bool> {
    group.sort_by(|a, b| a.offset.cmp(&b.offset).then(a.index.cmp(&b.index)));
    for (k, low) in group.iter().enumerate() {
        for high in &group[k + 1..] {
            let diff = (high.offset - low.offset) as u64;
            let max_hole = if low.is_store || high.is_store { 0 } else { 28 };
            let low_size = (low.bit_size / 8 * low.num_components) as u64;
            if diff > max_hole + low_size {
                continue;
            }
            if would_combine(sh, low, high) {
                return Err(PassError::Refused {
                    pass: PASS,
                    shape: "two accesses the callback lets it combine (vectorize_loads/stores are not ported)",
                });
            }
        }
    }
    let mut progress = false;
    for e in group.iter() {
        let mul = sh.index(e.instr, NirIndex::AlignMul).unwrap_or(0) as u32;
        let off = sh.index(e.instr, NirIndex::AlignOffset).unwrap_or(0) as u32;
        if e.align_mul != mul || e.align_offset != off {
            sh.set_index(e.instr, NirIndex::AlignMul, e.align_mul as i32);
            sh.set_index(e.instr, NirIndex::AlignOffset, e.align_offset as i32);
            progress = true;
        }
    }
    Ok(progress)
}

/// The most accesses one block holds here.
const MAX_ENTRIES: usize = 256;

/// `nir_opt_load_store_vectorize` with panfrost's options
/// (bifrost_nir.c:298-310): the alignment of each access updated; refused
/// when two accesses would be combined.
pub fn opt_load_store_vectorize(sh: &mut Shader) -> R<bool> {
    sh.flat_ifs(PASS)?;
    sh.index_blocks();
    let mut nblocks = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        nblocks += 1;
        b = sh.block_cf_tree_next(b);
    }
    /* per block: the last load entry of each mode (`struct block_ctx`) */
    let last = sh.arena.alloc_filled(nblocks + 1, [None::<InstrId>; 2]).map_err(|_| MaliError::OutOfScratch)?;
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        progress |= process_block(sh, block, last)?;
        block = sh.block_cf_tree_next(block);
    }
    /* nir_progress(true, impl, control_flow | live_defs) */
    sh.metadata_preserve(metadata::CONTROL_FLOW | metadata::LIVE_DEFS);
    Ok(progress)
}

/// `process_block` (:1922-1993).
fn process_block(sh: &mut Shader, block: BlockId, last: &mut [[Option<InstrId>; 2]]) -> R<bool> {
    let mut entries = [None::<Entry>; MAX_ENTRIES];
    let mut n = 0;
    /* add_entries_from_predecessor: the predecessors' last load, if they
     * all have the same one */
    for mode in [MODE_UBO, MODE_GLOBAL] {
        let mut entry: Option<InstrId> = None;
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
        if let Some(i) = entry {
            if let Some(e) = create_entry(sh, i, -1)? {
                entries[n] = Some(e);
                n += 1;
            }
        }
    }
    let mut index = 0;
    for i in sh.block_instrs(block) {
        index += 1;
        if let Kind::Intrinsic { op, .. } = sh.instr(i).kind {
            if matches!(op, NirIntrinsic::StoreDeref | NirIntrinsic::LoadDeref) {
                continue;
            }
        }
        if let Some(e) = create_entry(sh, i, index)? {
            if n == MAX_ENTRIES {
                return Err(PassError::Refused { pass: PASS, shape: "more than 256 memory accesses in a block" });
            }
            entries[n] = Some(e);
            n += 1;
        }
    }
    let mut progress = false;
    for mode in [MODE_UBO, MODE_GLOBAL] {
        for is_store in [false, true] {
            /* the groups by key, in the order they first appear */
            let mut done = [false; MAX_ENTRIES];
            for k in 0..n {
                let Some(e) = entries[k] else { continue };
                if done[k] || e.mode != mode || e.is_store != is_store {
                    continue;
                }
                let mut group = [e; MAX_ENTRIES];
                let mut g = 0;
                for (j, d) in done.iter_mut().enumerate().take(n).skip(k) {
                    if let Some(o) = entries[j] {
                        if o.mode == mode && o.is_store == is_store && o.same_key(&e) {
                            group[g] = o;
                            g += 1;
                            *d = true;
                        }
                    }
                }
                progress |= vectorize_group(sh, &mut group[..g])?;
            }
        }
        /* the block's last load entry of the mode, after the loads */
        if let Some(e) = entries[..n].iter().rev().flatten().find(|e| e.mode == mode) {
            if !e.is_store {
                last[sh.block(block).index as usize][mode] = Some(e.instr);
            }
        }
    }
    Ok(progress)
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
}
