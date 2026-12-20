// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two exit tests of a kept vertex `do .. while` loop with a store
//! between them (plan #494 item `fix-vsloop-dwexits`, S3b contract
//! C-S3B-VSLOOP-DWEXITS), dEQP-GLES2
//! `loops.do_while_{uniform,dynamic}_iterations.{conditional_break,mixed_break_continue}_vertex`.
//!
//! `do { res = res.yzwx; if (i == n) break; } while (++i < m);`: Mesa
//! 26.2.1's `nir_opt_loop` merges two adjacent basic terminators
//! (`opt_loop_merge_terminators`, nir_opt_loop.c:648-713) when only ALU
//! instructions stand between them and no phi follows the loop: no value
//! read after the loop differs between the two `break`s. The counter's
//! `++i` between the tests is such an ALU, and `i` is not read after the
//! loop, so the two are one terminator on `ior` of the masks
//! (deqp_s3b_vsloop_dwexits_condbreak_uni: `ICMP_OR.u32.eq.m1 r1, r2,
//! u5.w1`, `IADD_IMM.i32 r2, r2^, #0x1`, `ICMP_OR.s32.ge.m1 r4, r2,
//! u6.w0`, `LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^`, one `BRANCHZ`). The walk
//! takes the second test as one more pending test of the first
//! ([`super::Kj::pend`], [`vs_dwexits_defer`], [`vs_dwexits_merge`]),
//! which it did only when no local changed between them.
//!
//! `do { if (i == 0) continue; else if (i == 3) break; res = res.yzwx; }
//! while (++i < m);`: the `res` read after the loop differs between the
//! `break` (unrotated) and the bottom test (after the `continue`'s
//! selects), so Mesa keeps two terminators and a phi after the loop
//! (deqp_s3b_vsloop_dwexits_mixed_uni: `ICMP_AND.u32.eq.m1`, `BRANCHZ`, the
//! break block's `U16_TO_U32` copies of the carried pairs' halves; the
//! four `MUX.v2i16`, `IADD_IMM.i32`, `ICMP_OR.s32.ge.m1`, `BRANCHZ`, the
//! second break block's `MOV.i32` copies; the latch's `MKVEC.v2i16`s).
//! The walk keeps the loop ([`vs_dwexits_kept`]: its first jump folds in
//! the first pass, which made it a loop to unroll), builds the `break`'s
//! exit as before, the bottom test as a second exit ([`vs_dwexits_take`],
//! [`vs_dwexits_exit`]) and the exit block's phis ([`vs_dwexits_join`]).

use super::*;

/// The store to `local` at `steps[k - 1]`, in kept loop `steps[..=end]`
/// after a pending exit test, may stand between that test and the next
/// one without building the first ([`vs_dwexits_merge`] then joins the
/// two): only instructions follow it up to an exit test, `if (c) break;`
/// or `if (c) {} else break;`, and `local` is read nowhere outside the
/// loop.
pub(super) fn vs_dwexits_defer(m: &Module<'_>, steps: &[Step], k: usize, end: usize, local: usize) -> bool {
    let Some(&Step::LoopEnd(begin)) = steps.get(end) else { return false };
    let mut q = k;
    while q < end && matches!(steps[q], Step::Instr(_)) {
        q += 1;
    }
    let exit = match (steps.get(q), steps.get(q + 1), steps.get(q + 2)) {
        (Some(&Step::JIf(_, at)), Some(&Step::JElse(x)), Some(Step::Brk)) => {
            at as usize == q + 2 && x as usize == q + 3
        }
        (Some(&Step::JIf(_, at)), Some(Step::Brk), Some(&Step::JElse(x))) => at as usize == q + 3 && x == at,
        _ => false,
    };
    exit && !read_outside(m, steps, begin as usize, end, local)
}

/// Local `l` is loaded by a step outside the loop `steps[begin..=end]`,
/// before it included (an outer loop's next pass).
fn read_outside(m: &Module<'_>, steps: &[Step], begin: usize, end: usize, l: usize) -> bool {
    steps.iter().enumerate().any(|(i, s)| {
        (i < begin || i > end)
            && matches!(*s, Step::Instr(id) if matches!(m.instr(id), Some(IrOp::LoadLocal { local, .. }) if local.0 as usize == l))
    })
}

/// The exit test of kept loop `steps[..=end]` at `steps[k - 1]` may join
/// the pending ones, whose locals were `pend` (the walk's are `locals`),
/// as `opt_loop_merge_terminators` merges them: only instructions stand
/// between it and the previous test (whose then or else side ends at a
/// [`Step::JElse`]), and every local that differs is read nowhere outside
/// the loop (no phi after the loop). A read outside counts whatever its
/// place, before the loop included (an outer loop's next pass).
pub(super) fn vs_dwexits_merge(
    m: &Module<'_>,
    steps: &[Step],
    k: usize,
    end: usize,
    pend: &[[Val; 4]],
    locals: &[[Val; 4]],
) -> bool {
    let Some(&Step::LoopEnd(begin)) = steps.get(end) else { return false };
    let begin = begin as usize;
    /* only instructions back to the previous test's end */
    let mut q = k.saturating_sub(2);
    while q > begin && matches!(steps[q], Step::Instr(_)) {
        q -= 1;
    }
    if q <= begin || !matches!(steps[q], Step::JElse(_)) {
        return false;
    }
    (0..pend.len().min(locals.len())).all(|l| pend[l] == locals[l] || !read_outside(m, steps, begin, end, l))
}

