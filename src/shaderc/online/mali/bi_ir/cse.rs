// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora, Ltd.
// SPDX-FileCopyrightText: 2014 Valve Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_cse.c (hash_instr,
//    instrs_equal, instr_can_cse, bi_opt_cse)
// Upstream-Copyright: Copyright (C) 2021 Collabora, Ltd.,
//    Copyright (C) 2014 Valve Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_opt_cse` (bi_opt_cse.c:143-178): within a block, an instruction equal
//! to an earlier one has its destinations replaced, in the sources of every
//! later instruction (the replacement table is the whole program's and is
//! not cleared between blocks, :145, :148-151), by the earlier one's.
//!
//! Mesa keeps the earlier instructions in a hash set (`hash_instr`,
//! `instrs_equal`). Its order cannot reach the result: an instruction
//! equal to one in the set is never added, so the set holds one entry per
//! class and `_mesa_set_search_or_add` has one possible answer. Which
//! instructions are one class is what the two functions say together: a
//! lookup finds an entry only when both the hashes (:33-64) and
//! `instrs_equal` (:66-108) agree. The hash covers a destination's swizzle,
//! which `instrs_equal` does not, so two instructions that differ only
//! there are two classes (`same_class`); every other hashed field is one
//! `instrs_equal` compares too. A hash collision between instructions that
//! differ in a destination swizzle would merge them in Mesa; that is not
//! reproduced.
//!
//! The fields compared, by `bi_instr`'s layout (compiler.h:580-776): the
//! op, the sources (every field but `kill_ssa`), `dest_mod`, the first
//! word of the immediate union (`shift`, `index`: whichever immediate sits
//! at offset 0, `IMM_WORD0`), the modifier union (`flags`), `table`. Not
//! compared: `register_format`, `vecsize`, the immediates past the first
//! word (`sampler_index`, `texture_index`, `sr_count_2`, `byte_offset`).

use alloc::vec;
use alloc::vec::Vec;

use crate::bir::{is_staging_src, replace_src};
use crate::{modifier, opc, Index, Instr, MessageType, Shader};

/// The immediates at offset 0 of `bi_instr`'s immediate union.
const IMM_WORD0: [&str; 6] = ["shift", "fill", "index", "attribute_index", "varying_index", "sr_count"];

/// :112-140 `instr_can_cse`.
fn can_cse(i: &Instr) -> bool {
    if i.op == opc::DTSEL_IMM || i.op == opc::DISCARD_F32 {
        return false;
    }
    if i.info().message != MessageType::None && i.op != opc::LEA_BUF_IMM {
        return false;
    }
    i.branch_target.is_none()
}

fn no_kill(mut x: Index) -> Index {
    x.kill_ssa = false;
    x
}

/// `hash_instr` and `instrs_equal` together.
fn same_class(a: &Instr, b: &Instr) -> bool {
    if a.op != b.op || a.src.len() != b.src.len() || a.dest.len() != b.dest.len() {
        return false;
    }
    if a.dest.iter().zip(&b.dest).any(|(x, y)| x.swizzle != y.swizzle) {
        return false;
    }
    if a.src.iter().zip(&b.src).any(|(x, y)| no_kill(*x) != no_kill(*y)) {
        return false;
    }
    let info = a.info();
    for (k, m) in info.mods.iter().enumerate() {
        if m.table || m.modifier == modifier::REGISTER_FORMAT || m.modifier == modifier::VECSIZE {
            continue;
        }
        if a.mods[k] != b.mods[k] {
            return false;
        }
    }
    for (k, name) in info.imms.iter().enumerate() {
        if IMM_WORD0.contains(name) && a.imms[k] != b.imms[k] {
            return false;
        }
    }
    a.table == b.table
}

/// :143-178.
pub fn opt_cse(s: &mut Shader) {
    let mut replacement = vec![Index::NULL; s.ssa_alloc as usize];
    for b in &mut s.blocks {
        // the set: positions in the block of its entries
        let mut set: Vec<usize> = Vec::new();
        for n in 0..b.instrs.len() {
            let ins = &mut b.instrs[n];
            for s in 0..ins.src.len() {
                if !ins.src[s].is_ssa() || is_staging_src(ins, s) {
                    continue;
                }
                let repl = replacement[ins.src[s].value as usize];
                if !repl.is_null() {
                    replace_src(ins, s, repl);
                }
            }
            if !can_cse(&b.instrs[n]) {
                continue;
            }
            let found = set.iter().copied().find(|&p| same_class(&b.instrs[p], &b.instrs[n]));
            match found {
                Some(p) => {
                    for d in 0..b.instrs[n].dest.len() {
                        let v = b.instrs[n].dest[d].value as usize;
                        if v >= replacement.len() {
                            replacement.resize(v + 1, Index::NULL);
                        }
                        replacement[v] = b.instrs[p].dest[d];
                    }
                }
                None => set.push(n),
            }
        }
    }
}
