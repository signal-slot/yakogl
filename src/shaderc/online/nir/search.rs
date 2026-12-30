// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2016 Red Hat
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2021 Google
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_search.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_search.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_search_helpers.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_constant_folding.c (nir_try_constant_fold_alu)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c (nir_def_rewrite_uses_with_alu_src)
// Upstream-Copyright: Copyright (C) 2014, 2018 Intel Corporation (nir_search.c, nir_search.h,
//    nir_range_analysis.c, nir_range_analysis.h, nir_opt_constant_folding.c)
// Upstream-Copyright: Copyright (C) 2016 Red Hat (nir_search_helpers.h)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom and Copyright (C) 2021 Google
//    (nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! nir_search on the shader NIR: the driver of Mesa's algebraic passes
//! (`nir_algebraic_impl`, nir_search.c:841-916), step S5 of
//! docs/notes/mali-shader-nir.md (its sections 3.3 and 5).
//!
//! It runs one of the generated rule tables (rules_opt.rs, rules_late.rs,
//! rules_bifrost.rs) as Mesa runs the C table nir_algebraic.py makes:
//!
//! - the automaton: a value's state is the set of automaton items it
//!   matches (the note's section 3.3, rule 3). Mesa's numbered states are
//!   distinct item sets, so "the state number changed" is "the set
//!   changed", which is all the worklist reads (`nir_algebraic_automaton`,
//!   :756-805). As Mesa keeps a state number per def (`states`, :853),
//!   each def keeps the number of its set among the distinct sets the run
//!   met (`Search::sets`), not a set of every item of the table: a
//!   shader has few distinct sets, and a bit set per def of the 1511 items
//!   of `nir_opt_algebraic` was 192 bytes a def (docs/notes/
//!   mali-shader-nir.md, "The scratch arena"). The tables keep every item
//!   built of opcodes the shader NIR can hold, whatever the rule
//!   conditions say, so the sets change when Mesa's states do;
//! - the worklist: every ALU instruction, the last one first; after a
//!   replacement, the uses whose state changed, transitively
//!   (`nir_algebraic_update_automaton`, :616-638);
//! - the match: the rules of a state in Mesa's order, each tried with
//!   `1 << min(comm_exprs, 8)` source orders, `fp_math_ctrl` excluded and
//!   carried, the expression and variable conditions of
//!   nir_search_helpers.h, repeated variables, constants by value
//!   (`match_expression`, `match_value`, :198-385);
//! - the replacement: at the root, or after the source of a unary root,
//!   each new instruction folded at once when its sources are constants
//!   (`construct_value`, :398-525, `nir_try_constant_fold_alu` with
//!   [`fold::eval`](super::fold::eval)), then the root's uses rewritten
//!   through the replacement's swizzle (`nir_replace_instr`, :640-754).
//!
//! A condition, a constant or a shape the port does not cover refuses the
//! shader by name ([`SearchError::Refused`]) when a match reaches it; it is
//! never answered differently from Mesa. The pass may have replaced
//! instructions before it refuses, so a refused shader is dropped, not
//! compiled. `is_unsigned_multiple_of_*` asks `nir_def_num_lsb_zero`
//! ([`super::range_analysis::num_lsb_zero`], its table cleared after each
//! replacement as Mesa's `numlsb_ht`); `only_lower_{8,16}_bits_used`
//! asks `nir_def_bits_used` ([`super::range_analysis::def_bits_used`]).
//!
//! Everything lives in the scratch arena: the states, the worklists and
//! the class analysis's stacks, given back when the pass ends.

use super::super::MaliError;
use super::fp_class::{alu_of, const_as_float, fc, is_const, FpState};
use super::range_analysis::{def_bits_used, num_lsb_zero, RangeHt};
use super::rules::{stage, ExprCond, Node, Pass, SearchOp, VarCond, MAX_COMM_OPS, MAX_VARIABLES};
use super::{
    alu_type, fp, metadata, rules_late, rules_opt, AluSrc, AluType, Builder, Cursor, DefId, InstrId, Kind,
    NirIntrinsic, NirOp, Parent, PassError, Shader, Stage, TexSrcType,
};
use crate::shaderc::online::arena::{AVec, Arena};

/// Why an algebraic pass stopped. The shape is the one every snir pass
/// returns (a shape it does not port, named by the pass and the shape; a
/// core error passing through).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchError {
    /// A shape `pass` (Mesa's name) does not port. The pass may have
    /// changed the shader before it met it.
    Refused {
        pass: &'static str,
        shape: &'static str,
    },
    Mali(MaliError),
}

impl From<MaliError> for SearchError {
    fn from(e: MaliError) -> SearchError {
        SearchError::Mali(e)
    }
}

type R<T> = Result<T, SearchError>;

/// A set in `Search::set_rules` whose rules are not listed yet.
const NO_RULES: u32 = u32::MAX;

const IDENTITY: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

fn oos<E>(_: E) -> SearchError {
    SearchError::Mali(MaliError::OutOfScratch)
}

/// `nir_opt_algebraic` (the table of nir_opt_algebraic.py's
/// `optimizations`).
pub fn nir_opt_algebraic(sh: &mut Shader) -> R<bool> {
    nir_algebraic_impl(sh, &rules_opt::OPT)
}

/// `nir_opt_algebraic_late` (`late_optimizations`).
pub fn nir_opt_algebraic_late(sh: &mut Shader) -> R<bool> {
    nir_algebraic_impl(sh, &rules_late::LATE)
}

/// The search key of an opcode: the opcode, or `NirOp::COUNT +` its
/// unsized conversion (`nir_search_op_for_nir_op`, nir_search.c:112-144).
fn op_key(op: NirOp) -> usize {
    match op.search_conv() {
        Some(c) => NirOp::COUNT + c as usize,
        None => op as usize,
    }
}

/// `nir_op_matches_search_op` (:75-110).
fn op_matches(op: NirOp, sop: SearchOp) -> bool {
    match sop {
        SearchOp::Op(o) => o == op,
        SearchOp::Conv(c) => op.search_conv() == Some(c),
    }
}

/// `match_state` (:34-46): the variables a match bound, with the swizzle
/// each was read through.
struct Match {
    fp_math_ctrl: u8,
    comm_op_direction: u32,
    /// The bits of `comm_op_direction` the try has read.
    comm_ops_read: u32,
    variables_seen: u32,
    variables: [(DefId, [u8; 16]); MAX_VARIABLES],
}

/// One run of a pass: its table, the states and the worklists.
struct Search<'p, 'a> {
    pass: &'p Pass,
    stage: u8,
    /// `u64` words of one state.
    words: usize,
    /// The state of each def (by [`DefId`]): the number of its item set in
    /// `sets`; 0 is the empty set. Item 0, the wildcard, is in every state
    /// and not stored.
    states: AVec<'a, u32>,
    /// The distinct item sets, `words` words each, in the order the run met
    /// them; set 0 is the empty one.
    sets: AVec<'a, u64>,
    /// `sets` by hash, open addressing: a set's number + 1, 0 a free slot;
    /// a power of two long, at most half full.
    set_index: AVec<'a, u32>,
    scratch_state: AVec<'a, u64>,
    worklist: AVec<'a, InstrId>,
    worklist_head: usize,
    automaton_worklist: AVec<'a, InstrId>,
    /// The rules a set's instructions try, by set number: where they start in
    /// `rules`, `NO_RULES` until an instruction asks.
    set_rules: AVec<'a, u32>,
    /// The lists: how many rules, then the rules.
    rules: AVec<'a, u16>,
    fp: FpState<'a>,
    /// `numlsb_ht` (:862-867).
    numlsb: RangeHt<'a>,
}

