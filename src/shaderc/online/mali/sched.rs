// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2022 Collabora Ltd.
// SPDX-FileCopyrightText: 2025 Google LLC
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_pressure_schedule.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_iterator_schedule.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_liveness.c
// Upstream: Mesa 26.2.1 src/util/dag.c
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2025-2026 Arm Ltd.
// Upstream-Copyright: Copyright (C) 2025 Google LLC (bi_iterator_schedule.c)
// Upstream-Copyright: Copyright (C) 2018-2019 Alyssa Rosenzweig (bi_liveness.c)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (bi_liveness.c)
// Upstream-Copyright: Copyright (C) 2019 Broadcom (dag.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The pre-RA scheduler: `bi_pressure_schedule`, a bottom-up list scheduler
//! per block that takes, among the instructions whose users are all
//! scheduled, the one that lowers register pressure most, and keeps the
//! new order only if its peak pressure is lower than the original's
//! (bi_pressure_schedule.c:226-293). A block's branch stays at its end
//! (:52-53), its phis at its start (every later instruction depends on the
//! last phi, as on a preload move, :154-158).
//!
//! The DAG is util/dag.c's: a node's edges point at the earlier
//! instructions it depends on, the heads are the nodes nothing depends on
//! (in creation order, a node leaving the list when it gains a parent), and
//! pruning a head appends each child whose last parent it was to the tail.
//!
//! The live-out set of each block comes from `bi_compute_liveness_ssa`
//! (bi_liveness.c:26-104, [`liveness_ssa`]): a phi's write is killed and
//! its source for the predecessor made live on that edge.

use super::bir::{props, Dest, Idx, Ins, Msg, Op, Prog, Src, MAX_INSTRS, MAX_SRCS};
use super::MaliError;
use crate::shaderc::online::arena::Arena;

/// The children one DAG node may have: every edge [`create_dag`] adds goes
/// from the node it is creating, to the last writer of each of its SSA
/// sources ([`MAX_SRCS`]), the last preload and at most three of the
/// memory-load, memory-store and coverage chains (a DISCARD's three). Like
/// util/dag.c's per-node child lists, this bounds a node's row and not a
/// block, whose tables [`pressure_schedule`] sizes from the largest block
/// ([`MAX_BLOCK_INSTRS`]).
const MAX_CHILDREN: usize = MAX_SRCS + 4;

/// The most instructions one block may hold here: the DAG's nodes and the
/// block's order are `u16` indices, and [`schedule_capped`]'s order is
/// placed after the block's own instructions, so twice the block must be
/// indexable. Mesa's `bi_schedule` has no such bound (its DAG nodes are
/// pointers); a program's table grows past [`MAX_INSTRS`] in the arena
/// (bir.rs `Prog::new_in`), so a longer block is refused by name
/// ([`MaliError::InstrTableFull`]), not cut.
const MAX_BLOCK_INSTRS: usize = (u16::MAX as usize).div_ceil(2);

/// The values one [`Cap`] holds: each walk names at most three per kept
/// loop (its `cap_nodes`, `snir/loop_cap.rs` `Caps`), and
/// [`Prog::cap_words`] takes those of the loops without jumps as well.
pub const MAX_CAP: usize = 6 * super::nir::MAX_LOOPS;

/// The kept loops' pass-counter values ([`Prog::cap`], [`Prog::cap_words`]),
/// as a list: a handful of values whatever the program's size, where a
/// bit per value of the program would have to be sized by a cap on the
/// values. A value past [`MAX_CAP`] marks the set over (a defect: every
/// walk bounds its list); the schedulers then refuse the program.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cap {
    v: [u16; MAX_CAP],
    n: u8,
    over: bool,
}

impl Cap {
    pub const EMPTY: Cap = Cap { v: [0; MAX_CAP], n: 0, over: false };

    pub fn test(&self, v: u16) -> bool {
        self.v[..self.n as usize].contains(&v)
    }
    pub fn set(&mut self, v: u16) {
        if self.test(v) {
            return;
        }
        match self.v.get_mut(self.n as usize) {
            Some(x) => {
                *x = v;
                self.n += 1;
            }
            None => self.over = true,
        }
    }
    fn values(&self) -> &[u16] {
        &self.v[..self.n as usize]
    }
}

/* A set of SSA values: a bit per value of the program, `words(p)` words
 * ([`Prog::value_count`]), in the scratch arena. */

fn words(p: &Prog<'_>) -> usize {
    p.value_count().div_ceil(64)
}

fn test(live: &[u64], v: u16) -> bool {
    live[v as usize / 64] >> (v % 64) & 1 != 0
}
fn set(live: &mut [u64], v: u16) {
    live[v as usize / 64] |= 1 << (v % 64);
}
fn clear(live: &mut [u64], v: u16) {
    live[v as usize / 64] &= !(1 << (v % 64));
}
fn or(live: &mut [u64], o: &[u64]) {
    for (a, b) in live.iter_mut().zip(o.iter()) {
        *a |= *b;
    }
}

