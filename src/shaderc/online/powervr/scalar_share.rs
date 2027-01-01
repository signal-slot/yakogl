// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Scalar operations a fragment program repeats for each component, computed
//! once (issue #1199).
//!
//! The front end works on vectors: `refract`'s `k`, its square root and the
//! `k < 0` test, `normalize`'s reciprocal length and the `1 / w` of
//! `v.xyz / v.w` are scalars copied across the lanes, and selection makes a
//! group a lane of each. `prepare::share_common` merges such groups, but
//! takes no fixed temporary as a source, and in a fragment program every
//! varying is one (`chain::build_fragment_once`). So the first product of a
//! varying stays one a lane, each in a value of its own, and nothing computed
//! from it has equal sources either: one varying at the start of a chain
//! keeps the whole chain threefold.
//!
//! [`share_scalars`] runs before `share_common` and merges two groups when
//! the later one must compute the same bits:
//! * the operation, its type and every source with its modifiers are equal,
//!   the sources named after the merges before it;
//! * the earlier group runs wherever the later one does: before it in the
//!   same arm and loop body, or in one around them;
//! * nothing between the two writes a source. When a loop starts between
//!   them, nothing after the earlier group does: a later pass would read the
//!   new value;
//! * it is arithmetic or a move ([`repeatable`]): no look-up, derivative,
//!   discard, predicate or memory read.
//!
//! A merged value lives longer, which may cost registers, and it moves the
//! allocator's choices: the chain keeps the merged program only when it is
//! shorter and takes no more temporaries (`chain::build_fragment_with`).

use super::prepare::PrepareError;
use super::sel::{Bank, MachineOp, PredArm, SelDst, SelGroup, SelOp, SelSrc, VReg};
use super::select::Selected;
use crate::shaderc::online::arena::{AVec, Arena};
use crate::shaderc::online::ir::AluOp;

/// May an operation be merged with an equal one: is its value a function of
/// its sources alone, in this fragment alone? The machine operations are
/// those `prepare::pure_machine` names.
fn repeatable(op: SelOp) -> bool {
    use MachineOp as M;
    match op {
        SelOp::Alu(a) => !matches!(a, AluOp::Fddx | AluOp::Fddy),
        SelOp::Copy => true,
        SelOp::Machine(m) => matches!(
            m,
            M::Ubfe | M::Ushr | M::Tstz | M::Iabs | M::Fsat | M::U2f | M::F2u | M::Uge | M::UmulHi | M::Scmp(_)
        ),
        _ => false,
    }
}

/// Is `s` in a file whose registers hold their value until a group writes
/// them ([`writes`])? Not `idx0`, which an index write changes.
fn stable(s: &SelSrc) -> bool {
    match s {
        SelSrc::Virtual { .. } | SelSrc::Imm(_) => true,
        SelSrc::Fixed { bank, .. } => matches!(bank, Bank::Temp | Bank::Shared | Bank::Special | Bank::VtxIn),
    }
}

/// Does `g` write the register `s` reads?
fn writes(g: &SelGroup, s: &SelSrc) -> bool {
    let run = |first: u32, at: u32| (first..first + g.op.dst_width()).contains(&at);
    match (g.dst, s) {
        (Some(SelDst::Virtual(d)), SelSrc::Virtual { v, .. }) => run(d.0, v.0),
        (Some(SelDst::Fixed { bank: d, reg: r }), SelSrc::Fixed { bank, reg, .. }) => {
            d == *bank && run(u32::from(r), u32::from(*reg))
        }
        _ => false,
    }
}

fn reads(g: &SelGroup, v: VReg) -> bool {
    g.srcs.iter().flatten().any(|s| matches!(s, SelSrc::Virtual { v: x, .. } if *x == v))
}

/// A group a later one may be merged into.
#[derive(Clone, Copy)]
struct Kept {
    /// Where it is in the program given.
    at: u32,
    /// Its value.
    dst: VReg,
    /// It, its sources renamed.
    group: SelGroup,
}

