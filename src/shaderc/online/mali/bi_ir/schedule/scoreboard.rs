// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/bi_scoreboard.c (whole)
// Upstream: Mesa 26.2.1 src/util/u_worklist.c (the worklist order)
// Upstream-Copyright: Copyright (C) 2020 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_assign_scoreboard`: each message clause's scoreboard slot, and by a
//! forward data flow over the blocks each clause's dependencies on the
//! slots whose messages write what it reads or writes, and its staging
//! barrier.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use super::note;
use super::sched::must_message;
use crate::bir::mask64;
use crate::{opc, Block, Clause, IndexType, Instr, MessageType, Scoreboard, Shader, NUM_SLOTS};

const NUM_GENERAL_SLOTS: u32 = 6;
const SLOT_SERIAL: u32 = 0;

/// `bi_should_serialize` (no debug flags).
fn should_serialize(i: &Instr) -> bool {
    if i.op == opc::LD_ATTR_TEX {
        return true;
    }
    matches!(i.info().message, MessageType::Varying | MessageType::Load | MessageType::Store | MessageType::Atomic)
}

/// `bi_choose_scoreboard_slot`.
fn choose_slot(m: &Instr) -> u32 {
    if m.op == opc::ATEST || m.op == opc::ZS_EMIT {
        return 0;
    }
    if m.op == opc::BARRIER {
        return 7;
    }
    if should_serialize(m) {
        return SLOT_SERIAL;
    }
    0
}

/// `bi_instr_read_mask`.
pub fn read_mask(i: &Instr, staging_only: bool) -> u64 {
    let mut mask = 0;
    if staging_only && !i.info().sr_read {
        return mask;
    }
    for (s, src) in i.src.iter().enumerate() {
        if src.ty == IndexType::Register {
            mask |= mask64(i.count_read(s), src.value);
        }
        if staging_only {
            break;
        }
    }
    mask
}

/// `bi_instr_write_mask`.
pub fn write_mask(i: &Instr) -> u64 {
    let mut mask = 0;
    for (d, dest) in i.dest.iter().enumerate() {
        if dest.is_null() {
            continue;
        }
        mask |= mask64(i.count_write(d), dest.value);
    }
    if i.info().sr_write && !i.dest.is_empty() && !i.src.is_empty() && i.dest[0].is_null() && !i.src[0].is_null() {
        mask |= mask64(i.count_write(0), i.src[0].value);
    }
    mask
}

/// The clause's message instruction (`clause->message`, set by the
/// scheduler: the ADD that must be a message).
pub fn clause_message(c: &Clause) -> Option<&Instr> {
    c.tuples.iter().filter_map(|t| t.add.as_ref()).find(|a| must_message(a))
}

/// `bi_push_clause`.
fn push_clause(st: &mut Scoreboard, c: &Clause) {
    let Some(i) = clause_message(c) else { return };
    let slot = c.scoreboard_id as usize;
    st.read[slot] |= read_mask(i, true);
    if i.info().sr_write {
        st.write[slot] |= write_mask(i);
    }
}

/// `bi_set_dependencies` (with `bi_depend_on_writers` and
/// `bi_set_staging_barrier`).
fn set_dependencies(c: &mut Clause, st: &mut Scoreboard) {
    let mut deps = c.dependencies;
    let mut barrier = c.staging_barrier;
    for i in c.tuples.iter().flat_map(|t| [&t.fma, &t.add]).flatten() {
        let read = read_mask(i, false);
        let written = write_mask(i);
        let regmask = read | written;
        for slot in 0..NUM_SLOTS {
            if st.write[slot] & regmask == 0 {
                continue;
            }
            st.write[slot] = 0;
            st.read[slot] = 0;
            deps |= 1 << slot;
            note("scoreboard dependency");
        }
        for read in st.read.iter_mut() {
            if *read & written == 0 {
                continue;
            }
            *read = 0;
            note("staging barrier");
            barrier = true;
        }
    }
    if let Some(m) = clause_message(c) {
        if should_serialize(m) {
            deps |= 1 << SLOT_SERIAL;
        }
        if m.op == opc::BARRIER {
            note("BARRIER waits for all");
            deps |= ((1u32 << NUM_GENERAL_SLOTS) - 1) as u8;
        }
    }
    c.dependencies = deps;
    c.staging_barrier = barrier;
}

/// `scoreboard_block_update`.
fn block_update(blocks: &mut [Block], preds: &[Vec<usize>], b: usize) -> bool {
    for &p in &preds[b] {
        let out = blocks[p].scoreboard_out;
        for i in 0..NUM_SLOTS {
            blocks[b].scoreboard_in.read[i] |= out.read[i];
            blocks[b].scoreboard_in.write[i] |= out.write[i];
        }
    }
    let blk = &mut blocks[b];
    let mut state = blk.scoreboard_in;
    if state != Scoreboard::default() {
        note("scoreboard state from a predecessor");
    }
    for c in &mut blk.clauses {
        set_dependencies(c, &mut state);
        push_clause(&mut state, c);
    }
    let progress = state != blk.scoreboard_out;
    blk.scoreboard_out = state;
    progress
}

/// `bi_assign_scoreboard`.
pub fn assign_scoreboard(s: &mut Shader) {
    let n = s.blocks.len();
    let succs: Vec<Vec<usize>> = s
        .blocks
        .iter()
        .map(|b| b.successors.iter().map_while(|x| *x).filter_map(|x| s.block_position(x)).collect())
        .collect();
    let preds: Vec<Vec<usize>> =
        s.blocks.iter().map(|b| b.predecessors.iter().filter_map(|x| s.block_position(*x)).collect()).collect();
    for b in &mut s.blocks {
        for c in &mut b.clauses {
            if let Some(m) = clause_message(c) {
                c.scoreboard_id = choose_slot(m);
            }
        }
    }
    let mut list: VecDeque<usize> = (0..n).collect();
    let mut present = vec![true; n];
    while let Some(b) = list.pop_front() {
        present[b] = false;
        if block_update(&mut s.blocks, &preds, b) {
            for &x in &succs[b] {
                if !present[x] {
                    present[x] = true;
                    list.push_back(x);
                }
            }
        }
    }
}