/// Each block's live-out set ([`liveness_ssa`]): `words` words a block.
pub struct LiveSsa<'s> {
    words: usize,
    out: &'s mut [u64],
}

impl LiveSsa<'_> {
    fn out(&self, b: usize) -> &[u64] {
        &self.out[b * self.words..(b + 1) * self.words]
    }
}

fn ssa_dests(i: &Ins) -> impl Iterator<Item = (usize, u16)> + '_ {
    i.dests().iter().enumerate().filter_map(|(d, x)| match x.idx {
        Idx::Ssa(v, _) => Some((d, v)),
        _ => None,
    })
}

fn ssa_srcs(i: &Ins) -> impl Iterator<Item = (usize, u16)> + '_ {
    i.srcs().iter().enumerate().filter_map(|(s, x)| x.ssa_value().map(|v| (s, v)))
}

/// `bi_liveness_ins_update_ssa` (bi_liveness.c:11-24).
fn update(live: &mut [u64], i: &Ins) {
    for (_, v) in ssa_dests(i) {
        clear(live, v);
    }
    for (_, v) in ssa_srcs(i) {
        set(live, v);
    }
}

/// `bi_compute_liveness_ssa` (bi_liveness.c:26-104): each block's live-out
/// set, to a fixed point over the blocks in reverse layout order (the
/// worklist's order for a graph without back edges). A block's live-in
/// is its live-out through its instructions backwards, stopping at its
/// phis (:53-64); a predecessor's live-out gains that live-in with the
/// phis' writes killed and the phis' sources for the predecessor made
/// live (:73-99). The sets are in the scratch arena, a bit per value of
/// the program ([`Prog::value_count`]) for each of its blocks.
pub fn liveness_ssa<'s>(p: &Prog<'_>, scratch: &Arena<'s>) -> Result<LiveSsa<'s>, MaliError> {
    let oos = |_| MaliError::OutOfScratch;
    let (nb, w) = (p.nblocks as usize, words(p));
    let live_in = scratch.alloc_filled(nb * w, 0u64).map_err(oos)?;
    let live_out = scratch.alloc_filled(nb * w, 0u64).map_err(oos)?;
    let out = scratch.alloc_filled(w, 0u64).map_err(oos)?;
    let l = scratch.alloc_filled(w, 0u64).map_err(oos)?;
    loop {
        let mut changed = false;
        for b in (0..nb).rev().filter(|&b| !p.blocks[b].dead) {
            out.fill(0);
            for s in p.blocks[b].succs() {
                l.copy_from_slice(&live_in[s as usize * w..(s as usize + 1) * w]);
                let (start, end) = (p.block_start(s), p.block_end(s));
                let phis = (start..end).take_while(|&k| p.ins[k].op == Op::Phi);
                for k in phis.clone() {
                    for (_, v) in ssa_dests(&p.ins[k]) {
                        clear(l, v);
                    }
                }
                if let Some(i) = p.blocks[s as usize].pred_index(b as u8) {
                    for k in phis {
                        if let Some(v) = p.ins[k].src.get(i).and_then(|x| x.ssa_value()) {
                            set(l, v);
                        }
                    }
                }
                or(out, l);
            }
            l.copy_from_slice(out);
            for k in (p.block_start(b as u8)..p.block_end(b as u8)).rev() {
                if p.ins[k].op == Op::Phi {
                    break;
                }
                update(l, &p.ins[k]);
            }
            let row = b * w..(b + 1) * w;
            if *out != live_out[row.clone()] || *l != live_in[row.clone()] {
                changed = true;
                live_out[row.clone()].copy_from_slice(out);
                live_in[row].copy_from_slice(l);
            }
        }
        if !changed {
            return Ok(LiveSsa { words: w, out: live_out });
        }
    }
}

/// `calculate_pressure_delta` (bi_pressure_schedule.c:175-202).
fn delta(i: &Ins, live: &[u64]) -> i32 {
    let mut d = 0i32;
    for (k, v) in ssa_dests(i) {
        if test(live, v) {
            d -= i.count_write(k) as i32;
        }
    }
    for (s, v) in ssa_srcs(i) {
        let dupe = i.srcs()[..s].iter().any(|x| x.ssa_value() == Some(v));
        if !dupe && !test(live, v) {
            d += i.count_read(s) as i32;
        }
    }
    d
}

struct Dag<'s> {
    /// Children (earlier instructions) of each node, in the order their
    /// edges were added: row `p` at `p * MAX_CHILDREN`, its first
    /// `nedges[p]` entries, in the scratch arena.
    edges: &'s mut [u16],
    nedges: &'s mut [u16],
    parents: &'s mut [u16],
    heads: &'s mut [u16],
    nheads: usize,
    /// An edge found its parent's row full (a defect: [`MAX_CHILDREN`]
    /// bounds every node [`create_dag`] makes).
    full: bool,
}

