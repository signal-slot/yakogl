// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dce.c (bi_postra_liveness_ins,
//    bi_postra_liveness_block, bi_postra_liveness, bi_opt_dce_post_ra: lines 62-165)
// Upstream: Mesa 26.2.1 src/util/u_worklist.c (the worklist order)
// Upstream-Copyright: Copyright (C) 2020 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Register liveness after register allocation, by 64-bit register masks,
//! and the dead-code pass after scheduling that drops the destinations
//! nothing reads.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use super::{mask64, MESA_NULL};
use crate::{opc, Block, IndexType, Instr, Shader};

/// `bi_postra_liveness_ins`: the registers live before the instruction.
pub fn liveness_ins(mut live: u64, ins: &Instr) -> u64 {
    for (d, dest) in ins.dest.iter().enumerate() {
        if dest.ty == IndexType::Register {
            live &= !mask64(ins.count_write(d), dest.value);
        }
    }
    for (s, src) in ins.src.iter().enumerate() {
        if src.ty == IndexType::Register {
            live |= mask64(ins.count_read(s), src.value);
        }
    }
    live
}

/// A block's instructions in its list's order: after scheduling, each
/// tuple's FMA then ADD (bi_schedule.c `bi_schedule_block` relinks them so).
pub fn block_instrs(b: &Block) -> Vec<&Instr> {
    if b.scheduled {
        b.clauses.iter().flat_map(|c| c.tuples.iter()).flat_map(|t| [&t.fma, &t.add]).flatten().collect()
    } else {
        b.instrs.iter().collect()
    }
}

fn block_instrs_mut(b: &mut Block) -> Vec<&mut Instr> {
    if b.scheduled {
        b.clauses
            .iter_mut()
            .flat_map(|c| c.tuples.iter_mut())
            .flat_map(|t| [&mut t.fma, &mut t.add])
            .flatten()
            .collect()
    } else {
        b.instrs.iter_mut().collect()
    }
}

/// `bi_postra_liveness`: per block position, the registers live in and
/// out.
pub fn postra_liveness(s: &Shader) -> (Vec<u64>, Vec<u64>) {
    let n = s.blocks.len();
    let mut live_in = vec![0u64; n];
    let mut live_out = vec![0u64; n];
    let succs: Vec<Vec<usize>> = s
        .blocks
        .iter()
        .map(|b| b.successors.iter().map_while(|x| *x).filter_map(|x| s.block_position(x)).collect())
        .collect();
    let preds: Vec<Vec<usize>> =
        s.blocks.iter().map(|b| b.predecessors.iter().filter_map(|x| s.block_position(*x)).collect()).collect();
    // u_worklist: a block already on the list is not pushed again
    let mut list: VecDeque<usize> = (0..n).collect();
    let mut present = vec![true; n];
    while let Some(b) = list.pop_back() {
        present[b] = false;
        for &x in &succs[b] {
            live_out[b] |= live_in[x];
        }
        let mut live = live_out[b];
        for ins in block_instrs(&s.blocks[b]).into_iter().rev() {
            live = liveness_ins(live, ins);
        }
        let progress = live_in[b] != live;
        live_in[b] = live;
        if progress {
            for &p in &preds[b] {
                if !present[p] {
                    present[p] = true;
                    list.push_front(p);
                }
            }
        }
    }
    (live_in, live_out)
}

/// `bi_opt_dce_post_ra`.
pub fn dce_post_ra(s: &mut Shader) {
    let (_, live_out) = postra_liveness(s);
    for (b, block) in s.blocks.iter_mut().enumerate().rev() {
        let mut live = live_out[b];
        for ins in block_instrs_mut(block).into_iter().rev() {
            if ins.op == opc::DTSEL_IMM {
                ins.dest[0] = MESA_NULL;
            }
            let info = ins.info();
            for d in 0..ins.dest.len() {
                if ins.dest[d].ty != IndexType::Register {
                    continue;
                }
                let mask = mask64(ins.count_write(d), ins.dest[d].value);
                let cullable = ins.op != opc::BLEND && !info.sr_write;
                if live & mask == 0 && cullable {
                    ins.dest[d] = MESA_NULL;
                }
            }
            live = liveness_ins(live, ins);
        }
    }
}
