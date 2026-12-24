// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2022 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_liveness.c
//    (bi_liveness_ins_update_ssa, bi_compute_liveness_ssa)
// Upstream-Copyright: Copyright (C) 2020-2022 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! SSA liveness (`bi_compute_liveness_ssa`) and the last-use flags it sets
//! on the sources (`kill_ssa`, the `^` of a print).
//!
//! Mesa iterates a work list until the live-out sets settle, setting each
//! block's flags each time it visits it; a block is visited again whenever
//! its live-out set grows, so its flags are those of its final live-out
//! set. Here the sets are settled first and the flags set once from them,
//! which gives the same flags. A phi's sources are live at the end of
//! their predecessor and never the last use (`kill_ssa` cleared once per
//! edge in Mesa, so always).

use alloc::vec::Vec;

use super::{ssa_srcs, BitSet, Ctx};
use crate::{opc, Instr};

/// `bi_liveness_ins_update_ssa`.
pub fn ins_update_ssa(live: &mut BitSet, i: &mut Instr) {
    for d in &i.dest {
        live.clear(d.value);
    }
    for s in 0..i.src.len() {
        if !i.src[s].is_ssa() {
            continue;
        }
        let v = i.src[s].value;
        i.src[s].kill_ssa = !live.get(v);
        live.set(v);
    }
}

fn block_live_in(ctx: &mut Ctx, b: usize, live_out: &BitSet, set_flags: bool) -> BitSet {
    let mut live = live_out.clone();
    let instrs = &mut ctx.shader.blocks[b].instrs;
    for k in (0..instrs.len()).rev() {
        if instrs[k].op == opc::PHI {
            break;
        }
        if set_flags {
            ins_update_ssa(&mut live, &mut instrs[k]);
        } else {
            let mut i = instrs[k].clone();
            ins_update_ssa(&mut live, &mut i);
        }
    }
    live
}

/// `bi_compute_liveness_ssa`: the sources' last-use flags.
pub fn compute_liveness_ssa(ctx: &mut Ctx) {
    let n = ctx.shader.blocks.len();
    let mut live_out: Vec<BitSet> = (0..n).map(|_| BitSet::new(ctx.ssa_alloc)).collect();
    loop {
        let mut progress = false;
        for b in (0..n).rev() {
            let live_in = block_live_in(ctx, b, &live_out[b], false);
            let preds = ctx.shader.blocks[b].predecessors.clone();
            for p in preds {
                let pi = super::predecessor_index(&ctx.shader, b, p as usize);
                let mut live = live_in.clone();
                let blk = &ctx.shader.blocks[b];
                for phi in blk.instrs.iter().take_while(|i| i.op == opc::PHI) {
                    live.clear(phi.dest[0].value);
                }
                for phi in blk.instrs.iter().take_while(|i| i.op == opc::PHI) {
                    let o = phi.src[pi];
                    if o.is_ssa() {
                        live.set(o.value);
                    }
                }
                let out = live_out[p as usize].words_mut();
                for (w, &l) in live.words().iter().enumerate() {
                    if w >= out.len() {
                        out.resize(w + 1, 0);
                    }
                    if l & !out[w] != 0 {
                        progress = true;
                    }
                    out[w] |= l;
                }
            }
        }
        if !progress {
            break;
        }
    }
    for b in 0..n {
        block_live_in(ctx, b, &live_out[b].clone(), true);
        if !ctx.shader.blocks[b].predecessors.is_empty() {
            for phi in ctx.shader.blocks[b].instrs.iter_mut().take_while(|i| i.op == opc::PHI) {
                for s in ssa_srcs(&phi.clone()) {
                    phi.src[s].kill_ssa = false;
                }
            }
        }
    }
}