/// The scheduler's scratch tables, sized by the largest block, and by the
/// program's values (`last_write` an entry, the two sets a bit, each).
struct Tables<'s> {
    last_write: &'s mut [Option<u16>],
    live: &'s mut [u64],
    live_out: &'s mut [u64],
    edges: &'s mut [u16],
    nedges: &'s mut [u16],
    parents: &'s mut [u16],
    heads: &'s mut [u16],
    schedule: &'s mut [u16],
    /// [`schedule_capped`]'s place of each instruction it schedules, and
    /// which of the cap's it has placed.
    index: &'s mut [u16],
    placed: &'s mut [bool],
}

impl<'s> Dag<'s> {
    /// An empty DAG over `n` nodes; the tables hold at least
    /// `n * MAX_CHILDREN` (`edges`) and `n` (the others) entries, and
    /// `nedges` and `parents` are zero.
    fn new(edges: &'s mut [u16], nedges: &'s mut [u16], parents: &'s mut [u16], heads: &'s mut [u16]) -> Self {
        Dag { edges, nedges, parents, heads, nheads: 0, full: false }
    }

    fn remove_head(&mut self, n: u16) {
        if let Some(k) = self.heads[..self.nheads].iter().position(|&h| h == n) {
            self.heads.copy_within(k + 1..self.nheads, k);
            self.nheads -= 1;
        }
    }

    /// `dag_add_edge` (dag.c): once per (parent, child).
    fn add(&mut self, parent: Option<u16>, child: Option<u16>) {
        let (Some(p), Some(c)) = (parent, child) else { return };
        let (p, c) = (p as usize, c as usize);
        let row = p * MAX_CHILDREN;
        if self.edges[row..row + self.nedges[p] as usize].contains(&(c as u16)) {
            return;
        }
        if self.nedges[p] as usize == MAX_CHILDREN {
            self.full = true;
            return;
        }
        self.remove_head(c as u16);
        self.edges[row + self.nedges[p] as usize] = c as u16;
        self.nedges[p] += 1;
        self.parents[c] += 1;
    }

    /// `dag_prune_head` (dag.c).
    fn prune(&mut self, n: u16) {
        self.remove_head(n);
        let row = n as usize * MAX_CHILDREN;
        for k in 0..self.nedges[n as usize] as usize {
            let c = self.edges[row + k] as usize;
            self.parents[c] -= 1;
            if self.parents[c] == 0 {
                self.heads[self.nheads] = c as u16;
                self.nheads += 1;
            }
        }
    }
}

/// `create_dag` (bi_pressure_schedule.c:33-164) over one block's
/// instructions before its branch, for the messages here. `last_write`
/// has an entry per value the instructions name.
fn create_dag(ins: &[Ins], dag: &mut Dag<'_>, last_write: &mut [Option<u16>]) {
    last_write.fill(None);
    /* a thread-local LOAD and a DISCARD record a memory load (:70-82,
     * :141-149) */
    let (mut coverage, mut preload, mut memory_load, mut memory_store) = (None, None, None::<u16>, None);
    for (k, i) in ins.iter().enumerate() {
        let node = Some(k as u16);
        dag.heads[dag.nheads] = k as u16;
        dag.nheads += 1;
        for (_, v) in ssa_srcs(i) {
            dag.add(node, last_write[v as usize]);
        }
        for (_, v) in ssa_dests(i) {
            last_write[v as usize] = node;
        }
        dag.add(node, preload);
        match props(i.op).msg {
            Msg::Store => {
                dag.add(node, memory_load);
                dag.add(node, memory_store);
                memory_store = node;
            }
            Msg::Blend | Msg::ZStencil | Msg::Tile => {
                dag.add(node, coverage);
                coverage = node;
            }
            Msg::Atest => {
                dag.add(node, memory_store);
                memory_store = node;
                dag.add(node, coverage);
                coverage = node;
            }
            /* a LOAD of the thread-local segment: after the last store,
             * and chained to the last load (:70-82) */
            Msg::Load if matches!(i.op, Op::LoadTls { .. }) => {
                dag.add(node, memory_store);
                dag.add(node, memory_load);
                memory_load = node;
            }
            /* attribute and varying loads reorder freely (they are not
             * LD_TEX), and so do texture look-ups (the `default` arm); a
             * LD_PKA reads a UBO, "read-only so it can be moved around
             * freely" (:70-82) */
            Msg::Attribute | Msg::Varying | Msg::Tex | Msg::Load | Msg::None => {}
        }
        /* a DISCARD is serialised against ATEST (the coverage chain,
         * :136-139) and against memory operations (:141-149) */
        if matches!(i.op, Op::DiscardF32 { .. }) {
            dag.add(node, coverage);
            coverage = node;
            dag.add(node, memory_load);
            dag.add(node, memory_store);
            memory_load = node;
            memory_store = node;
        }
        if i.op == Op::Phi || (i.op == Op::MovI32 && matches!(i.src[0].idx, Idx::Reg(_))) {
            preload = node;
        }
    }
}

