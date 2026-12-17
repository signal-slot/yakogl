// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Kept loops with jumps ([`Kj`]).

use super::*;

/// The nodes of `order[start..]` that `root` reads, itself among them, put
/// first in their order, the others after them: where the back end's
/// blocks need them, a test's operands before its branch and what the
/// walk built since for the code after it. Returns the place of the first
/// of the others. More than 128 nodes there are refused.
pub(super) fn vs_kj_settle(vs: &mut Nir<'_>, start: usize, root: Val) -> Result<usize, MaliError> {
    let n = vs.len - start;
    if n > 128 {
        return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
    }
    let mut need = 0u128;
    if let Val::Lane(r, _) = root {
        if let Some(q) = vs.order[start..vs.len].iter().position(|&x| x == r) {
            need |= 1 << q;
        }
    }
    for q in (0..n).rev() {
        if need & (1 << q) == 0 {
            continue;
        }
        for v in vs.nodes[vs.order[start + q] as usize].src {
            let Val::Lane(x, _) = v else { continue };
            if let Some(j) = vs.order[start..start + q].iter().position(|&y| y == x) {
                need |= 1 << j;
            }
        }
    }
    let mut tmp = [0u16; 128];
    let mut k = 0;
    for pass in [true, false] {
        for q in 0..n {
            if (need & (1 << q) != 0) == pass {
                tmp[k] = vs.order[start + q];
                k += 1;
            }
        }
    }
    vs.order[start..start + n].copy_from_slice(&tmp[..n]);
    Ok(start + need.count_ones() as usize)
}

/// The single exit of a kept loop with jumps (plan #402 lower-vsloop2,
/// docs/notes/mali-deqp-vsloop2.md): the loop is left when `mask` is set,
/// or one of `others` is, with the locals `at_exit`: what the loop's
/// `break`s test, each a compare's mask, Mesa's one terminator of them
/// (deqp_vsloop2_for_dyn_mixed_break_continue: `LSHIFT_OR.i32` of the
/// `else if (i == 3) break;` and the head test). The pass counter's test
/// is OR-ed into `mask` as [`vs_kept_head`] does. The nodes the walk built from `start` on that the
/// test does not read stand after the branch (`after`), in the block the
/// body goes on in, or before it with the test first (`!after`: a
/// `do .. while` whose selects the exit reads). The `if`'s then side is the
/// `break`.
pub(super) fn vs_kj_exit(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    mask: Val,
    others: &[Val],
    start: usize,
    after: bool,
    at_exit: &[[Val; 4]],
) -> Result<(), MaliError> {
    if s.next != Val::Undef || !matches!(mask, Val::Lane(..)) {
        return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
    }
    let next = vs.alu(Alu::Iadd, Val::Lane(s.cap_phi, 0), Val::Const(u32::MAX), Val::Undef)?;
    let stop = vs.alu(Alu::Icmp(Cmpf::Lt), next, Val::Const(0), Val::Undef)?;
    let mut cond = vs.alu(Alu::Ior, mask, stop, Val::Undef)?;
    for &o in others {
        cond = vs.alu(Alu::Ior, o, cond, Val::Undef)?;
    }
    s.next = next;
    for v in [Val::Lane(s.cap_phi, 0), next, stop] {
        if let (Val::Lane(n, _), Some(slot)) = (v, vs.cap_nodes.get_mut(usize::from(vs.ncap))) {
            *slot = n;
            vs.ncap += 1;
        }
    }
    let split = vs_kj_settle(vs, start, cond)?;
    let before = vs.cur;
    if vs.order[start..vs.len].iter().any(|&id| vs.block[id as usize] != before) {
        return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
    }
    let then_first = vs.new_block(before)?;
    let else_first = vs.new_block(before)?;
    let join = vs.new_block(before)?;
    if after {
        for q in split..vs.len {
            vs.block[vs.order[q] as usize] = join;
        }
    }
    vs.cur = join;
    s.brk = then_first;
    s.brk_locals[..at_exit.len()].copy_from_slice(at_exit);
    /* a pair the body stored before the exit: its `vec2` stands in the
     * latch, first there */
    let at = vs.len as u16;
    for &(id, l, c) in &s.phis[..s.nphi] {
        if c & VS_PAIR == 0 {
            continue;
        }
        let (ca, cb) = vs_pair_lanes(c);
        let moved = if c & VS_LONE != 0 {
            at_exit[l as usize][ca] != Val::Lane(id, 0)
        } else {
            (at_exit[l as usize][ca], at_exit[l as usize][cb]) != (Val::Lane(id, 0), Val::Lane(id, 1))
        };
        if moved {
            if let Some(p) = s.pair_at[..s.npair].iter_mut().find(|p| p.0 == l && p.1 == u16::MAX) {
                p.1 = if after { split as u16 } else { at };
            }
        }
    }
    if vs.nifs >= MAX_IFS {
        return Err({ std::eprintln!("CFTRACE BlockTableFull {}:{}", file!(), line!()); MaliError::BlockTableFull });
    }
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.ifs[vs.nifs] = IfRegion {
        cond,
        before,
        then_first,
        then_last: then_first,
        else_first,
        else_last: else_first,
        after: join,
        live: true,
        guard: false,
        brk: Some(s.lp),
        seq,
        single: false,
        inot: false,
    };
    vs.nifs += 1;
    Ok(())
}

