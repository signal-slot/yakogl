// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Texture fetches that do not depend on each other share one wait (the
//! feature `pvr-fetch-gang`, not a default feature; the Kconfig option that
//! turns it on is on by default for the AM62P; issue #1199).
//!
//! The chain gives every fetch (`smp`) a wait of its own (`wdf`), as pco
//! does. gl_test case 274 ran the other order on the AM62P
//! (tools/cts/log/2027-01-01-am62p-gltest-f2a4882c and `-rerun`): five
//! fetches behind one wait give the same pixels, bit for bit. In a program
//! of 255 instruction groups the one wait saved 8.4 to 8.7 % of the fragment
//! time on a full-screen quad and 6.5 to 7.3 % on small triangles; in one of
//! 50 groups it cost 11 to 12 % and 6 to 7 %. Two fetches a wait gained at
//! most 1.6 % and lost up to 4.5 %. A second data-return channel was no
//! faster than one.
//!
//! So [`gang_fetches`] moves fetches together only where that run measured a
//! gain, and the chain (`chain::build_fragment_with`) keeps the moved
//! program only when it costs no pixel task:
//!
//! * at least [`MIN_FETCHES`] fetches share the wait, at most
//!   [`MAX_FETCHES`];
//! * the program without the option is at least [`MIN_GROUPS`] groups long;
//! * the moved program is shorter and as many pixel tasks fit the unified
//!   store as before ([`resident_tasks`]); one that no longer fits the
//!   temporaries at all is dropped the same way.
//!
//! # What moves
//!
//! The pass works on the program the allocator is about to place. In a
//! straight run of groups outside every `if` arm and loop, it takes the
//! first fetch and every later one whose operands no group after that first
//! fetch has to compute from a fetched value. Those are the members. The run
//! from the first member to the last one's wait is written again in this
//! order:
//!
//! 1. the groups a later member's operands need, in their order;
//! 2. the members, in their order;
//! 3. one wait;
//! 4. every other group, in its order: what reads a result, a fetch that
//!    depends on one (with its own wait), and whatever neither needs nor is
//!    needed, which stays behind the wait so that no value lives longer than
//!    it has to.
//!
//! Two groups change places only when neither writes a register the other
//! reads or writes, so every register holds at every group the value it held
//! before. Registers are not written once here (a sum is built in place),
//! which is why the rule is on both reads and writes.
//!
//! # What never moves
//!
//! * A group in an `if` arm or a loop, and a fetch across one's edge.
//! * Anything in a program with a discard flag (`Selected::discard`: a
//!   `discard` of the shader's own, or the draw's sample state). The stream
//!   does not say where the flag is written, so such a program is left as it
//!   is, which is more than the rule "no fetch across a discard" asks.
//! * A fetch across a derivative (`dFdx`, `dFdy`), a group that reads or
//!   writes the predicate or the execution mask, a memory load (`ld`), an
//!   indexed uniform read, or any group the list in [`movable`] does not
//!   name: each ends the run.
//!
//! # The registers
//!
//! Data-return channel 0 only: `verify::check_ld_waits` takes any wait as
//! covering both channels, and the second one measured no gain.
//!
//! Members may read one data block (four of glmark2 terrain's five fetches
//! are at one coordinate, `prepare::share_sample_data`): no fetch writes its
//! block, so the block holds the same words for each. With this feature the
//! wait checker lets a fetch read a block another fetch is still waiting on,
//! and still refuses a write to it and any touch of a result. Case 274's
//! fetches each had a block of their own, so **a block read by several
//! fetches before one wait has not run on the board yet**.
//!
//! Every member's results and block stay live to the shared wait
//! (`alloc::mark_runs` keeps them to the next wait, whichever fetch it
//! follows), so the temporaries rise: each member holds four result
//! registers at once.

use super::sel::{Bank, MachineOp, PredArm, SelDst, SelGroup, SelOp, SelSrc};
use super::select::Selected;
use crate::shaderc::online::arena::{AVec, Arena, ArenaError};
use crate::shaderc::online::ir::AluOp;