/// `pressure_schedule_block` (:226-275) over `p.ins[start..end]`, whose
/// DAG holds `start..stop` (the instructions before the block's branch).
fn schedule_block(
    p: &mut Prog<'_>,
    (start, stop, end): (usize, usize, usize),
    live_out: &[u64],
    tables: &mut Tables<'_>,
    out: &mut [Ins],
) -> Result<(), MaliError> {
    if (start..end).any(|k| touches(&p.ins[k], &p.cap)) {
        return schedule_capped(p, (start, stop, end), live_out, tables, out);
    }
    let (mut pressure, mut orig_max) = (0i32, 0i32);
    let live = &mut *tables.live;
    live.copy_from_slice(live_out);
    for k in (start..end).rev() {
        pressure += delta(&p.ins[k], live);
        orig_max = orig_max.max(pressure);
        update(live, &p.ins[k]);
    }
    let n = stop - start;
    if n == 0 {
        return Ok(());
    }
    tables.nedges[..n].fill(0);
    tables.parents[..n].fill(0);
    let mut dag = Dag::new(&mut *tables.edges, &mut *tables.nedges, &mut *tables.parents, &mut *tables.heads);
    create_dag(&p.ins[start..stop], &mut dag, tables.last_write);
    if dag.full {
        return Err(MaliError::Defect(super::Defect::ScheduleTable));
    }
    let live = &mut *tables.live;
    live.copy_from_slice(live_out);
    let (mut pressure, mut max) = (0i32, 0i32);
    let schedule = &mut *tables.schedule;
    let mut ns = 0usize;
    while dag.nheads > 0 {
        /* choose_instr: the first head with the least delta */
        let mut best = None;
        let mut min = i32::MAX;
        for &h in &dag.heads[..dag.nheads] {
            let d = delta(&p.ins[start + h as usize], live);
            if d < min {
                min = d;
                best = Some(h);
            }
        }
        let b = best.ok_or(MaliError::Defect(super::Defect::Schedule))?;
        pressure += delta(&p.ins[start + b as usize], live);
        max = max.max(pressure);
        dag.prune(b);
        schedule[ns] = b;
        ns += 1;
        update(live, &p.ins[start + b as usize]);
    }
    if ns != n {
        return Err(MaliError::Defect(super::Defect::Schedule));
    }
    if max >= orig_max {
        return Ok(());
    }
    /* list_add at the head, one by one: the bottom-up order reversed */
    for (k, &s) in schedule[..ns].iter().enumerate() {
        out[ns - 1 - k] = p.ins[start + s as usize];
    }
    p.ins[start..stop].copy_from_slice(&out[..n]);
    Ok(())
}

/// Instruction `i` reads or writes a value of the kept-loop cap (`cap`,
/// [`Prog::cap`]).
fn touches(i: &Ins, cap: &Cap) -> bool {
    ssa_dests(i).any(|(_, v)| cap.test(v)) || ssa_srcs(i).any(|(_, v)| cap.test(v))
}

/// Instruction `i` computes a value of the cap (its counter's step or its
/// compare with 0; not its phi, which stays with the block's phis).
fn of_cap(i: &Ins, cap: &Cap) -> bool {
    i.op != Op::Phi && ssa_dests(i).any(|(_, v)| cap.test(v))
}