/// The value of integer `v` with `locals`, if constants and the locals'
/// constant lanes make it: a constant, a local's lane, or a compare or sum
/// of such (enough to read a `do .. while`'s first jump in its first pass).
fn ir_int_value(m: &Module<'_>, v: ir::ValueId, locals: &[[Val; 4]; MAX_LOCALS], depth: u32) -> Option<i32> {
    if depth > 8 {
        return None;
    }
    match m.def(v)? {
        ir::Op::ConstI32(c) => Some(c[0]),
        &ir::Op::LoadLocal { local, index: None, comps: 1 } => match locals.get(local.0 as usize)?[0] {
            Val::Const(c) => Some(c as i32),
            _ => None,
        },
        &ir::Op::Alu(a, s) => {
            let x = ir_int_value(m, s[0].val, locals, depth + 1)?;
            let y = ir_int_value(m, s[1].val, locals, depth + 1)?;
            match a {
                ir::AluOp::Ieq => Some(i32::from(x == y)),
                ir::AluOp::Ine => Some(i32::from(x != y)),
                ir::AluOp::Ilt => Some(i32::from(x < y)),
                ir::AluOp::Ile => Some(i32::from(x <= y)),
                ir::AluOp::Iadd => Some(x.wrapping_add(y)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The [`Step::JLoop`] at `steps[k - 1]`, its [`Step::LoopEnd`] at
/// `steps[end]`, is the `do .. while` of dEQP's `mixed_break_continue`,
/// `do { if (c0) continue; else if (c1) break; B } while (cb);`: a
/// `continue`'s `if` first (its then side the copy of the bottom test and
/// the `continue`), its else side the exit test `if (c1) break;`, then
/// instructions alone and the bottom test `if (cb) {} else break;`, which
/// reads a value no pass folds. `c0` holds in the first pass (`i == 0`),
/// so [`super::vs_jloop_kept`] takes it for a loop unrolled, whose bottom
/// test then does not fold: Mesa 26.2.1 keeps it (no terminator of a known
/// trip count), with two exits ([`vs_dwexits_exit`]).
#[inline(never)]
pub(super) fn vs_dwexits_kept(
    m: &Module<'_>,
    steps: &[Step],
    k: usize,
    end: usize,
    body: ir::Range,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> bool {
    if end < k + 3 || end >= steps.len() || !matches!(steps[end], Step::LoopEnd(_)) {
        return false;
    }
    let mut q = k;
    while q < end && matches!(steps[q], Step::Instr(_)) {
        q += 1;
    }
    let Step::JIf(c0, at) = steps[q] else { return false };
    let at = at as usize;
    if at < q + 3 || at > end || !matches!(steps[at - 2], Step::Cont) {
        return false;
    }
    let Step::JElse(x) = steps[at - 1] else { return false };
    let x = x as usize;
    let mut r = at;
    while r < x && matches!(steps[r], Step::Instr(_)) {
        r += 1;
    }
    match (steps.get(r), steps.get(r + 1), steps.get(r + 2)) {
        (Some(&Step::JIf(_, a1)), Some(Step::Brk), Some(&Step::JElse(x1)))
            if a1 as usize == r + 3 && x1 as usize == r + 3 && r + 3 == x => {}
        _ => return false,
    }
    if x + 3 > end || !steps[x..end - 3].iter().all(|s| matches!(s, Step::Instr(_))) {
        return false;
    }
    let (Step::JIf(cb, ab), Step::JElse(xb), Step::Brk) = (steps[end - 3], steps[end - 2], steps[end - 1]) else {
        return false;
    };
    if ab as usize != end - 1 || xb as usize != end {
        return false;
    }
    if ir_int_value(m, c0.val, locals, 0).is_none_or(|v| v == 0) {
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
    !super::super::nir_fs::ir_folds(m, cb.val, &l, 0)
}

/// Before the end of the `continue`'s `if` of kept loop `j`
/// ([`super::vs_kj_close`]): when the loop's first exit is built already
/// (the `break` test of [`vs_dwexits_kept`]'s loop, built before the store
/// that follows it) and both sides end in the bottom test, that test is a
/// second exit, taken out of the frame here and returned for
/// [`vs_dwexits_exit`] once the selects stand.
pub(super) fn vs_dwexits_take(s: &KeptLoop<'_>, j: &mut Kj<'_>) -> Option<Val> {
    if s.next == Val::Undef {
        return None;
    }
    let f = j.nframes.checked_sub(1).and_then(|i| j.frames[i].as_mut())?;
    match f.exits {
        [Some(a), Some(b)] if a == b && f.in_then => {
            f.exits = [None, None];
            Some(a)
        }
        _ => None,
    }
}

/// The row of [`Kj::rows`] that holds the locals at the second exit.
pub(super) const DW_ROW: usize = Kj::SPARE + 1;

/// The second exit of kept loop `s` ([`vs_dwexits_kept`]), where the walk
/// stands after the selects: the loop is left when `mask` is set, with the
/// locals `locals` (kept in row [`DW_ROW`] of `j` for [`vs_dwexits_join`]).
/// Mesa 26.2.1 does not merge it with the first (`opt_loop_merge_terminators`
/// gives up: a local read after the loop differs between the two), so it
/// is a terminator of its own, after the selects and the step
/// (deqp_s3b_vsloop_dwexits_mixed_uni: the `MUX.v2i16`s, `IADD_IMM.i32`,
/// `ICMP_OR.s32.ge.m1`, `BRANCHZ`, then its break block's `MOV.i32` copies).
/// The pass counter's test stays on the first exit.
pub(super) fn vs_dwexits_exit(
    vs: &mut Nir<'_>,
    s: &mut KeptLoop<'_>,
    j: &mut Kj<'_>,
    mask: Val,
    locals: &[[Val; 4]; MAX_LOCALS],
) -> Result<(), MaliError> {
    if !matches!(mask, Val::Lane(..)) || j.npend != 0 || j.nframes != 0 {
        return Err(MaliError::LoopVertex);
    }
    j.set_row(DW_ROW, locals);
    let before = vs.cur;
    let then_first = vs.new_block(before)?;
    let else_first = vs.new_block(before)?;
    let join = vs.new_block(before)?;
    vs.cur = join;
    if vs.nifs >= MAX_IFS {
        return Err(MaliError::BlockTableFull);
    }
    let seq = vs.nseq;
    vs.nseq += 1;
    vs.ifs[vs.nifs] = IfRegion {
        cond: mask,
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

/// After [`super::vs_kept_end`] of a loop with a second exit
/// ([`vs_dwexits_exit`]): the exit block's phis of the two exits' values,
/// one per lane of a local read after the loop that the two leave apart
/// (`locals`, the first exit's, set to them). The loop of steps
/// `steps[begin..=end]`. Each phi is a 16-bit lane, as Mesa's of the
/// carried fp16 pairs: the first exit's value a half of a header phi,
/// which a phi source takes alone (`U16_TO_U32 r2, r0.h1` in the first
/// break block, [`super::vs_shrink_pair_phis`]' copy), the second's a
/// select (`MOV.i32` of out-of-SSA). Another form has no reference.
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_dwexits_join(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    steps: &[Step],
    end: usize,
    s: &KeptLoop<'_>,
    j: &Kj<'_>,
    locals: &mut [[Val; 4]; MAX_LOCALS],
) -> Result<(), MaliError> {
    let Some(&Step::LoopEnd(begin)) = steps.get(end) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let exit = vs.cur;
    /* both exits' blocks reach it: the header is its dominator */
    vs.dom[exit as usize] = s.header;
    let nl = j.nl;
    for l in 0..nl {
        if !read_outside(m, steps, begin as usize, end, l) {
            continue;
        }
        /* the lanes from y on, x last: the order of Mesa's copies in each
         * break block (deqp_s3b_vsloop_dwexits_mixed_uni: `U16_TO_U32 r2,
         * r0.h1`, `r1, r1^.h0`, then `r0, r0^.h0`; out-of-SSA copies the
         * phis in their order, and RA gives them those registers) */
        for c in (1..4).chain(0..1) {
            let (a, b) = (locals[l][c], j.row(DW_ROW)[l][c]);
            if a == b {
                continue;
            }
            let (Val::Lane(na, ca), Val::Lane(nb, _)) = (a, b) else { return Err(MaliError::LoopVertex) };
            let (da, db) = (vs.nodes[na as usize], vs.nodes[nb as usize]);
            if da.kind != Kind::Phi || da.bits != 16 || db.bits != 16 || db.width != 1 || !vs_is_f16(vs, b) {
                return Err(MaliError::LoopVertex);
            }
            let a = if da.width == 2 {
                let nd = NirNode {
                    kind: Kind::Alu(Alu::Vec2),
                    src: [Val::Lane(na, ca), Val::Const(0), Val::Undef],
                    bits: 16,
                    width: 2,
                };
                let cp = vs.push_node(nd)?;
                vs.block[cp as usize] = s.brk;
                Val::Lane(cp, 0)
            } else {
                a
            };
            let phi = vs.push_node(NirNode { kind: Kind::Phi, src: [a, b, Val::Undef], bits: 16, width: 1 })?;
            locals[l][c] = Val::Lane(phi, 0);
        }
    }
    Ok(())
}