/// `nir_algebraic_impl` (:841-916) running `pass` on the shader's impl.
pub fn nir_algebraic_impl(sh: &mut Shader, pass: &Pass) -> R<bool> {
    let arena = sh.arena;
    let stage = match sh.stage {
        Stage::Vertex => stage::VERTEX,
        Stage::Fragment => stage::FRAGMENT,
    };
    let words = pass.n_items.div_ceil(64);
    let mut s = Search {
        pass,
        stage,
        words,
        /* Mesa sizes its range table at 1.25 times ssa_alloc */
        states: AVec::with_capacity(arena, sh.defs.len() + sh.defs.len() / 4 + 8).map_err(oos)?,
        sets: AVec::new(),
        set_index: AVec::new(),
        scratch_state: AVec::new(),
        worklist: AVec::new(),
        worklist_head: 0,
        automaton_worklist: AVec::new(),
        set_rules: AVec::new(),
        rules: AVec::new(),
        fp: FpState::new(),
        numlsb: RangeHt::new(),
    };
    let r = s.run(sh);
    let Search {
        states,
        sets,
        set_index,
        scratch_state,
        worklist,
        automaton_worklist,
        set_rules,
        rules,
        fp,
        numlsb,
        ..
    } = s;
    numlsb.release(sh);
    fp.release(arena);
    rules.release(arena);
    set_rules.release(arena);
    automaton_worklist.release(arena);
    worklist.release(arena);
    scratch_state.release(arena);
    set_index.release(arena);
    sets.release(arena);
    states.release(arena);
    let progress = r?;
    if progress {
        sh.metadata_preserve(metadata::CONTROL_FLOW);
    }
    Ok(progress)
}

impl<'p, 'a> Search<'p, 'a> {
    fn refused(&self, shape: &'static str) -> SearchError {
        SearchError::Refused { pass: self.pass.name, shape }
    }

    fn run(&mut self, sh: &mut Shader<'_, 'a>) -> R<bool> {
        let arena = sh.arena;
        /* the items by search key are the table's (`Pass::key_start`) */
        for _ in 0..self.words {
            self.scratch_state.push(arena, 0).map_err(oos)?;
            /* set 0, the empty one */
            self.sets.push(arena, 0).map_err(oos)?;
        }
        for _ in 0..16 {
            self.set_index.push(arena, 0).map_err(oos)?;
        }
        self.index_set(0);

        /* the automaton's states, top to bottom */
        let mut blocks: AVec<'a, super::BlockId> = AVec::new();
        let mut b = sh.start_block();
        while !b.is_none() {
            blocks.push(arena, b).map_err(oos)?;
            b = sh.block_cf_tree_next(b);
        }
        for &b in blocks.as_slice() {
            let mut i = sh.block_first_instr(b);
            while !i.is_none() {
                self.automaton(sh, i)?;
                i = sh.instr_next(i);
            }
        }
        /* the worklist pops the last instruction first, so the biggest
         * patterns match first */
        for &b in blocks.as_slice().iter().rev() {
            let mut i = sh.block_last_instr(b);
            while !i.is_none() {
                sh.instr_mut(i).pass_flags = 0;
                if matches!(sh.instr(i).kind, Kind::Alu { .. }) {
                    self.worklist.push(arena, i).map_err(oos)?;
                }
                i = sh.instr_prev(i);
            }
        }
        blocks.release(arena);

        let mut progress = false;
        while self.worklist_head < self.worklist.len() {
            let i = self.worklist[self.worklist_head];
            self.worklist_head += 1;
            /* an instruction already replaced may still be on the list */
            if sh.instr(i).pass_flags != 0 {
                continue;
            }
            progress |= self.algebraic_instr(sh, i)?;
        }
        Ok(progress)
    }

    // ---- the automaton ----

    /// Room for the state of every def the shader has.
    fn ensure_states(&mut self, sh: &Shader<'_, 'a>) -> R<()> {
        let want = sh.defs.len();
        while self.states.len() < want {
            self.states.push(sh.arena, 0).map_err(oos)?;
        }
        Ok(())
    }

    /// The words of `d`'s item set.
    fn set_of(&self, d: usize) -> &[u64] {
        let n = self.states.as_slice().get(d).copied().unwrap_or(0) as usize;
        &self.sets.as_slice()[n * self.words..(n + 1) * self.words]
    }

    /// FNV-1a of a set's words.
    fn hash(words: &[u64]) -> usize {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &w in words {
            h = (h ^ w).wrapping_mul(0x0000_0100_0000_01b3);
        }
        (h ^ (h >> 29)) as usize
    }

    /// Put set `n` of `sets` into `set_index` (which has a free slot).
    fn index_set(&mut self, n: usize) {
        let w = self.words;
        let mask = self.set_index.len() - 1;
        let mut at = Self::hash(&self.sets.as_slice()[n * w..(n + 1) * w]) & mask;
        while self.set_index[at] != 0 {
            at = (at + 1) & mask;
        }
        self.set_index[at] = n as u32 + 1;
    }

    /// The number of the set in `scratch_state`, added to `sets` when the
    /// run has not met it yet.
    fn intern(&mut self, a: &Arena<'a>) -> R<u32> {
        let w = self.words;
        let mask = self.set_index.len() - 1;
        let mut at = Self::hash(self.scratch_state.as_slice()) & mask;
        loop {
            let slot = self.set_index[at] as usize;
            if slot == 0 {
                break;
            }
            if self.sets.as_slice()[(slot - 1) * w..slot * w] == *self.scratch_state.as_slice() {
                return Ok(slot as u32 - 1);
            }
            at = (at + 1) & mask;
        }
        let n = self.sets.len() / w;
        self.sets.extend_from_slice(a, self.scratch_state.as_slice()).map_err(oos)?;
        if (n + 1) * 2 > self.set_index.len() {
            /* twice as long, every set placed again */
            let len = self.set_index.len() * 2;
            core::mem::take(&mut self.set_index).release(a);
            self.set_index = AVec::with_capacity(a, len).map_err(oos)?;
            for _ in 0..len {
                self.set_index.push(a, 0).map_err(oos)?;
            }
            for m in 0..=n {
                self.index_set(m);
            }
        } else {
            self.index_set(n);
        }
        Ok(n as u32)
    }

