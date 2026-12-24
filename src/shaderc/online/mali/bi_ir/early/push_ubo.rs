// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora Ltd.
// SPDX-FileCopyrightText: 2018 Alyssa Rosenzweig
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_push_ubo.c
//    (bi_is_ubo, bi_is_pushable_ubo, bi_analyze_ranges, bi_pick_blend_constants,
//    bi_pick_ubo, bi_opt_push_ubo, bi_find_component, bi_create_fau_interference_graph,
//    bi_opt_reorder_push)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_compiler.h (struct
//    pan_fau_layout, pan_fau_available, pan_fau_emit_reloc, PAN_MAX_PUSH,
//    pan_res_handle_get_index)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_compiler.c (pan_lookup_pushed_ubo)
// Upstream-Copyright: Copyright (C) 2021 Collabora Ltd. (bi_opt_push_ubo.c),
//    Copyright (C) 2018 Alyssa Rosenzweig and Copyright (C) 2019-2021 Collabora Ltd.
//    (pan_compiler.h, pan_compiler.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Pushing UBO words to the FAU (`bi_opt_push_ubo`) and pairing the pushed
//! words that one instruction reads (`bi_opt_reorder_push`).
//!
//! A `LOAD` from a UBO the driver lets the compiler push
//! ([`super::Ctx::pushable_ubos`]; gallium: the uniform block and the
//! sysval block, pan_shader.c) at constant block and offset becomes a
//! `COLLECT` of FAU uniform words. The words are laid out in the FAU
//! layout ([`FauLayout`]), which a vertex shader's two IDVS variants share:
//! the varying variant's push continues after the position variant's
//! words, and a word the first pushed is found where it is. A fragment
//! shader first takes the blend constants (sysval block, words 0-3).

use alloc::vec::Vec;

use super::build::new;
use super::{md_is, BitSet, Ctx};
use crate::{fau, modifier, opc, Index, IndexType, MessageType, SrCount};

/// `PAN_MAX_PUSH`.
pub const MAX_PUSH: usize = 128;
/// `MAX_UBO_WORDS`.
const MAX_UBO_WORDS: usize = 65536 / 16;

/// `struct pan_fau_layout` with no constants pushed: each word's
/// `(ubo, byte offset)` (`struct pan_ubo_relocation`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FauLayout {
    pub words: [(u16, u16); MAX_PUSH],
    /// Driver-reserved words at the start.
    pub reserved: u32,
    pub count: u32,
    pub max: u32,
}

impl Default for FauLayout {
    /// Gallium's layout on Bifrost: 128 words, none reserved
    /// (bifrost_nir.c:1291-1293).
    fn default() -> FauLayout {
        FauLayout { words: [(0, 0); MAX_PUSH], reserved: 0, count: 0, max: MAX_PUSH as u32 }
    }
}

impl FauLayout {
    /// `pan_fau_available`.
    pub fn available(&self) -> u32 {
        self.max - self.count
    }

    /// `pan_fau_emit_reloc`.
    pub fn emit_reloc(&mut self, ubo: u16, offset: u16) -> u32 {
        assert!(self.count < self.max);
        self.words[self.count as usize] = (ubo, offset);
        self.count += 1;
        self.count - 1
    }

    /// `pan_lookup_pushed_ubo`: the first word of `(ubo, offs)`.
    pub fn lookup(&self, ubo: u16, offs: u16) -> u32 {
        (self.reserved..self.count).find(|&i| self.words[i as usize] == (ubo, offs)).expect("UBO not pushed")
    }
}

/// `pan_res_handle_get_index`.
fn res_index(handle: u32) -> u32 {
    handle & 0xFF_FFFF
}

/// `bi_is_ubo`.
fn is_ubo(i: &crate::Instr) -> bool {
    i.info().message == MessageType::Load && md_is(i, modifier::SEG, "ubo")
}

fn is_pushable_ubo(ctx: &Ctx, i: &crate::Instr) -> bool {
    if !(is_ubo(i) && i.src[0].ty == IndexType::Constant && i.src[1].ty == IndexType::Constant) {
        return false;
    }
    let ubo = res_index(i.src[1].value);
    ubo < 32 && ctx.pushable_ubos & (1 << ubo) != 0 && i.src[0].value & 3 == 0
}

/// `bi_get_opcode_props(ins)->sr_count` of a load.
fn sr_count(i: &crate::Instr) -> u32 {
    match i.info().sr_count {
        SrCount::Fixed(n) => n as u32,
        _ => i.count_staging(),
    }
}

struct UboBlock {
    pushed: BitSet,
    range: Vec<u8>,
}