/// [`schedule_block`] of a block the kept-loop cap reaches (nir_fs.rs
/// `loop_cap_limit`, a DELIBERATE deviation from Mesa, which has no pass
/// counter): the schedule Mesa makes of the block without the cap, then
/// each word of the cap right before the first instruction that reads it.
/// The DAG and the pressure are those of the block with the cap's own
/// instructions left out and its values read or written by the others
/// (the phi, the head test's third source) as no SSA values, so the cap
/// moves no instruction of Mesa's (deqp_loops_fs_dowhile_if: the body's
/// four `MUX.v2i16` before the counter's step and the tail test, as
/// Mesa's, the cap's two words before that test).
fn schedule_capped(
    p: &mut Prog<'_>,
    (start, stop, end): (usize, usize, usize),
    live_out: &[u64],
    tables: &mut Tables<'_>,
    out: &mut [Ins],
) -> Result<(), MaliError> {
    let cap = p.cap;
    /* the block without the cap: `out[..m]` its instructions before the
     * branch, then its branch and after; `index[j]` the place of `out[j]` */
    let blind = |i: &Ins| {
        let mut i = *i;
        for d in i.dest[..i.nd as usize].iter_mut() {
            if matches!(d.idx, Idx::Ssa(v, _) if cap.test(v)) {
                *d = Dest::NULL;
            }
        }
        for x in i.src[..i.ns as usize].iter_mut() {
            if x.ssa_value().is_some_and(|v| cap.test(v)) {
                *x = Src::NULL;
            }
        }
        i
    };
    let index = &mut *tables.index;
    let mut m = 0;
    for k in start..stop {
        if !of_cap(&p.ins[k], &cap) {
            out[m] = blind(&p.ins[k]);
            index[m] = k as u16;
            m += 1;
        }
    }
    let mut e = m;
    for k in stop..end {
        out[e] = blind(&p.ins[k]);
        e += 1;
    }
    let masked = &mut *tables.live_out;
    masked.copy_from_slice(live_out);
    for &v in cap.values() {
        if (v as usize) < 64 * masked.len() {
            clear(masked, v);
        }
    }
    let (mut pressure, mut orig_max) = (0i32, 0i32);
    let live = &mut *tables.live;
    live.copy_from_slice(masked);
    for i in out[..e].iter().rev() {
        pressure += delta(i, live);
        orig_max = orig_max.max(pressure);
        update(live, i);
    }
    if m == 0 {
        return Ok(());
    }
    tables.nedges[..m].fill(0);
    tables.parents[..m].fill(0);
    let mut dag = Dag::new(&mut *tables.edges, &mut *tables.nedges, &mut *tables.parents, &mut *tables.heads);
    create_dag(&out[..m], &mut dag, tables.last_write);
    if dag.full {
        return Err(MaliError::Defect(super::Defect::ScheduleTable));
    }
    let live = &mut *tables.live;
    live.copy_from_slice(tables.live_out);
    let (mut pressure, mut max) = (0i32, 0i32);
    let schedule = &mut *tables.schedule;
    let mut ns = 0usize;
    while dag.nheads > 0 {
        let mut best = None;
        let mut min = i32::MAX;
        for &h in &dag.heads[..dag.nheads] {
            let d = delta(&out[h as usize], live);
            if d < min {
                min = d;
                best = Some(h);
            }
        }
        let b = best.ok_or(MaliError::Defect(super::Defect::Schedule))?;
        pressure += delta(&out[b as usize], live);
        max = max.max(pressure);
        dag.prune(b);
        schedule[ns] = b;
        ns += 1;
        update(live, &out[b as usize]);
    }
    if ns != m {
        return Err(MaliError::Defect(super::Defect::Schedule));
    }
    if max >= orig_max {
        return Ok(());
    }
    /* Mesa's order (the bottom-up one reversed), each cap word placed
     * before its first reader there, in the block's order; one no
     * instruction before the branch reads goes before the branch */
    let n = stop - start;
    let placed = &mut *tables.placed;
    placed[..n].fill(false);
    let mut o = 0usize;
    let ordered = &mut out[m..m + n];
    for k in (0..ns).rev() {
        let at = index[schedule[k] as usize] as usize;
        place_caps(p, start, stop, &p.ins[at], &cap, placed, ordered, &mut o);
        ordered[o] = p.ins[at];
        o += 1;
    }
    for k in start..stop {
        if !placed[k - start] && of_cap(&p.ins[k], &cap) {
            placed[k - start] = true;
            ordered[o] = p.ins[k];
            o += 1;
        }
    }
    if o != n {
        return Err(MaliError::Defect(super::Defect::Schedule));
    }
    p.ins[start..stop].copy_from_slice(&out[m..m + n]);
    Ok(())
}

/// The cap's instructions of `p.ins[start..stop]` that `i` reads, not yet
/// placed, each after those it reads in turn, appended to `ordered`; none
/// for a phi.
#[allow(clippy::too_many_arguments)]
fn place_caps(
    p: &Prog<'_>,
    start: usize,
    stop: usize,
    i: &Ins,
    cap: &Cap,
    placed: &mut [bool],
    ordered: &mut [Ins],
    o: &mut usize,
) {
    /* a phi reads the cap's step on the back edge, from the latch */
    if i.op == Op::Phi {
        return;
    }
    for (_, v) in ssa_srcs(i) {
        if !cap.test(v) {
            continue;
        }
        let Some(k) = (start..stop).find(|&k| ssa_dests(&p.ins[k]).any(|(_, d)| d == v)) else { continue };
        if placed[k - start] || !of_cap(&p.ins[k], cap) {
            continue;
        }
        placed[k - start] = true;
        let c = p.ins[k];
        place_caps(p, start, stop, &c, cap, placed, ordered, o);
        ordered[*o] = c;
        *o += 1;
    }
}

