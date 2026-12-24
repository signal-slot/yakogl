// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora Ltd.
// SPDX-FileCopyrightText: 2014 Valve Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_cse.c
//    (instrs_equal, instr_can_cse, bi_opt_cse)
// Upstream-Copyright: Copyright (C) 2021 Collabora Ltd.,
//    Copyright (C) 2014 Valve Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Local common subexpression elimination (`bi_opt_cse`): in each block,
//! an instruction equal to an earlier one (op, sources but their last-use
//! flags, destination count, modifiers, table and immediates:
//! `instrs_equal`) has its destinations' reads replaced by the earlier
//! one's; the instruction itself is left to the dead code elimination.
//! Mesa keeps the earlier instructions in a hash set; the first equal one
//! found is the only one, so a list searched in order gives the same.

use alloc::vec::Vec;

use super::{is_staging_src, replace_src, Ctx, NULL};
use crate::{opc, Index, IndexType, Instr, MessageType};

fn instrs_equal(a: &Instr, b: &Instr) -> bool {
    a.op == b.op
        && a.src.len() == b.src.len()
        && a.dest.len() == b.dest.len()
        && a.src.iter().zip(&b.src).all(|(x, y)| Index { kill_ssa: false, ..*x } == Index { kill_ssa: false, ..*y })
        && a.mods == b.mods
        && a.table == b.table
        && a.imms == b.imms
        && a.register_format == b.register_format
}

fn can_cse(i: &Instr) -> bool {
    if i.op == opc::DTSEL_IMM || i.op == opc::DISCARD_F32 {
        return false;
    }
    if i.info().message != MessageType::None && i.op != opc::LEA_BUF_IMM {
        return false;
    }
    i.branch_target.is_none()
}

/// `bi_opt_cse`.
pub fn opt_cse(ctx: &mut Ctx) {
    let mut replacement: Vec<Index> = alloc::vec![Index { ty: IndexType::Null, ..NULL }; ctx.ssa_alloc as usize];
    for blk in ctx.shader.blocks.iter_mut() {
        let mut set: Vec<usize> = Vec::new();
        for k in 0..blk.instrs.len() {
            let i = &mut blk.instrs[k];
            for s in 0..i.src.len() {
                if !i.src[s].is_ssa() || is_staging_src(i, s) {
                    continue;
                }
                let repl = replacement[i.src[s].value as usize];
                if !repl.is_null() {
                    replace_src(i, s, repl);
                }
            }
            if !can_cse(&blk.instrs[k]) {
                continue;
            }
            match set.iter().find(|&&m| instrs_equal(&blk.instrs[m], &blk.instrs[k])) {
                Some(&m) => {
                    for d in 0..blk.instrs[k].dest.len() {
                        let v = blk.instrs[k].dest[d].value as usize;
                        replacement[v] = blk.instrs[m].dest[d];
                    }
                }
                None => set.push(k),
            }
        }
    }
}