/// The fewest fetches that share a wait. Case 274 measured five (a gain in
/// the long program) and two (none); four is the task's choice between
/// them, and is not measured.
pub const MIN_FETCHES: usize = 4;

/// The most fetches behind one wait: `verify::check_ld_waits` holds sixteen
/// register runs, two a fetch.
pub const MAX_FETCHES: usize = 8;

/// The shortest program, in instruction groups as built without the option
/// (iterators and output code included, as case 274 counts its forms),
/// whose fetches are moved.
///
/// **Not measured.** Case 274 measured a loss at 50 groups and a gain at
/// 255, and nothing between: 150 is near the middle. glmark2 terrain's drawn
/// fragment program (about 190 groups) is above it; its blurs (53 and 88),
/// desktop's (about 100) and effect2d's (about 80 and 120) are below.
pub const MIN_GROUPS: usize = 150;

/// The temporaries one instance slot has (`rogue_hw_utils.h`
/// `rogue_get_unified_store_temps_per_instance` for the BXS-4-64: a store
/// 256 deep in 8 banks, less the reserved lines).
const STORE_TEMPS: u32 = 1792;
/// A program's temporaries are allocated in steps of this many
/// (`ROGUE_PDS_US_TEMP_ALLOCATION_GRANULARITY`).
const TEMP_STEP: u32 = 8;
/// The slots a USC has (`bxs-4-64.h` `usc_slots`): no more tasks than that.
const USC_SLOTS: u32 = 64;

/// How many pixel tasks of a program with `temps` temporaries fit the
/// unified store at once: the store's temporaries over two instance groups
/// a task (`rogue_get_instance_groups_per_slot`), each holding the
/// program's count rounded up to the allocation step. 33 temporaries give
/// 22 tasks, as 40 do; 41 give 18.
pub fn resident_tasks(temps: u16) -> u32 {
    let held = u32::from(temps).max(1).div_ceil(TEMP_STEP) * TEMP_STEP;
    (STORE_TEMPS / (2 * held)).min(USC_SLOTS)
}

#[cfg(feature = "host-test")]
static OFF: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Host tests: turn the pass off (`false`) or on again in a build that has
/// the feature, so that one test can compile a shader both ways. Returns
/// what it was.
#[cfg(feature = "host-test")]
pub fn set_enabled(on: bool) -> bool {
    !OFF.swap(!on, core::sync::atomic::Ordering::SeqCst)
}

fn enabled() -> bool {
    #[cfg(feature = "host-test")]
    {
        !OFF.load(core::sync::atomic::Ordering::SeqCst)
    }
    #[cfg(not(feature = "host-test"))]
    {
        true
    }
}

/// A run of registers in the pass's numbering: the virtual registers, then
/// the temporaries a group names directly (an iterated varying's).
type Run = core::ops::Range<usize>;

/// The temporaries a group may name directly.
const FIXED_TEMPS: usize = 256;

/// A set of registers, a bit each.
struct Set<'a>(&'a mut [u32]);

impl Set<'_> {
    fn clear(&mut self) {
        self.0.fill(0);
    }
    fn add(&mut self, r: Run) {
        for k in r {
            self.0[k / 32] |= 1 << (k % 32);
        }
    }
    fn any(&self, r: Run) -> bool {
        r.into_iter().any(|k| self.0[k / 32] & (1 << (k % 32)) != 0)
    }
}

