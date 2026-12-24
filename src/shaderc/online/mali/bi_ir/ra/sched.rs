// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2022 Collabora Ltd.
// SPDX-FileCopyrightText: 2025 Google LLC
// SPDX-FileCopyrightText: 2019 Broadcom
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_iterator_schedule.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_pressure_schedule.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_liveness.c
// Upstream: Mesa 26.2.1 src/util/dag.c
// Upstream-Copyright: Copyright (C) 2022 Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2025 Google LLC (bi_iterator_schedule.c)
// Upstream-Copyright: Copyright (C) 2018-2019 Alyssa Rosenzweig (bi_liveness.c)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (bi_liveness.c)
// Upstream-Copyright: Copyright (C) 2019 Broadcom (dag.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The pre-RA schedulers and the SSA liveness they read.
//!
//! - `bi_iterator_schedule` (bi_iterator_schedule.c:56-108): a loop
//!   counter's update (the writer of a phi's source that reads the phi)
//!   moves down to just before the first later reader of its result or the
//!   block's branch.
//! - `bi_pressure_schedule` (bi_pressure_schedule.c): per block, a
//!   bottom-up list scheduler over util/dag.c's DAG that takes, among the
//!   instructions nothing left depends on, the first in the heads list with
//!   the smallest pressure change (:203-218), and keeps the new order only
//!   if its peak pressure is lower (:255-258). The heads list is util/dag.c's:
//!   nodes in creation order, a node leaving it when it gains a parent
//!   (`append_edge` :27-41), a child whose last parent is pruned going to
//!   the tail (`dag_remove_edge` :87-101).
//!
//! Both read the SSA liveness of [`crate::liveness`].
//!
//! Mesa's bit sets are `BITSET_WORDS(ssa_alloc)` words and indexed by an
//! operand's `value` whatever its kind (a null destination is value 0,
//! :128-131 of bi_pressure_schedule.c, bi_liveness.c:31-33); the same
//! here, a value past the set being dropped where Mesa would go out of
//! bounds.

use alloc::vec;
use alloc::vec::Vec;

use super::{seg_is_ubo, Ctx};
use crate::bir::{is_equiv, is_scheduling_barrier, BitSet};
use crate::liveness::{compute_liveness_ssa, ins_update_ssa};
use crate::{opc, Instr, MessageType};

/// bi_iterator_schedule.c:13-27 `phi_src_is_simple_iterator`.
fn is_simple_iterator(phi: &Instr, src: &Instr) -> bool {
    src.dest.len() == 1 && src.op != opc::PHI && src.src.iter().any(|s| is_equiv(phi.dest[0], *s))
}

/// bi_iterator_schedule.c:56-108.
pub fn iterator_schedule(c: &mut Ctx<'_>) {
    // the writer of each SSA value: (block, its destination value)
    let mut writer: Vec<Option<usize>> = vec![None; c.s.ssa_alloc as usize];
    for (b, block) in c.s.blocks.iter().enumerate() {
        for i in &block.instrs {
            for d in i.dest.iter().filter(|d| d.is_ssa()) {
                writer[d.value as usize] = Some(b);
            }
        }
    }
    let find = |instrs: &[Instr], v: u32| instrs.iter().position(|i| i.dest.iter().any(|d| d.is_ssa() && d.value == v));
    // the iterators: (block, the SSA value its instruction writes)
    let mut iterators: Vec<(usize, u32)> = Vec::new();
    for block in &c.s.blocks {
        for phi in &block.instrs {
            if phi.op != opc::PHI || phi.dest.len() != 1 {
                continue;
            }
            for s in phi.src.iter().filter(|s| s.is_ssa()) {
                let Some(b) = writer[s.value as usize] else { continue };
                let instrs = &c.s.blocks[b].instrs;
                let Some(p) = find(instrs, s.value) else { continue };
                if is_simple_iterator(phi, &instrs[p]) {
                    // the instruction is found again by its first SSA
                    // destination: it has one
                    iterators.push((b, instrs[p].dest[0].value));
                }
            }
        }
    }
    for (b, v) in iterators {
        let instrs = &mut c.s.blocks[b].instrs;
        let Some(p) = find(instrs, v) else { continue };
        // :29-43 get_new_iterator_position
        let dest = instrs[p].dest[0];
        let mut prev = None;
        for (k, i) in instrs.iter().enumerate().skip(p) {
            if i.info().branch || i.src.iter().any(|s| is_equiv(dest, *s)) {
                break;
            }
            prev = Some(k);
        }
        let Some(prev) = prev else { continue };
        if prev == p {
            continue;
        }
        let i = instrs.remove(p);
        // after prev, which moved up one
        instrs.insert(prev, i);
    }
}

