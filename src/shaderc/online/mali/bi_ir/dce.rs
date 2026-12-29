// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019-2020 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dce.c (bi_opt_dce,
//    bi_opt_dce_post_ra)
// Upstream-Copyright: Copyright (C) 2018 Alyssa Rosenzweig,
//    Copyright (C) 2019-2020 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Dead code elimination, before register allocation on SSA values
//! ([`opt_dce`]) and after scheduling on registers ([`dce_post_ra`]).

use crate::bir::{mask64, side_effects, ssa_srcs, BitSet, NULL};
use crate::liveness::{block_instrs_mut, postra_liveness, postra_liveness_ins};
use crate::{opc, IndexType, Shader};

/// bi_opt_dce.c:15-60 `bi_opt_dce`: backwards over the program, an
/// instruction none of whose SSA destinations is read and that has no side
/// effect ([`side_effects`]) goes; a loop header's ([`crate::Block::loop_header`])
/// phis are kept and their sources read first. With `partial`, an unread
/// destination of a kept instruction becomes null.
pub fn opt_dce(s: &mut Shader, partial: bool) {
    let mut seen = BitSet::new(s.ssa_alloc);
    for blk in &s.blocks {
        if blk.loop_header {
            for i in blk.instrs.iter().take_while(|i| i.op == opc::PHI) {
                for k in ssa_srcs(i) {
                    seen.set(i.src[k].value);
                }
            }
        }
    }
    for blk in s.blocks.iter_mut().rev() {
        let mut k = blk.instrs.len();
        while k > 0 {
            k -= 1;
            if blk.loop_header && blk.instrs[k].op == opc::PHI {
                break;
            }
            let i = &mut blk.instrs[k];
            let mut needed = false;
            for d in 0..i.dest.len() {
                if !i.dest[d].is_ssa() {
                    continue;
                }
                if seen.get(i.dest[d].value) {
                    needed = true;
                } else if partial {
                    i.dest[d] = NULL;
                }
            }
            if !needed && !side_effects(i) {
                blk.instrs.remove(k);
            } else {
                for k in ssa_srcs(i) {
                    seen.set(i.src[k].value);
                }
            }
        }
    }
}

/// bi_opt_dce.c:137-165 `bi_opt_dce_post_ra`: a register destination
/// nothing reads becomes null (a `DTSEL_IMM`'s always).
pub fn dce_post_ra(s: &mut Shader) {
    let (_, live_out) = postra_liveness(s);
    for (b, block) in s.blocks.iter_mut().enumerate().rev() {
        let mut live = live_out[b];
        for ins in block_instrs_mut(block).into_iter().rev() {
            if ins.op == opc::DTSEL_IMM {
                ins.dest[0] = NULL;
            }
            let info = ins.info();
            for d in 0..ins.dest.len() {
                if ins.dest[d].ty != IndexType::Register {
                    continue;
                }
                let mask = mask64(ins.count_write(d), ins.dest[d].value);
                let cullable = ins.op != opc::BLEND && !info.sr_write;
                if live & mask == 0 && cullable {
                    ins.dest[d] = NULL;
                }
            }
            live = postra_liveness_ins(live, ins);
        }
    }
}