/// `bi_iterator_schedule` (bi_iterator_schedule.c:58-108), which Mesa runs
/// right before `bi_pressure_schedule`: a phi's source whose writer reads
/// the phi (a loop's iterator, `i + 1` of `i = phi(.., i + 1)`) moves down
/// its block to just before the first instruction that reads it or the
/// block's branch, so that the phi and its step can share a register
/// (`while (i++ < n)`: Mesa's `ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0` then
/// `IADD_IMM.i32 r3, r3^, #0x1`, deqp_vsloop3_wh_dyn_sequence). The
/// iterators are listed first, phi by phi, each source in order, then
/// moved in that order.
///
/// The kept-loop cap's words (nir_fs.rs `loop_cap_limit`, a DELIBERATE
/// deviation: Mesa has no pass counter) are not in Mesa's block: its step
/// is no iterator, and an iterator moves past Mesa's instructions alone,
/// to after the last of them before its reader (a `do .. while (++i <
/// n)`'s step does not move past the cap's words before its test).
///
/// A 16-bit `vec2` is no iterator here: Mesa makes it a `MKVEC.v2i16` into
/// a temporary and a `MOV.i32` of that (`bi_make_vec_to`'s one-source
/// collect), so the phi's source is written by the move, which does not
/// read the phi (phi_src_is_simple_iterator); this back end writes the
/// `MKVEC.v2i16` straight into the value. More than 64 iterators are
/// refused (the list is on the stack).
pub fn iterator_schedule(p: &mut Prog<'_>) -> Result<(), MaliError> {
    if p.cap.over || p.cap_words.over {
        return Err(MaliError::Defect(super::Defect::ScheduleTable));
    }
    let writer = |p: &Prog<'_>, v: u16| (0..p.n).find(|&j| ssa_dests(&p.ins[j]).any(|(_, d)| d == v));
    let mut its = [0u16; 64];
    let mut ni = 0usize;
    for k in 0..p.n {
        let phi = p.ins[k];
        if phi.op != Op::Phi || phi.nd != 1 {
            continue;
        }
        let Idx::Ssa(pv, _) = phi.dest[0].idx else { continue };
        for (_, v) in ssa_srcs(&phi) {
            let Some(w) = writer(p, v) else { continue };
            let i = &p.ins[w];
            if i.nd != 1 || i.op == Op::Phi || i.op == Op::MkvecV2i16 || of_cap(i, &p.cap_words) {
                continue;
            }
            if !i.srcs().iter().any(|s| s.ssa_value() == Some(pv)) {
                continue;
            }
            if ni == its.len() {
                return Err(MaliError::Defect(super::Defect::ScheduleTable));
            }
            its[ni] = v;
            ni += 1;
        }
    }
    for &v in &its[..ni] {
        let Some(at) = writer(p, v) else { continue };
        let end = p.block_end(p.ins[at].block);
        /* get_new_iterator_position: the last instruction before the
         * first reader or the branch, from the iterator on */
        let mut prev = None;
        for j in at..end {
            let i = &p.ins[j];
            if props(i.op).branch || i.srcs().iter().any(|s| s.ssa_value() == Some(v)) {
                break;
            }
            if !of_cap(i, &p.cap_words) {
                prev = Some(j);
            }
        }
        if let Some(to) = prev.filter(|&to| to != at) {
            let i = p.ins[at];
            p.ins.copy_within(at + 1..=to, at);
            p.ins[to] = i;
        }
    }
    Ok(())
}