/// The registers `g` writes and reads, or `None` when it names a register
/// the pass does not follow (another file's as a destination, the index
/// register, a number past the set).
fn regs(g: &SelGroup, vregs: usize) -> Option<(Option<Run>, [Option<Run>; 3])> {
    let run = |first: usize, width: u32| {
        let r = first..first + width as usize;
        (r.end <= vregs + FIXED_TEMPS).then_some(r)
    };
    let fixed = |reg: u16, width: u32| {
        (usize::from(reg) + width as usize <= FIXED_TEMPS).then(|| run(vregs + usize::from(reg), width)).flatten()
    };
    let write = match g.dst {
        None => None,
        Some(SelDst::Virtual(v)) => Some(run(v.0 as usize, g.op.dst_width()).filter(|r| r.end <= vregs)?),
        Some(SelDst::Fixed { bank: Bank::Temp, reg }) => Some(fixed(reg, g.op.dst_width())?),
        Some(SelDst::Fixed { .. }) => return None,
    };
    let mut reads = [None, None, None];
    for (slot, s) in g.srcs.iter().enumerate() {
        reads[slot] = match *s {
            None | Some(SelSrc::Imm(_)) => None,
            Some(SelSrc::Virtual { v, .. }) => {
                Some(run(v.0 as usize, g.op.src_width(slot)).filter(|r| r.end <= vregs)?)
            }
            Some(SelSrc::Fixed { bank: Bank::Temp, reg, .. }) => Some(fixed(reg, g.op.src_width(slot))?),
            Some(SelSrc::Fixed { bank: Bank::Idx0, .. }) => return None,
            /* the shared, coefficient, vertex input and special files:
             * nothing the pass moves writes them */
            Some(SelSrc::Fixed { .. }) => None,
        };
    }
    Some((write, reads))
}

/// A group that may change places with another: its value is a function of
/// the registers [`regs`] names and it writes one of them. Not a derivative
/// (its value is the neighbouring pixels' too), nor anything that reads or
/// writes the predicate, the execution mask or memory; the machine
/// operations are `prepare.rs`'s `pure_machine` list.
fn movable(g: &SelGroup, vregs: usize) -> bool {
    use MachineOp as M;
    let op = match g.op {
        SelOp::Alu(a) => !matches!(a, AluOp::Fddx | AluOp::Fddy),
        SelOp::Copy => true,
        SelOp::Machine(
            M::Ubfe | M::Ushr | M::Tstz | M::Iabs | M::Fsat | M::U2f | M::F2u | M::Uge | M::UmulHi | M::Scmp(_),
        ) => true,
        _ => false,
    };
    op && regs(g, vregs).is_some_and(|(write, _)| write.is_some())
}

/// Is `groups[i]` a fetch the pass may move: an `smp` with its wait right
/// after it, whose registers [`regs`] follows?
fn fetch(groups: &[SelGroup], i: usize, vregs: usize) -> bool {
    matches!(groups[i].op, SelOp::Sample { .. })
        && groups.get(i + 1).is_some_and(|w| w.op == SelOp::WaitData)
        && regs(&groups[i], vregs).is_some_and(|(write, reads)| write.is_some() && reads[1].is_some())
}

/* What a group of the run being written again is. */
const BEFORE: u8 = 1;
const MEMBER: u8 = 2;
const WAIT: u8 = 3;
const AFTER: u8 = 4;

/// The pass's scratch: the class of each group, and four register sets.
struct Work<'a> {
    class: &'a mut [u8],
    /// Written, and read, by the members and the groups kept behind them.
    held_w: Set<'a>,
    held_r: Set<'a>,
    /// Written, and read, by the later members and what they need.
    need_w: Set<'a>,
    need_r: Set<'a>,
}

