// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_ra.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/valhall/va_lower_split_64bit.c
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2025-2026 Arm Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Register allocation: `bi_register_allocate` (bi_ra.c:1218-1326) on a
//! program of blocks, no spilling.
//!
//! In Mesa's order: `va_lower_split_64bit` (a 64-bit source given as two
//! words gets a COLLECT and a SPLIT), the out-of-SSA pass (each phi a
//! register written by a move at the end of every predecessor, the move
//! then propagated into the writer, [`out_of_ssa`]), `bi_lower_vector`
//! (COLLECT and SPLIT become word moves, the dead ones are removed),
//! `squeeze_index` (values renumbered by first appearance), then LCRA,
//! "Linearly Constrained Register Allocation" (bi_ra.c:36-172), with the
//! interference of each block marked from its live-out set
//! ([`liveness_ra`], `bi_compute_liveness_ra`).
//!
//! The register file, as `bi_register_allocate` chooses it (bi_ra.c:
//! 1274-1292, every stage, arch >= 7):
//!
//! 1. First the split file, r0-r15 and r48-r63 (`full_regs` false: the
//!    default affinity of :435-438, and `bi_make_affinity`'s `split_file`,
//!    which also keeps a multi-register write from running from r15 into
//!    r16). A solution gives 32 work registers, two threads a core.
//! 2. If that finds no solution, the equations are made again from nothing
//!    (`lcra_alloc_equations`) in the full file, r0-r63 (`full_regs` true;
//!    a blend shader keeps r0-r15 either way). A solution gives 64 work
//!    registers (`BI_MAX_REGS`), one thread a core.
//!
//! The work register count is what [`allocate`] returns; the program's
//! descriptor takes its `Register allocation` from it as Mesa does
//! (`pan_register_allocation`, pan_shader.h:33-38: 32 or fewer is
//! `32_PER_THREAD`, more is `64_PER_THREAD`; `src/mali/program.rs`), and
//! a reference's `work_reg_count` (pan_shc, the shaderdb line's threads)
//! is the same number. Mesa then spills until the full file holds the
//! program (and before both, spills in SSA form when its register demand
//! is over 64, `bi_spill_ssa`); neither is transcribed: a program the full
//! file does not hold is refused as [`MaliError::Spill`].

use super::bir::{self, props, Dest, Idx, Ins, Op, Prog, Src, MAX_BLOCKS};
use super::MaliError;
use crate::shaderc::online::arena::Arena;

/// Each block's live-in and live-out words per value
/// (`bi_block::live_in`/`live_out`), `nv` bytes a block, and the set of
/// the block being walked ([`LiveRa::walk_out`]): the program's own
/// blocks and values when [`allocate`] took them (after the out-of-SSA
/// pass, the last to make values; the renumbering after it only lowers
/// them), in the scratch arena.
pub struct LiveRa<'s> {
    nv: usize,
    live_in: &'s mut [u8],
    live_out: &'s mut [u8],
    live: &'s mut [u8],
}

impl<'s> LiveRa<'s> {
    fn new(p: &Prog<'_>, scratch: &Arena<'s>) -> Result<LiveRa<'s>, MaliError> {
        let oom = |_| MaliError::OutOfScratch;
        let (nb, nv) = (p.nblocks as usize, p.value_count());
        Ok(LiveRa {
            nv,
            live_in: scratch.alloc_filled(nb * nv, 0u8).map_err(oom)?,
            live_out: scratch.alloc_filled(nb * nv, 0u8).map_err(oom)?,
            live: scratch.alloc_filled(nv, 0u8).map_err(oom)?,
        })
    }

    pub fn live_out(&self, b: u8) -> &[u8] {
        &self.live_out[b as usize * self.nv..(b as usize + 1) * self.nv]
    }

    /// The walking set, a copy of block `b`'s live-out set.
    fn walk_out(&mut self, b: u8) -> &mut [u8] {
        let row = b as usize * self.nv..(b as usize + 1) * self.nv;
        self.live.copy_from_slice(&self.live_out[row]);
        self.live
    }
}