/// The selects of a `continue`'s `if` in a kept loop ([`KjFrame`]): per
/// local lane the two sides leave apart, `bcsel(c, then, else)` at the
/// lane's width (a carried fp16 half: `MUX.v2i16 .., c.h00`), the locals of
/// `e` set to them. `swap`: `c` is the inverse of the `if`'s condition
/// (`bcsel(inot(c), a, b)` is `bcsel(c, b, a)`). The lanes in their order,
/// as Mesa's NIR has the selects (`NIR_DEBUG=print_vs` of
/// deqp_vsloop2_for_dyn_conditional_continue: `bcsel_pan %20, %10.x,
/// %10.y`, then y, z and w); `bi_pressure_schedule` orders the `MUX`es.
pub(super) fn vs_kj_join(
    vs: &mut Nir<'_>,
    c: Val,
    swap: bool,
    t: &[[Val; 4]],
    e: &mut [[Val; 4]],
) -> Result<(), MaliError> {
    for l in (0..e.len().min(t.len())).rev() {
        for i in 0..4 {
            let (a, b) = (t[l][i], e[l][i]);
            if a == b {
                continue;
            }
            if a == Val::Undef || b == Val::Undef {
                e[l][i] = Val::Undef;
                continue;
            }
            let (x, y) = if swap { (b, a) } else { (a, b) };
            e[l][i] = if vs_is_f16(vs, a) && vs_is_f16(vs, b) {
                let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, x, y], bits: 16, width: 1 };
                Val::Lane(vs.push_node(nd)?, 0)
            } else if vs_is_f16(vs, a) || vs_is_f16(vs, b) {
                return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
            } else {
                vs.alu(Alu::Bcsel, c, x, y)?
            };
        }
    }
    Ok(())
}

/// A `continue` behind a run-time condition in a kept loop: `if (c) { A;
/// continue; } B` is `if (c) { A } else { B }`, whose sides Mesa makes
/// selects (`nir_opt_if` and `nir_opt_peephole_select` once the copies of
/// the loop's step and test the two sides end in are one). The walk takes
/// the else side first, to the end of the body (the pass a `continue` does
/// not cut short, whose nodes stand in Mesa's order), then the then side,
/// whose step and test are the nodes the else side made (CSE), then joins
/// the two ([`vs_kj_close`]). The locals before the `if` and after the else
/// side are rows of [`Kj::rows`].
#[derive(Clone, Copy)]
pub(super) struct KjFrame {
    pub(super) cond: Val,
    /// `cond` is the inverse of the `if`'s condition.
    pub(super) swap: bool,
    /// The else side is walked: the walk is in the then side.
    pub(super) in_then: bool,
    /// The then side's steps, its `continue` excluded.
    pub(super) then: (usize, usize),
    /// The exit test each side ends in (the else side's, the then side's):
    /// the mask the loop is left on.
    pub(super) exits: [Option<Val>; 2],
    /// The nodes and the order's length when the `if` was met.
    pub(super) n0: usize,
    pub(super) len0: usize,
}

/// The `if`s of `continue`s one kept loop nests ([`KjFrame`]).
pub(super) const KJ_FRAMES: usize = 2;

/// The walk's state of a kept loop with jumps ([`Step::JLoop`]).
pub(super) struct Kj<'s> {
    pub(super) end: usize,
    pub(super) frames: [Option<KjFrame>; KJ_FRAMES],
    pub(super) nframes: usize,
    /// The exit tests met and not yet built ([`vs_kj_flush`]), `npend` of
    /// them: the mask the loop is left on (`true`) or goes on with, and the
    /// inverse of the `continue`'s condition it stands behind, if any; and
    /// the order's length at the first.
    pub(super) pend: [(Val, bool, Val); 3],
    pub(super) npend: usize,
    pub(super) pend_len: usize,
    /// The locals the walk keeps aside, `nl` (the shader's locals) a row,
    /// in the scratch arena (not on the walk's stack, which
    /// tests/mali_locals.rs bounds): row 0 at the pending exit tests, rows
    /// `1 + 2 * f` and `2 + 2 * f` before frame `f`'s `if` and after its
    /// else side, the last row [`vs_kj_close`]'s copy.
    pub(super) rows: &'s mut [[Val; 4]],
    pub(super) nl: usize,
}

