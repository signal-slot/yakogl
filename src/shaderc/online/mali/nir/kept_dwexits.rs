// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two exit tests of a kept vertex `do .. while` loop with a store
//! between them (plan #494 item `fix-vsloop-dwexits`, S3b contract
//! C-S3B-VSLOOP-DWEXITS): `do { res = res.yzwx; if (i == n) break; }
//! while (++i < m);`, dEQP-GLES2
//! `loops.do_while_{uniform,dynamic}_iterations.conditional_break_vertex`.
//!
//! Mesa 26.2.1's `nir_opt_loop` merges two adjacent basic terminators
//! (`opt_loop_merge_terminators`, nir_opt_loop.c:648-713) when only ALU
//! instructions stand between them and no phi follows the loop: no value
//! read after the loop differs between the two `break`s. The counter's
//! `++i` between the tests is such an ALU, and `i` is not read after the
//! loop, so the two are one terminator on `ior` of the masks
//! (deqp_s3b_vsloop_dwexits_condbreak_uni: `ICMP_OR.u32.eq.m1 r1, r2,
//! u5.w1`, `IADD_IMM.i32 r2, r2^, #0x1`, `ICMP_OR.s32.ge.m1 r4, r2,
//! u6.w0`, `LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^`, one `BRANCHZ`). The walk
//! takes the second test as one more pending test of the first
//! ([`super::Kj::pend`]), which it did only when no local changed between
//! them.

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