/// `sel` with each group that repeats an earlier one removed and its readers
/// pointed at the earlier value (the module's documentation has the rules),
/// and how many of them were arithmetic. Moves are merged for the arithmetic
/// that reads them: a program that repeats nothing else gains nothing (those
/// of glmark2 stayed as long).
///
/// A value written more than once (a local's home, which an `if` or a loop
/// writes), or that is a word of a run read or written whole (a sample's
/// data), keeps its group: its register is not only a name.
pub fn share_scalars<'a>(sel: &Selected<'a>, arena: &'a Arena<'a>) -> Result<(Selected<'a>, u32), PrepareError> {
    let n = sel.vregs as usize;
    /* Per value: how often it is written, 2 for more; 2 in a run too. */
    let defs = arena.alloc_filled(n, 0u8)?;
    let mut mark = |v: VReg, width: u32| {
        for k in 0..width {
            if let Some(d) = defs.get_mut((v.0 + k) as usize) {
                *d = if width > 1 { 2 } else { (*d + 1).min(2) };
            }
        }
    };
    for g in sel.groups {
        if let Some(SelDst::Virtual(v)) = g.dst {
            mark(v, g.op.dst_width());
        }
        for (slot, s) in g.srcs.iter().enumerate() {
            if let (Some(SelSrc::Virtual { v, .. }), w @ 2..) = (s, g.op.src_width(slot)) {
                mark(*v, w);
            }
        }
    }
    let defs: &[u8] = defs;
    let to = arena.alloc_filled(n, VReg(0))?;
    for (i, t) in to.iter_mut().enumerate() {
        *t = VReg(i as u32);
    }
    let rename = |s: SelSrc, to: &[VReg]| match s {
        SelSrc::Virtual { v, mods } => SelSrc::Virtual { v: to.get(v.0 as usize).copied().unwrap_or(v), mods },
        other => other,
    };
    let mut out: AVec<'a, SelGroup> = AVec::with_capacity(arena, sel.groups.len())?;
    let mut kept: AVec<'a, Kept> = AVec::new();
    /* Per open arm or loop, innermost last: how many of `kept` came before
     * it, and where the loop starts (`u32::MAX` for an arm). What an arm or
     * a loop computes is offered to nothing past its end. */
    let mut open: AVec<'a, (usize, u32)> = AVec::new();
    let mut merged = 0;
    for (j, g) in sel.groups.iter().enumerate() {
        let mut g = *g;
        for s in g.srcs.iter_mut().flatten() {
            *s = rename(*s, to);
        }
        match g.op {
            SelOp::Pred(PredArm::Then) => open.push(arena, (kept.len(), u32::MAX))?,
            SelOp::LoopBegin => open.push(arena, (kept.len(), j as u32))?,
            SelOp::Pred(PredArm::Else | PredArm::End) | SelOp::LoopEnd => {
                let (before, _) = *open
                    .as_slice()
                    .last()
                    .ok_or(PrepareError::Unsupported("an arm's or a loop's end with no start"))?;
                kept.truncate(before);
                if g.op != SelOp::Pred(PredArm::Else) {
                    open.pop();
                }
            }
            _ => {}
        }
        let dst = match g.dst {
            Some(SelDst::Virtual(v)) if defs.get(v.0 as usize) == Some(&1) => v,
            _ => {
                out.push(arena, g)?;
                continue;
            }
        };
        if !repeatable(g.op) || !g.srcs.iter().flatten().all(stable) {
            out.push(arena, g)?;
            continue;
        }
        let holds = |e: &Kept| {
            let looped = open.as_slice().iter().any(|(_, start)| *start != u32::MAX && *start > e.at);
            let end = if looped { sel.groups.len() } else { j };
            let mut between = sel.groups[e.at as usize..end].iter();
            !between.any(|w| g.srcs.iter().flatten().any(|s| writes(w, s)))
        };
        /* the latest equal one: when a source was written since, an earlier
         * one is no better */
        let same =
            kept.as_slice().iter().rev().find(|e| (e.group.op, e.group.ty, e.group.srcs) == (g.op, g.ty, g.srcs));
        /* a loop's next pass may read the value before it is computed again,
         * and would then see the earlier group's new one */
        let early = || sel.groups[..=j].iter().any(|r| reads(r, dst));
        if let Some(e) = same.filter(|e| holds(e) && !early()) {
            to[dst.0 as usize] = e.dst;
            merged += u32::from(g.op != SelOp::Copy);
            continue;
        }
        kept.push(arena, Kept { at: j as u32, dst, group: g })?;
        out.push(arena, g)?;
    }
    let to: &[VReg] = to;
    let outputs = arena.alloc_copy(sel.outputs)?;
    for s in outputs.iter_mut().flat_map(|(_, c)| c.iter_mut().flatten()) {
        *s = rename(*s, to);
    }
    let discard = sel.discard.map(|s| rename(s, to));
    let alpha_to_one = sel.alpha_to_one.map(|(a, f)| (rename(a, to), rename(f, to)));
    // SAFETY: nothing reads the two tables past this point, and nothing
    // returned points into them.
    unsafe {
        arena.give_back(to);
        arena.give_back(defs);
    }
    open.release(arena);
    kept.release(arena);
    let groups = out.into_slice();
    Ok((Selected { groups, vregs: sel.vregs, outputs, inputs: sel.inputs, discard, alpha_to_one }, merged))
}