impl Kj<'_> {
    pub(super) const PEND: usize = 0;
    pub(super) const SPARE: usize = 1 + 2 * KJ_FRAMES;

    pub(super) fn row(&self, r: usize) -> &[[Val; 4]] {
        &self.rows[r * self.nl..(r + 1) * self.nl]
    }

    pub(super) fn set_row(&mut self, r: usize, locals: &[[Val; 4]; MAX_LOCALS]) {
        let nl = self.nl;
        self.rows[r * nl..(r + 1) * nl].copy_from_slice(&locals[..nl]);
    }

    /// One more test of the pending exit, the first one at the walk's place.
    pub(super) fn pend(&mut self, test: (Val, bool, Val), len: usize, locals: &[[Val; 4]; MAX_LOCALS]) {
        if self.npend == 0 {
            self.pend_len = len;
            self.set_row(Self::PEND, locals);
        }
        self.pend[self.npend] = test;
        self.npend += 1;
    }
}

/// Builds the exit of the tests kept loop `j` holds ([`Kj::pend`]), where
/// the walk stands: the later tests' masks first, then the first one's
/// (the head test's inverse), as Mesa's merged terminator has them
/// (deqp_vsloop2_for_dyn_mixed_break_continue: `ICMP_AND.u32.eq.m1` of the
/// `break`, then `ICMP_OR.s32.ge.m1` of the head test).
pub(super) fn vs_kj_flush(vs: &mut Nir<'_>, s: &mut KeptLoop, j: &mut Kj<'_>) -> Result<(), MaliError> {
    if j.npend == 0 {
        return Ok(());
    }
    let n = j.npend;
    j.npend = 0;
    let mut masks = [Val::Undef; 3];
    for i in (0..n).rev() {
        let (c, on, behind) = j.pend[i];
        let m = if on { c } else { vs_inverse_test(vs, c)? };
        masks[i] = if behind == Val::Undef { m } else { vs.alu(Alu::Iand, m, behind, Val::Undef)? };
    }
    vs_kj_exit(vs, s, masks[0], &masks[1..n], j.pend_len, true, j.row(Kj::PEND))
}

/// The end of the innermost `continue`'s `if` of kept loop `j`
/// ([`KjFrame`]), both its sides walked: `locals` the then side's, set to
/// the join's. The selects stand where the `if` ended, before what the two
/// sides share (the loop's step, and its test), as
/// `nir_opt_peephole_select` leaves them (`NIR_DEBUG=print_vs` of
/// deqp_vsloop2_do_dyn_double_continue: `ieq_pan`, `i2i16`, the four
/// `bcsel_pan`, then `iadd`, `imul`, `ige_pan` and the `if` of the exit).
/// When both sides end in the loop's test (the `do .. while`'s, which each
/// `continue` copies), that one test is the exit, after the selects.
#[inline(never)]
pub(super) fn vs_kj_close(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop,
    j: &mut Kj<'_>,
    locals: &mut [[Val; 4]; MAX_LOCALS],
) -> Result<(), MaliError> {
    let Some(f) = j.nframes.checked_sub(1).and_then(|i| j.frames[i]) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    j.nframes -= 1;
    vs_kj_flush(vs, s, j)?;
    let nl = j.nl;
    let (pre, els) = (1 + 2 * j.nframes, 2 + 2 * j.nframes);
    /* the spare row: the else side's locals as the walk left them */
    j.rows.copy_within(els * nl..(els + 1) * nl, Kj::SPARE * nl);
    let exit = match f.exits {
        [None, None] => None,
        [Some(a), Some(b)] if a == b => Some(a),
        _ => return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex }),
    };
    let len = vs.len;
    vs_kj_join(vs, f.cond, f.swap, &locals[..nl], &mut j.rows[els * nl..(els + 1) * nl])?;
    let made = vs.len - len;
    let mut at = len;
    for l in 0..nl {
        for i in 0..4 {
            let (e, was, before) = (j.row(els)[l][i], j.row(Kj::SPARE)[l][i], j.row(pre)[l][i]);
            let Val::Lane(n, _) = e else { continue };
            if locals[l][i] != was || was == before || usize::from(n) < f.n0 {
                continue;
            }
            if let Some(q) = vs.order[..len].iter().position(|&x| x == n) {
                at = at.min(q);
            }
        }
    }
    /* a select must stand after what it reads (a value the then side
     * alone computes stands at the end) */
    for q in len..vs.len {
        for v in vs.nodes[vs.order[q] as usize].src {
            let Val::Lane(n, _) = v else { continue };
            if vs.order[at..len].contains(&n) {
                return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
            }
        }
    }
    vs.order[at..vs.len].rotate_right(made);
    /* the latch's `vec2`s of the pairs the selects made stand at its end,
     * after the step; the others' move on with what the selects pushed */
    for p in s.pair_at[..s.npair].iter_mut() {
        let l = usize::from(p.0);
        if l < nl && j.row(els)[l] != j.row(Kj::SPARE)[l] {
            p.1 = u16::MAX;
        } else if p.1 != u16::MAX && usize::from(p.1) >= at {
            p.1 += made as u16;
        }
    }
    locals[..nl].copy_from_slice(j.row(els));
    if let Some(mask) = exit {
        let start = vs.len;
        vs_kj_exit(vs, s, mask, &[], start, false, &locals[..nl])?;
    }
    Ok(())
}

