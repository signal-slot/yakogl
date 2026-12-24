// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2025 Google LLC
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_control_flow.c (whole)
// Upstream-Copyright: Copyright (C) 2025 Google LLC.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_opt_control_flow`: blocks with one predecessor, one successor and
//! nothing but an optional branch are removed where their predecessor can
//! go to their successor directly, then a branch to the block that follows
//! anyway is dropped.
//!
//! Where Mesa takes the last instruction of an empty block
//! (`list_last_entry` of an empty list, a pointer into the block itself),
//! there is no instruction here: an empty predecessor counts as not ending
//! in a branch.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::note;
use crate::bir::{mod_name, num_successors};
use crate::{modifier, Shader, MODIFIERS};

fn pos(s: &Shader, index: u32) -> usize {
    s.block_position(index).expect("a block the program has")
}

/// `is_simple_block`.
fn is_simple(s: &Shader, index: u32) -> bool {
    let b = &s.blocks[pos(s, index)];
    if num_successors(b) != 1 || b.predecessors.len() != 1 {
        return false;
    }
    match b.instrs.len() {
        0 => true,
        1 => b.instrs[0].info().branch,
        _ => false,
    }
}

/// `remove_simple_block`.
fn remove_simple_block(s: &mut Shader, index: u32) {
    let b = &s.blocks[pos(s, index)];
    let pred = b.predecessors[0];
    let succ = b.successors[0].expect("one successor");
    let p = pos(s, pred);
    let k = if s.blocks[p].successors[0] == Some(index) { 0 } else { 1 };
    s.blocks[p].successors[k] = Some(succ);
    if s.blocks[p].successors[k ^ 1] == Some(succ) {
        s.blocks[p].successors[1] = None;
    }
    let sp = pos(s, succ);
    let mut preds = Vec::new();
    for &q in &s.blocks[sp].predecessors {
        if q == index {
            preds.push(pred);
        } else if q != pred {
            preds.push(q);
        }
    }
    s.blocks[sp].predecessors = preds;
    let bp = pos(s, index);
    s.blocks.remove(bp);
}

/// `inverse_cmpf`: false for `gtlt`, which has no inverse (and for the
/// options Mesa does not expect).
fn inverse_cmpf(cmpf: &str) -> Option<&'static str> {
    Some(match cmpf {
        "eq" => "ne",
        "gt" => "le",
        "ge" => "lt",
        "ne" => "eq",
        "lt" => "ge",
        "le" => "gt",
        _ => return None,
    })
}

/// `try_remove_simple_block`.
fn try_remove(s: &mut Shader, prev: Option<u32>, block: Option<u32>, next: u32, seen: &mut BTreeSet<u32>) -> bool {
    let Some(block) = block else { return false };
    seen.insert(block);
    if !is_simple(s, block) {
        return false;
    }
    let b = &s.blocks[pos(s, block)];
    let pred = b.predecessors[0];
    let succ = b.successors[0].expect("one successor");
    let pp = pos(s, pred);
    let last = s.blocks[pp].instrs.last();
    let last_is_branch = last.is_some_and(|i| i.info().branch);
    let succ_seen = seen.contains(&succ);
    if last_is_branch && !succ_seen {
        let li = s.blocks[pp].instrs.len() - 1;
        let target = s.blocks[pp].instrs[li].branch_target;
        let mut take = target == Some(block);
        if !take && Some(pred) == prev && target == Some(next) {
            // inverse_cmpf, which changes the branch's condition
            let ins = &mut s.blocks[pp].instrs[li];
            if let Some(inv) = inverse_cmpf(mod_name(ins, modifier::CMPF)) {
                let v = MODIFIERS[modifier::CMPF as usize].value(inv).unwrap_or(0);
                ins.set_mod(modifier::CMPF, None, v);
                take = true;
            }
        }
        if take {
            note(if target == Some(block) {
                "simple block removed (branched to)"
            } else {
                "simple block removed (branch inverted)"
            });
            s.blocks[pp].instrs[li].branch_target = Some(succ);
            remove_simple_block(s, block);
            return true;
        }
    }
    if !last_is_branch && Some(pred) == prev && succ == next {
        note("simple block removed (fallen through)");
        remove_simple_block(s, block);
        return true;
    }
    false
}

/// `try_remove_simple_blocks`.
fn try_remove_simple_blocks(s: &mut Shader) -> bool {
    let mut changed = false;
    let mut seen = BTreeSet::new();
    let mut prev = None;
    let mut block = None;
    // Mesa walks the list while unlinking the block before `next`: walk
    // the indices of the blocks as they are when each is reached
    let mut k = 0;
    while k < s.blocks.len() {
        let next = s.blocks[k].index;
        let removed = try_remove(s, prev, block, next, &mut seen);
        changed |= removed;
        if !removed {
            prev = block;
        }
        block = Some(next);
        // the removed block was before `next`
        k = pos(s, next) + 1;
    }
    changed
}

/// `remove_branch_to_next_block`.
fn remove_branch_to_next_block(s: &mut Shader) {
    for k in 1..s.blocks.len() {
        let next = s.blocks[k].index;
        let b = &mut s.blocks[k - 1];
        let n = num_successors(b);
        if let Some(last) = b.instrs.last() {
            if n == 1 && last.info().branch && last.branch_target == Some(next) {
                note("branch to the next block dropped");
                b.instrs.pop();
            }
        }
    }
}

/// `bi_opt_control_flow`.
pub fn opt_control_flow(s: &mut Shader) {
    while try_remove_simple_blocks(s) {}
    remove_branch_to_next_block(s);
}
