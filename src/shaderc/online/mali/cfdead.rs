// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! cf-dead (docs/notes/mali-cfdead-lowering.md, step CD): the `if`s Mesa
//! 26.2.1 leaves no trace of are removed from the front end's IR before
//! the walks see it. Two rules, as GLSL's `opt_if_simplification` /
//! `opt_dead_code` and NIR's `nir_opt_dead_cf` / `nir_opt_dce` apply them
//! ahead of `nir_opt_peephole_select`:
//!
//! * **CD-a**: an `if` whose condition is a constant is its taken side. The
//!   constant is the vertex walk's own ([`nir::ir_const_lane`], through
//!   [`nir::fold_int`] and the fp32 `fadd` / `fmul` / `fneg` of
//!   `nir::fold_f32`: no second folder), with the integer identities of
//!   nir_opt_algebraic.py:1704-1707 on one value compared with itself
//!   (`ieq a, a` and `ige a, a` true, `ilt a, a` and `ine a, a` false;
//!   deqp_cfdead_fs_self_compare's `int c = d; if (d >= c)`), and `flt a, a`
//!   false (:1710, which holds for a NaN: deqp_fsunires_inter_9's `if (b >
//!   float(b))`). No other float compare of one value with itself is folded
//!   (`feq a, a` is false for a NaN).
//! * **CD-b**: an `if` whose sides write only what nothing reads after it
//!   is dropped: a local no live value loads later, an output stored again
//!   on every path before the end, a varying the program's fragment shader
//!   does not read. Its sides hold no discard, loop or jump, and no value
//!   something after the `if` reads.
//!
//! * **A dead loop** (loops2 LP1): a loop none of whose stores is read after
//!   it, with no discard, output store or `return`, is deleted whole, as
//!   `nir_opt_dead_cf` deletes it (`for (..) { continue; }`). An `if`
//!   inside a kept loop is never touched.
//!
//! * **A loop's guards** (loops2 LP2, fragment stage): the two forms GLSL
//!   and NIR leave no trace of in a loop Mesa keeps. A loop's test on the
//!   literal `true` (`while (true)`, `do .. while (true)`: the front end's
//!   `if (true) {} else break;`) is removed, which leaves the `for (;;)`
//!   form (deqp_loops_guard_fs_{wh,do}_*_infinite_with_conditional_break:
//!   the words of deqp_loops_fs_inf_break). And a `do`-`while` body's `if
//!   (c) continue;`, which the front end lowers with a copy of the loop's
//!   test before the `continue`, becomes `if (c) {} else { rest }` before
//!   the body's own test, as `nir_lower_continue_constructs` and
//!   `opt_if_simplification` leave it ([`Pass::cont_rest`]).
//!
//! The liveness is a backward walk of the node tree: a local is live when a
//! needed value loads it before a whole store replaces it, an output when
//! the end of `main` is reached before another store of it. A loop is
//! walked to a fixed point of its head's set. What the pass decides dead
//! is dead in the source's own meaning, so Mesa's dead-code passes drop it
//! too; an `if` it keeps reaches the walks as before.
//!
//! The instructions of a removed side stay in the module's value table
//! (the ids do not move) as constants nothing reads, so that no scan of
//! the table meets a store that is not in the program.

use super::nir;
use super::MaliError;
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::ir::{AluOp, IoSlot, Module, Node as IrNode, Op as IrOp, Range, Src, ValueId};
use crate::shaderc::SHC_STAGE_FRAGMENT;

/// How deep the blocks of a stage may nest for the pass to look at it.
const MAX_DEPTH: usize = 48;

/// The stage after the pass: `m`'s instructions with the removed sides'
/// made constants, and its node tree without the removed `if`s.
#[derive(Clone, Copy, Debug)]
pub(super) struct Folded<'s> {
    pub instrs: &'s [IrOp],
    pub nodes: &'s [IrNode],
    pub body: Range,
    pub uses_discard: bool,
}

impl<'s> Folded<'s> {
    /// `m` with the pass's instructions and nodes.
    pub(super) fn module<'x>(self, m: &Module<'x>) -> Module<'x>
    where
        's: 'x,
    {
        Module { instrs: self.instrs, nodes: self.nodes, body: self.body, uses_discard: self.uses_discard, ..*m }
    }
}

const KEEP: u8 = 0;
const DROP: u8 = 1;
const THEN: u8 = 2;
const ELSE: u8 = 3;
/// A `do`-`while` body's `if (c) continue;`: the rest of the body is its
/// else side ([`Pass::cont_rest`]).
const CONT: u8 = 4;

/// The outputs that are read after a point, one bit per slot
/// ([`out_bit`]).
type Outs = u128;

/// The bit of output `slot` in [`Outs`]; `None` for a slot the pass keeps
/// live everywhere.
fn out_bit(slot: IoSlot) -> Option<u32> {
    match slot {
        IoSlot::Varying(l) if l < 96 => Some(u32::from(l)),
        IoSlot::Position => Some(96),
        IoSlot::PointSize => Some(97),
        IoSlot::FragColor(t) if t < 16 => Some(100 + u32::from(t)),
        IoSlot::FragDepth => Some(120),
        _ => None,
    }
}