/// `bi_compute_liveness_ra` (bi_ra.c:215-279): per block, the words of
/// each value live out (the union of the successors' live-in) and live in
/// (live-out through the instructions backwards), to a fixed point over
/// the blocks in reverse layout order.
pub fn liveness_ra(p: &Prog<'_>, l: &mut LiveRa<'_>) {
    let LiveRa { nv, live_in, live_out, live } = l;
    let nv = *nv;
    live_in.fill(0);
    live_out.fill(0);
    loop {
        let mut changed = false;
        for b in (0..p.nblocks).rev().filter(|&b| !p.blocks[b as usize].dead) {
            live.fill(0);
            for s in p.blocks[b as usize].succs() {
                for (x, y) in live.iter_mut().zip(&live_in[s as usize * nv..(s as usize + 1) * nv]) {
                    *x |= *y;
                }
            }
            let row = b as usize * nv..(b as usize + 1) * nv;
            if live_out[row.clone()] != **live {
                live_out[row.clone()].copy_from_slice(live);
                changed = true;
            }
            for k in (p.block_start(b)..p.block_end(b)).rev() {
                live_update(live, &p.ins[k]);
            }
            if live_in[row.clone()] != **live {
                live_in[row].copy_from_slice(live);
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

/// `bi_postra_liveness` (bi_opt_dce.c:86-137): each block's registers live
/// in and out, to a fixed point over the blocks in reverse layout order.
pub fn postra_liveness(p: &Prog<'_>) -> ([u64; MAX_BLOCKS], [u64; MAX_BLOCKS]) {
    let (mut reg_in, mut reg_out) = ([0u64; MAX_BLOCKS], [0u64; MAX_BLOCKS]);
    loop {
        let mut changed = false;
        for b in (0..p.nblocks).rev().filter(|&b| !p.blocks[b as usize].dead) {
            let mut live = 0u64;
            for s in p.blocks[b as usize].succs() {
                live |= reg_in[s as usize];
            }
            reg_out[b as usize] = live;
            for k in (p.block_start(b)..p.block_end(b)).rev() {
                live = postra_live(live, &p.ins[k]);
            }
            if reg_in[b as usize] != live {
                reg_in[b as usize] = live;
                changed = true;
            }
        }
        if !changed {
            return (reg_in, reg_out);
        }
    }
}

/// `bi_after_block_logical` (compiler.h:1805-1817): before the block's
/// final branch, or at its end.
fn logical_end(p: &Prog<'_>, b: u8) -> usize {
    match p.last_of(b) {
        Some(k) if props(p.ins[k].op).branch => k,
        _ => p.block_end(b),
    }
}

/// `bi_out_of_ssa` (bi_ra.c:993-1151): each phi becomes a fresh value
/// written at the logical end of every predecessor (a `MOV.i32` of the
/// phi's source for it, or `IADD_IMM.i32 #0, c` of a constant, the
/// Valhall form of a move of an immediate, :1033-1040) and read by a
/// `MOV.i32` where the phi stood, which the rest of the block then reads
/// directly (:1059-1073). Then each `reg = ssa` move whose source has one
/// use and is written in the move's block takes the writer's destination
/// (:1077-1146: the block scanned from its end, a write of the register
/// after a read of it or before the writer stops the search). Returns the
/// first of the new values (`first_reg`).
fn out_of_ssa(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<u16, MaliError> {
    let first_reg = p.ssa_alloc;
    for b in 0..p.nblocks {
        if p.blocks[b as usize].dead {
            continue;
        }
        while let Some(k) = (p.block_start(b)..p.block_end(b)).find(|&k| p.ins[k].op == Op::Phi) {
            let phi = p.ins[k];
            let reg = temp(p)?;
            for i in 0..p.blocks[b as usize].npred as usize {
                let pred = p.blocks[b as usize].pred[i];
                let src = phi.src[i];
                let mov = match src.idx {
                    Idx::Const(c) => Ins::new(Op::IaddImmI32(c), &[Dest::ssa(reg)], &[Src::of(Idx::Lut(0))]),
                    _ => Ins::new(Op::MovI32, &[Dest::ssa(reg)], &[src]),
                };
                let at = logical_end(p, pred);
                p.insert_in(at, mov, pred)?;
            }
            /* the phi, where it now stands */
            let k = (p.block_start(b)..p.block_end(b)).find(|&k| p.ins[k].op == Op::Phi).unwrap_or(k);
            let mov = Ins::new(Op::MovI32, &[phi.dest[0]], &[Src::ssa(reg)]);
            p.ins[k] = Ins { block: b, ..mov };
            let Idx::Ssa(dest, _) = phi.dest[0].idx else { return Err(MaliError::Defect(super::Defect::Vector)) };
            for j in (p.block_start(b)..p.block_end(b)).rev() {
                if p.ins[j].op == Op::Phi {
                    break;
                }
                for s in 0..p.ins[j].ns as usize {
                    if let Idx::Ssa(v, off) = p.ins[j].src[s].idx {
                        if v == dest {
                            p.ins[j].src[s].idx = Idx::Ssa(reg, off);
                        }
                    }
                }
            }
        }
    }
    /* the local propagation of the moves made */
    let nv = p.value_count();
    let used = scratch.alloc_filled(nv, false).map_err(|_| MaliError::OutOfScratch)?;
    let multiple = scratch.alloc_filled(nv, false).map_err(|_| MaliError::OutOfScratch)?;
    for i in p.as_slice() {
        for s in i.srcs() {
            if let Some(v) = s.ssa_value() {
                if used[v as usize] {
                    multiple[v as usize] = true;
                }
                used[v as usize] = true;
            }
        }
    }
    for b in 0..p.nblocks {
        if p.blocks[b as usize].dead {
            continue;
        }
        let mut j = p.block_end(b);
        while j > p.block_start(b) {
            j -= 1;
            let mov = p.ins[j];
            let (Op::MovI32, Idx::Ssa(dst, _), Some(src)) = (mov.op, mov.dest[0].idx, mov.src[0].ssa_value()) else {
                continue;
            };
            if dst < first_reg || src >= first_reg || multiple[src as usize] {
                continue;
            }
            let mut found = false;
            for i in (p.block_start(b)..p.block_end(b)).rev() {
                /* bail: write-after-read */
                if p.ins[i].srcs().iter().any(|s| s.ssa_value() == Some(dst)) {
                    break;
                }
                for d in 0..p.ins[i].nd as usize {
                    let Idx::Ssa(v, _) = p.ins[i].dest[d].idx else { continue };
                    /* bail: write-after-write */
                    if v == dst {
                        break;
                    }
                    if v != src {
                        continue;
                    }
                    /* found: the writer takes the register (`bi_replace_index`
                     * keeps the destination's own offset and swizzle) */
                    if let Idx::Ssa(_, off) = p.ins[i].dest[d].idx {
                        p.ins[i].dest[d].idx = Idx::Ssa(dst, off);
                    }
                    found = true;
                    break;
                }
                if found {
                    break;
                }
            }
            if found {
                p.remove(j);
            }
        }
    }
    Ok(first_reg)
}

/// The registers the hardware preloads that the RA pins
/// (`bi_preload_reg`, compiler.h, for v9+): the blend shader's colour
/// input, its link register and the cumulative coverage.
pub const BLEND_SRC0_C0: u8 = 0;
pub const BLEND_LINK: u8 = 48;
pub const CUMULATIVE_COVERAGE: u8 = 60;
/// `BI_PRELOAD_POSITION_XY` (compiler.h:1138, `bi_preload_reg`
/// :1207-1208): a fragment shader's pixel position, x in the low half and
/// y in the high half. Read through the `MOV.i32` `bi_preload` makes,
/// which the RA coalesces like any preload (no pin).
pub const POSITION_XY: u8 = 59;
/// `BI_PRELOAD_VERTEX_ID` and `BI_PRELOAD_INSTANCE_ID` for arch >= 9
/// (compiler.h:1192-1195): an IDVS vertex shader's gl_VertexID and
/// gl_InstanceID ([`super::nir::Kind::Preload`]).
pub const VERTEX_ID: u8 = 60;
pub const INSTANCE_ID: u8 = 61;
/// `BI_PRELOAD_PRIMITIVE_FLAGS` (compiler.h:1205-1206): a fragment shader's
/// primitive flags, bit 0 set for a back-facing primitive.
pub const PRIMITIVE_FLAGS: u8 = 58;

const NO: u32 = u32::MAX;
const EVEN_BITS_MASK: u64 = 0x5555_5555_5555_5555;

/// The work register count of a program allocated in the split file.
pub const WORK_REGS_SPLIT: u8 = 32;
/// The work register count of a program allocated in the full file
/// (`BI_MAX_REGS`, compiler.h:1114): one thread per core, the descriptor's
/// `Register allocation` 64 per thread (`pan_register_allocation`).
pub const WORK_REGS_FULL: u8 = 64;

fn temp(p: &mut Prog<'_>) -> Result<u16, MaliError> {
    Ok(p.temp()?)
}

/// `va_lower_split_64bit` (va_lower_split_64bit.c:17-91).
fn lower_split_64bit(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    /* producers, recorded before the pass adds any (a value it adds has
     * no entry: no producer) */
    let nv = p.value_count();
    let lut_op = scratch.alloc_filled(nv, None::<Op>).map_err(|_| MaliError::OutOfScratch)?;
    let lut_src0 = scratch.alloc_filled(nv, Src::NULL).map_err(|_| MaliError::OutOfScratch)?;
    for i in p.as_slice() {
        for d in i.dests() {
            if let Idx::Ssa(v, _) = d.idx {
                lut_op[v as usize] = Some(i.op);
                lut_src0[v as usize] = i.src[0];
            }
        }
    }
    let mut k = 0;
    while k < p.n {
        let mut added = 0;
        for s in 0..(p.ins[k].ns as usize).min(4) {
            let i = p.ins[k + added];
            if i.src[s].idx == Idx::Null {
                continue;
            }
            if !(bir::src_info(i.op, s).bits == 64 && i.count_read(s) == 1) {
                continue;
            }
            let (a, b) = (i.src[s], i.src[s + 1]);
            /* already a FAU pair */
            let pair = match (a.idx, b.idx) {
                (Idx::Special(x, false), Idx::Special(y, true)) => x == y,
                (Idx::Uniform(x), Idx::Uniform(y)) => x % 2 == 0 && y == x + 1,
                _ => false,
            };
            if pair {
                continue;
            }
            if let (Idx::Ssa(va, _), Idx::Ssa(vb, _)) = (a.idx, b.idx) {
                let lut = |v: u16| lut_op.get(v as usize).copied().flatten();
                if lut(va) == Some(Op::Split) && same_producer(p, va, vb) {
                    let split_src = lut_src0[va as usize];
                    match split_src.idx {
                        Idx::Ssa(w, _) if lut(w) != Some(Op::Collect) => {}
                        _ => continue,
                    }
                }
            }
            let vec = temp(p)?;
            let collect = Ins::new(Op::Collect, &[Dest::ssa(vec)], &[a, b]);
            let (t0, t1) = (temp(p)?, temp(p)?);
            let split = Ins::new(Op::Split, &[Dest::ssa(t0), Dest::ssa(t1)], &[Src::ssa(vec)]);
            let at = k + added;
            p.insert_in(at, collect, i.block)?;
            p.insert_in(at + 1, split, i.block)?;
            added += 2;
            let i = &mut p.ins[k + added];
            i.src[s] = Src { idx: Idx::Ssa(t0, 0), ..a };
            i.src[s + 1] = Src { idx: Idx::Ssa(t1, 0), ..b };
        }
        k += added + 1;
    }
    Ok(())
}

/// Whether two values are dests of the same SPLIT.
fn same_producer(p: &Prog<'_>, a: u16, b: u16) -> bool {
    p.as_slice().iter().any(|i| {
        i.op == Op::Split
            && i.dests().iter().any(|d| d.idx == Idx::Ssa(a, 0))
            && i.dests().iter().any(|d| d.idx == Idx::Ssa(b, 0))
    })
}

/// `bi_liveness_ins_update_ra` (bi_ra.c:198-213): per value, the words live.
fn live_update(live: &mut [u8], i: &Ins) {
    for (d, x) in i.dests().iter().enumerate() {
        if let Idx::Ssa(v, _) = x.idx {
            live[v as usize] &= !(i.writemask(d) as u8);
        }
    }
    for (s, x) in i.srcs().iter().enumerate() {
        if let Idx::Ssa(v, off) = x.idx {
            live[v as usize] |= (((1u32 << i.count_read(s)) - 1) << off) as u8;
        }
    }
}

/// `bi_lower_vector` (bi_ra.c:819-895): a SPLIT's destinations below
/// `first_reg` (SSA values, not a phi's register) read the source's words
/// directly; the dead moves of each block go, from its live-out set.
fn lower_vector(p: &mut Prog<'_>, first_reg: u16, l: &mut LiveRa<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    let remap = scratch.alloc_filled(first_reg as usize, None::<(u16, u8)>).map_err(|_| MaliError::OutOfScratch)?;
    let mut k = 0;
    while k < p.n {
        let i = p.ins[k];
        match i.op {
            Op::Split => {
                let Idx::Ssa(src, 0) = i.src[0].idx else {
                    return Err(MaliError::Defect(super::Defect::Vector));
                };
                p.remove(k);
                for (d, x) in i.dests().iter().enumerate() {
                    let mov = Ins::new(Op::MovI32, &[*x], &[Src::of(Idx::Ssa(src, d as u8))]);
                    p.insert_in(k + d, mov, i.block)?;
                    if let Idx::Ssa(v, _) = x.idx {
                        if v < first_reg {
                            remap[v as usize] = Some((src, d as u8));
                        }
                    }
                }
                k += i.nd as usize;
            }
            Op::Collect => {
                let Idx::Ssa(dst, 0) = i.dest[0].idx else {
                    return Err(MaliError::Defect(super::Defect::Vector));
                };
                p.remove(k);
                let mut at = k;
                for (s, x) in i.srcs().iter().enumerate() {
                    if x.idx == Idx::Null {
                        continue;
                    }
                    let d = Dest { idx: Idx::Ssa(dst, s as u8), swz: bir::Swz::H01 };
                    p.insert_in(at, Ins::new(Op::MovI32, &[d], &[*x]), i.block)?;
                    at += 1;
                }
                k = at;
            }
            _ => k += 1,
        }
    }
    for i in 0..p.n {
        for s in 0..p.ins[i].ns as usize {
            if let Idx::Ssa(v, _) = p.ins[i].src[s].idx {
                if v < first_reg {
                    if let Some((w, off)) = remap[v as usize] {
                        p.ins[i].src[s].idx = Idx::Ssa(w, off);
                    }
                }
            }
        }
    }
    /* the dead moves, per block from its successors' live-in (:868-895) */
    liveness_ra(p, l);
    for b in (0..p.nblocks).rev() {
        if p.blocks[b as usize].dead {
            continue;
        }
        let live = l.walk_out(b);
        let mut k = p.block_end(b);
        let start = p.block_start(b);
        while k > start {
            k -= 1;
            let i = p.ins[k];
            let all_null = i.dests().iter().enumerate().all(|(d, x)| match x.idx {
                Idx::Ssa(v, _) => live[v as usize] as u32 & i.writemask(d) == 0,
                _ => true,
            });
            if all_null && !i.side_effects() {
                p.remove(k);
            } else {
                live_update(live, &i);
            }
        }
    }
    Ok(())
}

/// `squeeze_index` (bi_ra.c:957-977).
fn squeeze(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<u16, MaliError> {
    let map = scratch.alloc_filled(p.value_count(), 0u16).map_err(|_| MaliError::OutOfScratch)?;
    let mut alloc = 0u16;
    let mut get = |map: &mut [u16], v: u16| -> u16 {
        if map[v as usize] == 0 {
            alloc += 1;
            map[v as usize] = alloc;
        }
        map[v as usize] - 1
    };
    for k in 0..p.n {
        for d in 0..p.ins[k].nd as usize {
            if let Idx::Ssa(v, off) = p.ins[k].dest[d].idx {
                p.ins[k].dest[d].idx = Idx::Ssa(get(map, v), off);
            }
        }
        for s in 0..p.ins[k].ns as usize {
            if let Idx::Ssa(v, off) = p.ins[k].src[s].idx {
                p.ins[k].src[s].idx = Idx::Ssa(get(map, v), off);
            }
        }
    }
    p.ssa_alloc = alloc;
    Ok(alloc)
}

/// One neighbour of a node: what the cell `linear[node * n + other]` of
/// Mesa's table holds, or a part of it.
#[derive(Clone, Copy)]
struct Edge {
    other: u16,
    /// Bit `solution[node] - solution[other] + 7` set: forbidden.
    forbidden: u16,
}

/// Mesa's `lcra_state::linear` (bi_ra.c:36-68), an `n * n` table, with only
/// the pairs that interfere: a program's nodes interfere with the few
/// that are live beside them, so nearly every cell of a long program's
/// table is 0. Node `i`'s neighbours are `edges[start[i]..start[i + 1]]`.
/// A pair marked twice has two entries, which forbid together what Mesa's
/// one cell does.
///
/// The pairs are walked twice. The first walk counts each row
/// ([`Interference::count`]), so the rows are made at exactly their length:
/// nothing grows, and rows the arena does not hold are
/// [`MaliError::OutOfScratch`]. The second fills them
/// ([`Interference::pair`]).
struct Interference<'s> {
    /// Until row `i` is filled `start[i]` is its first filled entry, which
    /// moves down from the row's end to its start.
    start: &'s mut [u32],
    edges: &'s mut [Edge],
}

impl<'s> Interference<'s> {
    /// The empty rows of `n` nodes: `walk` calls [`Interference::count`] on
    /// its argument for every pair [`Interference::pair`] is then given.
    fn new(n: usize, scratch: &Arena<'s>, walk: impl FnOnce(&mut [u32])) -> Result<Interference<'s>, MaliError> {
        let oom = |_| MaliError::OutOfScratch;
        let start = scratch.alloc_filled(n + 1, 0u32).map_err(oom)?;
        walk(start);
        let mut total = 0u32;
        for s in start.iter_mut() {
            total = total.checked_add(*s).ok_or(MaliError::OutOfScratch)?;
            *s = total;
        }
        let edges = scratch.alloc_filled(total as usize, Edge { other: 0, forbidden: 0 }).map_err(oom)?;
        #[cfg(any(test, feature = "host-test"))]
        INTERFERENCE_HELD.fetch_max(
            core::mem::size_of_val(start) + core::mem::size_of_val(edges),
            core::sync::atomic::Ordering::Relaxed,
        );
        Ok(Interference { start, edges })
    }

    /// One entry more in the rows of `i` and `j`.
    #[inline]
    fn count(rows: &mut [u32], i: usize, j: usize) {
        rows[i] = rows[i].saturating_add(1);
        rows[j] = rows[j].saturating_add(1);
    }

    /// `lcra_add_node_interference` (bi_ra.c:70-99): `i` writes the words
    /// `cmask_i` while the words `cmask_j` of `j`, another node, are live.
    #[inline]
    fn pair(&mut self, i: usize, cmask_i: u32, j: usize, cmask_j: u32) {
        let (fw, bw) = forbidden(cmask_i, cmask_j);
        for (node, other, forbidden) in [(j, i, fw), (i, j, bw)] {
            self.start[node] -= 1;
            self.edges[self.start[node] as usize] = Edge { other: other as u16, forbidden };
        }
    }

    /// Node `i`'s neighbours, once every pair is in.
    #[inline]
    fn row(&self, i: usize) -> &[Edge] {
        &self.edges[self.start[i] as usize..self.start[i + 1] as usize]
    }
}

/// The most bytes one program's [`Interference`] took since a test last
/// set this to 0 (tests/mali_snir_arena_ra.rs).
#[cfg(any(test, feature = "host-test"))]
pub static INTERFERENCE_HELD: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// As [`INTERFERENCE_HELD`], the most bytes one allocation added to the
/// scratch arena, all its tables together.
#[cfg(any(test, feature = "host-test"))]
pub static ALLOCATOR_ADDED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// What `i` writing the words `cmask_i` while the words `cmask_j` of `j`
/// are live forbids (bi_ra.c:70-99), as
/// (`linear[j * n + i]`, `linear[i * n + j]`): for each word `a` of `i` and
/// `b` of `j`, the distances `a - b` and `b - a`, at bit 7 + distance.
/// Mesa tests the 15 distances one by one; the tests compare the two.
#[inline]
fn forbidden(cmask_i: u32, cmask_j: u32) -> (u16, u16) {
    let distances = |from: u32, mut to: u32| {
        let mut m = 0u32;
        while to != 0 {
            m |= (from << 7) >> to.trailing_zeros();
            to &= to - 1;
        }
        (m & 0x7fff) as u16
    };
    (distances(cmask_i, cmask_j), distances(cmask_j, cmask_i))
}

struct Lcra<'s> {
    n: usize,
    affinity: &'s mut [u64],
    linear: Interference<'s>,
    solutions: &'s mut [u32],
}

impl Lcra<'_> {
    /// `lcra_test_linear` (bi_ra.c:101-142).
    fn test(&self, i: usize) -> bool {
        let c = self.solutions[i] as i64;
        self.linear.row(i).iter().all(|e| {
            let s = self.solutions[e.other as usize];
            let lhs = c - s as i64;
            s == NO || !(-7..=7).contains(&lhs) || e.forbidden & (1 << (lhs + 7)) == 0
        })
    }

    /// `lcra_solve` (bi_ra.c:144-172).
    fn solve(&mut self) -> bool {
        for step in 0..self.n {
            if self.solutions[step] != NO || self.affinity[step] == 0 {
                continue;
            }
            let mut ok = false;
            for r in 0..64 {
                if self.affinity[step] >> r & 1 == 0 {
                    continue;
                }
                self.solutions[step] = r;
                if self.test(step) {
                    ok = true;
                    break;
                }
            }
            if !ok {
                return false;
            }
        }
        true
    }
}

/// `bi_make_affinity` (bi_ra.c:296-320).
fn make_affinity(clobber: u64, count: u32, split: bool) -> u64 {
    let mut clobbered = 0u64;
    for i in 0..count {
        clobbered |= clobber >> i;
    }
    if count > 1 {
        let excess = count - 1;
        let mask = (1u64 << excess) - 1;
        clobbered |= mask << (64 - excess);
        if split {
            clobbered |= mask << (16 - excess);
        }
    }
    if split {
        clobbered |= 0xffff_ffffu64 << 16;
    }
    !clobbered
}

/// `bi_postra_liveness_ins` (bi_opt_dce.c:64-84): hardware registers.
pub fn postra_live(mut live: u64, i: &Ins) -> u64 {
    for (d, x) in i.dests().iter().enumerate() {
        if let Idx::Reg(r) = x.idx {
            live &= !(((1u64 << i.count_write(d)) - 1) << r);
        }
    }
    for (s, x) in i.srcs().iter().enumerate() {
        if let Idx::Reg(r) = x.idx {
            live |= ((1u64 << i.count_read(s)) - 1) << r;
        }
    }
    live
}

/// `bi_register_allocate` for this back end's programs. Returns the work
/// register count.
pub fn allocate(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<u8, MaliError> {
    allocate_in(p, scratch, false)
}

/// [`allocate`] for a blend shader (`inputs->is_blend`, blend.rs): r0-r15
/// only ("Blend shaders are restricted to R0-R15", bi_ra.c:431-437), its
/// BLEND neither precoloured nor clobbering (:390, :450), and the moves
/// from the link register and the coverage free to coalesce into them
/// (:507-513).
pub fn allocate_blend(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<u8, MaliError> {
    allocate_in(p, scratch, true)
}

fn allocate_in(p: &mut Prog<'_>, scratch: &Arena<'_>, blend: bool) -> Result<u8, MaliError> {
    #[cfg(any(test, feature = "host-test"))]
    let before = scratch.used();
    lower_split_64bit(p, scratch)?;
    let first_reg = out_of_ssa(p, scratch)?;
    let mut lr = LiveRa::new(p, scratch)?;
    lower_vector(p, first_reg, &mut lr, scratch)?;
    let n = squeeze(p, scratch)? as usize;
    let oom = |_| MaliError::OutOfScratch;
    liveness_ra(p, &mut lr);
    let mut l = Lcra {
        n,
        affinity: scratch.alloc_filled(n, 0u64).map_err(oom)?,
        linear: Interference::new(n, scratch, |rows| count_interference(p, &mut lr, rows))?,
        solutions: scratch.alloc_filled(n, NO).map_err(oom)?,
    };
    #[cfg(any(test, feature = "host-test"))]
    ALLOCATOR_ADDED.fetch_max(scratch.used().saturating_sub(before), core::sync::atomic::Ordering::Relaxed);
    /* a BLEND's dual-source colour (blend_src1_c0, bi_ra.c:448-451) is
     * not lowered */
    for i in p.as_slice() {
        if let (Op::Blend { .. }, false, Idx::Ssa(v, _)) = (i.op, blend, i.src[4].idx) {
            return Err(MaliError::Defect(super::Defect::DualSource(v)));
        }
    }
    /* "Try with reduced register pressure to improve thread count"
     * (bi_ra.c:1274-1284, arch >= 7): the split file, 32 work registers;
     * "otherwise, use the register file" (:1287-1292), the whole of it, 64
     * work registers. Mesa's next step, spilling until it succeeds, is not
     * transcribed: a program the full file does not hold is refused. */
    let work_reg_count = if allocate_registers(p, &mut l, &mut lr, blend, false) {
        WORK_REGS_SPLIT
    } else if allocate_registers(p, &mut l, &mut lr, blend, true) {
        WORK_REGS_FULL
    } else {
        return Err(MaliError::Spill);
    };
    /* bi_install_registers (bi_ra.c:577-590) */
    let reg = |idx: Idx| -> Result<Idx, MaliError> {
        match idx {
            Idx::Ssa(v, off) => {
                let s = l.solutions[v as usize];
                if s == NO {
                    return Err(MaliError::Defect(super::Defect::Unallocated));
                }
                Ok(Idx::Reg((s + off as u32) as u8))
            }
            other => Ok(other),
        }
    };
    for k in 0..p.n {
        for d in 0..p.ins[k].nd as usize {
            p.ins[k].dest[d].idx = reg(p.ins[k].dest[d].idx)?;
        }
        for s in 0..p.ins[k].ns as usize {
            p.ins[k].src[s].idx = reg(p.ins[k].src[s].idx)?;
        }
    }
    /* bi_opt_post_ra (bifrost_compile.c:4200-4208) */
    let mut k = 0;
    while k < p.n {
        let i = p.ins[k];
        if i.op == Op::MovI32 && i.dest[0].idx == i.src[0].idx {
            p.remove(k);
        } else {
            k += 1;
        }
    }
    Ok(work_reg_count)
}

/// Each value of `live` with a live word, and its words. Few are live at
/// once, so the set is read eight values at a time.
#[inline]
fn each_live(live: &[u8], mut f: impl FnMut(usize, u32)) {
    let (eights, rest) = live.as_chunks::<8>();
    for (c, eight) in eights.iter().enumerate() {
        let mut w = u64::from_le_bytes(*eight);
        while w != 0 {
            let k = w.trailing_zeros() / 8;
            f(c * 8 + k as usize, (w >> (8 * k)) as u32 & 0xff);
            w &= !(0xff << (8 * k));
        }
    }
    for (k, &words) in rest.iter().enumerate().filter(|(_, &words)| words != 0) {
        f(eights.len() * 8 + k, words as u32);
    }
}

/// The interference `bi_mark_interference` (bi_ra.c:322-408) marks at `i`,
/// `live` being live after it: each pair is given to `pair` as (node, its
/// words, another node, its words). It does not depend on the register file.
#[inline]
fn mark_pairs(i: &Ins, live: &[u8], mut pair: impl FnMut(usize, u32, usize, u32)) {
    for (d, x) in i.dests().iter().enumerate() {
        let Idx::Ssa(node, _) = x.idx else { continue };
        let (node, mask) = (node as usize, i.writemask(d));
        let moved = match (i.op, i.src[0].idx) {
            (Op::MovI32, Idx::Ssa(v, off)) => Some((v as usize, 1u32 << off)),
            _ => None,
        };
        each_live(live, |j, mut r| {
            if let Some((v, word)) = moved {
                if v == j {
                    r &= !word;
                }
            }
            if r != 0 && j != node {
                pair(node, mask, j, r);
            }
        });
        if d == 1 {
            if let Idx::Ssa(first, _) = i.dest[0].idx {
                if first as usize != node {
                    pair(node, mask, first as usize, i.writemask(0));
                }
            }
        }
    }
}

/// Count the pairs [`allocate_registers`] marks, in the same walk: each
/// block in reverse, from the live-out set [`liveness_ra`] left in `lr`.
fn count_interference(p: &Prog<'_>, lr: &mut LiveRa<'_>, rows: &mut [u32]) {
    for b in (0..p.nblocks).rev().filter(|&b| !p.blocks[b as usize].dead) {
        let live = lr.walk_out(b);
        for i in p.as_slice()[p.block_start(b)..p.block_end(b)].iter().rev() {
            mark_pairs(i, live, |a, _, b, _| Interference::count(rows, a, b));
            live_update(live, i);
        }
    }
}

/// `bi_allocate_registers` (bi_ra.c:427-547) on fresh equations
/// (`lcra_alloc_equations`): every destination's default affinity, the
/// precoloured nodes, the interference (`bi_compute_interference`, its
/// `split_file` being `!full_regs`), the coalesced preload moves, then
/// `lcra_solve`. Whether it found a solution. The pairs that interfere are
/// the same in both files: the split file's try, always the first, puts
/// them into `l.linear`, and the full file's reads them there.
fn allocate_registers(p: &Prog<'_>, l: &mut Lcra<'_>, lr: &mut LiveRa<'_>, blend: bool, full_regs: bool) -> bool {
    l.affinity.fill(0);
    l.solutions.fill(NO);
    /* Blend shaders are restricted to r0-r15; other shaders at full
     * occupancy (the split file) also reach r48-r63, at half occupancy the
     * whole file (bi_ra.c:431-438) */
    let default_affinity = if blend {
        0xffffu64
    } else if full_regs {
        u64::MAX
    } else {
        0xffffu64 | (0xffffu64 << 48)
    };
    for i in p.as_slice() {
        for d in i.dests() {
            if let Idx::Ssa(v, _) = d.idx {
                l.affinity[v as usize] = default_affinity;
            }
        }
        if let (Op::Blend { .. }, false) = (i.op, blend) {
            if let Idx::Ssa(v, _) = i.src[0].idx {
                l.solutions[v as usize] = BLEND_SRC0_C0 as u32;
            }
            if let Idx::Ssa(v, _) = i.dest[0].idx {
                l.solutions[v as usize] = BLEND_LINK as u32;
            }
        }
        if matches!(i.op, Op::Atest | Op::ZsEmit { .. }) {
            if let Idx::Ssa(v, _) = i.dest[0].idx {
                l.solutions[v as usize] = CUMULATIVE_COVERAGE as u32;
            }
        }
        if i.op == Op::Atest {
            if let Idx::Ssa(v, _) = i.src[0].idx {
                l.solutions[v as usize] = CUMULATIVE_COVERAGE as u32;
            }
        }
    }
    /* bi_compute_interference (bi_ra.c:410-424): each block in reverse,
     * from its live-out set (bi_mark_interference, :322-408) */
    let split_file = !full_regs;
    let (_, reg_out) = postra_liveness(p);
    for b in (0..p.nblocks).rev().filter(|&b| !p.blocks[b as usize].dead) {
        let live = lr.walk_out(b);
        let mut preload_live = reg_out[b as usize];
        for i in p.as_slice()[p.block_start(b)..p.block_end(b)].iter().rev() {
            for (d, x) in i.dests().iter().enumerate() {
                let Idx::Ssa(node, offset) = x.idx else { continue };
                let count = i.count_write(d);
                let mut aff = make_affinity(preload_live, count, split_file) >> offset;
                if count >= 2 || offset != 0 {
                    aff &= EVEN_BITS_MASK;
                }
                l.affinity[node as usize] &= aff;
            }
            if split_file {
                mark_pairs(i, live, |a, ca, b, cb| l.linear.pair(a, ca, b, cb));
            }
            for (s, x) in i.srcs().iter().enumerate() {
                let Idx::Ssa(v, _) = x.idx else { continue };
                if i.count_read(s) >= 2 || (s < bir::nr_srcs(i.op) && bir::src_info(i.op, s).bits > 32) {
                    l.affinity[v as usize] &= EVEN_BITS_MASK;
                }
            }
            if let (Op::Blend { .. }, false) = (i.op, blend) {
                let clobber = 0xffffu64 | (1u64 << BLEND_LINK);
                for (a, &words) in l.affinity.iter_mut().zip(live.iter()) {
                    if words != 0 {
                        *a &= !clobber;
                    }
                }
            }
            preload_live = postra_live(preload_live, i);
            live_update(live, i);
        }
    }
    debug_assert!(l.linear.start[0] == 0, "the rows are full");
    /* coalesce the moves from preloaded registers (bi_ra.c:490-522) */
    for k in 0..p.n {
        let i = p.ins[k];
        let (Op::MovI32, Idx::Reg(reg), Idx::Ssa(node, _)) = (i.op, i.src[0].idx, i.dest[0].idx) else { continue };
        let node = node as usize;
        if l.solutions[node] != NO {
            continue;
        }
        let mut affinity = l.affinity[node];
        if blend {
            affinity |= (1u64 << BLEND_LINK) | (1u64 << CUMULATIVE_COVERAGE);
        }
        if affinity >> reg & 1 != 0 {
            l.solutions[node] = reg as u32;
            if !l.test(node) {
                l.solutions[node] = NO;
            }
        }
    }
    l.solve()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    /// xorshift32.
    struct Rng(u32);

    impl Rng {
        fn below(&mut self, n: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 % n
        }
    }

    type Pair = (usize, u32, usize, u32);

    /// `count` pairs of different nodes below `n`, some marked again with
    /// other words, either way round.
    fn pairs(rng: &mut Rng, n: usize, count: usize) -> Vec<Pair> {
        let mut v: Vec<Pair> = Vec::new();
        while n > 1 && v.len() < count {
            let (mut i, mut j) = (rng.below(n as u32) as usize, rng.below(n as u32) as usize);
            if !v.is_empty() && rng.below(4) == 0 {
                let again = v[rng.below(v.len() as u32) as usize];
                (i, j) = if rng.below(2) == 0 { (again.0, again.2) } else { (again.2, again.0) };
            }
            if i != j {
                v.push((i, 1 + rng.below(15), j, 1 + rng.below(15)));
            }
        }
        v
    }

    /// The rows of `pairs`, counted, then filled.
    fn rows_of<'s>(n: usize, pairs: &[Pair], scratch: &Arena<'s>) -> Result<Interference<'s>, MaliError> {
        let mut rows = Interference::new(n, scratch, |rows| {
            pairs.iter().for_each(|&(i, _, j, _)| Interference::count(rows, i, j));
        })?;
        pairs.iter().for_each(|&(i, ci, j, cj)| rows.pair(i, ci, j, cj));
        assert_eq!(rows.start[0], 0);
        Ok(rows)
    }

    /// `lcra_add_node_interference`'s loop (bi_ra.c:70-99), as Mesa has it.
    fn mesa_forbidden(cmask_i: u32, cmask_j: u32) -> (u16, u16) {
        let (mut fw, mut bw) = (0u16, 0u16);
        for d in 0..8 {
            if cmask_i & (cmask_j << d) != 0 {
                fw |= 1 << (7 + d);
                bw |= 1 << (7 - d);
            }
            if cmask_i & (cmask_j >> d) != 0 {
                bw |= 1 << (7 + d);
                fw |= 1 << (7 - d);
            }
        }
        (fw, bw)
    }

    #[test]
    fn forbidden_is_mesas_loop_on_every_mask() {
        for i in 0..256 {
            for j in 0..256 {
                assert_eq!(forbidden(i, j), mesa_forbidden(i, j), "{i:#x} {j:#x}");
            }
        }
    }

    /// Mesa's table (`lcra_add_node_interference` on `n * n` cells).
    fn dense(n: usize, pairs: &[Pair]) -> Vec<u16> {
        let mut linear = vec![0u16; n * n];
        for &(i, ci, j, cj) in pairs {
            let (fw, bw) = mesa_forbidden(ci, cj);
            linear[j * n + i] |= fw;
            linear[i * n + j] |= bw;
        }
        linear
    }

    /// `lcra_solve` with `lcra_test_linear` over the dense table.
    fn dense_solve(linear: &[u16], affinity: &[u64], solutions: &mut [u32]) -> bool {
        let n = affinity.len();
        for step in 0..n {
            if solutions[step] != NO || affinity[step] == 0 {
                continue;
            }
            let free = (0..64u32).filter(|r| affinity[step] >> r & 1 != 0).find(|&r| {
                (0..n).filter(|&j| j != step && solutions[j] != NO).all(|j| {
                    let lhs = r as i64 - solutions[j] as i64;
                    !(-7..=7).contains(&lhs) || linear[step * n + j] & (1 << (lhs + 7)) == 0
                })
            });
            solutions[step] = free.unwrap_or(63 - affinity[step].leading_zeros());
            if free.is_none() {
                return false;
            }
        }
        true
    }

    /// The rows hold the dense table's cells and no others, and the solver
    /// finds the same registers, or none, on both.
    #[test]
    fn the_sparse_interference_is_the_dense_table() {
        let mut rng = Rng(0x2545_f491);
        let mut mem = vec![0u8; 1 << 20];
        let (mut solved, mut failed) = (0, 0);
        for round in 0..300 {
            let n = rng.below(80) as usize;
            let count = n * rng.below(24) as usize;
            let marked = pairs(&mut rng, n, count);
            let linear = dense(n, &marked);
            let scratch = Arena::new(&mut mem);
            let sparse = rows_of(n, &marked, &scratch).unwrap();
            let mut cells = vec![0u16; n * n];
            for i in 0..n {
                for e in sparse.row(i) {
                    cells[i * n + e.other as usize] |= e.forbidden;
                }
            }
            assert!(cells == linear, "round {round}: the cells of {n} nodes");
            assert_eq!(sparse.edges.len(), 2 * marked.len(), "round {round}: rows of exactly the marked pairs");

            /* a file of 16 or 64 registers, some nodes with none, some
             * precoloured */
            let file = if rng.below(2) == 0 { 0xffff } else { u64::MAX };
            let mut affinity: Vec<u64> = (0..n).map(|_| if rng.below(16) == 0 { 0 } else { file }).collect();
            let mut solutions: Vec<u32> = (0..n).map(|_| if rng.below(10) == 0 { rng.below(64) } else { NO }).collect();
            let mut want = solutions.clone();
            let ok = dense_solve(&linear, &affinity, &mut want);
            let mut l = Lcra { n, affinity: &mut affinity, linear: sparse, solutions: &mut solutions };
            assert_eq!(l.solve(), ok, "round {round}: the verdict");
            assert_eq!(solutions, want, "round {round}: the registers");
            if ok {
                solved += 1;
            } else {
                failed += 1;
            }
        }
        assert!(solved > 0 && failed > 0, "{solved} solved, {failed} failed: both outcomes are compared");
    }

    /// [`each_live`] gives the bytes that are not 0, in order, at every
    /// length of the last chunk.
    #[test]
    fn each_live_reads_every_live_value() {
        let mut rng = Rng(99);
        for n in 0..40 {
            let live: Vec<u8> = (0..n).map(|_| if rng.below(3) == 0 { rng.below(256) as u8 } else { 0 }).collect();
            let mut got = Vec::new();
            each_live(&live, |j, words| got.push((j, words)));
            let want: Vec<_> = live.iter().enumerate().filter(|(_, &w)| w != 0).map(|(j, &w)| (j, w as u32)).collect();
            assert_eq!(got, want, "{n} values");
        }
    }

    /// Rows the arena does not hold are refused, whatever is missing; no
    /// pair is dropped.
    #[test]
    fn rows_past_the_arena_are_out_of_scratch() {
        let marked = pairs(&mut Rng(7), 20, 50);
        let need = 21 * 4 + 100 * 4;
        let mut mem = vec![0u32; need / 4];
        // SAFETY: the bytes of the vector's own words, borrowed from it.
        let mem = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, need) };
        let mut rows = |bytes: usize| {
            let scratch = Arena::new(&mut mem[..bytes]);
            let r = rows_of(20, &marked, &scratch);
            r.map(|r| r.edges.len())
        };
        assert_eq!(rows(need).ok(), Some(100));
        for bytes in [0, 21 * 4 - 1, 21 * 4, need - 1] {
            assert!(matches!(rows(bytes), Err(MaliError::OutOfScratch)), "{bytes} bytes");
        }
    }
}