    /// `nir_algebraic_automaton` (:756-805): the state of `i`'s def from
    /// its sources' states; true when it changed.
    fn automaton(&mut self, sh: &Shader<'_, 'a>, i: InstrId) -> R<bool> {
        let w = self.words;
        match sh.instr(i).kind {
            Kind::Alu { op, .. } => {
                let k = op_key(op);
                let (first, last) = (self.pass.key_start[k] as usize, self.pass.key_start[k + 1] as usize);
                /* an opcode no pattern names keeps the wildcard state */
                if first == last {
                    return Ok(false);
                }
                self.ensure_states(sh)?;
                for x in 0..w {
                    self.scratch_state[x] = 0;
                }
                let n = op.info().num_inputs as usize;
                /* the words of each source's set, looked up once */
                let mut src_at = [0usize; 4];
                for (k, at) in src_at.iter_mut().enumerate().take(n) {
                    let d = sh.src_def(sh.instr_src(i, k as u32)).0 as usize;
                    *at = self.states.as_slice().get(d).copied().unwrap_or(0) as usize * w;
                }
                let sets = self.sets.as_slice();
                /* item 0, the wildcard, is in every set */
                let has = |at: usize, it: u16| it == 0 || sets[at + it as usize / 64] >> (it % 64) & 1 == 1;
                /* the last group's end is the closing entry's start */
                for g in self.pass.key_groups[first..last + 1].windows(2) {
                    if !has(src_at[0], g[0].0) {
                        continue;
                    }
                    for &x in &self.pass.key_items[g[0].1 as usize..g[1].1 as usize] {
                        let it = &self.pass.items[x as usize];
                        if it.n as usize == n && (1..n).all(|k| has(src_at[k], it.children[k])) {
                            self.scratch_state[it.id as usize / 64] |= 1 << (it.id % 64);
                        }
                    }
                }
                let d = sh.instr(i).def.0 as usize;
                let n = self.intern(sh.arena)?;
                let changed = self.states[d] != n;
                self.states[d] = n;
                Ok(changed)
            }
            Kind::LoadConst { .. } => {
                self.ensure_states(sh)?;
                /* CONST_STATE: the constant item and the wildcard */
                let d = sh.instr(i).def.0 as usize;
                if self.set_of(d)[0] & 2 != 0 {
                    return Ok(false);
                }
                for x in 0..w {
                    self.scratch_state[x] = self.set_of(d)[x];
                }
                self.scratch_state[0] |= 2;
                self.states[d] = self.intern(sh.arena)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// `add_uses_to_worklist` (:602-614): the instruction uses of `d`
    /// whose state changes, onto the automaton worklist.
    fn add_uses_to_worklist(&mut self, sh: &Shader<'_, 'a>, d: DefId) -> R<()> {
        let mut s = sh.first_use(d);
        while !s.is_none() {
            let next = sh.next_use(s);
            if let Parent::Instr(user) = sh.src_parent(s) {
                if self.automaton(sh, user)? {
                    self.automaton_worklist.push(sh.arena, user).map_err(oos)?;
                }
            }
            s = next;
        }
        Ok(())
    }

    /// `nir_algebraic_update_automaton` (:616-638): the uses of `d` whose
    /// state changed, and theirs, until the states stay; each onto the
    /// algebraic worklist.
    fn update_automaton(&mut self, sh: &Shader<'_, 'a>, d: DefId) -> R<()> {
        let mark = self.automaton_worklist.len();
        self.add_uses_to_worklist(sh, d)?;
        let mut head = mark;
        while head < self.automaton_worklist.len() {
            let i = self.automaton_worklist[head];
            head += 1;
            self.worklist.push(sh.arena, i).map_err(oos)?;
            self.add_uses_to_worklist(sh, sh.instr(i).def)?;
        }
        while self.automaton_worklist.len() > mark {
            self.automaton_worklist.pop();
        }
        Ok(())
    }

    // ---- matching ----

    /// The rules of set `n`, in Mesa's order and of this stage, as a range of
    /// `rules`. They are the set's alone, so the many instructions that share
    /// a set list them once (nir_algebraic.py numbers a state's transforms
    /// when it writes the table).
    fn rules_of(&mut self, a: &Arena<'a>, n: usize) -> R<(usize, usize)> {
        while self.set_rules.len() <= n {
            self.set_rules.push(a, NO_RULES).map_err(oos)?;
        }
        if self.set_rules[n] == NO_RULES {
            let at = self.rules.len();
            self.rules.push(a, 0).map_err(oos)?;
            for x in 0..self.words {
                let mut bits = self.sets[n * self.words + x];
                if x == 0 {
                    bits |= 1;
                }
                while bits != 0 {
                    let id = x * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    for &r in self.pass.item_rules[id] {
                        if self.pass.rules[r as usize].stages & self.stage != 0 {
                            self.rules.push(a, r).map_err(oos)?;
                        }
                    }
                }
            }
            /* nir_algebraic.py visits a state's patterns sorted */
            self.rules.as_mut_slice()[at + 1..].sort_unstable();
            self.rules[at] = (self.rules.len() - at - 1) as u16;
            self.set_rules[n] = at as u32;
        }
        let first = self.set_rules[n] as usize + 1;
        Ok((first, first + self.rules[first - 1] as usize))
    }

    /// `nir_algebraic_instr` (:807-839): the rules of `i`'s state, in
    /// Mesa's order, until one replaces it.
    fn algebraic_instr(&mut self, sh: &mut Shader<'_, 'a>, i: InstrId) -> R<bool> {
        if !matches!(sh.instr(i).kind, Kind::Alu { .. }) {
            return Ok(false);
        }
        let d = sh.instr(i).def.0 as usize;
        let set = self.states.as_slice().get(d).copied().unwrap_or(0) as usize;
        let (first, last) = self.rules_of(sh.arena, set)?;
        /* `variables_seen` says which entries of `variables` a try wrote */
        let mut m = Match {
            fp_math_ctrl: 0,
            comm_op_direction: 0,
            comm_ops_read: 0,
            variables_seen: 0,
            variables: [(DefId::NONE, [0; 16]); MAX_VARIABLES],
        };
        for k in first..last {
            let rule = &self.pass.rules[self.rules[k] as usize];
            if self.replace_instr(sh, i, rule.search, rule.replace, rule.comm_exprs, &mut m)? {
                self.fp.invalidate();
                core::mem::take(&mut self.numlsb).release(sh);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `match_value` (:198-315): node `v` against source `src` of `instr`.
    #[allow(clippy::too_many_arguments)]
    fn match_value(
        &mut self,
        sh: &Shader<'_, 'a>,
        v: u16,
        instr: InstrId,
        src: usize,
        mut num_components: usize,
        mut swizzle: &[u8; 16],
        m: &mut Match,
    ) -> R<bool> {
        let Kind::Alu { op, .. } = sh.instr(instr).kind else {
            return Err(self.refused("a match below a non-ALU instruction"));
        };
        /* an explicitly sized source resets the components and swizzle */
        let size = op.info().input_sizes[src];
        if size != 0 {
            num_components = size as usize;
            swizzle = &IDENTITY;
        }
        let s = sh.instr_src(instr, src as u32);
        let mut new_swizzle = [0u8; 16];
        for c in 0..num_components {
            new_swizzle[c] = sh.src(s).swizzle[swizzle[c] as usize];
        }
        let d = sh.src_def(s);
        let bits = sh.def(d).bits;
        let node_bits = match self.pass.nodes[v as usize] {
            Node::Expr { bits, .. }
            | Node::Var { bits, .. }
            | Node::Float { bits, .. }
            | Node::Int { bits, .. }
            | Node::Bool { bits, .. } => bits,
        };
        if node_bits > 0 && bits as i8 != node_bits {
            return Ok(false);
        }
        match self.pass.nodes[v as usize] {
            Node::Expr { .. } => match alu_of(sh, d) {
                Some((di, _, _)) => self.match_expression(sh, v, di, num_components, &new_swizzle, m),
                None => Ok(false),
            },
            Node::Var { var, is_const: want_const, cond, .. } => {
                if want_const && !is_const(sh, d) {
                    return Ok(false);
                }
                if let Some(c) = cond {
                    if !self.var_cond(sh, c, instr, src, num_components, &new_swizzle)? {
                        return Ok(false);
                    }
                }
                let var = var as usize;
                if m.variables_seen & (1 << var) != 0 {
                    let (vd, vs) = m.variables[var];
                    return Ok(vd == d && vs[..num_components] == new_swizzle[..num_components]);
                }
                m.variables_seen |= 1 << var;
                m.variables[var] = (d, new_swizzle);
                Ok(true)
            }
            Node::Float { value, .. } => {
                if !is_const(sh, d) {
                    return Ok(false);
                }
                /* there are no 8-bit or 1-bit floats */
                if bits < 16 {
                    return Ok(false);
                }
                let k = sh.const_values(sh.def_instr(d));
                for &c in &new_swizzle[..num_components] {
                    let Some(val) = const_as_float(bits, k[c as usize]) else {
                        return Err(self.refused("a float constant of a size without a float type"));
                    };
                    if val != value {
                        return Ok(false);
                    }
                    /* the comparison does not see the sign of zero */
                    if (val.to_bits() == 0) != (value.to_bits() == 0) {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Node::Int { value, .. } => self.match_int(sh, d, value as u64, num_components, &new_swizzle),
            /* NIR_TRUE is ~0u: 32 bits */
            Node::Bool { value, .. } => {
                self.match_int(sh, d, if value { 0xffff_ffff } else { 0 }, num_components, &new_swizzle)
            }
        }
    }

    /// The integer and boolean constant case of `match_value`
    /// (:293-305).
    fn match_int(&self, sh: &Shader, d: DefId, value: u64, n: usize, swz: &[u8; 16]) -> R<bool> {
        if !is_const(sh, d) {
            return Ok(false);
        }
        let mask = uint_max(sh.def(d).bits);
        let k = sh.const_values(sh.def_instr(d));
        Ok(swz[..n].iter().all(|&c| k[c as usize] & mask == value & mask))
    }

    /// `match_expression` (:317-385): expression node `e` against the ALU
    /// instruction `instr` read through `swizzle`.
    fn match_expression(
        &mut self,
        sh: &Shader<'_, 'a>,
        e: u16,
        instr: InstrId,
        num_components: usize,
        swizzle: &[u8; 16],
        m: &mut Match,
    ) -> R<bool> {
        let Node::Expr { op: sop, bits, swizzle: eswz, comm, src1_const, cond, exclude, srcs, .. } =
            self.pass.nodes[e as usize]
        else {
            return Err(self.refused("a search expression that is not one"));
        };
        let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(instr).kind else {
            return Ok(false);
        };
        if let Some(c) = cond {
            if !self.expr_cond(sh, c, instr)? {
                return Ok(false);
            }
        }
        if !op_matches(op, sop) {
            return Ok(false);
        }
        if bits > 0 && sh.def(sh.instr(instr).def).bits as i8 != bits {
            return Ok(false);
        }
        if exclude & fp_math_ctrl != 0 {
            return Ok(false);
        }
        m.fp_math_ctrl |= fp_math_ctrl;
        let info = op.info();
        /* an explicitly sized destination takes the identity swizzle only,
         * except for the one-component swizzle condition */
        if eswz >= 0 {
            if num_components != 1 || swizzle[0] as i8 != eswz {
                return Ok(false);
            }
        } else if info.output_size != 0 && swizzle[..num_components] != IDENTITY[..num_components] {
            return Ok(false);
        }
        let flip = if comm >= 0 && (comm as u8) < MAX_COMM_OPS {
            m.comm_ops_read |= 1 << comm;
            (m.comm_op_direction >> comm) as usize & 1
        } else {
            0
        };
        for i in 0..info.num_inputs as usize {
            /* a constant second source is checked first */
            let src_idx = if i < 2 { i ^ src1_const as usize } else { i };
            let at = if i < 2 { src_idx ^ flip } else { src_idx };
            if !self.match_value(sh, srcs[src_idx], instr, at, num_components, swizzle, m)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // ---- the conditions (nir_search_helpers.h) ----

    fn expr_cond(&mut self, sh: &Shader<'_, 'a>, c: ExprCond, instr: InstrId) -> R<bool> {
        let d = sh.instr(instr).def;
        Ok(match c {
            /* list_is_singular of the uses, if uses included */
            ExprCond::IsUsedOnce => {
                let f = sh.first_use(d);
                !f.is_none() && sh.next_use(f).is_none()
            }
            ExprCond::IsNotUsedByIf => sh.foreach_if_use(d).next().is_none(),
            ExprCond::IsUsedByNonFsat => sh.foreach_use(d).any(|s| !matches!(user_alu(sh, s), Some((_, NirOp::Fsat)))),
            ExprCond::IsOnlyUsedAsFloat => self.only_used_as_float(sh, d, false, 0)?,
            ExprCond::IsOnlyUsedAsFloatNsz => self.only_used_as_float(sh, d, true, 0)?,
            ExprCond::IsOnlyUsedByFadd => self.only_used_by_fadd(sh, d, 0)?,
            ExprCond::IsNotOnlyUsedByFadd => !self.only_used_by_fadd(sh, d, 0)?,
            /* nir_search_helpers.h:872-876 */
            ExprCond::NoSignedWrap => matches!(sh.instr(instr).kind, Kind::Alu { nsw: true, .. }),
            /* nir_search_helpers.h:657-675 */
            ExprCond::OnlyLower8BitsUsed | ExprCond::OnlyLower16BitsUsed => {
                let mask = if c == ExprCond::OnlyLower8BitsUsed { 0xff } else { 0xffff };
                sh.def(d).comps == 1 && def_bits_used(sh, d, 0) & !mask == 0
            }
        })
    }

    /// `is_only_used_as_float_impl` (nir_search_helpers.h:509-574).
    fn only_used_as_float(&self, sh: &Shader, d: DefId, nsz: bool, depth: u32) -> R<bool> {
        for s in sh.foreach_use(d) {
            let Parent::Instr(user) = sh.src_parent(s) else { continue };
            let (op, ctrl) = match sh.instr(user).kind {
                Kind::Alu { op, fp_math_ctrl, .. } => (op, fp_math_ctrl),
                Kind::Intrinsic { op: NirIntrinsic::Ddx | NirIntrinsic::Ddy, .. } => {
                    if nsz {
                        return Ok(false);
                    }
                    continue;
                }
                Kind::Intrinsic { .. } => return Ok(false),
                /* :534-548: a float source of a look-up does not care
                 * about signed zeros; a backend source has no known type */
                Kind::Tex(n) => {
                    let t = sh.src(s).tex_src_type;
                    if !matches!(t, TexSrcType::Backend1 | TexSrcType::Backend2)
                        && super::print::tex_src_type(sh.tex(n).op, t) == AluType::FLOAT
                    {
                        continue;
                    }
                    return Ok(false);
                }
                _ => return Ok(false),
            };
            let index = src_index(sh, user, s);
            /* bcsel acts as a move of its sources 1 and 2 */
            let is_mov = (op == NirOp::Bcsel && index != 0) || op_is_vec_or_mov(op);
            if is_mov && depth < 8 && self.only_used_as_float(sh, sh.instr(user).def, nsz, depth + 1)? {
                continue;
            }
            if AluType(op.info().input_types[index]).base().0 != alu_type::FLOAT {
                return Ok(false);
            }
            if ctrl & fp::PRESERVE_SIGNED_ZERO != 0 && nsz {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `is_only_used_by_fadd` (:586-605), through `fneg` and `fabs`.
    fn only_used_by_fadd(&self, sh: &Shader, d: DefId, depth: u32) -> R<bool> {
        /* Mesa recurses without a bound; a chain this long of negations is
         * refused rather than walked on the machine stack */
        if depth > 64 {
            return Err(self.refused("is_only_used_by_fadd through more than 64 fneg/fabs"));
        }
        for s in sh.foreach_use(d) {
            match user_alu(sh, s) {
                Some((u, NirOp::Fneg | NirOp::Fabs)) => {
                    if !self.only_used_by_fadd(sh, sh.instr(u).def, depth + 1)? {
                        return Ok(false);
                    }
                }
                Some((_, NirOp::Fadd)) => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    /// The `nir_search_variable_cond`s: source `src` of `instr`, read
    /// through `swz` for `n` components.
    fn var_cond(
        &mut self,
        sh: &Shader<'_, 'a>,
        c: VarCond,
        instr: InstrId,
        src: usize,
        n: usize,
        swz: &[u8; 16],
    ) -> R<bool> {
        use fc::*;
        let d = sh.src_def(sh.instr_src(instr, src as u32));
        let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(instr).kind else {
            return Err(self.refused("a variable condition below a non-ALU instruction"));
        };
        let bits = sh.def(d).bits;
        let konst = if is_const(sh, d) { Some(sh.const_values(sh.def_instr(d))) } else { None };
        let as_uint = |c: u8| konst.map_or(0, |k| k[c as usize]);
        let as_int = |c: u8| sign_extend(as_uint(c), bits);
        let base = AluType(op.info().input_types[src]).base().0;
        let relation = |this: &mut Self, exclude: u16| -> R<bool> {
            let mut exclude = exclude;
            if exclude & (ANY_INF | NAN) != 0 && base == alu_type::FLOAT {
                /* fp_math_ctrl lets a float source be assumed not NaN or Inf */
                if fp_math_ctrl & fp::PRESERVE_INF == 0 {
                    exclude &= !ANY_INF;
                }
                if fp_math_ctrl & fp::PRESERVE_NAN == 0 {
                    exclude &= !NAN;
                }
                if exclude == 0 {
                    return Ok(true);
                }
            }
            Ok(this.fp.analyze(sh, d)? & exclude == 0)
        };
        let comps = &swz[..n];
        Ok(match c {
            VarCond::IsLtZero => relation(self, ANY_POS | ANY_ZERO)?,
            VarCond::IsANumberLtZero => relation(self, ANY_POS | ANY_ZERO | NAN)?,
            VarCond::IsNotPositive => relation(self, ANY_POS)?,
            VarCond::IsANumberNotPositive => relation(self, ANY_POS | NAN)?,
            VarCond::IsGtZero => relation(self, ANY_NEG | ANY_ZERO)?,
            VarCond::IsANumberGtZero => relation(self, ANY_NEG | ANY_ZERO | NAN)?,
            VarCond::IsNotNegative => relation(self, ANY_NEG)?,
            VarCond::IsANumberNotNegative => relation(self, ANY_NEG | NAN)?,
            VarCond::IsNotNegativeOrNegativeZero => relation(self, ANY_NEG | NEG_ZERO)?,
            VarCond::IsNotZero => relation(self, ANY_ZERO)?,
            VarCond::IsANumberNotZero => relation(self, ANY_ZERO | NAN)?,
            VarCond::IsZeroToOne => relation(self, ANY_NEG | GT_POS_ONE | POS_INF)?,
            VarCond::IsANumberZeroToOne => relation(self, ANY_NEG | GT_POS_ONE | POS_INF | NAN)?,
            VarCond::IsLePosOne => relation(self, GT_POS_ONE | POS_INF)?,
            VarCond::IsANumberGt0AndLt1 => relation(self, ANY_NEG | ANY_ZERO | POS_ONE | GT_POS_ONE | POS_INF | NAN)?,
            VarCond::IsGePosOne => relation(self, ANY_NEG | ANY_ZERO | GT_ZERO_LT_POS_ONE)?,
            VarCond::IsANumberGePosOne => relation(self, ANY_NEG | ANY_ZERO | GT_ZERO_LT_POS_ONE | NAN)?,
            VarCond::IsANumber => relation(self, NAN)?,
            VarCond::IsFinite => relation(self, ANY_INF | NAN)?,
            VarCond::IsIntegral => relation(self, NON_INTEGRAL)?,
            VarCond::IsIntegralNotNegative => relation(self, ANY_NEG | NON_INTEGRAL)?,
            VarCond::IsNan | VarCond::IsAnyCompNan => {
                let Some(k) = konst else { return Ok(false) };
                let mut nan = [false; 16];
                for (x, &c) in comps.iter().enumerate() {
                    match const_as_float(bits, k[c as usize]) {
                        Some(f) => nan[x] = f.is_nan(),
                        None => return Err(self.refused("a NaN test of a constant without a float size")),
                    }
                }
                if c == VarCond::IsNan {
                    nan[..n].iter().all(|&x| x)
                } else {
                    nan[..n].iter().any(|&x| x)
                }
            }
            VarCond::IsPosPowerOfTwo => {
                konst.is_some()
                    && comps.iter().all(|&c| match base {
                        alu_type::INT => {
                            let v = as_int(c);
                            v > 0 && (v as u64) & (v as u64 - 1) == 0
                        }
                        alu_type::UINT => {
                            let v = as_uint(c);
                            v != 0 && v & (v - 1) == 0
                        }
                        _ => false,
                    })
            }
            VarCond::IsNegPowerOfTwo => {
                let int_min = if bits >= 64 { i64::MIN } else { -(1i64 << (bits - 1)) };
                konst.is_some()
                    && comps.iter().all(|&c| match base {
                        alu_type::INT => {
                            let v = as_int(c);
                            let p = v.wrapping_neg() as u64;
                            !(v == int_min || v >= 0 || p & p.wrapping_sub(1) != 0)
                        }
                        _ => false,
                    })
            }
            VarCond::IsRepresentableAsF16 => {
                /* nir_search_helpers.h:359-376 with _mesa_float_is_half
                 * (util/half_float.h:133-146): the value through
                 * float and half back is itself, and not a half denormal */
                let Some(k) = konst else { return Ok(false) };
                let mut all = true;
                for &c in comps {
                    let Some(v) = const_as_float(bits, k[c as usize]) else {
                        return Err(self.refused("an f16 test of a constant without a float size"));
                    };
                    let h = super::fold_helpers::float_to_half(v as f32);
                    let denorm = h & 0x7fff != 0 && h & 0x7fff <= 0x3ff;
                    all &= v == super::fold_helpers::half_to_float(h) as f64 && !denorm;
                }
                all
            }
            VarCond::IsUlt32 => konst.is_some() && comps.iter().all(|&c| as_uint(c) < 32),
            VarCond::IsNotConst => konst.is_none(),
            VarCond::IsNotConstAndNotFsign => konst.is_none() && !is_fsign(sh, d),
            VarCond::IsNotFmul => !is_fmul(sh, d),
            VarCond::IsFmul => is_fmul(sh, d),
            VarCond::IsUndef => matches!(sh.instr(sh.def_instr(d)).kind, Kind::Undef),
            VarCond::IsCreatedAsFloat => {
                matches!(alu_of(sh, d), Some((_, o, _)) if AluType(o.info().output_type).base().0 == alu_type::FLOAT)
            }
            VarCond::CannotAddOutputModifier => {
                let can = match alu_of(sh, d) {
                    Some((_, o, _)) => {
                        let f = sh.first_use(d);
                        !f.is_none()
                            && sh.next_use(f).is_none()
                            && AluType(o.info().output_type).base().0 == alu_type::FLOAT
                    }
                    None => false,
                };
                !can
            }
            VarCond::IsUpperHalfZero | VarCond::IsUpperHalfNegativeOne => {
                let half = bits as u32 / 2;
                let high = bit_consecutive(half, half);
                let want = if c == VarCond::IsUpperHalfZero { 0 } else { high };
                konst.is_some() && comps.iter().all(|&c| as_uint(c) & high == want)
            }
            VarCond::IsLowerHalfZero | VarCond::IsLowerHalfNegativeOne => {
                let low = bit_consecutive(0, bits as u32 / 2);
                let want = if c == VarCond::IsLowerHalfZero { 0 } else { low };
                konst.is_some() && comps.iter().all(|&c| as_uint(c) & low == want)
            }
            VarCond::IsNotUintMax => konst.is_some() && comps.iter().all(|&c| as_int(c) != -1),
            VarCond::IsNotUintZero => konst.is_some() && comps.iter().all(|&c| as_uint(c) != 0),
            VarCond::XIsZero | VarCond::YIsZero | VarCond::ZIsZero | VarCond::WIsZero => {
                let k = match c {
                    VarCond::XIsZero => 0,
                    VarCond::YIsZero => 1,
                    VarCond::ZIsZero => 2,
                    _ => 3,
                };
                /* compare_component: the scalar through movs and vecs */
                let (sd, sc) = chase_movs(sh, d, swz[k]);
                if !is_const(sh, sd) {
                    false
                } else {
                    match const_as_float(sh.def(sd).bits, sh.const_values(sh.def_instr(sd))[sc as usize]) {
                        Some(f) => f == 0.0,
                        None => return Err(self.refused("a zero test of a constant without a float size")),
                    }
                }
            }
            VarCond::IsUnsignedMultipleOf2
            | VarCond::IsUnsignedMultipleOf4
            | VarCond::IsUnsignedMultipleOf8
            | VarCond::IsUnsignedMultipleOf16
            | VarCond::IsUnsignedMultipleOf32
            | VarCond::IsUnsignedMultipleOf64 => {
                /* ffs(test) - 1 zero bits in every component read */
                let num = match c {
                    VarCond::IsUnsignedMultipleOf2 => 1,
                    VarCond::IsUnsignedMultipleOf4 => 2,
                    VarCond::IsUnsignedMultipleOf8 => 3,
                    VarCond::IsUnsignedMultipleOf16 => 4,
                    VarCond::IsUnsignedMultipleOf32 => 5,
                    _ => 6,
                };
                let mut all = true;
                for &k in comps {
                    let lsb = num_lsb_zero(sh, &mut self.numlsb, (d, k)).map_err(|e| match e {
                        PassError::Refused { pass, shape } => SearchError::Refused { pass, shape },
                        PassError::Mali(m) => SearchError::Mali(m),
                    })?;
                    if lsb < num {
                        all = false;
                        break;
                    }
                }
                all
            }
        })
    }

    // ---- the replacement ----

    /// `nir_replace_instr` (:640-754): match `search` at `instr` and, when
    /// it matches, build `replace` and move `instr`'s uses onto it.
    fn replace_instr(
        &mut self,
        sh: &mut Shader<'_, 'a>,
        instr: InstrId,
        search: u16,
        replace: u16,
        comm_exprs: u8,
        m: &mut Match,
    ) -> R<bool> {
        let d = sh.instr(instr).def;
        let (comps, bits) = (sh.def(d).comps, sh.def(d).bits);
        let mut found = false;
        for comb in 0..1u32 << comm_exprs.min(MAX_COMM_OPS) {
            /* the last try failed on the source orders it read: the same
             * orders fail again, whatever the others are */
            if comb != 0 && (comb ^ m.comm_op_direction) & m.comm_ops_read == 0 {
                continue;
            }
            m.comm_op_direction = comb;
            m.comm_ops_read = 0;
            m.fp_math_ctrl = fp::FAST_MATH;
            m.variables_seen = 0;
            if self.match_expression(sh, search, instr, comps as usize, &IDENTITY, m)? {
                found = true;
                break;
            }
        }
        if !found {
            return Ok(false);
        }

        /* a unary root's replacement goes after its source, against code
         * motion; any other one before the root */
        let Kind::Alu { op, .. } = sh.instr(instr).kind else { return Ok(false) };
        let src0 = alu_of(sh, sh.src_def(sh.instr_src(instr, 0)));
        let mut cursor = match src0 {
            Some((si, _, _)) if matches!(op, NirOp::Fneg | NirOp::Fabs | NirOp::Ineg | NirOp::Iabs | NirOp::Inot) => {
                Cursor::AfterInstr(si)
            }
            _ => Cursor::BeforeInstr(instr),
        };

        let (vd, vswz) = self.construct_value(sh, replace, comps, bits, m, &mut cursor)?;

        /* nir_def_rewrite_uses_with_alu_src (nir_builder.c:428-456) */
        let trivial = sh.def(vd).comps == comps && vswz[..comps as usize] == IDENTITY[..comps as usize];
        if trivial {
            sh.def_rewrite_uses(d, vd);
        } else {
            let mut mov = DefId::NONE;
            let mut s = sh.first_use(d);
            while !s.is_none() {
                let next = sh.next_use(s);
                let alu_user = match sh.src_parent(s) {
                    Parent::Instr(u) => matches!(sh.instr(u).kind, Kind::Alu { .. }),
                    Parent::If(_) => false,
                };
                if alu_user {
                    let old = sh.src(s).swizzle;
                    let mut sw = old;
                    for c in 0..16 {
                        sw[c] = vswz[old[c] as usize];
                    }
                    sh.set_src_swizzle(s, sw)?;
                    sh.src_rewrite(s, vd);
                } else {
                    if mov.is_none() {
                        mov = self.mov_alu(sh, vd, &vswz, comps, &mut cursor)?;
                    }
                    sh.src_rewrite(s, mov);
                }
                s = next;
            }
            if !mov.is_none() {
                self.automaton(sh, sh.def_instr(mov))?;
            }
        }
        self.update_automaton(sh, vd)?;

        /* the root may still be on the worklist: mark it, then drop it */
        sh.instr_mut(instr).pass_flags = 1;
        sh.instr_remove(instr);
        Ok(true)
    }

    /// `nir_mov_alu` (nir_builder.h:737-768) of a source the caller knows
    /// is not the def itself: a `mov` with the whole swizzle.
    fn mov_alu(
        &mut self,
        sh: &mut Shader<'_, 'a>,
        d: DefId,
        swz: &[u8; 16],
        comps: u8,
        cursor: &mut Cursor,
    ) -> R<DefId> {
        let i = sh.alu_create(NirOp::Mov, &[AluSrc { def: d, swizzle: *swz }], comps, sh.def(d).bits)?;
        let s = sh.instr_src(i, 0);
        sh.set_src_swizzle(s, *swz)?;
        insert(sh, cursor, i)?;
        Ok(sh.instr(i).def)
    }

    /// `construct_value` (:398-525): the replacement value of node `v`,
    /// its instructions inserted at `cursor`; the def and the swizzle it is
    /// read through.
    fn construct_value(
        &mut self,
        sh: &mut Shader<'_, 'a>,
        v: u16,
        num_components: u8,
        search_bitsize: u8,
        m: &Match,
        cursor: &mut Cursor,
    ) -> R<(DefId, [u8; 16])> {
        let replace_bitsize = |bits: i8, sh: &Shader| -> u8 {
            if bits > 0 {
                bits as u8
            } else if bits < 0 {
                sh.def(m.variables[(-bits - 1) as usize].0).bits
            } else {
                search_bitsize
            }
        };
        match self.pass.nodes[v as usize] {
            Node::Expr { op: sop, bits, swizzle, add, n, srcs, .. } => {
                let dst_bit_size = replace_bitsize(bits, sh);
                let op = match sop {
                    SearchOp::Op(o) => o,
                    SearchOp::Conv(c) => match c.sized(dst_bit_size) {
                        Some(o) => o,
                        None => return Err(self.refused("a conversion to a size it has not")),
                    },
                };
                if !op.is_reachable() {
                    return Err(self.refused(op.name()));
                }
                let info = op.info();
                let mut comps = num_components;
                if info.output_size != 0 {
                    comps = info.output_size;
                }
                let def_comps = comps;
                let mut vals = [(DefId::NONE, [0u8; 16]); 4];
                for (i, val) in vals.iter_mut().enumerate().take(info.num_inputs as usize) {
                    if info.input_sizes[i] != 0 {
                        comps = info.input_sizes[i];
                    }
                    *val = self.construct_value(sh, srcs[i], comps, search_bitsize, m, cursor)?;
                }
                debug_assert_eq!(n, info.num_inputs);
                let srcs = &vals[..info.num_inputs as usize];
                /* "if the expression we are replacing has any exact values,
                 * the entire replacement should be exact" */
                let ctrl = (m.fp_math_ctrl | add) & info.valid_fp_math_ctrl;
                /* fold at once, so more matches within one pass */
                let d = match self.try_constant_fold_alu(sh, op, def_comps, dst_bit_size, srcs, cursor)? {
                    Some(d) => d,
                    None => {
                        let mut alu_srcs = [AluSrc::from(DefId::NONE); 4];
                        for (k, &(sd, sw)) in srcs.iter().enumerate() {
                            alu_srcs[k] = AluSrc { def: sd, swizzle: sw };
                        }
                        let i = sh.alu_create(op, &alu_srcs[..srcs.len()], def_comps, dst_bit_size)?;
                        /* the sources as construct_value made them, every channel */
                        for (k, &(_, sw)) in srcs.iter().enumerate() {
                            let s = sh.instr_src(i, k as u32);
                            sh.set_src_swizzle(s, sw)?;
                        }
                        if let Kind::Alu { ref mut fp_math_ctrl, .. } = sh.instr_mut(i).kind {
                            *fp_math_ctrl = ctrl;
                        }
                        insert(sh, cursor, i)?;
                        sh.instr(i).def
                    }
                };
                self.automaton(sh, sh.def_instr(d))?;
                let swz = if swizzle < 0 { IDENTITY } else { [swizzle as u8; 16] };
                Ok((d, swz))
            }
            Node::Var { var, swizzle, .. } => {
                let (d, s) = m.variables[var as usize];
                let mut out = [0u8; 16];
                for (c, o) in out.iter_mut().enumerate() {
                    /* an unswizzled variable has the identity; a swizzled
                     * one's array is zero after its list */
                    let pick = if swizzle.is_empty() { c as u8 } else { swizzle.get(c).copied().unwrap_or(0) };
                    *o = s[pick as usize];
                }
                Ok((d, out))
            }
            Node::Float { bits, value } => {
                let b = replace_bitsize(bits, sh);
                let raw = match b {
                    16 => super::fold_helpers::float_to_half(value as f32) as u64,
                    32 => (value as f32).to_bits() as u64,
                    64 => value.to_bits(),
                    _ => return Err(self.refused("a float constant of a size without a float type")),
                };
                self.imm(sh, b, raw, cursor)
            }
            /* nir_const_value_for_raw_uint: a 1-bit value is `(bool)x` */
            Node::Int { bits, value } => {
                let b = replace_bitsize(bits, sh);
                let raw = if b == 1 { (value != 0) as u64 } else { value as u64 };
                self.imm(sh, b, raw, cursor)
            }
            /* nir_const_value_for_bool: 0 or -1 */
            Node::Bool { bits, value } => {
                let b = replace_bitsize(bits, sh);
                self.imm(sh, b, if value { u64::MAX } else { 0 }, cursor)
            }
        }
    }

    /// A one-component constant at the cursor, with its state.
    fn imm(&mut self, sh: &mut Shader<'_, 'a>, bits: u8, raw: u64, cursor: &mut Cursor) -> R<(DefId, [u8; 16])> {
        let i = sh.load_const_create(bits, &[raw])?;
        insert(sh, cursor, i)?;
        self.automaton(sh, i)?;
        Ok((sh.instr(i).def, [0; 16]))
    }

    /// `nir_try_constant_fold_alu` (nir_opt_constant_folding.c:95-169) of
    /// an instruction not built yet: its constants (or a `bcsel` of two
    /// folds) at the cursor, None when a source is not constant.
    fn try_constant_fold_alu(
        &mut self,
        sh: &mut Shader<'_, 'a>,
        op: NirOp,
        comps: u8,
        def_bits: u8,
        srcs: &[(DefId, [u8; 16])],
        cursor: &mut Cursor,
    ) -> R<Option<DefId>> {
        let info = op.info();
        let mut bit_size = if AluType(info.output_type).size() == 0 { def_bits } else { 0 };
        let mut val = [[0u64; 16]; 4];
        let mut bcsel = DefId::NONE;
        for (i, &(sd, sw)) in srcs.iter().enumerate() {
            if bit_size == 0 && AluType(info.input_types[i]).size() == 0 {
                bit_size = sh.def(sd).bits;
            }
            let n = if info.input_sizes[i] != 0 { info.input_sizes[i] } else { comps } as usize;
            if is_const(sh, sd) {
                let k = sh.const_values(sh.def_instr(sd));
                for j in 0..n {
                    val[i][j] = k[sw[j] as usize];
                }
                continue;
            }
            /* a bcsel of two constants folds into a bcsel of two folds */
            match bcsel_of_two_constants(sh, sd) {
                Some(BcselConsts { cond, then_def, then_swz, .. }) if should_fold_bcsel(op, def_bits) => {
                    if !bcsel.is_none() && bcsel != cond {
                        return Ok(None);
                    }
                    bcsel = cond;
                    let k = sh.const_values(sh.def_instr(then_def));
                    for j in 0..n {
                        val[i][j] = k[then_swz[sw[j] as usize] as usize];
                    }
                }
                _ => return Ok(None),
            }
        }
        if bit_size == 0 {
            bit_size = 32;
        }
        let then_const = self.const_value_for_alu(sh, op, comps, def_bits, bit_size, srcs.len(), &val, cursor)?;
        if bcsel.is_none() {
            return Ok(Some(then_const));
        }
        for (i, &(sd, sw)) in srcs.iter().enumerate() {
            let Some(BcselConsts { else_def, else_swz, .. }) = bcsel_of_two_constants(sh, sd) else { continue };
            let n = if info.input_sizes[i] != 0 { info.input_sizes[i] } else { comps } as usize;
            let k = sh.const_values(sh.def_instr(else_def));
            for j in 0..n {
                val[i][j] = k[else_swz[sw[j] as usize] as usize];
            }
        }
        let else_const = self.const_value_for_alu(sh, op, comps, def_bits, bit_size, srcs.len(), &val, cursor)?;
        let mut b = Builder::at(sh, *cursor);
        let d = b.alu(NirOp::Bcsel, &[bcsel.into(), then_const.into(), else_const.into()])?;
        *cursor = b.cursor;
        self.automaton(sh, sh.def_instr(d))?;
        Ok(Some(d))
    }

    /// `const_value_for_alu` (nir_opt_constant_folding.c:37-55): the fold,
    /// a constant at the cursor. A pair `fold::eval` does not translate
    /// refuses the shader.
    #[allow(clippy::too_many_arguments)]
    fn const_value_for_alu(
        &mut self,
        sh: &mut Shader<'_, 'a>,
        op: NirOp,
        comps: u8,
        def_bits: u8,
        bit_size: u8,
        nsrcs: usize,
        val: &[[u64; 16]; 4],
        cursor: &mut Cursor,
    ) -> R<DefId> {
        let mut dst = [0u64; 16];
        /* the poison mask: nir_try_constant_fold_alu passes NULL */
        if super::fold::eval(op, comps as usize, bit_size as u32, &val[..nsrcs], &mut dst).is_none() {
            return Err(SearchError::Refused { pass: self.pass.name, shape: "a constant fold fold::eval refuses" });
        }
        let i = sh.load_const_create(def_bits, &dst[..comps as usize])?;
        insert(sh, cursor, i)?;
        self.automaton(sh, i)?;
        Ok(sh.instr(i).def)
    }
}

/// `nir_builder_instr_insert`: at the cursor, which then follows it.
fn insert(sh: &mut Shader, cursor: &mut Cursor, i: InstrId) -> Result<(), MaliError> {
    sh.instr_insert(*cursor, i)?;
    *cursor = Cursor::AfterInstr(i);
    Ok(())
}

/// `u_uintN_max`.
fn uint_max(bits: u8) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// `nir_const_value_as_int`: the raw bits sign-extended (a 1-bit true is
/// -1).
fn sign_extend(v: u64, bits: u8) -> i64 {
    if bits >= 64 {
        v as i64
    } else {
        let sh = 64 - bits as u32;
        ((v << sh) as i64) >> sh
    }
}

/// `u_bit_consecutive64(start, count)`.
fn bit_consecutive(start: u32, count: u32) -> u64 {
    let m = if count >= 64 { u64::MAX } else { (1u64 << count) - 1 };
    if start >= 64 {
        0
    } else {
        m << start
    }
}

/// `nir_op_is_vec_or_mov`.
fn op_is_vec_or_mov(op: NirOp) -> bool {
    matches!(op, NirOp::Mov | NirOp::Vec2 | NirOp::Vec3 | NirOp::Vec4 | NirOp::Vec5 | NirOp::Vec8 | NirOp::Vec16)
}

/// The ALU instruction a use belongs to and its opcode.
fn user_alu(sh: &Shader, s: super::SrcId) -> Option<(InstrId, NirOp)> {
    match sh.src_parent(s) {
        Parent::Instr(u) => match sh.instr(u).kind {
            Kind::Alu { op, .. } => Some((u, op)),
            _ => None,
        },
        Parent::If(_) => None,
    }
}

/// The index of source `s` among `user`'s sources.
fn src_index(sh: &Shader, user: InstrId, s: super::SrcId) -> usize {
    sh.instr_srcs(user).position(|x| x == s).unwrap_or(0)
}

/// `is_fmul` (nir_search_helpers.h:399-415): an `fmul` (or `fmulz`,
/// `fmul_rtz`), through `fneg`s.
fn is_fmul(sh: &Shader, d: DefId) -> bool {
    let mut d = d;
    loop {
        match alu_of(sh, d) {
            Some((i, NirOp::Fneg, _)) => d = sh.src_def(sh.instr_src(i, 0)),
            Some((_, NirOp::Fmul | NirOp::Fmulz | NirOp::FmulRtz, _)) => return true,
            _ => return false,
        }
    }
}

/// `is_fsign` (:417-432): an `fsign`, or the `fneg` of one.
fn is_fsign(sh: &Shader, d: DefId) -> bool {
    let mut a = alu_of(sh, d);
    if let Some((i, NirOp::Fneg, _)) = a {
        a = alu_of(sh, sh.src_def(sh.instr_src(i, 0)));
    }
    matches!(a, Some((_, NirOp::Fsign, _)))
}

/// `nir_scalar_chase_movs` (nir.c:3151-3168) from component `c` of `d`.
fn chase_movs(sh: &Shader, d: DefId, c: u8) -> (DefId, u8) {
    let (mut d, mut c) = (d, c);
    loop {
        match alu_of(sh, d) {
            Some((i, NirOp::Mov, _)) => {
                let s = sh.instr_src(i, 0);
                c = sh.src(s).swizzle[c as usize];
                d = sh.src_def(s);
            }
            Some((i, NirOp::Vec2 | NirOp::Vec3 | NirOp::Vec4 | NirOp::Vec5 | NirOp::Vec8 | NirOp::Vec16, _)) => {
                let s = sh.instr_src(i, c as u32);
                c = sh.src(s).swizzle[0];
                d = sh.src_def(s);
            }
            _ => return (d, c),
        }
    }
}

/// `should_fold_bcsel` (nir_opt_constant_folding.c:69-93).
fn should_fold_bcsel(op: NirOp, def_bits: u8) -> bool {
    if def_bits > 32 {
        return false;
    }
    if matches!(op, NirOp::U2u8 | NirOp::I2i8 | NirOp::U2u16 | NirOp::I2i16 | NirOp::U2u32 | NirOp::I2i32) {
        return false;
    }
    !op_is_vec_or_mov(op) && op != NirOp::Fneg
}

/// A `bcsel` of two constants: its condition, and each constant with the
/// swizzle it is read through.
struct BcselConsts {
    cond: DefId,
    then_def: DefId,
    then_swz: [u8; 16],
    else_def: DefId,
    else_swz: [u8; 16],
}

/// `is_bcsel_with_two_constants` (:57-67).
fn bcsel_of_two_constants(sh: &Shader, d: DefId) -> Option<BcselConsts> {
    let (i, op, _) = alu_of(sh, d)?;
    if op != NirOp::Bcsel || sh.def(d).comps != 1 {
        return None;
    }
    let (s0, s1, s2) = (sh.instr_src(i, 0), sh.instr_src(i, 1), sh.instr_src(i, 2));
    let (c, t, e) = (sh.src_def(s0), sh.src_def(s1), sh.src_def(s2));
    if sh.src(s0).swizzle[0] != 0 || sh.def(c).comps != 1 || !is_const(sh, t) || !is_const(sh, e) {
        return None;
    }
    Some(BcselConsts { cond: c, then_def: t, then_swz: sh.src(s1).swizzle, else_def: e, else_swz: sh.src(s2).swizzle })
}
