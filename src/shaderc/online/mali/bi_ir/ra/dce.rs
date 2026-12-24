// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019-2020 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dce.c
// Upstream-Copyright: Copyright (C) 2018 Alyssa Rosenzweig
// Upstream-Copyright: Copyright (C) 2019-2020 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_opt_dce(ctx, false)` (bi_opt_dce.c:15-60): backwards over the
//! program, an instruction none of whose SSA destinations is read later
//! and with no side effect goes; the phis of a loop header are kept and
//! their sources read. And `bi_postra_liveness` (:62-135), which RA reads.

use alloc::vec;

use super::{side_effects, Ctx};
use crate::{IndexType, Instr};

/// :15-60, `partial` false.
pub fn dce(c: &mut Ctx<'_>) {
    let mut seen = vec![false; c.ssa_alloc as usize];
    let headers: alloc::vec::Vec<bool> = (0..c.s.blocks.len()).map(|b| c.loop_header(b)).collect();
    for (b, block) in c.s.blocks.iter().enumerate() {
        if !headers[b] {
            continue;
        }
        for i in &block.instrs {
            if i.op != crate::opc::PHI {
                break;
            }
            for s in i.src.iter().filter(|s| s.is_ssa()) {
                seen[s.value as usize] = true;
            }
        }
    }
    for b in (0..c.s.blocks.len()).rev() {
        let instrs = &mut c.s.blocks[b].instrs;
        let mut n = instrs.len();
        while n > 0 {
            n -= 1;
            let i = &instrs[n];
            if headers[b] && i.op == crate::opc::PHI {
                break;
            }
            let needed = i.dest.iter().any(|d| d.is_ssa() && seen[d.value as usize]);
            if !needed && !side_effects(i) {
                instrs.remove(n);
            } else {
                for s in i.src.iter().filter(|s| s.is_ssa()) {
                    seen[s.value as usize] = true;
                }
            }
        }
    }
}

/// :62-82 `bi_postra_liveness_ins`.
pub fn postra_liveness_ins(mut live: u64, i: &Instr) -> u64 {
    for (d, x) in i.dest.iter().enumerate() {
        if x.ty == IndexType::Register {
            live &= !(mask(i.count_write(d)) << x.value);
        }
    }
    for (s, x) in i.src.iter().enumerate() {
        if x.ty == IndexType::Register {
            live |= mask(i.count_read(s)) << x.value;
        }
    }
    live
}

/// `BITFIELD64_MASK`.
pub fn mask(n: u32) -> u64 {
    if n >= 64 {
        u64::MAX
    } else {
        (1u64 << n) - 1
    }
}

/// :99-123 `bi_postra_liveness`: each block's registers live out and in
/// (the fixed point does not depend on the worklist's order).
pub fn postra_liveness(c: &Ctx<'_>) -> (alloc::vec::Vec<u64>, alloc::vec::Vec<u64>) {
    let n = c.s.blocks.len();
    let mut live_in = vec![0u64; n];
    let mut live_out = vec![0u64; n];
    let succs: alloc::vec::Vec<_> = (0..n).map(|b| c.succs(b)).collect();
    loop {
        let mut progress = false;
        for b in (0..n).rev() {
            for &s in &succs[b] {
                live_out[b] |= live_in[s];
            }
            let mut live = live_out[b];
            for i in c.s.blocks[b].instrs.iter().rev() {
                live = postra_liveness_ins(live, i);
            }
            progress |= live != live_in[b];
            live_in[b] = live;
        }
        if !progress {
            break;
        }
    }
    (live_in, live_out)
}