/// util/dag.c, the parts the pressure scheduler uses.
struct Dag {
    /// Per node, its children (`edges`), in insertion order.
    edges: Vec<Vec<usize>>,
    parents: Vec<u32>,
    heads: Vec<usize>,
}

impl Dag {
    /// `dag_init_node`.
    fn add_node(&mut self) -> usize {
        let n = self.edges.len();
        self.edges.push(Vec::new());
        self.parents.push(0);
        self.heads.push(n);
        n
    }
    /// `dag_add_edge` with data 0.
    fn add_edge(&mut self, parent: usize, child: usize) {
        if self.edges[parent].contains(&child) {
            return;
        }
        self.heads.retain(|&h| h != child);
        self.edges[parent].push(child);
        self.parents[child] += 1;
    }
    /// `dag_prune_head`.
    fn prune_head(&mut self, node: usize) {
        self.heads.retain(|&h| h != node);
        for k in 0..self.edges[node].len() {
            let child = self.edges[node][k];
            self.parents[child] -= 1;
            if self.parents[child] == 0 {
                self.heads.push(child);
            }
        }
    }
}

/// bi_pressure_schedule.c:28-31 `add_dep`.
fn add_dep(dag: &mut Dag, a: usize, b: Option<usize>) {
    if let Some(b) = b {
        dag.add_edge(a, b);
    }
}

/// bi_pressure_schedule.c:33-160 `create_dag`: a node per instruction up
/// to the block's first branch, by position.
fn create_dag(instrs: &[Instr], ssa_alloc: u32) -> Dag {
    let mut dag = Dag { edges: Vec::new(), parents: Vec::new(), heads: Vec::new() };
    let mut last_write: Vec<Option<usize>> = vec![None; ssa_alloc as usize];
    let mut coverage = None;
    let mut preload = None;
    let mut memory_load = None;
    let mut memory_store = None;
    for i in instrs {
        if i.op == opc::JUMP || i.info().branch {
            break;
        }
        let node = dag.add_node();
        for s in i.src.iter().filter(|s| s.is_ssa()) {
            add_dep(&mut dag, node, last_write.get(s.value as usize).copied().flatten());
        }
        for d in &i.dest {
            let v = d.value as usize;
            if v >= last_write.len() {
                last_write.resize(v + 1, None);
            }
            last_write[v] = Some(node);
        }
        add_dep(&mut dag, node, preload);
        match i.info().message {
            MessageType::Load => {
                if !seg_is_ubo(i) {
                    add_dep(&mut dag, node, memory_store);
                    add_dep(&mut dag, node, memory_load);
                    memory_load = Some(node);
                }
            }
            MessageType::Attribute => {
                if matches!(i.op, opc::LD_TEX | opc::LD_TEX_IMM | opc::LD_ATTR_TEX) {
                    add_dep(&mut dag, node, memory_store);
                    add_dep(&mut dag, node, memory_load);
                    memory_load = Some(node);
                }
            }
            MessageType::Store => {
                add_dep(&mut dag, node, memory_load);
                add_dep(&mut dag, node, memory_store);
                memory_store = Some(node);
            }
            MessageType::Atomic | MessageType::Barrier => {
                add_dep(&mut dag, node, memory_load);
                add_dep(&mut dag, node, memory_store);
                memory_load = Some(node);
                memory_store = Some(node);
            }
            MessageType::Blend | MessageType::ZStencil | MessageType::Tile => {
                add_dep(&mut dag, node, coverage);
                coverage = Some(node);
            }
            MessageType::Atest => {
                add_dep(&mut dag, node, memory_store);
                memory_store = Some(node);
                add_dep(&mut dag, node, coverage);
                coverage = Some(node);
            }
            _ => {}
        }
        if i.op == opc::DISCARD_F32 {
            add_dep(&mut dag, node, coverage);
            coverage = Some(node);
        }
        if i.op == opc::DISCARD_F32 || is_scheduling_barrier(i) {
            add_dep(&mut dag, node, memory_load);
            add_dep(&mut dag, node, memory_store);
            memory_load = Some(node);
            memory_store = Some(node);
        }
        if i.op == opc::PHI || (i.op == opc::MOV_I32 && i.src[0].ty == crate::IndexType::Register) {
            preload = Some(node);
        }
    }
    dag
}

