// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// SPDX-FileCopyrightText: 2023-2024 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2023-2024 Valve Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_ra.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_ra_ssa.c
//    (bi_calc_register_demand :29-160)
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2023-2024 Alyssa Rosenzweig (bi_ra_ssa.c)
// Upstream-Copyright: Copyright (C) 2023-2024 Valve Corporation (bi_ra_ssa.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_register_allocate` (bi_ra.c:1218-1326) for arch 7 and 8, in Mesa's
//! order:
//!
//! 1. `bi_compute_liveness_ssa` and `bi_calc_register_demand`
//!    ([`register_demand`]); over 64 registers Mesa spills in SSA form
//!    (`bi_spill_ssa`), which is not transcribed: [`Refusal::SpillSsa`].
//! 2. `bi_out_of_ssa` (:993-1151): each phi a new value written by a move
//!    at the logical end of every predecessor and read by a move in its
//!    place, then single-use moves `new = ssa` folded into the writer.
//! 3. `bi_lower_vector` (:814-895): SPLIT and COLLECT become word moves,
//!    then the dead instructions go.
//! 4. `bi_coalesce_tied` (:897-945): an instruction that reads and writes
//!    its staging registers reads them from its destination, moved there.
//! 5. `squeeze_index` (:957-977): values renumbered by first appearance,
//!    destinations before sources, every destination whatever its kind
//!    (a null one is value 0).
//! 6. LCRA (:13-172, :426-527): first the split file (r0-r15, r48-r63),
//!    then, from nothing again, the full file; Mesa's next step, spilling
//!    a node and trying again (:1288-1313), is not transcribed:
//!    [`Refusal::Spill`].
//! 7. `bi_install_registers` (:577-590), with the dual-texture fixup.
//!
//! LCRA's constraint table is Mesa's `nodearray` as a dense row per node
//! plus the list of its non-zero entries; a solution does not depend on
//! which (`lcra_test_linear` returns false on any violated constraint), and
//! the order Mesa iterates them in only reaches the choice of spill node.

use alloc::vec;
use alloc::vec::Vec;

use super::{mov, preload, Ctx, Refusal};
use crate::bir::{is_equiv, mask64, replace_index, replace_src, side_effects, writemask};
use crate::liveness::{compute_liveness_ssa, postra_liveness, postra_liveness_ins};
use crate::{opc, Index, IndexType, Instr};

/// `BI_MAX_REGS`.
const MAX_REGS: u32 = 64;

/// bi_ra_ssa.c:29-160 `bi_calc_register_demand` (no spill registers
/// reserved: `has_spill_pcopy_reserved` is set by the SSA spiller only).
pub fn register_demand(c: &mut Ctx<'_>) -> u32 {
    let (live_in, _) = compute_liveness_ssa(c.s);
    let n = c.s.ssa_alloc as usize;
    let mut widths = vec![0u32; n];
    let mut gpr = vec![true; n];
    for b in &c.s.blocks {
        for i in &b.instrs {
            for (d, x) in i.dest.iter().enumerate() {
                if x.is_ssa() {
                    widths[x.value as usize] = i.count_write(d);
                    gpr[x.value as usize] = !x.memory;
                }
            }
        }
    }
    for b in &c.s.blocks {
        for i in b.instrs.iter().take_while(|i| i.op == opc::PHI) {
            if !i.dest[0].is_ssa() {
                continue;
            }
            let v = i.dest[0].value as usize;
            widths[v] = 1;
            for s in i.src.iter().filter(|s| s.is_ssa()) {
                widths[v] = widths[v].max(widths[s.value as usize]);
            }
        }
    }
    let mut max_demand = 0u32;
    for (b, block) in c.s.blocks.iter().enumerate() {
        let mut demand: u32 = 0;
        for v in 0..n {
            if live_in[b].get(v as u32) && gpr[v] {
                demand += widths[v];
            }
        }
        max_demand = max_demand.max(demand);
        let mut late_kill = 0;
        for i in &block.instrs {
            if i.op == opc::PHI {
                continue;
            }
            demand -= late_kill;
            late_kill = 0;
            for (s, x) in i.src.iter().enumerate() {
                if !x.kill_ssa || x.memory {
                    continue;
                }
                if i.src[..s].iter().any(|y| is_equiv(*y, *x)) {
                    continue;
                }
                demand = demand.wrapping_sub(widths[x.value as usize]);
            }
            for x in i.dest.iter().filter(|x| x.is_ssa()) {
                if x.memory {
                    continue;
                }
                let real = widths[x.value as usize];
                let pot = real.next_power_of_two();
                demand = demand.wrapping_add(pot);
                late_kill += pot - real;
            }
            max_demand = max_demand.max(demand);
        }
    }
    max_demand
}