struct Pass<'m, 'a, 's> {
    m: &'m Module<'m>,
    scratch: &'a Arena<'s>,
    /// Per value: something that runs later reads it.
    need: &'s mut [bool],
    /// Per node of `m.nodes`: what becomes of an `if` there.
    verdict: &'s mut [u8],
    /// The outputs live at the end of `main`.
    end: Outs,
    /// Per local: its one store in the stage, when that store is whole and
    /// one of `main`'s own statements.
    single: &'s [Option<Src>],
    /// Per node of `m.nodes`: an `if` there is kept ([`Pass::twins`]).
    banned: &'s mut [bool],
    failed: bool,
}

/// What is read after a point: the locals and the outputs.
struct Live<'s> {
    locals: &'s mut [bool],
    outs: Outs,
}

impl<'s> Pass<'_, '_, 's> {
    fn copy(&mut self, l: &Live<'_>) -> Option<Live<'s>> {
        match self.scratch.alloc_copy(l.locals) {
            Ok(locals) => Some(Live { locals, outs: l.outs }),
            Err(_) => {
                self.failed = true;
                None
            }
        }
    }

    /// The value lane `l` of `s` is, through the locals stored once
    /// ([`Pass::single`]).
    fn root(&self, mut s: Src, mut l: usize) -> (ValueId, usize) {
        for _ in 0..16 {
            l = usize::from(s.swizzle[l & 3] & 3);
            let Some(&IrOp::LoadLocal { local, index: None, .. }) = self.m.def(s.val) else { break };
            let Some(&Some(src)) = self.single.get(local.0 as usize) else { break };
            s = src;
        }
        (s.val, l)
    }

    /// Lanes `l` of `a` and of `b` are one value: the same lane of one
    /// instruction, of one uniform or of one input.
    fn same(&self, a: Src, b: Src, l: usize) -> bool {
        let (va, la) = self.root(a, l);
        let (vb, lb) = self.root(b, l);
        if la != lb {
            return false;
        }
        if va == vb {
            return true;
        }
        match (self.m.def(va), self.m.def(vb)) {
            /* two reads of one local with no store of it between them
             * (`if (b > float(b))` of a `b` stored more than once): one
             * value once the locals are SSA values */
            (
                Some(&IrOp::LoadLocal { local: p, index: None, comps: pc }),
                Some(&IrOp::LoadLocal { local: q, index: None, comps: qc }),
            ) => {
                let (lo, hi) = (va.0.min(vb.0) as usize, va.0.max(vb.0) as usize);
                let stored = |o: &IrOp| matches!(*o, IrOp::StoreLocal { local, .. } if local == p);
                let straight = self.m.instrs.get(lo..hi).is_some_and(|between| !between.iter().any(stored));
                p == q && pc == qc && straight && self.one_block(lo, hi)
            }
            (
                Some(&IrOp::LoadUniform { dword_off: p, comps: pc }),
                Some(&IrOp::LoadUniform { dword_off: q, comps: qc }),
            ) => p == q && pc == qc,
            (Some(&IrOp::LoadInput { slot: p, comps: pc }), Some(&IrOp::LoadInput { slot: q, comps: qc })) => {
                p == q && pc == qc
            }
            _ => false,
        }
    }

    /// Instructions `lo` and `hi` are statements of one block with only
    /// instructions between them (no `if`, loop or jump): the second runs
    /// whenever the first does, and nothing else between the two.
    fn one_block(&self, lo: usize, hi: usize) -> bool {
        let straight = |r: Range| {
            let nodes = self.m.nodes_of(r);
            let at = |x: usize| nodes.iter().position(|n| matches!(*n, IrNode::Instr(id) if id.0 as usize == x));
            match (at(lo), at(hi)) {
                (Some(i), Some(j)) if i <= j => nodes[i..=j].iter().all(|n| matches!(n, IrNode::Instr(_))),
                _ => false,
            }
        };
        straight(self.m.body)
            || self.m.nodes.iter().any(|n| match *n {
                IrNode::If { then_, else_, .. } => straight(then_) || straight(else_),
                IrNode::Loop { body, .. } => straight(body),
                _ => false,
            })
    }

    /// Lane `l` of `s` as a boolean constant, when it is one.
    fn const_lane(&self, s: Src, l: usize, depth: usize) -> Option<bool> {
        let lane = usize::from(s.swizzle[l & 3] & 3);
        if let Some(c) = nir::ir_const_lane(self.m, s.val, lane, 0) {
            return Some(c != 0);
        }
        if depth > 8 {
            return None;
        }
        match *self.m.def(s.val)? {
            IrOp::Alu(op @ (AluOp::Ieq | AluOp::Ile | AluOp::Ilt | AluOp::Ine), [a, b, _]) => {
                self.same(a, b, lane).then_some(matches!(op, AluOp::Ieq | AluOp::Ile))
            }
            /* `flt a, a` is false, for a NaN too (nir_opt_algebraic.py:1710;
             * deqp_fsunires_inter_9's `if (b > float(b)) gl_FragColor = a;`,
             * whose varying the link then drops: the reference has no
             * varying program) */
            IrOp::Alu(AluOp::Flt, [a, b, _]) => self.same(a, b, lane).then_some(false),
            IrOp::Alu(op @ (AluOp::Bany | AluOp::Ball), [a, ..]) => {
                let n = usize::from(self.m.comps_of(a.val).min(4));
                let mut acc = op == AluOp::Ball;
                for k in 0..n {
                    let c = self.const_lane(a, k, depth + 1)?;
                    acc = if op == AluOp::Ball { acc && c } else { acc || c };
                }
                Some(acc)
            }
            IrOp::Alu(AluOp::Bnot, [a, ..]) => self.const_lane(a, lane, depth + 1).map(|c| !c),
            _ => None,
        }
    }

    /// A loop's test on the literal `true`, `if (true) {} else break;`
    /// (`while (true)`, `do .. while (true)` and the copy of such a test
    /// before a `continue`): no test at all, the `for (;;)` form. The
    /// fragment stage's only (the vertex walk takes the loops as written).
    fn true_test(&self, cond: Src, then_: Range, else_: Range) -> bool {
        self.m.stage == SHC_STAGE_FRAGMENT
            && then_.len == 0
            && self.m.nodes_of(else_) == [IrNode::Break]
            && matches!(self.m.def(cond.val), Some(IrOp::ConstBool(c)) if c[usize::from(cond.swizzle[0] & 3)])
    }

    /// Runs `a` and `b` are one `do`-`while` test, the front end's copies
    /// (`Lower::lower_continue`): the same instructions but for the values
    /// each run defines, read in the same places, then the test's `if (t)
    /// {} else break;`.
    fn same_test(&self, a: &[IrNode], b: &[IrNode]) -> bool {
        if a.len() != b.len() {
            return false;
        }
        let pos = |r: &[IrNode], v: ValueId| r.iter().position(|n| matches!(*n, IrNode::Instr(id) if id.0 == v.0));
        let src = |x: Src, y: Src| {
            x.swizzle == y.swizzle
                && match (pos(a, x.val), pos(b, y.val)) {
                    (Some(p), Some(q)) => p == q,
                    (None, None) => x.val == y.val,
                    _ => false,
                }
        };
        let brk = |r: Range| self.m.nodes_of(r) == [IrNode::Break];
        (0..a.len()).all(|k| match (a[k], b[k]) {
            (IrNode::Instr(x), IrNode::Instr(y)) => match (self.m.instr(x), self.m.instr(y)) {
                (
                    Some(&IrOp::LoadLocal { local: p, index: None, comps: c }),
                    Some(&IrOp::LoadLocal { local: q, index: None, comps: d }),
                ) => p == q && c == d,
                (
                    Some(&IrOp::StoreLocal { local: p, index: None, src: s, write_mask: w }),
                    Some(&IrOp::StoreLocal { local: q, index: None, src: t, write_mask: v }),
                ) => p == q && w == v && src(s, t),
                (
                    Some(&IrOp::LoadUniform { dword_off: p, comps: c }),
                    Some(&IrOp::LoadUniform { dword_off: q, comps: d }),
                ) => p == q && c == d,
                (Some(IrOp::ConstI32(p)), Some(IrOp::ConstI32(q))) => p == q,
                (Some(IrOp::ConstF32(p)), Some(IrOp::ConstF32(q))) => p == q,
                (Some(IrOp::ConstBool(p)), Some(IrOp::ConstBool(q))) => p == q,
                (Some(&IrOp::Alu(p, s)), Some(&IrOp::Alu(q, t))) => p == q && (0..p.arity()).all(|i| src(s[i], t[i])),
                _ => false,
            },
            (IrNode::If { cond: c, then_: ct, else_: ce }, IrNode::If { cond: d, then_: dt, else_: de }) => {
                k + 1 == a.len() && src(c, d) && ct.len == 0 && dt.len == 0 && brk(ce) && brk(de)
            }
            _ => false,
        })
    }

    /// Block `r` holds no jump and no loop, itself or in a nested `if`.
    fn jump_free(&self, r: Range, depth: usize) -> bool {
        depth <= MAX_DEPTH
            && self.m.nodes_of(r).iter().all(|nd| match *nd {
                IrNode::Instr(_) => true,
                IrNode::If { then_, else_, .. } => self.jump_free(then_, depth + 1) && self.jump_free(else_, depth + 1),
                _ => false,
            })
    }

    /// Node `j` of block `r` is a fragment `do`-`while` body's `if (c)
    /// continue;`: the nodes after it that the `continue` skips, how many.
    ///
    /// The front end writes the `continue` of a `do`-`while` as a copy of
    /// the loop's test and then the jump (`Lower::lower_continue`): `do {
    /// A; if (c) { test; continue; } R; test; }`. Mesa's NIR has the test
    /// once, in the loop's continue construct, which
    /// `nir_lower_continue_constructs` inlines at the body's end after
    /// moving the code that follows the `continue`'s `if` into its other
    /// side (`lower_jumps_in_if`, nir_lower_continue_constructs.c:91-140):
    /// `do { A; if (c) {} else { R } test; }`, a `do`-`while` whose body
    /// holds a plain `if`, which the peephole flattens into selects on `c`
    /// ahead of the step (deqp_loops_guard_fs_do_dyn_conditional_continue:
    /// `ICMP_OR.u32.eq.m1` of the user's `i`, `IADD_IMM`, the bound's
    /// compare, four `MUX.v2i16`). `R` holds no jump and no loop. A
    /// `continue` of the body itself after it (`double_continue`: `R;
    /// test; continue; test`) ends the body with the test before it
    /// ([`Pass::put`]), so the two forms are one, as their Mesa words are.
    fn cont_rest(&self, r: Range, j: usize) -> Option<usize> {
        if self.m.stage != SHC_STAGE_FRAGMENT {
            return None;
        }
        let nodes = self.m.nodes_of(r);
        let IrNode::If { then_, else_, .. } = *nodes.get(j)? else { return None };
        if else_.len != 0 || !self.m.nodes.iter().any(|n| *n == IrNode::Loop { body: r, do_while: true }) {
            return None;
        }
        let (&IrNode::Continue, test) = self.m.nodes_of(then_).split_last()? else { return None };
        let (IrNode::If { .. }, instrs) = test.split_last()? else { return None };
        if !instrs.iter().all(|n| matches!(n, IrNode::Instr(_))) {
            return None;
        }
        /* the body's live end: its own `continue`, or its last node */
        let end = nodes.iter().position(|n| *n == IrNode::Continue).unwrap_or(nodes.len());
        let tail = end.checked_sub(test.len()).filter(|&t| t > j + 1)?;
        let rest = Range { first: r.first + j as u32 + 1, len: (tail - j - 1) as u32 };
        (self.same_test(test, &nodes[tail..end]) && self.jump_free(rest, 0)).then_some(tail - j - 1)
    }

    /// Nothing block `r` does is seen after it, `live` being read there.
    /// `in_loop`: the block is of a loop's body, whose jumps stay inside
    /// what is judged.
    fn dead(&self, r: Range, live: &Live<'_>, depth: usize) -> bool {
        self.dead_in(r, live, false, depth)
    }

    fn dead_in(&self, r: Range, live: &Live<'_>, in_loop: bool, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let nodes = self.m.nodes_of(r);
        nodes.iter().enumerate().all(|(j, nd)| match *nd {
            IrNode::Instr(id) => {
                if self.need.get(id.0 as usize) != Some(&false) {
                    return false;
                }
                match self.m.instr(id) {
                    /* a local stored to itself (`gl_FragColor =
                     * gl_FragColor;`, the load just before the store)
                     * changes nothing (deqp_constprod_chainlit_fs) */
                    Some(&IrOp::StoreLocal { local, index: None, src, .. })
                        if src.swizzle == crate::shaderc::online::ir::SWIZZLE_IDENTITY
                            && j > 0
                            && nodes[j - 1] == IrNode::Instr(crate::shaderc::online::ir::InstrId(src.val.0))
                            && matches!(self.m.def(src.val), Some(&IrOp::LoadLocal { local: l, index: None, .. }) if l == local) =>
                    {
                        true
                    }
                    Some(&IrOp::StoreLocal { local, .. }) => live.locals.get(local.0 as usize) == Some(&false),
                    Some(&IrOp::StoreOutput { slot, .. }) => out_bit(slot).is_some_and(|b| live.outs & (1 << b) == 0),
                    Some(IrOp::Discard) | None => false,
                    Some(_) => true,
                }
            }
            IrNode::If { then_, else_, .. } => {
                self.dead_in(then_, live, in_loop, depth + 1) && self.dead_in(else_, live, in_loop, depth + 1)
            }
            IrNode::Loop { body, .. } => in_loop && self.dead_in(body, live, true, depth + 1),
            IrNode::Break | IrNode::Continue => in_loop,
            IrNode::Return => false,
        })
    }

    fn need(&mut self, s: Src) {
        if let Some(n) = self.need.get_mut(s.val.0 as usize) {
            *n = true;
        }
    }

    /// Block `r` backwards: `live` is what is read after it, and becomes
    /// what is read before it. `lp` is the innermost loop's sets after it
    /// and at its head.
    fn block(&mut self, r: Range, live: &mut Live<'s>, lp: Option<(&Live<'_>, &Live<'_>)>, depth: usize) {
        if depth > MAX_DEPTH {
            self.failed = true;
            return;
        }
        let nodes = self.m.nodes_of(r);
        for (j, nd) in nodes.iter().enumerate().rev() {
            if self.failed {
                return;
            }
            let at = r.first as usize + j;
            match *nd {
                IrNode::Instr(id) => self.instr(id.0 as usize, live),
                IrNode::If { cond, then_, else_ } => {
                    /* an `if` of a loop's body stays: which loops Mesa
                     * unrolls, keeps or deletes is the loop steps' to
                     * decide, on the body as written; but a test on the
                     * literal `true` and a `do`-`while`'s `if (c) continue;`,
                     * whose NIR has neither form (LP2) */
                    let v = match self.const_lane(cond, 0, 0) {
                        _ if lp.is_some() && self.true_test(cond, then_, else_) => THEN,
                        _ if lp.is_some() && self.cont_rest(r, j).is_some() => CONT,
                        _ if lp.is_some() || self.banned.get(at) == Some(&true) => KEEP,
                        Some(true) => THEN,
                        Some(false) => ELSE,
                        None if self.dead(then_, live, depth) && self.dead(else_, live, depth) => DROP,
                        None => KEEP,
                    };
                    if let Some(x) = self.verdict.get_mut(at) {
                        *x = v;
                    }
                    match v {
                        THEN => self.block(then_, live, lp, depth + 1),
                        ELSE => self.block(else_, live, lp, depth + 1),
                        DROP => {}
                        _ => {
                            let Some(mut other) = self.copy(live) else { return };
                            self.block(then_, live, lp, depth + 1);
                            self.block(else_, &mut other, lp, depth + 1);
                            for (a, b) in live.locals.iter_mut().zip(other.locals.iter()) {
                                *a |= *b;
                            }
                            live.outs |= other.outs;
                            self.need(cond);
                        }
                    }
                }
                IrNode::Loop { body, .. } => {
                    /* a loop none of whose stores is read after it, with
                     * no discard and no `return`: `nir_opt_dead_cf` deletes
                     * it (loops2 LP1: `for (..) { continue; }`,
                     * deqp_loops2_fs_for_uni_only_continue, the words of a
                     * shader with no loop) */
                    if lp.is_none() && self.banned.get(at) != Some(&true) && self.dead_in(body, live, true, depth) {
                        if let Some(x) = self.verdict.get_mut(at) {
                            *x = DROP;
                        }
                        continue;
                    }
                    let Some(exit) = self.copy(live) else { return };
                    /* the head's set grows until the body adds nothing */
                    for _ in 0..=live.locals.len() + 128 {
                        let Some(head) = self.copy(live) else { return };
                        let Some(mut cur) = self.copy(live) else { return };
                        self.block(body, &mut cur, Some((&exit, &head)), depth + 1);
                        let mut grew = cur.outs & !live.outs != 0;
                        live.outs |= cur.outs;
                        for (a, b) in live.locals.iter_mut().zip(cur.locals.iter()) {
                            grew |= *b && !*a;
                            *a |= *b;
                        }
                        if !grew || self.failed {
                            break;
                        }
                    }
                }
                IrNode::Break | IrNode::Continue => match lp {
                    Some((exit, head)) => {
                        let from = if matches!(nd, IrNode::Break) { exit } else { head };
                        live.locals.copy_from_slice(from.locals);
                        live.outs = from.outs;
                    }
                    None => self.failed = true,
                },
                IrNode::Return => {
                    live.locals.fill(false);
                    live.outs = self.end;
                }
            }
        }
    }

    fn instr(&mut self, id: usize, live: &mut Live<'s>) {
        let Some(&op) = self.m.instrs.get(id) else { return };
        match op {
            IrOp::StoreLocal { local, index, src, write_mask } => {
                let Some(l) = live.locals.get_mut(local.0 as usize) else { return };
                if !*l {
                    return;
                }
                let whole = self.m.locals.get(local.0 as usize).is_some_and(|d| {
                    let all = (1u8 << d.ty.comps.min(4)) - 1;
                    index.is_none() && d.array_len == 1 && write_mask & all == all
                });
                if whole {
                    *l = false;
                }
                self.need(src);
                if let Some(i) = index {
                    self.need(i);
                }
            }
            IrOp::StoreOutput { slot, src } => {
                match out_bit(slot) {
                    Some(b) if live.outs & (1 << b) == 0 => return,
                    Some(b) => live.outs &= !(1 << b),
                    None => {}
                }
                self.need(src);
            }
            IrOp::Discard => {}
            _ => {
                if self.need.get(id) != Some(&true) {
                    return;
                }
                if let IrOp::LoadLocal { local, .. } = op {
                    if let Some(l) = live.locals.get_mut(local.0 as usize) {
                        *l = true;
                    }
                }
                op.for_each_src(|s| {
                    if let Some(n) = self.need.get_mut(s.val.0 as usize) {
                        *n = true;
                    }
                });
            }
        }
    }

    /// Whether value `x` reads input or uniform `leaf` (a `LoadInput` or
    /// `LoadUniform` instruction's fields), through its operands and the
    /// locals stored once.
    fn reads(&self, x: ValueId, leaf: &IrOp, depth: usize) -> bool {
        let Some(op) = self.m.def(x) else { return false };
        if op == leaf {
            return true;
        }
        if depth >= 12 {
            /* too deep to tell: taken as a read */
            return true;
        }
        match *op {
            IrOp::LoadLocal { local, .. } => match self.single.get(local.0 as usize) {
                Some(&Some(src)) => self.reads(src.val, leaf, depth + 1),
                /* a local with other stores: taken as a read */
                _ => true,
            },
            IrOp::Alu(a, s) => s[..a.arity()].iter().any(|s| self.reads(s.val, leaf, depth + 1)),
            _ => false,
        }
    }

    /// Operations `x` and `y` may be one value once Mesa's passes have
    /// run: the same operation, both reading one input or uniform.
    fn equal(&self, x: ValueId, y: ValueId) -> bool {
        let (Some(&IrOp::Alu(p, _)), Some(&IrOp::Alu(q, _))) = (self.m.def(x), self.m.def(y)) else { return false };
        if p != q {
            return false;
        }
        let mut shared = false;
        let mut stack = [x; 16];
        let mut n = 1;
        let mut steps = 0;
        while n > 0 && !shared {
            n -= 1;
            let v = stack[n];
            steps += 1;
            if steps > 64 {
                return true;
            }
            match self.m.def(v) {
                Some(leaf @ (IrOp::LoadInput { .. } | IrOp::LoadUniform { .. })) => shared = self.reads(y, leaf, 0),
                Some(&IrOp::LoadLocal { local, .. }) => match self.single.get(local.0 as usize) {
                    Some(&Some(src)) if n < stack.len() => {
                        stack[n] = src.val;
                        n += 1;
                    }
                    _ => return true,
                },
                Some(&IrOp::Alu(a, s)) => {
                    for s in &s[..a.arity()] {
                        if n == stack.len() {
                            return true;
                        }
                        stack[n] = s.val;
                        n += 1;
                    }
                }
                _ => {}
            }
        }
        shared
    }

    /// Block `r`, the side of an `if` the pass dropped, holds an operation
    /// the kept program may compute again after it ([`Pass::equal`]).
    /// Mesa's program then has that value where the `if` stood, not where
    /// the later statement wrote it (deqp_ctrlres_vs_nested_long: the `h +
    /// 0.001` of a dead side's condition comes before the `1.25 + m`
    /// written ahead of its second use; by reading, its
    /// `nir_opt_peephole_select` moved the side's instructions out before
    /// the selects died and `nir_opt_cse` gave the later one that place).
    /// The order has no rule here, so such an `if` is not dropped.
    fn twins(&self, r: Range, kept: &[bool], depth: usize) -> bool {
        depth <= MAX_DEPTH
            && self.m.nodes_of(r).iter().any(|nd| match *nd {
                IrNode::Instr(id) => {
                    let x = ValueId(id.0);
                    let other = |y: usize| kept.get(y) == Some(&true) && self.equal(x, ValueId(y as u32));
                    matches!(self.m.instr(id), Some(IrOp::Alu(..)))
                        && (id.0 as usize + 1..self.m.instrs.len()).any(|y| self.need[y] && other(y))
                }
                IrNode::If { then_, else_, .. } => {
                    self.twins(then_, kept, depth + 1) || self.twins(else_, kept, depth + 1)
                }
                IrNode::Loop { body, .. } => self.twins(body, kept, depth + 1),
                _ => false,
            })
    }

    /// Marks in `kept` the instructions of block `r` the program keeps.
    fn kept(&self, r: Range, kept: &mut [bool], depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for (j, nd) in self.m.nodes_of(r).iter().enumerate() {
            match *nd {
                IrNode::Instr(id) => {
                    if let Some(k) = kept.get_mut(id.0 as usize) {
                        *k = true;
                    }
                }
                IrNode::If { then_, else_, .. } => match self.verdict.get(r.first as usize + j).copied() {
                    Some(DROP) => {}
                    Some(THEN) => self.kept(then_, kept, depth + 1),
                    Some(ELSE) => self.kept(else_, kept, depth + 1),
                    _ => {
                        self.kept(then_, kept, depth + 1);
                        self.kept(else_, kept, depth + 1);
                    }
                },
                IrNode::Loop { body, .. } if self.verdict.get(r.first as usize + j) != Some(&DROP) => {
                    self.kept(body, kept, depth + 1)
                }
                _ => {}
            }
        }
    }

    /// Bans each dropped `if` of block `r` with a twin ([`Pass::twins`]),
    /// and says whether it banned one.
    fn ban(&mut self, r: Range, kept: &[bool], depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let mut any = false;
        for (j, nd) in self.m.nodes_of(r).iter().enumerate() {
            let at = r.first as usize + j;
            match *nd {
                IrNode::If { then_, else_, .. } => match self.verdict.get(at).copied() {
                    Some(DROP) => {
                        if self.twins(then_, kept, 0) || self.twins(else_, kept, 0) {
                            self.banned[at] = true;
                            any = true;
                        }
                    }
                    Some(THEN) => any |= self.ban(then_, kept, depth + 1),
                    Some(ELSE) => any |= self.ban(else_, kept, depth + 1),
                    _ => {
                        any |= self.ban(then_, kept, depth + 1);
                        any |= self.ban(else_, kept, depth + 1);
                    }
                },
                IrNode::Loop { body, .. } if self.verdict.get(at) == Some(&DROP) => {
                    if self.twins(body, kept, 0) {
                        self.banned[at] = true;
                        any = true;
                    }
                }
                IrNode::Loop { body, .. } => any |= self.ban(body, kept, depth + 1),
                _ => {}
            }
        }
        any
    }

    /// Whether block `r` loses an `if`, also under a kept one.
    fn changed(&self, r: Range, depth: usize) -> bool {
        depth <= MAX_DEPTH
            && self.m.nodes_of(r).iter().enumerate().any(|(j, nd)| match *nd {
                IrNode::If { then_, else_, .. } => match self.verdict.get(r.first as usize + j) {
                    Some(&KEEP) => self.changed(then_, depth + 1) || self.changed(else_, depth + 1),
                    _ => true,
                },
                IrNode::Loop { body, .. } => {
                    self.verdict.get(r.first as usize + j) == Some(&DROP) || self.changed(body, depth + 1)
                }
                _ => false,
            })
    }

    /// The instructions of block `r`, removed with it, made constants.
    fn clear(&self, r: Range, instrs: &mut [IrOp], depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for nd in self.m.nodes_of(r) {
            match *nd {
                IrNode::Instr(id) => {
                    if let Some(op) = instrs.get_mut(id.0 as usize) {
                        *op = IrOp::ConstF32([0; 4]);
                    }
                }
                IrNode::If { then_, else_, .. } => {
                    self.clear(then_, instrs, depth + 1);
                    self.clear(else_, instrs, depth + 1);
                }
                IrNode::Loop { body, .. } => self.clear(body, instrs, depth + 1),
                _ => {}
            }
        }
    }

    /// Block `r`'s own nodes at `out[*n..]`: a taken side in its `if`'s
    /// place, a dropped `if` nowhere. The removed sides' instructions are
    /// cleared in `instrs`.
    fn put(&self, r: Range, out: &mut [IrNode], n: &mut usize, instrs: &mut [IrOp], depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        /* the nodes a `continue`'s `if` took as its else side */
        let mut moved = 0;
        /* where such a body's own `continue` stands: it and the dead copy
         * of the test after it go (the body's end is the loop's back
         * edge), the live copy before it the body's test */
        let mut end = usize::MAX;
        for (j, nd) in self.m.nodes_of(r).iter().enumerate() {
            if j < moved {
                continue;
            }
            if j >= end {
                match *nd {
                    IrNode::Instr(id) => {
                        if let Some(op) = instrs.get_mut(id.0 as usize) {
                            *op = IrOp::ConstF32([0; 4]);
                        }
                    }
                    IrNode::If { then_, else_, .. } => {
                        self.clear(then_, instrs, depth + 1);
                        self.clear(else_, instrs, depth + 1);
                    }
                    IrNode::Loop { body, .. } => self.clear(body, instrs, depth + 1),
                    _ => {}
                }
                continue;
            }
            if let IrNode::If { cond, then_, else_ } = *nd {
                match self.verdict.get(r.first as usize + j).copied().unwrap_or(KEEP) {
                    CONT => {
                        let rest = self.cont_rest(r, j)?;
                        self.clear(then_, instrs, depth + 1);
                        let else_ = Range { first: r.first + j as u32 + 1, len: rest as u32 };
                        *out.get_mut(*n)? = IrNode::If { cond, then_: Range::EMPTY, else_ };
                        *n += 1;
                        moved = j + 1 + rest;
                        end = self.m.nodes_of(r).iter().position(|n| *n == IrNode::Continue).unwrap_or(usize::MAX);
                        continue;
                    }
                    DROP => {
                        self.clear(then_, instrs, depth + 1);
                        self.clear(else_, instrs, depth + 1);
                        continue;
                    }
                    THEN => {
                        self.clear(else_, instrs, depth + 1);
                        self.put(then_, out, n, instrs, depth + 1)?;
                        continue;
                    }
                    ELSE => {
                        self.clear(then_, instrs, depth + 1);
                        self.put(else_, out, n, instrs, depth + 1)?;
                        continue;
                    }
                    _ => {}
                }
            }
            if let IrNode::Loop { body, .. } = *nd {
                if self.verdict.get(r.first as usize + j) == Some(&DROP) {
                    self.clear(body, instrs, depth + 1);
                    continue;
                }
            }
            *out.get_mut(*n)? = *nd;
            *n += 1;
        }
        Some(())
    }

    /// Block `r` laid out at `out[*n..]`, its nested blocks after it.
    fn layout(&self, r: Range, out: &mut [IrNode], n: &mut usize, instrs: &mut [IrOp], depth: usize) -> Option<Range> {
        if depth > MAX_DEPTH {
            return None;
        }
        let first = *n;
        self.put(r, out, n, instrs, depth)?;
        let end = *n;
        for q in first..end {
            let nd = match out[q] {
                IrNode::If { cond, then_, else_ } => {
                    let then_ = self.layout(then_, out, n, instrs, depth + 1)?;
                    let else_ = self.layout(else_, out, n, instrs, depth + 1)?;
                    IrNode::If { cond, then_, else_ }
                }
                IrNode::Loop { body, do_while } => {
                    IrNode::Loop { body: self.layout(body, out, n, instrs, depth + 1)?, do_while }
                }
                o => o,
            };
            out[q] = nd;
        }
        Some(Range { first: first as u32, len: (end - first) as u32 })
    }
}

/// Run the pass on stage `m`. `varying`: the program's fragment shader
/// reads the varying at this location (a vertex shader compiled for no
/// fragment shader keeps every one). `None`: the stage holds no `if` the
/// pass removes, or it is too deep to look at.
pub(super) fn pass<'s>(
    m: &Module<'_>,
    varying: &dyn Fn(u8) -> bool,
    scratch: &Arena<'s>,
) -> Result<Option<Folded<'s>>, MaliError> {
    if !m.nodes.iter().any(|n| matches!(n, IrNode::If { .. } | IrNode::Loop { .. })) {
        return Ok(None);
    }
    let oom = |_| MaliError::OutOfScratch;
    let single = scratch.alloc_filled(m.locals.len(), None::<Src>).map_err(oom)?;
    let stores = scratch.alloc_filled(m.locals.len(), 0u16).map_err(oom)?;
    for op in m.instrs {
        if let IrOp::StoreLocal { local, .. } = *op {
            if let Some(c) = stores.get_mut(local.0 as usize) {
                *c = c.saturating_add(1);
            }
        }
    }
    for nd in m.nodes_of(m.body) {
        let IrNode::Instr(id) = *nd else { continue };
        let Some(&IrOp::StoreLocal { local, index: None, src, write_mask }) = m.instr(id) else { continue };
        let l = local.0 as usize;
        let whole = m.locals.get(l).is_some_and(|d| {
            let all = (1u8 << d.ty.comps.min(4)) - 1;
            d.array_len == 1 && write_mask & all == all
        });
        if whole && stores.get(l) == Some(&1) {
            single[l] = Some(src);
        }
    }
    let mut end: Outs = 0;
    for d in m.outputs {
        match (d.slot(), out_bit(d.slot())) {
            (IoSlot::Varying(l), Some(b)) => {
                if varying(l) {
                    end |= 1 << b;
                }
            }
            (_, Some(b)) => end |= 1 << b,
            _ => {}
        }
    }
    /* a store of a slot the stage does not declare is kept */
    for op in m.instrs {
        if let IrOp::StoreOutput { slot, .. } = *op {
            if let Some(b) = out_bit(slot) {
                if !m.outputs.iter().any(|d| d.slot() == slot) {
                    end |= 1 << b;
                }
            }
        }
    }
    let mut p = Pass {
        m,
        scratch,
        need: scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?,
        verdict: scratch.alloc_filled(m.nodes.len(), KEEP).map_err(oom)?,
        end,
        single,
        banned: scratch.alloc_filled(m.nodes.len(), false).map_err(oom)?,
        failed: false,
    };
    let kept = scratch.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    let locals = scratch.alloc_filled(m.locals.len(), false).map_err(oom)?;
    /* each round but the last bans a dropped `if` or more */
    for _ in 0..=m.nodes.len() {
        p.need.fill(false);
        p.verdict.fill(KEEP);
        locals.fill(false);
        let Ok(l) = scratch.alloc_copy(locals) else { return Err(MaliError::OutOfScratch) };
        let mut live = Live { locals: l, outs: end };
        p.block(m.body, &mut live, None, 0);
        if p.failed {
            return Ok(None);
        }
        kept.fill(false);
        p.kept(m.body, kept, 0);
        if !p.ban(m.body, kept, 0) {
            break;
        }
    }
    if !p.changed(m.body, 0) {
        return Ok(None);
    }
    let instrs = scratch.alloc_copy(m.instrs).map_err(oom)?;
    let out = scratch.alloc_filled(m.nodes.len(), IrNode::Return).map_err(oom)?;
    let mut n = 0;
    let Some(body) = p.layout(m.body, out, &mut n, instrs, 0) else { return Ok(None) };
    let uses_discard = m.uses_discard && instrs.iter().any(|op| matches!(op, IrOp::Discard));
    Ok(Some(Folded { instrs: &*instrs, nodes: &out[..n], body, uses_discard }))
}