/// bi_pressure_schedule.c:162-197 `calculate_pressure_delta`.
fn pressure_delta(i: &Instr, live: &BitSet) -> i32 {
    let mut delta = 0i32;
    for (d, x) in i.dest.iter().enumerate() {
        if live.get(x.value) {
            delta -= i.count_write(d) as i32;
        }
    }
    for (s, x) in i.src.iter().enumerate() {
        if !x.is_ssa() {
            continue;
        }
        let dupe = i.src[..s].iter().any(|y| is_equiv(*y, *x));
        if !dupe && !live.get(x.value) {
            delta += i.count_read(s) as i32;
        }
    }
    delta
}

/// bi_pressure_schedule.c:220-277 `pressure_schedule_block`.
fn schedule_block(instrs: &mut Vec<Instr>, live_out: &BitSet, ssa_alloc: u32) {
    let mut dag = create_dag(instrs, ssa_alloc);
    let mut live = live_out.clone();
    let mut pressure = 0i32;
    let mut orig_max = 0i32;
    for i in instrs.iter_mut().rev() {
        pressure += pressure_delta(i, &live);
        orig_max = orig_max.max(pressure);
        ins_update_ssa(&mut live, i);
    }
    let mut live = live_out.clone();
    let mut max = 0i32;
    pressure = 0;
    let mut schedule = Vec::new();
    while !dag.heads.is_empty() {
        // :203-218 choose_instr
        let mut best = None;
        let mut min = i32::MAX;
        for &n in &dag.heads {
            let d = pressure_delta(&instrs[n], &live);
            if d < min {
                best = Some(n);
                min = d;
            }
        }
        let node = best.unwrap();
        pressure += pressure_delta(&instrs[node], &live);
        max = max.max(pressure);
        dag.prune_head(node);
        schedule.push(node);
        ins_update_ssa(&mut live, &mut instrs[node]);
    }
    if max >= orig_max {
        return;
    }
    let nodes = schedule.len();
    let old = core::mem::take(instrs);
    let mut slots: Vec<Option<Instr>> = old.into_iter().map(Some).collect();
    for &n in schedule.iter().rev() {
        instrs.push(slots[n].take().unwrap());
    }
    instrs.extend(slots.into_iter().skip(nodes).flatten());
}

/// bi_pressure_schedule.c:279-293.
pub fn pressure_schedule(c: &mut Ctx<'_>) {
    let (_, live_out) = compute_liveness_ssa(c.s);
    let ssa_alloc = c.s.ssa_alloc;
    for (b, block) in c.s.blocks.iter_mut().enumerate() {
        schedule_block(&mut block.instrs, &live_out[b], ssa_alloc);
    }
}