/// The first jump of the [`Step::JLoop`] at `steps[k - 1]` tests a value no
/// pass folds: Mesa keeps the loop (no limiting terminator with a known
/// trip count, nir_opt_loop_unroll.c). The value folds when the constants
/// and the locals' constant lanes make it, the locals the body stores read
/// as constants (what a pass may leave of them).
#[inline(never)]
pub(super) fn vs_jloop_kept(
    m: &Module<'_>,
    steps: &[Step],
    k: usize,
    body: ir::Range,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> bool {
    let mut depth = 0usize;
    let mut cond = None;
    for s in &steps[k..] {
        match *s {
            Step::If(_) => depth += 1,
            Step::EndIf => depth = depth.saturating_sub(1),
            Step::JIf(c, _) if depth == 0 => {
                cond = Some(c);
                break;
            }
            Step::Instr(_) | Step::Else => {}
            _ if depth == 0 => break,
            _ => {}
        }
    }
    let Some(cond) = cond else { return false };
    let mut l = *locals;
    vs_visit(m, m.nodes_of(body), None, &mut |nd| {
        if let IrNode::Instr(id) = *nd {
            if let Some(&IrOp::StoreLocal { local, .. }) = m.instr(id) {
                if let Some(x) = l.get_mut(local.0 as usize) {
                    *x = [Val::Const(0); 4];
                }
            }
        }
    });
    !super::super::nir_fs::ir_folds(m, cond.val, &l, 0)
}

/// The [`Step::JLoop`] at `steps[k - 1]`, its [`Step::LoopEnd`] at
/// `steps[end]`, is a `do .. while` whose only jump is its trailing exit
/// test (`if (c) {} else break;`: a [`Step::JIf`], an empty then side, a
/// [`Step::Brk`]) and whose body holds jump-free kept loops
/// ([`Step::LoopBegin`]) among its instructions, the test reading a value
/// no pass folds: Mesa keeps it with its test at the bottom
/// (deqp_loops2_vs_do_uni_nested: the outer loop's `IADD_IMM.i32` step,
/// `ICMP_OR.s32.ge.m1 .. u5.w1`, `BRANCHZ` after the inner loop). [`walk`]
/// takes it as a kept loop around the inner ones (its `outer_kept`), the
/// test [`vs_kept_head`]'s at the end of the body.
#[inline(never)]
pub(super) fn vs_dw_nest_kept(
    m: &Module<'_>,
    steps: &[Step],
    k: usize,
    end: usize,
    body: ir::Range,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> bool {
    if end < k + 3 || end >= steps.len() {
        return false;
    }
    let (Step::JIf(cond, at), Step::JElse(x), Step::Brk) = (steps[end - 3], steps[end - 2], steps[end - 1]) else {
        return false;
    };
    if at as usize != end - 1 || x as usize != end {
        return false;
    }
    let mut j = k;
    let mut inner = false;
    while j < end - 3 {
        match steps[j] {
            Step::Instr(_) => j += 1,
            Step::LoopBegin(_, e) if (e as usize) < end - 3 => {
                inner = true;
                j = e as usize + 1;
            }
            _ => return false,
        }
    }
    if !inner {
        return false;
    }
    let mut l = *locals;
    vs_visit(m, m.nodes_of(body), None, &mut |nd| {
        if let IrNode::Instr(id) = *nd {
            if let Some(&IrOp::StoreLocal { local, .. }) = m.instr(id) {
                if let Some(x) = l.get_mut(local.0 as usize) {
                    *x = [Val::Const(0); 4];
                }
            }
        }
    });
    !super::super::nir_fs::ir_folds(m, cond.val, &l, 0)
}