/// `bi_opt_push_ubo`.
pub fn opt_push_ubo(ctx: &mut Ctx, fragment: bool) {
    /* bi_analyze_ranges */
    let nr_blocks = ctx.num_ubos as usize + 1;
    let mut blocks: Vec<UboBlock> = (0..nr_blocks)
        .map(|_| UboBlock { pushed: BitSet::new(MAX_UBO_WORDS as u32), range: alloc::vec![0; MAX_UBO_WORDS] })
        .collect();
    for blk in &ctx.shader.blocks {
        for i in &blk.instrs {
            if !is_pushable_ubo(ctx, i) {
                continue;
            }
            let ubo = res_index(i.src[1].value) as usize;
            let word = i.src[0].value as usize / 4;
            let channels = sr_count(i) as u8;
            assert!(ubo < nr_blocks);
            if fragment && ubo == 1 && word == 0 {
                continue;
            }
            if word >= MAX_UBO_WORDS {
                continue;
            }
            let r = &mut blocks[ubo].range[word];
            *r = (*r).max(channels);
        }
    }
    if fragment {
        /* bi_pick_blend_constants */
        assert!(ctx.fau.count == 0 && ctx.fau.reserved == 0);
        for channel in 0..4 {
            ctx.fau.emit_reloc(1, channel * 4);
        }
        blocks[1].pushed.set(0);
    }
    ctx.ubo_reloc.0 = ctx.fau.count;
    /* bi_pick_ubo */
    'pick: for ubo in (0..nr_blocks).rev() {
        for r in 0..MAX_UBO_WORDS {
            let range = blocks[ubo].range[r] as u32;
            if range == 0 {
                continue;
            }
            if ctx.fau.available() < range {
                break 'pick;
            }
            for offs in 0..range {
                ctx.fau.emit_reloc(ubo as u16, ((r as u32 + offs) * 4) as u16);
            }
            blocks[ubo].pushed.set(r as u32);
        }
    }
    ctx.ubo_reloc.1 = ctx.fau.count;
    ctx.ubo_mask = 0;
    for b in 0..ctx.shader.blocks.len() {
        let mut k = 0;
        while k < ctx.shader.blocks[b].instrs.len() {
            let ins = &ctx.shader.blocks[b].instrs[k];
            if !is_ubo(ins) {
                k += 1;
                continue;
            }
            let ubo = res_index(ins.src[1].value);
            let offset = ins.src[0].value;
            if !is_pushable_ubo(ctx, ins) {
                if ins.src[1].ty == IndexType::Constant {
                    ctx.ubo_mask |= 1u32.checked_shl(ubo).unwrap_or(0);
                } else {
                    ctx.ubo_mask = !0;
                }
                k += 1;
                continue;
            }
            if !blocks[ubo as usize].pushed.get(offset / 4) {
                ctx.ubo_mask |= 1 << ubo;
                k += 1;
                continue;
            }
            let nr = sr_count(ins);
            let srcs: Vec<Index> = (0..nr)
                .map(|w| {
                    let base = ctx.fau.lookup(ubo as u16, (offset + 4 * w) as u16);
                    Index::fau(fau::UNIFORM | (base >> 1), base & 1 != 0)
                })
                .collect();
            let vec = new(opc::COLLECT_I32, &[ins.dest[0]], &srcs);
            /* the COLLECT after the load, then the load removed */
            ctx.shader.blocks[b].instrs[k] = vec;
            k += 1;
        }
    }
}

fn is_uniform(i: Index) -> bool {
    i.ty == IndexType::Fau && i.value & fau::UNIFORM != 0
}

fn uniform_word(i: Index) -> usize {
    (((i.value & !fau::UNIFORM) << 1) | i.offset as u32) as usize
}

fn find_component(adj: &[[bool; MAX_PUSH]], visited: &mut [bool; MAX_PUSH], component: &mut Vec<usize>, node: usize) {
    visited[node] = true;
    component.push(node);
    for n in 0..MAX_PUSH {
        if adj[node][n] && !visited[n] {
            find_component(adj, visited, component, n);
        }
    }
}

/// `bi_opt_reorder_push`.
pub fn opt_reorder_push(ctx: &mut Ctx) {
    let (start, end) = (ctx.ubo_reloc.0 as usize, ctx.ubo_reloc.1 as usize);
    let mut adj = alloc::vec![[false; MAX_PUSH]; MAX_PUSH];
    for blk in &ctx.shader.blocks {
        for i in &blk.instrs {
            let nodes: Vec<usize> = i
                .src
                .iter()
                .filter(|s| is_uniform(**s))
                .map(|s| uniform_word(*s))
                .filter(|&w| w >= start && w < end)
                .collect();
            for (a, &x) in nodes.iter().enumerate() {
                for (b, &y) in nodes.iter().enumerate() {
                    if a != b {
                        adj[x][y] = true;
                        adj[y][x] = true;
                    }
                }
            }
        }
    }
    let mut visited = [false; MAX_PUSH];
    let mut ordering = Vec::new();
    let mut unpaired = Vec::new();
    for i in start..end {
        if visited[i] {
            continue;
        }
        let mut component = Vec::new();
        find_component(&adj, &mut visited, &mut component, i);
        if component.len() % 2 == 1 {
            unpaired.push(component.pop().unwrap());
        }
        ordering.extend_from_slice(&component);
    }
    ordering.extend_from_slice(&unpaired);
    let mut old_to_new = [0usize; MAX_PUSH];
    for (i, o) in old_to_new.iter_mut().enumerate().take(start) {
        *o = i;
    }
    for (i, &o) in ordering.iter().enumerate() {
        old_to_new[o] = start + i;
    }
    for blk in ctx.shader.blocks.iter_mut() {
        for i in blk.instrs.iter_mut() {
            for s in i.src.iter_mut() {
                if is_uniform(*s) {
                    let new_node = old_to_new[uniform_word(*s)] as u32;
                    s.value = fau::UNIFORM | (new_node >> 1);
                    s.offset = (new_node & 1) as u8;
                }
            }
        }
    }
    let old = ctx.fau.words;
    for (i, &o) in ordering.iter().enumerate() {
        ctx.fau.words[start + i] = old[o];
    }
    assert_eq!(end, start + ordering.len());
}
