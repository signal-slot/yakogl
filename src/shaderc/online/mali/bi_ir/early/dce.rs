// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019-2022 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dce.c (bi_opt_dce)
// Upstream-Copyright: Copyright (C) 2018 Alyssa Rosenzweig,
//    Copyright (C) 2019-2022 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! SSA dead code elimination (`bi_opt_dce`, bi_opt_dce.c:15-60): backwards
//! over the program, an instruction none of whose SSA destinations is
//! read and that has no side effect ([`super::side_effects`]) goes; a loop
//! header's phis are kept and their sources read first. With `partial`, an
//! unread destination of a kept instruction becomes null.

use super::{side_effects, ssa_srcs, BitSet, Ctx, NULL};
use crate::opc;

/// `bi_opt_dce`.
pub fn opt_dce(ctx: &mut Ctx, partial: bool) {
    let mut seen = BitSet::new(ctx.ssa_alloc);
    for blk in &ctx.shader.blocks {
        if blk.loop_header {
            for i in blk.instrs.iter().take_while(|i| i.op == opc::PHI) {
                for s in ssa_srcs(i) {
                    seen.set(i.src[s].value);
                }
            }
        }
    }
    for blk in ctx.shader.blocks.iter_mut().rev() {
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
                for s in ssa_srcs(i) {
                    seen.set(i.src[s].value);
                }
            }
        }
    }
}