/// :198-213 `bi_liveness_ins_update_ra`.
fn liveness_ins_update_ra(live: &mut [u8], i: &Instr) {
    for d in 0..i.dest.len() {
        if let Some(x) = live.get_mut(i.dest[d].value as usize) {
            *x &= !(writemask(i, d) as u8);
        }
    }
    for (s, x) in i.src.iter().enumerate() {
        if !x.is_ssa() {
            continue;
        }
        let rmask = mask64(i.count_read(s), 0) as u32;
        live[x.value as usize] |= (rmask << x.offset) as u8;
    }
}

/// :243-279 `bi_compute_liveness_ra`: each block's live-in per value (the
/// fixed point does not depend on the worklist's order).
fn compute_liveness_ra(c: &Ctx<'_>) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let n = c.s.blocks.len();
    let t = c.s.ssa_alloc as usize;
    let mut live_in = vec![vec![0u8; t]; n];
    let mut live_out = vec![vec![0u8; t]; n];
    let succs: Vec<Vec<usize>> = (0..n).map(|b| c.succs(b)).collect();
    loop {
        let mut progress = false;
        for b in (0..n).rev() {
            for &s in &succs[b] {
                for v in 0..t {
                    live_out[b][v] |= live_in[s][v];
                }
            }
            let mut live = live_out[b].clone();
            for i in c.s.blocks[b].instrs.iter().rev() {
                liveness_ins_update_ra(&mut live, i);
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

/// :1005-1075, the position `bi_after_block_logical` names.
fn after_block_logical(instrs: &[Instr]) -> usize {
    match instrs.last() {
        Some(l) if l.branch_target.is_some() => instrs.len() - 1,
        _ => instrs.len(),
    }
}

/// :979-991 `bi_mov_words_to`.
fn mov_words(dst: Index, src: Index, words: u32) -> Vec<Instr> {
    (0..words)
        .map(|w| {
            let mut d = dst;
            let mut s = src;
            d.offset += w as u8;
            s.offset += w as u8;
            mov(d, s)
        })
        .collect()
}

/// :993-1151 `bi_out_of_ssa`; returns `first_reg`.
fn out_of_ssa(c: &mut Ctx<'_>) -> u32 {
    let first_reg = c.s.ssa_alloc;
    for b in 0..c.s.blocks.len() {
        let mut k = 0;
        while k < c.s.blocks[b].instrs.len() && c.s.blocks[b].instrs[k].op == opc::PHI {
            let phi = c.s.blocks[b].instrs[k].clone();
            let words = if phi.table != 0 { phi.table } else { 1 };
            let reg = c.temp();
            for pred in c.preds(b) {
                let i = c.predecessor_index(b, pred);
                // a memory source (a spilled value) is not reached: no spilling
                let moves = mov_words(reg, phi.src[i], words);
                let instrs = &mut c.s.blocks[pred].instrs;
                let at = after_block_logical(instrs);
                for (n, m) in moves.into_iter().enumerate() {
                    instrs.insert(at + n, m);
                }
            }
            let moves = mov_words(phi.dest[0], reg, words);
            let nm = moves.len();
            let instrs = &mut c.s.blocks[b].instrs;
            instrs.remove(k);
            for (n, m) in moves.into_iter().enumerate() {
                instrs.insert(k + n, m);
            }
            // propagate within the block, backwards until a phi
            for prop in instrs.iter_mut().rev() {
                if prop.op == opc::PHI {
                    break;
                }
                for s in 0..prop.src.len() {
                    if is_equiv(prop.src[s], phi.dest[0]) {
                        replace_src(prop, s, reg);
                    }
                }
            }
            k += nm;
        }
    }

    let n = c.s.ssa_alloc as usize;
    let mut used = vec![false; n];
    let mut multiple = vec![false; n];
    for b in &c.s.blocks {
        for i in &b.instrs {
            for s in i.src.iter().filter(|s| s.is_ssa()) {
                let v = s.value as usize;
                if used[v] {
                    multiple[v] = true;
                } else {
                    used[v] = true;
                }
            }
        }
    }
    for b in 0..c.s.blocks.len() {
        let instrs = &mut c.s.blocks[b].instrs;
        let mut m = instrs.len();
        while m > 0 {
            m -= 1;
            let mv = &instrs[m];
            if mv.op != opc::MOV_I32
                || mv.dest[0].ty != IndexType::Normal
                || mv.dest[0].value < first_reg
                || !mv.src[0].is_ssa()
                || mv.src[0].value >= first_reg
                || multiple[mv.src[0].value as usize]
            {
                continue;
            }
            let (mdest, msrc) = (mv.dest[0], mv.src[0]);
            let mut found = false;
            for k in (0..instrs.len()).rev() {
                let i = &mut instrs[k];
                if i.src.iter().any(|s| is_equiv(*s, mdest)) {
                    break;
                }
                for d in 0..i.dest.len() {
                    if is_equiv(i.dest[d], mdest) {
                        break;
                    }
                    if !is_equiv(i.dest[d], msrc) {
                        continue;
                    }
                    i.dest[d] = replace_index(i.dest[d], mdest);
                    found = true;
                    break;
                }
                if found {
                    break;
                }
            }
            if found {
                instrs.remove(m);
            }
        }
    }
    first_reg
}

/// :814-895 `bi_lower_vector`.
fn lower_vector(c: &mut Ctx<'_>, first_reg: u32) {
    let mut remap = vec![Index::NULL; c.s.ssa_alloc as usize];
    for b in &mut c.s.blocks {
        let old = core::mem::take(&mut b.instrs);
        for i in old {
            if i.op == opc::SPLIT_I32 {
                let mut src = i.src[0];
                for (d, dest) in i.dest.iter().enumerate() {
                    src.offset = d as u8;
                    b.instrs.push(mov(*dest, src));
                    if dest.value < first_reg {
                        remap[dest.value as usize] = src;
                    }
                }
            } else if i.op == opc::COLLECT_I32 {
                let mut dest = i.dest[0];
                for (s, x) in i.src.iter().enumerate() {
                    if x.is_null() {
                        continue;
                    }
                    dest.offset = s as u8;
                    b.instrs.push(mov(dest, *x));
                }
            } else {
                b.instrs.push(i);
            }
        }
    }
    for b in &mut c.s.blocks {
        for i in &mut b.instrs {
            for s in 0..i.src.len() {
                if !i.src[s].is_ssa() || i.src[s].value >= first_reg {
                    continue;
                }
                let r = remap[i.src[s].value as usize];
                if !r.is_null() {
                    replace_src(i, s, r);
                }
            }
        }
    }

    let (mut live_in, _) = compute_liveness_ra(c);
    let t = c.s.ssa_alloc as usize;
    for b in (0..c.s.blocks.len()).rev() {
        let mut live = vec![0u8; t];
        for s in c.succs(b) {
            for v in 0..t {
                live[v] |= live_in[s][v];
            }
        }
        let instrs = &mut c.s.blocks[b].instrs;
        let mut k = instrs.len();
        while k > 0 {
            k -= 1;
            let ins = &instrs[k];
            let all_null = !(0..ins.dest.len())
                .any(|d| live.get(ins.dest[d].value as usize).copied().unwrap_or(0) & writemask(ins, d) as u8 != 0);
            if all_null && !side_effects(ins) {
                instrs.remove(k);
            } else {
                liveness_ins_update_ra(&mut live, ins);
            }
        }
        live_in[b] = live;
    }
}

/// :905-913 `bi_is_tied`.
fn is_tied(i: &Instr) -> bool {
    matches!(
        i.op,
        opc::TEXC
            | opc::TEXC_DUAL
            | opc::ATOM_RETURN_I32
            | opc::AXCHG_I32
            | opc::ACMPXCHG_I32
            | opc::AXCHG_I64
            | opc::ACMPXCHG_I64
    ) && !i.src[0].is_null()
}

/// :921-945 `bi_coalesce_tied`.
fn coalesce_tied(c: &mut Ctx<'_>) {
    for b in &mut c.s.blocks {
        let old = core::mem::take(&mut b.instrs);
        for mut i in old {
            if is_tied(&i) {
                let n = i.count_read(0);
                let (mut dst, mut src) = (i.dest[0], i.src[0]);
                for _ in 0..n {
                    b.instrs.push(mov(dst, src));
                    dst.offset += 1;
                    src.offset += 1;
                }
                let d0 = i.dest[0];
                replace_src(&mut i, 0, d0);
            }
            b.instrs.push(i);
        }
    }
}

/// :947-977 `squeeze_index`.
fn squeeze_index(c: &mut Ctx<'_>) {
    let mut map = vec![0u32; c.s.ssa_alloc as usize];
    let mut alloc = 0u32;
    let mut find = |map: &mut Vec<u32>, v: u32| {
        let v = v as usize;
        if v >= map.len() {
            map.resize(v + 1, 0);
        }
        if map[v] == 0 {
            alloc += 1;
            map[v] = alloc;
        }
        map[v] - 1
    };
    for b in &mut c.s.blocks {
        for i in &mut b.instrs {
            for d in &mut i.dest {
                d.value = find(&mut map, d.value);
            }
            for s in i.src.iter_mut().filter(|s| s.is_ssa()) {
                s.value = find(&mut map, s.value);
            }
        }
    }
    c.s.ssa_alloc = alloc;
}

/// Mesa's `struct lcra_state` (:13-34).
struct Lcra {
    affinity: Vec<u64>,
    /// Per node, the constraint against each other node (`nodearray`),
    /// dense, and the nodes with a constraint.
    linear: Vec<Vec<u16>>,
    neighbours: Vec<Vec<u32>>,
    /// `~0` for none.
    solutions: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl Lcra {
    /// :42-56 `lcra_alloc_equations`.
    fn new(n: usize) -> Lcra {
        Lcra {
            affinity: vec![0; n],
            linear: vec![Vec::new(); n],
            neighbours: vec![Vec::new(); n],
            solutions: vec![NONE; n],
        }
    }

    fn orr(&mut self, i: usize, j: usize, v: u16) {
        let n = self.affinity.len();
        let row = &mut self.linear[i];
        if row.is_empty() {
            row.resize(n, 0);
        }
        if row[j] == 0 && v != 0 {
            self.neighbours[i].push(j as u32);
        }
        row[j] |= v;
    }

    /// :70-99 `lcra_add_node_interference`.
    fn add_node_interference(&mut self, i: usize, cmask_i: u32, j: usize, cmask_j: u32) {
        if i == j {
            return;
        }
        let mut fw = 0u16;
        let mut bw = 0u16;
        for d in 0..8 {
            if cmask_i & (cmask_j << d) != 0 {
                fw |= 1 << (7 + d);
                bw |= 1 << (7 - d);
            }
            if cmask_i & (cmask_j >> d) != 0 {
                bw |= 1 << (7 + d);
                fw |= 1 << (7 - d);
            }
        }
        self.orr(j, i, fw);
        self.orr(i, j, bw);
    }

    /// :101-142 `lcra_test_linear`.
    fn test_linear(&self, i: usize) -> bool {
        let constant = self.solutions[i] as i32;
        for &j in &self.neighbours[i] {
            let j = j as usize;
            if self.solutions[j] == NONE {
                continue;
            }
            let lhs = constant - self.solutions[j] as i32;
            if !(-7..=7).contains(&lhs) {
                continue;
            }
            if self.linear[i][j] & (1 << (lhs + 7)) != 0 {
                return false;
            }
        }
        true
    }

    /// :144-172 `lcra_solve`.
    fn solve(&mut self) -> bool {
        for step in 0..self.affinity.len() {
            if self.solutions[step] != NONE || self.affinity[step] == 0 {
                continue;
            }
            let mut ok = false;
            let mut a = self.affinity[step];
            while a != 0 {
                let r = a.trailing_zeros();
                a &= a - 1;
                self.solutions[step] = r;
                if self.test_linear(step) {
                    ok = true;
                    break;
                }
            }
            if !ok {
                return false;
            }
        }
        true
    }
}

/// :294-320 `bi_make_affinity`.
fn make_affinity(clobber: u64, count: u32, split_file: bool) -> u64 {
    let mut clobbered = 0u64;
    for i in 0..count {
        clobbered |= clobber >> i;
    }
    if count > 1 {
        let excess = count - 1;
        let m = mask64(excess, 0);
        clobbered |= m << (64 - excess);
        if split_file {
            clobbered |= m << (16 - excess);
        }
    }
    if split_file {
        clobbered |= mask64(32, 0) << 16;
    }
    !clobbered
}

/// :322-408 `bi_mark_interference` (arch < 9: no pair alignment).
fn mark_interference(
    instrs: &[Instr],
    l: &mut Lcra,
    live: &mut [u8],
    mut preload_live: u64,
    is_blend: bool,
    split_file: bool,
) {
    let node_count = live.len();
    for ins in instrs.iter().rev() {
        for d in 0..ins.dest.len() {
            let node = ins.dest[d].value as usize;
            let count = ins.count_write(d);
            let offset = ins.dest[d].offset;
            let affinity = make_affinity(preload_live, count, split_file) >> offset;
            if let Some(a) = l.affinity.get_mut(node) {
                *a &= affinity;
            }
            let wm = writemask(ins, d);
            for (i, &lv) in live.iter().enumerate() {
                let mut r = lv;
                if ins.op == opc::MOV_I32 && ins.src[0].is_ssa() && i == ins.src[0].value as usize {
                    r &= !(1u8 << ins.src[0].offset);
                }
                if r != 0 {
                    l.add_node_interference(node, wm, i, r as u32);
                }
            }
            let first = ins.dest[0].value as usize;
            if d == 1 {
                l.add_node_interference(node, wm, first, writemask(ins, 0));
            }
        }
        if !is_blend && ins.op == opc::BLEND {
            let clobber = mask64(16, 0) | (1u64 << preload::BLEND_LINK);
            for (aff, lv) in l.affinity.iter_mut().zip(live.iter()).take(node_count) {
                if *lv != 0 {
                    *aff &= !clobber;
                }
            }
        }
        preload_live = postra_liveness_ins(preload_live, ins);
        liveness_ins_update_ra(live, ins);
    }
}

/// :426-527 `bi_allocate_registers`.
fn allocate_registers(c: &Ctx<'_>, full_regs: bool) -> (Lcra, bool) {
    let n = c.s.ssa_alloc as usize;
    let mut l = Lcra::new(n);
    let is_blend = c.s.is_blend;
    let default_affinity = if is_blend {
        mask64(16, 0)
    } else if full_regs {
        u64::MAX
    } else {
        mask64(16, 0) | (mask64(16, 0) << 48)
    };
    for b in &c.s.blocks {
        for ins in &b.instrs {
            for d in &ins.dest {
                l.affinity[d.value as usize] = default_affinity;
            }
            if ins.op == opc::BLEND && !is_blend {
                l.solutions[ins.src[0].value as usize] = preload::BLEND_SRC0_C0;
                if ins.src[4].is_ssa() {
                    l.solutions[ins.src[4].value as usize] = preload::BLEND_SRC1_C0;
                }
                if !ins.dest[0].is_null() {
                    l.solutions[ins.dest[0].value as usize] = preload::BLEND_LINK;
                }
            }
            if (ins.op == opc::ATEST || ins.op == opc::ZS_EMIT) && !ins.dest[0].is_null() {
                l.solutions[ins.dest[0].value as usize] = preload::CUMULATIVE_COVERAGE;
            }
            if ins.op == opc::ATEST && ins.src[0].is_ssa() {
                l.solutions[ins.src[0].value as usize] = preload::CUMULATIVE_COVERAGE;
            }
        }
    }

    // :410-424 bi_compute_interference
    let (_, live_out) = compute_liveness_ra(c);
    let (_, reg_live_out) = postra_liveness(c.s);
    for b in (0..c.s.blocks.len()).rev() {
        let mut live = live_out[b].clone();
        mark_interference(&c.s.blocks[b].instrs, &mut l, &mut live, reg_live_out[b], is_blend, !full_regs);
    }

    for b in &c.s.blocks {
        for ins in &b.instrs {
            if ins.op != opc::MOV_I32 || ins.src[0].ty != IndexType::Register {
                continue;
            }
            let reg = ins.src[0].value;
            let node = ins.dest[0].value as usize;
            if l.solutions[node] != NONE {
                continue;
            }
            let mut affinity = l.affinity[node];
            if is_blend {
                affinity |= 1u64 << preload::BLEND_LINK;
                affinity |= 1u64 << preload::CUMULATIVE_COVERAGE;
            }
            if affinity & (1u64 << reg) != 0 {
                l.solutions[node] = reg;
                if !l.test_linear(node) {
                    l.solutions[node] = NONE;
                }
            }
        }
    }
    let ok = l.solve();
    (l, ok)
}

/// :529-556 `bi_reg_from_index`.
fn reg_from_index(l: &Lcra, index: Index) -> Index {
    if !index.is_ssa() {
        return index;
    }
    let solution = l.solutions[index.value as usize];
    if solution == NONE {
        return index;
    }
    let mut r = Index::reg(solution + index.offset as u32);
    r.swizzle = index.swizzle;
    r.abs = index.abs;
    r.neg = index.neg;
    r
}

/// :577-590 `bi_install_registers`, with :558-575
/// `bi_fixup_dual_tex_register`.
fn install_registers(c: &mut Ctx<'_>, l: &Lcra) {
    for b in &mut c.s.blocks {
        for ins in &mut b.instrs {
            for d in ins.dest.iter_mut() {
                *d = reg_from_index(l, *d);
            }
            for s in ins.src.iter_mut() {
                *s = reg_from_index(l, *s);
            }
            if ins.op == opc::TEXC_DUAL {
                ins.src[3].value |= (ins.dest[1].value & 0x3f) << 12;
            }
        }
    }
}

/// :1218-1326 `bi_register_allocate` (arch 7 and 8, no spilling); returns
/// `work_reg_count`.
pub fn register_allocate(c: &mut Ctx<'_>) -> Result<u32, Refusal> {
    let demand = register_demand(c);
    if demand > MAX_REGS {
        return Err(Refusal::SpillSsa { demand });
    }
    let first_reg = out_of_ssa(c);
    lower_vector(c, first_reg);
    coalesce_tied(c);
    squeeze_index(c);
    let (l, ok) = allocate_registers(c, false);
    let (l, regs) = if ok {
        (l, 32)
    } else {
        let (l, ok) = allocate_registers(c, true);
        if !ok {
            return Err(Refusal::Spill);
        }
        (l, MAX_REGS)
    };
    install_registers(c, &l);
    Ok(regs)
}