/// The members of a gang that starts at the fetch `start` of the run ending
/// before `end`: classes `work.class[start..=last]`, and `last`, the last
/// member's wait. `None` when fewer than [`MIN_FETCHES`] can share the wait.
fn members(groups: &[SelGroup], start: usize, end: usize, vregs: usize, work: &mut Work<'_>) -> Option<usize> {
    let of = |i: usize| regs(&groups[i], vregs).unwrap_or((None, [None, None, None]));
    work.held_w.clear();
    work.held_r.clear();
    let (mut n, mut last) = (0, start);
    let mut i = start;
    while i < end {
        let (write, reads) = of(i);
        /* free of everything held: it may go in front of it */
        let free = !reads.iter().flatten().any(|r| work.held_w.any(r.clone()))
            && !write.iter().any(|w| work.held_w.any(w.clone()) || work.held_r.any(w.clone()));
        let is_fetch = fetch(groups, i, vregs);
        let class = match (is_fetch, free) {
            (true, true) if n < MAX_FETCHES => MEMBER,
            (false, true) => BEFORE,
            _ => AFTER,
        };
        if class != BEFORE {
            reads.iter().flatten().for_each(|r| work.held_r.add(r.clone()));
            write.iter().for_each(|w| work.held_w.add(w.clone()));
        }
        work.class[i] = class;
        if is_fetch {
            work.class[i + 1] = if class == MEMBER { WAIT } else { AFTER };
            if class == MEMBER {
                n += 1;
                last = i + 1;
            }
            i += 1;
        }
        i += 1;
    }
    if n < MIN_FETCHES {
        return None;
    }
    /* Of the groups free to go in front, only those a later member needs
     * do; the others stay behind the wait, in their places among the
     * groups there. One may stay only if it changes places with no later
     * member and no later group that goes in front. */
    work.need_w.clear();
    work.need_r.clear();
    for i in (start..=last).rev() {
        let (write, reads) = of(i);
        let stays = work.class[i] == BEFORE
            && !write.iter().any(|w| work.need_r.any(w.clone()) || work.need_w.any(w.clone()))
            && !reads.iter().flatten().any(|r| work.need_w.any(r.clone()));
        if stays {
            work.class[i] = AFTER;
        } else if matches!(work.class[i], BEFORE | MEMBER) {
            reads.iter().flatten().for_each(|r| work.need_r.add(r.clone()));
            write.iter().for_each(|w| work.need_w.add(w.clone()));
        }
    }
    Some(last)
}

/// `sel` with its independent fetches moved behind shared waits (the module
/// text says which and how), and how many waits now serve several fetches.
/// With `apply` clear the program is returned as it was and only counted:
/// the chain asks first, and builds the moved program only for a program
/// long enough.
pub(super) fn gang_fetches<'a>(
    sel: Selected<'a>,
    a: &'a Arena<'a>,
    apply: bool,
) -> Result<(Selected<'a>, usize), ArenaError> {
    let groups = sel.groups;
    let vregs = sel.vregs as usize;
    if !enabled()
        || sel.discard.is_some()
        || (0..groups.len()).filter(|&i| fetch(groups, i, vregs)).count() < MIN_FETCHES
    {
        return Ok((sel, 0));
    }
    let words = (vregs + FIXED_TEMPS).div_ceil(32);
    let mut work = Work {
        class: a.alloc_filled(groups.len(), 0u8)?,
        held_w: Set(a.alloc_filled(words, 0u32)?),
        held_r: Set(a.alloc_filled(words, 0u32)?),
        need_w: Set(a.alloc_filled(words, 0u32)?),
        need_r: Set(a.alloc_filled(words, 0u32)?),
    };
    let mut out: AVec<'a, SelGroup> = AVec::new();
    if apply {
        out = AVec::with_capacity(a, groups.len())?;
    }
    let mut gangs = 0;
    /* how deep in `if` arms and loops the walk is */
    let mut depth = 0usize;
    let mut i = 0;
    while i < groups.len() {
        match groups[i].op {
            SelOp::LoopBegin | SelOp::Pred(PredArm::Then) => depth += 1,
            SelOp::LoopEnd | SelOp::Pred(PredArm::End) => depth = depth.saturating_sub(1),
            _ => {}
        }
        /* the straight run from a fetch at `i`: fetches with their waits
         * and groups that may move */
        let mut end = i;
        if depth == 0 && fetch(groups, i, vregs) {
            while end < groups.len() {
                if fetch(groups, end, vregs) {
                    end += 2;
                } else if movable(&groups[end], vregs) {
                    end += 1;
                } else {
                    break;
                }
            }
        }
        let Some(last) = (end > i).then(|| members(groups, i, end, vregs, &mut work)).flatten() else {
            if apply {
                out.push(a, groups[i])?;
            }
            i += 1;
            continue;
        };
        gangs += 1;
        if apply {
            for class in [BEFORE, MEMBER, WAIT, AFTER] {
                for k in i..=last {
                    /* one wait for all of them: the last member's */
                    if work.class[k] == class && (class != WAIT || k == last) {
                        out.push(a, groups[k])?;
                    }
                }
            }
        }
        i = last + 1;
    }
    if !apply || gangs == 0 {
        return Ok((sel, gangs));
    }
    Ok((Selected { groups: out.into_slice(), ..sel }, gangs))
}
