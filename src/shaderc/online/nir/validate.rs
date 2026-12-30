// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The check that every value is computed before it is read, on the shader
//! as the translation leaves it and after each pass that changed it (Mesa
//! has nir_validate for this and more). A shader that breaks the rule still
//! compiles, and most often to the right words, because a later pass
//! happens to put the value right; where none does, the program reads a
//! register nobody wrote.
//!
//! Only a hosted `host-test` build has it. It reads the shader and writes
//! nothing into it, the block indices and the dominance tree included, so
//! that a tested build makes the words any other build makes; its tables
//! are the heap's, so that the arena's sizes stay the product's.

use super::*;
use std::vec;
use std::vec::Vec;

/// The blocks of the function body in their order, and their dominators.
struct Blocks {
    /// By [`BlockId`]: the block's place in the order, `usize::MAX` for one
    /// that is not in the body.
    place: Vec<usize>,
    /// By place: the place of the immediate dominator, `usize::MAX` for a
    /// block no path reaches. The first block is its own.
    idom: Vec<usize>,
}

const NO: usize = usize::MAX;

impl Blocks {
    fn of(sh: &Shader, order: &[BlockId]) -> Blocks {
        let mut place = vec![NO; sh.blocks.len()];
        for (k, b) in order.iter().enumerate() {
            place[b.ix()] = k;
        }
        let mut idom = vec![NO; order.len()];
        idom[0] = 0;
        let mut changed = true;
        while changed {
            changed = false;
            for (k, &b) in order.iter().enumerate().skip(1) {
                let (at, n) = (sh.block(b).preds_at as usize, sh.block(b).num_preds as usize);
                let mut new = NO;
                for p in (at..at + n).map(|x| place[sh.preds[x].ix()]) {
                    if p == NO || idom[p] == NO {
                        continue;
                    }
                    new = if new == NO { p } else { common(&idom, p, new) };
                }
                if idom[k] != new {
                    idom[k] = new;
                    changed = true;
                }
            }
        }
        Blocks { place, idom }
    }

    /// Every path to the place `b` goes through the place `a`.
    fn dominates(&self, a: usize, mut b: usize) -> bool {
        while b > a {
            b = self.idom[b];
        }
        a == b
    }
}

/// The closest block that dominates both: a dominator comes earlier in the
/// order, so the later one climbs.
fn common(idom: &[usize], mut a: usize, mut b: usize) -> usize {
    while a != b {
        if a > b {
            a = idom[a];
        } else {
            b = idom[b];
        }
    }
    a
}

/// The first source of `sh` whose value is not computed on every path to
/// its reader, in words; None for a shader that has none.
pub fn read_before_computed(sh: &Shader) -> Option<std::string::String> {
    let mut order = Vec::new();
    let mut b = sh.start_block();
    while !b.is_none() {
        order.push(b);
        b = sh.block_cf_tree_next(b);
    }
    let blocks = Blocks::of(sh, &order);
    /* each instruction's number in the order of the whole body; one that
     * was removed has none */
    let mut number = vec![NO; sh.num_instrs()];
    let mut n = 0;
    for &b in &order {
        for i in sh.block_instrs(b) {
            number[i.ix()] = n;
            n += 1;
        }
    }
    /* the value of `s` at the end of block `to` (`reader` None) or at the
     * instruction `reader` of it */
    let computed = |s: SrcId, to: BlockId, reader: Option<InstrId>| {
        let to = blocks.place[to.ix()];
        if to == NO || blocks.idom[to] == NO {
            return true; /* no path gets there */
        }
        let def = sh.def(sh.src_def(s)).instr;
        if number[def.ix()] == NO {
            return false;
        }
        let from = blocks.place[sh.instr(def).block.ix()];
        match reader {
            Some(r) if from == to => number[def.ix()] < number[r.ix()],
            _ => blocks.dominates(from, to),
        }
    };
    let index = |s: SrcId| sh.def(sh.src_def(s)).index;
    for &b in &order {
        for i in sh.block_instrs(b) {
            let phi = matches!(sh.instr(i).kind, Kind::Phi);
            for s in sh.instr_srcs(i) {
                let at = if phi { sh.src(s).pred } else { b };
                if !computed(s, at, (!phi).then_some(i)) {
                    return Some(std::format!("{:?} reads %{}", sh.instr(i).kind, index(s)));
                }
            }
        }
        let next = sh.block_following_if(b);
        if !next.is_none() {
            if let CfKind::If { cond, .. } = sh.cf(next).kind {
                if !computed(cond, b, None) {
                    return Some(std::format!("an if reads %{}", index(cond)));
                }
            }
        }
    }
    None
}

impl Shader<'_, '_> {
    /// Stops the test whose shader reads a value before it is computed,
    /// with the step that left it so.
    pub fn validate(&self, after: &str) {
        if let Some(what) = read_before_computed(self) {
            panic!("after {after}: {what}, which is not computed there");
        }
    }
}