/// `bi_pressure_schedule` (:278-293): each block, with its live-out set.
pub fn pressure_schedule(p: &mut Prog<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    if p.cap.over || p.cap_words.over {
        return Err(MaliError::Defect(super::Defect::ScheduleTable));
    }
    let live_out = liveness_ssa(p, scratch)?;
    /* a block's DAG holds the instructions before its branch, so the
     * largest block bounds every table; its edges are at most
     * MAX_CHILDREN a node, linear in the block's size */
    let max_n = (0..p.nblocks)
        .filter(|&b| !p.blocks[b as usize].dead)
        .map(|b| p.block_end(b) - p.block_start(b))
        .max()
        .unwrap_or(0);
    if max_n > MAX_BLOCK_INSTRS {
        return Err(MaliError::InstrTableFull);
    }
    let oos = |_| MaliError::OutOfScratch;
    let (nv, w) = (p.value_count(), live_out.words);
    let mut tables = Tables {
        last_write: scratch.alloc_filled(nv, None).map_err(oos)?,
        live: scratch.alloc_filled(w, 0u64).map_err(oos)?,
        live_out: scratch.alloc_filled(w, 0u64).map_err(oos)?,
        edges: scratch.alloc_filled(max_n * MAX_CHILDREN, 0u16).map_err(oos)?,
        nedges: scratch.alloc_filled(max_n, 0u16).map_err(oos)?,
        parents: scratch.alloc_filled(max_n, 0u16).map_err(oos)?,
        heads: scratch.alloc_filled(max_n, 0u16).map_err(oos)?,
        schedule: scratch.alloc_filled(max_n, 0u16).map_err(oos)?,
        index: scratch.alloc_filled(max_n, 0u16).map_err(oos)?,
        placed: scratch.alloc_filled(max_n, false).map_err(oos)?,
    };
    /* schedule_capped puts a block's order after its DAG's instructions:
     * up to twice the largest block */
    let out = scratch.alloc_filled(MAX_INSTRS.max(2 * max_n), Ins::NOP).map_err(|_| MaliError::OutOfScratch)?;
    for b in 0..p.nblocks {
        if p.blocks[b as usize].dead {
            continue;
        }
        let (start, end) = (p.block_start(b), p.block_end(b));
        /* "Leave branches at the end" (:52-53) */
        let stop = (start..end).find(|&k| props(p.ins[k].op).branch).unwrap_or(end);
        schedule_block(p, (start, stop, end), live_out.out(b as usize), &mut tables, out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// More nodes than a `u8` index holds (the size-limit programs need
    /// 312): the DAG keeps every edge, parent count and head, each node's
    /// children in its own row of the flat list in the order they came.
    #[test]
    fn dag_indices_pass_255() {
        const N: usize = 300;
        let mut edges = vec![0u16; N * MAX_CHILDREN];
        let (mut nedges, mut parents, mut heads) = (vec![0u16; N], vec![0u16; N], vec![0u16; N]);
        let mut dag = Dag::new(&mut edges, &mut nedges, &mut parents, &mut heads);
        for k in 0..N {
            dag.heads[dag.nheads] = k as u16;
            dag.nheads += 1;
        }
        /* node k depends on k - 1 (a chain), every third also on k - 2 */
        for k in 1..N as u16 {
            dag.add(Some(k), Some(k - 1));
            dag.add(Some(k), Some(k - 1)); /* once per pair */
            if k % 3 == 0 {
                dag.add(Some(k), Some(k - 2));
            }
        }
        assert_eq!(dag.nheads, 1);
        assert_eq!(dag.heads[0], N as u16 - 1);
        assert_eq!(dag.nedges[N - 1], 1); /* 299 is not a multiple of 3 */
        assert_eq!(dag.edges[(N - 1) * MAX_CHILDREN], N as u16 - 2);
        assert_eq!(dag.nedges[270], 2);
        assert_eq!(dag.edges[270 * MAX_CHILDREN..270 * MAX_CHILDREN + 2], [269, 268]);
        assert!(!dag.full);
        assert_eq!(dag.parents[0], 1);
        assert_eq!(dag.parents[N - 1], 0);
        /* pruning from the head down visits the chain in order */
        let mut order = Vec::new();
        while dag.nheads > 0 {
            let h = dag.heads[0];
            dag.prune(h);
            order.push(h);
        }
        let want: Vec<u16> = (0..N as u16).rev().collect();
        assert_eq!(order, want);
    }

    /// `bi_iterator_schedule`: the loop counter's `IADD_IMM`, which writes
    /// the header phi's source and reads the phi, moves down to just
    /// before the branch; the moves after it stay in order
    /// (deqp_loops_fs_for_uni's latch: Mesa 26.2.1's words have it after
    /// both `MKVEC`s).
    #[test]
    fn a_loop_counter_moves_to_the_branch() {
        use super::super::bir::{Dest, Src};
        let ins = |op, d: &[u16], s: &[Src]| {
            let d: Vec<Dest> = d.iter().map(|&x| Dest::ssa(x)).collect();
            Ins::new(op, &d, s)
        };
        let prog = [
            ins(Op::Phi, &[8], &[Src::of(Idx::Const(0)), Src::ssa(11)]),
            ins(Op::IaddImmI32(1), &[11], &[Src::ssa(8)]),
            ins(Op::MkvecV2i16, &[12], &[Src::ssa(7), Src::ssa(6)]),
            ins(Op::MovI32, &[13], &[Src::ssa(12)]),
            ins(Op::Branchz { target: 0, eq: true }, &[], &[Src::of(Idx::Const(0))]),
        ];
        let mut buf = vec![Ins::NOP; 8];
        let mut p = Prog::new(&mut buf);
        p.ssa_alloc = 14;
        for x in prog {
            p.push(x).unwrap();
        }
        iterator_schedule(&mut p).unwrap();
        assert_eq!(p.as_slice(), [prog[0], prog[2], prog[3], prog[1], prog[4]]);
    }

    /// `create_dag` over 300 instructions that touch nothing: all heads.
    #[test]
    fn create_dag_pass_255() {
        const N: usize = 300;
        let ins = vec![Ins::NOP; N];
        let mut edges = vec![0u16; N * MAX_CHILDREN];
        let (mut nedges, mut parents, mut heads) = (vec![0u16; N], vec![0u16; N], vec![0u16; N]);
        let mut dag = Dag::new(&mut edges, &mut nedges, &mut parents, &mut heads);
        create_dag(&ins, &mut dag, &mut []);
        assert_eq!(dag.nheads, N);
        assert_eq!(dag.heads[N - 1], N as u16 - 1);
        assert!(nedges.iter().all(|&e| e == 0));
    }

    /// A node's row holds [`MAX_CHILDREN`]: an instruction of [`MAX_SRCS`]
    /// sources written by earlier ones has one child each, in source
    /// order; an edge past a full row marks the DAG full (a defect), never
    /// lands in another node's row.
    #[test]
    fn a_node_holds_max_children() {
        use super::super::bir::Dest;
        let mut dag_ins = Vec::new();
        for v in 0..MAX_SRCS as u16 {
            dag_ins.push(Ins::new(Op::FaddF32, &[Dest::ssa(v)], &[Src::of(Idx::Const(0)), Src::of(Idx::Const(0))]));
        }
        let srcs: Vec<Src> = (0..MAX_SRCS as u16).map(Src::ssa).collect();
        let at = dag_ins.len();
        dag_ins.push(Ins::new(Op::FaddF32, &[], &srcs));
        const N: usize = 16;
        let mut edges = vec![0u16; N * MAX_CHILDREN];
        let (mut nedges, mut parents, mut heads) = (vec![0u16; N], vec![0u16; N], vec![0u16; N]);
        let mut dag = Dag::new(&mut edges, &mut nedges, &mut parents, &mut heads);
        create_dag(&dag_ins, &mut dag, &mut [None; MAX_SRCS]);
        assert!(!dag.full);
        assert_eq!(dag.edges[at * MAX_CHILDREN..at * MAX_CHILDREN + MAX_SRCS], [0, 1, 2, 3, 4]);
        for c in (0..N as u16).filter(|&c| c as usize != at) {
            dag.add(Some(at as u16), Some(c));
        }
        assert!(dag.full);
        assert_eq!(dag.nedges[at] as usize, MAX_CHILDREN);
        assert!(dag.nedges[..at].iter().all(|&e| e == 0));
    }

    /// One block of 1500 instructions, three times the old per-block limit
    /// and near [`MAX_INSTRS`]: 750 values all defined before any is read
    /// keep 750 live; the schedule puts each right before its reader,
    /// bottom-up the first head of least delta (each reader in creation
    /// order, then the value it frees), so the block ends with the first
    /// pair and starts with the last.
    #[test]
    fn a_block_of_1500_instructions_is_scheduled() {
        use super::super::bir::Dest;
        const PAIRS: u16 = 750;
        let k0 = [Src::of(Idx::Const(0)), Src::of(Idx::Const(0))];
        let def = |v: u16| Ins::new(Op::FaddF32, &[Dest::ssa(v)], &k0);
        let read = |v: u16| Ins::new(Op::FaddF32, &[Dest::ssa(PAIRS + v)], &[Src::ssa(v), Src::ssa(v)]);
        let mut buf = vec![Ins::NOP; MAX_INSTRS];
        let mut mem = vec![0u8; 4 << 20];
        let a = Arena::new(&mut mem);
        let mut p = Prog::new(&mut buf);
        p.ssa_alloc = 2 * PAIRS;
        for v in 0..PAIRS {
            p.push(def(v)).unwrap();
        }
        for v in 0..PAIRS {
            p.push(read(v)).unwrap();
        }
        pressure_schedule(&mut p, &a).unwrap();
        let want: Vec<Ins> = (0..PAIRS).rev().flat_map(|v| [def(v), read(v)]).collect();
        assert_eq!(p.as_slice(), want);
    }

    /// [`schedule_capped`] over one block of 1001 instructions: its order
    /// is built after the DAG's own instructions, more than [`MAX_INSTRS`]
    /// entries together. The cap's word, which nothing before the end
    /// reads, follows Mesa's order of the 500 pairs.
    #[test]
    fn a_capped_block_past_half_the_table_is_scheduled() {
        use super::super::bir::Dest;
        const PAIRS: u16 = 500;
        let k0 = [Src::of(Idx::Const(0)), Src::of(Idx::Const(0))];
        let def = |v: u16| Ins::new(Op::FaddF32, &[Dest::ssa(v)], &k0);
        let read = |v: u16| Ins::new(Op::FaddF32, &[Dest::ssa(PAIRS + v)], &[Src::ssa(v), Src::ssa(v)]);
        let step = Ins::new(Op::IaddImmI32(1), &[Dest::ssa(2 * PAIRS)], &[Src::of(Idx::Const(0))]);
        let mut buf = vec![Ins::NOP; MAX_INSTRS];
        let mut mem = vec![0u8; 4 << 20];
        let a = Arena::new(&mut mem);
        let mut p = Prog::new(&mut buf);
        p.ssa_alloc = 2 * PAIRS + 1;
        p.cap.set(2 * PAIRS);
        p.push(step).unwrap();
        for v in 0..PAIRS {
            p.push(def(v)).unwrap();
        }
        for v in 0..PAIRS {
            p.push(read(v)).unwrap();
        }
        pressure_schedule(&mut p, &a).unwrap();
        let mut want: Vec<Ins> = (0..PAIRS).rev().flat_map(|v| [def(v), read(v)]).collect();
        want.push(step);
        assert_eq!(p.as_slice(), want);
    }
}
