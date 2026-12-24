// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora, Ltd.
// SPDX-FileCopyrightText: 2018-2019 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_liveness.c
//    (bi_liveness_ins_update_ssa, bi_compute_liveness_ssa)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dce.c
//    (bi_postra_liveness_ins, bi_postra_liveness_block, bi_postra_liveness:
//    lines 62-135)
// Upstream: Mesa 26.2.1 src/util/u_worklist.c (the worklist order)
// Upstream-Copyright: Copyright (C) 2020 Collabora, Ltd.,
//    Copyright (C) 2018-2019 Alyssa Rosenzweig, Copyright (C) 2014 Intel
//    Corporation (bi_liveness.c)
// Upstream-Copyright: Copyright (C) 2018 Alyssa Rosenzweig,
//    Copyright (C) 2019-2020 Collabora, Ltd. (bi_opt_dce.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Liveness, the one analysis every stage reads:
//!
//! - SSA liveness (`bi_compute_liveness_ssa`, bi_liveness.c:26-104): the
//!   live-in and live-out sets of each block and the last-use flags of the
//!   sources (`kill_ssa`, the `^` of a print), which Mesa's debug build sets
//!   at each `bi_validate` and the pre-RA scheduler and RA read. Phis act on
//!   the edge: a phi's sources are live at the end of their predecessor and
//!   never the last use. The sets are [`BitSet`]s of `ctx->ssa_alloc` values
//!   ([`Shader::ssa_alloc`]), indexed by an operand's `value` whatever its
//!   kind, as Mesa's are.
//! - Register liveness after register allocation (`bi_postra_liveness`,
//!   bi_opt_dce.c:62-135), by 64-bit register masks, on a block's
//!   instructions or, once scheduled, its tuples' (`block_instrs`).

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use crate::bir::{mask64, BitSet};
use crate::{opc, Block, IndexType, Instr, Shader};

/// bi_liveness.c:8-24 `bi_liveness_ins_update_ssa`.
pub fn ins_update_ssa(live: &mut BitSet, i: &mut Instr) {
    for d in &i.dest {
        live.clear(d.value);
    }
    for s in i.src.iter_mut().filter(|s| s.is_ssa()) {
        s.kill_ssa = !live.get(s.value);
        live.set(s.value);
    }
}

/// The positions of a block's predecessors, in Mesa's order.
fn preds(s: &Shader, b: usize) -> Vec<usize> {
    s.blocks[b].predecessors.iter().filter_map(|&i| s.block_position(i)).collect()
}

/// bi_liveness.c:26-104 `bi_compute_liveness_ssa`: (live in, live out) per
/// block position, and the `kill_ssa` flags.
pub fn compute_liveness_ssa(s: &mut Shader) -> (Vec<BitSet>, Vec<BitSet>) {
    let n = s.blocks.len();
    let mut live_in = vec![BitSet::new(s.ssa_alloc); n];
    let mut live_out = vec![BitSet::new(s.ssa_alloc); n];
    let preds: Vec<Vec<usize>> = (0..n).map(|b| preds(s, b)).collect();
    // u_worklist: a queue of blocks, each at most once; every block first,
    // each by bi_worklist_push_head
    let mut work: VecDeque<usize> = VecDeque::new();
    let mut queued = vec![true; n];
    for b in 0..n {
        work.push_front(b);
    }
    while let Some(blk) = work.pop_front() {
        queued[blk] = false;
        let mut live = live_out[blk].clone();
        for i in s.blocks[blk].instrs.iter_mut().rev() {
            if i.op == opc::PHI {
                break;
            }
            ins_update_ssa(&mut live, i);
        }
        live_in[blk] = live;
        for (pi, &pred) in preds[blk].iter().enumerate() {
            let mut live = live_in[blk].clone();
            for i in &s.blocks[blk].instrs {
                if i.op != opc::PHI {
                    break;
                }
                live.clear(i.dest[0].value);
            }
            // bi_predecessor_index: the first position of the predecessor
            let k = preds[blk].iter().position(|&p| p == pred).unwrap_or(pi);
            for i in s.blocks[blk].instrs.iter_mut() {
                if i.op != opc::PHI {
                    break;
                }
                if i.src[k].is_ssa() {
                    live.set(i.src[k].value);
                    i.src[k].kill_ssa = false;
                }
            }
            if live_out[pred].union_with(&live) && !queued[pred] {
                // bi_worklist_push_tail
                work.push_back(pred);
                queued[pred] = true;
            }
        }
    }
    (live_in, live_out)
}

/// bi_opt_dce.c:62-82 `bi_postra_liveness_ins`: the registers live before
/// the instruction.
pub fn postra_liveness_ins(mut live: u64, ins: &Instr) -> u64 {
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

/// [`block_instrs`], to change them.
pub fn block_instrs_mut(b: &mut Block) -> Vec<&mut Instr> {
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

/// bi_opt_dce.c:99-135 `bi_postra_liveness`: per block position, the
/// registers live in and out.
pub fn postra_liveness(s: &Shader) -> (Vec<u64>, Vec<u64>) {
    let n = s.blocks.len();
    let mut live_in = vec![0u64; n];
    let mut live_out = vec![0u64; n];
    let succs: Vec<Vec<usize>> = s
        .blocks
        .iter()
        .map(|b| b.successors.iter().map_while(|x| *x).filter_map(|x| s.block_position(x)).collect())
        .collect();
    let preds: Vec<Vec<usize>> = (0..n).map(|b| preds(s, b)).collect();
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
            live = postra_liveness_ins(live, ins);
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
