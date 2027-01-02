// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.

//! Where a draw's CPU time goes, step by step, on the OSAL's clock, reported
//! to the OSAL in nanoseconds.
//!
//! A lap reads the OSAL's raw counter where it has one (OSAL_QUERY_CYCLES)
//! and sums counter ticks; the scope's sums are converted to nanoseconds
//! once, when it is reported, so a lap costs no division. An OSAL without a
//! raw counter is asked once and then timed with `osal::clock_ns`
//! (OSAL_QUERY_CLOCK_NS), in nanoseconds throughout.
//!
//! A build with `YAKOGL_DRAW_STEP_STATS=n` in cargo's environment
//! (CONFIG_YAKOGL_DRAW_STEP_STATS=n, capi/yakogl_capi.cmake) has no timer:
//! [`Timer`]'s and [`Call`]'s functions are empty, so the laps compile to
//! nothing.
//!
//! The question it answers: the i.MX8MP cluster's frame 2 spent about
//! 2.75 s inside glDraw* with the online compiler, none of it compiling and
//! about none of it waiting for the GPU (CHECK_RUN, 2026-10-05). The GL
//! core's `build_common`, the GC7000 backend's `draw_one`, the PowerVR
//! backend's `pvr_backend_draw`, the Mali backend's `mali_draw` and the V3D
//! 4.2 backend's `v3d_draw` each cut their work into [`Step`]s with a
//! [`Timer`]. When the outermost timer of a
//! scope ends, the scope's steps go to the OSAL in one
//! OSAL_QUERY_DRAW_STATS ([`OsalDrawStats`]); the OSAL keeps the totals and
//! an application reads them there (zephyr_timing.c `osal_draw_stats`), as
//! it reads the OSAL's GPU waits. The library keeps no totals and exports
//! nothing of its own for it.
//!
//! Where the OSAL reads the CPU's PMU (OSAL_QUERY_PMU_READ: the Zephyr
//! OSALs with CONFIG_YAKOGL_DRAW_STEP_PMU), each lap also reads the cycle
//! and event counters, and the scope's counts per step go to the OSAL in one
//! OSAL_QUERY_DRAW_PMU ([`OsalDrawPmu`]) next to the times, which an
//! application reads with `osal_draw_pmu`. The question it answers: whether
//! a step's time on the board is instructions, cache refills or neither.
//! [`OsalDrawStats`] stays as it is; an OSAL that reads no PMU refuses
//! the first read (-ENOTSUP) and is not asked again.
//!
//! The buffer upload calls are timed the same way, each as a scope of its own
//! under its own step ([`Call`]): glMapBufferRange and glMapBufferOES;
//! glUnmapBuffer, its OES name and glFlushMappedBufferRange; glBufferData and
//! glBufferSubData. Such a scope's report says so
//! ([`OsalDrawStats::upload`]), so that a reader that counts draws leaves it
//! out.
//!
//! A step's time is exclusive: a draw nested inside another step (a
//! pending clear the GL core draws on its own) is counted under its own
//! steps and taken out of the outer step's, and the scope is reported once,
//! by the outermost timer. A lap that could not read the clock is counted
//! in `untimed`, never as zero time. The PMU counts are exclusive the same
//! way; a lap whose two reads are of different CPUs (the thread moved) is
//! counted in [`OsalDrawPmu::unread`], never as zero.

use crate::osal;
use crate::util::Global;
use core::sync::atomic::{AtomicUsize, Ordering};

/// One timed step. The numbering is `struct osal_draw_stats` ns index:
/// record.rs's CHECK_RUN_STEP_* are the draw's ([`DRAW_STEPS`]) plus
/// [`RECORD_STEP_BASE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Step {
    /// GL core: the draw's target, the program's uploaded code, its
    /// sampler-state and blend variants, and the pending clear's fusion.
    GlProgram = 0,
    /// GL core: the uniform blocks filled and staged.
    GlUniforms,
    /// GL core: the vertex attributes resolved, converted and staged.
    GlAttribs,
    /// GL core: the textures each sampler reads, and the depth a sampled
    /// depth texture is brought up to first (texture.rs `resolve_depth`: the
    /// wait for the kick that rendered it and the copy into its texels).
    GlTextures,
    /// GL core: the fixed-function state.
    GlState,
    /* The back end's steps. A build has one back end (Cargo.toml: exactly
     * one `gpu-*`), so the back ends share these numbers: each says below
     * what it counts under them. One set keeps the steps within the
     * record's 4-bit step field (record.rs CHECK_RUN_STEP_MAX), which a set
     * per back end would not. */
    /// The back end's checks and bookkeeping around its steps below. Mali:
    /// the draw's checks and its programs' records (arch 10), or the
    /// programs' tables for the draw (arch 7). V3D 4.2: the draw's checks,
    /// the job's target and the draw's job state.
    BackRest,
    /// The depth/stencil surface chosen. GC7000: the draw's owned image
    /// made current, or no surface set for a draw with no depth or stencil.
    /// PowerVR: the frame's depth/stencil
    /// buffers made room for, resolved, seeded and refused. Mali: the clear
    /// and the depth/stencil buffer (the wait for the frames before depth
    /// texels the CPU wrote are copied is here); on arch 7 also the frame
    /// opened (one of another target ended). V3D 4.2: a job ended and
    /// submitted (a wait for a kick is here) or begun, with its depth/stencil
    /// buffers, the depth texels seeded and the clears.
    BackDs,
    /// The textures' data or state the draw needs. GC7000: the back end has
    /// no work in it (the texture state is written with the draw, under
    /// BackEmit). PowerVR: the texture descriptors of
    /// both stages. Mali arch 10: the textures of both stages staged and the
    /// depth a sampled depth texture reads (the wait for the kick that
    /// rendered a texture the draw copies is here). V3D 4.2: the stale tiled
    /// copies dropped, and the texture units of both stages: their images,
    /// states and samplers.
    BackTextures,
    /// A frame submitted and the next opened (a wait for a kick is here),
    /// and, on the GC7000, memory for a draw too large for the arena. Mali: the
    /// draw's programs found in the frame, or uploaded into it; on arch 10
    /// also a frame ended and the next opened, with the wait for its slot.
    /// V3D 4.2: the program's three stages found and checked, or its
    /// render-target variant built; a submit is not here but under BackDs.
    BackFrame,
    /// The uniforms and uniform blocks. GC7000: each stage's uniforms taken
    /// for the draw, and what its code loads from memory readied (a uniform
    /// array read at a run-time index copied; a block's bound range used in
    /// place, or copied); the constant registers are written into the stream
    /// under BackEmit.
    /// PowerVR: the snapshots, the block address pairs and the
    /// common-store DMA programs that fill the shared registers. Mali: the two
    /// stages' words put together. V3D 4.2 counts nothing here: its job
    /// builder writes the uniform streams (BackEmit).
    BackUniforms,
    /// The vertex input and the indices. PowerVR: the staged indices and
    /// arrays copied into the arena and the vertex-fetch PDS program. Mali: the
    /// attributes and the indices staged, and on arch 7 the textures. V3D
    /// 4.2: the client arrays and indices staged.
    BackVertex,
    /// The draw's state and commands. GC7000: the clear and the draw
    /// written into the stream. PowerVR: the fragment kick and varying PDS
    /// programs, the PPP state block, the depth-bias and scissor tables and
    /// the VDM words. Mali: the descriptors and the jobs. V3D 4.2: the C job
    /// builder `v3d_job_draw` (uniform streams, records and packets).
    BackEmit,
    /* The upload calls' steps, after the draw's: the record numbers the
     * draw's only and counts these calls with its other timed GL calls
     * (record.rs CHECK_RUN_STEP_GL_CALLS). Each is the whole call, so it
     * includes any wait for the GPU inside it: the calls wait for no kick
     * themselves, but the OSAL may, where it allocates or frees GPU memory
     * (new storage, a copy on write) or writes memory the CPU has no view
     * of. */
    /// glMapBufferRange and glMapBufferOES.
    GlMapBuffer,
    /// glUnmapBuffer, glUnmapBufferOES and glFlushMappedBufferRange.
    GlUnmapBuffer,
    /// glBufferData and glBufferSubData.
    GlBufferData,
}

/// How many [`Step`]s there are.
pub const STEPS: usize = Step::GlBufferData as usize + 1;

/// How many of them are a draw's: the first ones, up to [`Step::BackEmit`].
pub const DRAW_STEPS: usize = Step::BackEmit as usize + 1;

/// record.rs numbers the draw's steps after its two the application measures
/// itself (the other GL calls, and glDraw* outside these steps).
pub const RECORD_STEP_BASE: u32 = 2;

/// `struct osal_draw_stats` (osal_internal.h): one scope's time per step.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalDrawStats {
    pub ns: [u64; STEPS],
    /// Laps either end of which the clock could not read.
    pub untimed: u32,
    /// 1: the scope is a buffer upload call ([`Call`]), not a draw.
    pub upload: u32,
}
/* zephyr_timing.c pins the C side to the same size: 8 * OSAL_DRAW_STEPS + 8 */
const _: () = assert!(STEPS == 15 && core::mem::size_of::<OsalDrawStats>() == 8 * STEPS + 8);

/// `struct osal_cycles` (osal_internal.h): the raw counter at one moment.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalCycles {
    pub cycles: u64,
    /// The counter's rate, ticks a second: the same at every read.
    pub hz: u64,
}
/* zephyr_timing.c pins the C side to the same size */
const _: () = assert!(core::mem::size_of::<OsalCycles>() == 16);

/// `ticks` of a `hz` counter in nanoseconds, rounded down, as zephyr_timing.c
/// converts its clock: whole seconds and the remainder apart, as the ticks
/// times 1e9 overflow 64 bits after minutes.
fn ticks_to_ns(ticks: u64, hz: u64) -> u64 {
    match ticks.checked_mul(1_000_000_000) {
        /* one division: a scope's sums are far below the overflow */
        Some(t) => t / hz,
        None => (ticks / hz).wrapping_mul(1_000_000_000).wrapping_add(ticks % hz * 1_000_000_000 / hz),
    }
}

/// The PMU counters a lap reads: [0] the cycle counter, [1..] the event
/// counters (`OSAL_PMU_COUNTERS`, osal_internal.h).
pub const PMU_COUNTERS: usize = 7;

/// `struct osal_pmu_read` (osal_internal.h): the counters at one moment.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalPmuRead {
    /// [0] 64 bits wide, the event counters 32 ([`pmu_delta`]).
    pub count: [u64; PMU_COUNTERS],
    /// The CPU whose counters these are.
    pub cpu: u32,
    pub reserved: u32,
}

/// `struct osal_draw_pmu` (osal_internal.h): one scope's PMU counts per
/// step.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalDrawPmu {
    pub count: [[u64; PMU_COUNTERS]; STEPS],
    /// The event of each counter: the OSAL fills it in for the application;
    /// the library reports 0.
    pub event: [u32; PMU_COUNTERS],
    /// Laps whose counts were not kept (the reads of two CPUs, or one read
    /// missing).
    pub unread: u32,
}
/* zephyr_timing.c pins the C side to the same sizes */
const _: () = assert!(
    PMU_COUNTERS == 7
        && core::mem::size_of::<OsalPmuRead>() == 8 * PMU_COUNTERS + 8
        && core::mem::size_of::<OsalDrawPmu>() == 8 * STEPS * PMU_COUNTERS + 4 * PMU_COUNTERS + 4
);

/// Counter `c`'s count from `from` to `to`: the cycle counter is 64 bits
/// wide (PMCR_EL0.LC), the PMUv3 event counters 32, so theirs is taken
/// modulo 2^32 (a lap of more than 2^32 events, seconds of a 1.4 GHz core,
/// would read short).
pub fn pmu_delta(c: usize, from: u64, to: u64) -> u64 {
    if c == 0 {
        to.wrapping_sub(from)
    } else {
        u64::from((to as u32).wrapping_sub(from as u32))
    }
}

/// The scope being timed: its steps so far, the running sum the exclusive
/// laps subtract from, and how many timers are live in it; the same for the
/// PMU counts, and whether any lap read the PMU. Until the report, `stats.ns`
/// and `sum` are in the clock's ticks: of a `hz` counter, or nanoseconds
/// where `hz` is 0.
struct Scope {
    stats: OsalDrawStats,
    sum: u64,
    hz: u64,
    depth: u32,
    pmu: OsalDrawPmu,
    pmu_sum: [u64; PMU_COUNTERS],
    pmu_any: bool,
}

static SCOPE: Global<Scope> = Global::new(Scope {
    stats: OsalDrawStats { ns: [0; STEPS], untimed: 0, upload: 0 },
    sum: 0,
    hz: 0,
    depth: 0,
    pmu: OsalDrawPmu { count: [[0; PMU_COUNTERS]; STEPS], event: [0; PMU_COUNTERS], unread: 0 },
    pmu_sum: [0; PMU_COUNTERS],
    pmu_any: false,
});

fn scope() -> &'static mut Scope {
    // SAFETY: single-threaded by contract (the GL entry points); each
    // function here takes it once and lets go before it returns.
    unsafe { SCOPE.get() }
}

/// The OSAL table (`osal::g_osal`'s address) whose first report answered
/// -ENOTSUP, or 0. While the installed table is that one nothing is timed
/// or reported: no clock reads, no laps, no report. Another table (an OSAL
/// installed later, one that may keep totals) is a new answer, so it is
/// asked again.
static OFF_FOR: AtomicUsize = AtomicUsize::new(0);

/// As [`OFF_FOR`], for the raw counter (OSAL_QUERY_CYCLES).
static CYCLES_OFF_FOR: AtomicUsize = AtomicUsize::new(0);

/// As [`OFF_FOR`], for the PMU reads (OSAL_QUERY_PMU_READ).
static PMU_OFF_FOR: AtomicUsize = AtomicUsize::new(0);

fn ops_id() -> usize {
    osal::ops().map_or(0, |o| o as *const osal::OsalOps as usize)
}

/// The installed OSAL has said it keeps no totals.
fn off() -> bool {
    off_for(&OFF_FOR)
}

/// The installed OSAL is the one `which` names (it said no).
fn off_for(which: &AtomicUsize) -> bool {
    let id = which.load(Ordering::Relaxed);
    if id == 0 {
        return false;
    }
    if id == ops_id() {
        return true;
    }
    which.store(0, Ordering::Relaxed);
    false
}

/// The clock now, as (ticks, rate): the raw counter and its rate, or, where
/// the OSAL has none, nanoseconds and 0. Its first refusal of the counter
/// stops the asking, as [`OFF_FOR`] the timing. `None`: no clock.
fn now() -> Option<(u64, u64)> {
    if !off_for(&CYCLES_OFF_FOR) {
        match osal::cycles() {
            Ok(c) if c.hz != 0 => return Some((c.cycles, c.hz)),
            _ => CYCLES_OFF_FOR.store(ops_id(), Ordering::Relaxed),
        }
    }
    osal::clock_ns().map(|ns| (ns, 0))
}

/// The PMU counters now, or `None` where the OSAL reads none: its first
/// refusal (-ENOTSUP, or any error) stops the reads, as [`OFF_FOR`] the
/// timing.
fn pmu_now() -> Option<OsalPmuRead> {
    if off_for(&PMU_OFF_FOR) {
        return None;
    }
    let r = osal::pmu_read().ok();
    if r.is_none() {
        PMU_OFF_FOR.store(ops_id(), Ordering::Relaxed);
    }
    r
}

/// `false` where the build's environment says
/// `YAKOGL_DRAW_STEP_STATS=n` (the module's note).
const COMPILED: bool = match option_env!("YAKOGL_DRAW_STEP_STATS") {
    Some(v) => !matches!(v.as_bytes(), b"n"),
    None => true,
};

/// Times consecutive steps: each [`Timer::lap`] counts the time since the
/// previous lap (or [`Timer::start`]) under a step, less what nested timers
/// counted meanwhile. The outermost timer reports the scope when it ends.
pub struct Timer {
    /// Whether the OSAL keeps totals ([`off`]), asked once a timer: most
    /// builds keep none, and a draw has some fifteen laps.
    on: bool,
    /// The clock's ticks at the last lap.
    at: Option<u64>,
    counted: u64,
    pmu_at: Option<OsalPmuRead>,
    pmu_counted: [u64; PMU_COUNTERS],
}

impl Timer {
    #[inline(always)]
    pub fn start() -> Timer {
        if COMPILED {
            Timer::start_timed()
        } else {
            Timer { on: false, at: None, counted: 0, pmu_at: None, pmu_counted: [0; PMU_COUNTERS] }
        }
    }

    fn start_timed() -> Timer {
        let s = scope();
        s.depth += 1;
        let on = !off();
        let (at, pmu_at) = if on { (now(), pmu_now()) } else { (None, None) };
        let at = at.map(|(ticks, hz)| {
            s.hz = hz;
            ticks
        });
        Timer { on, at, counted: s.sum, pmu_at, pmu_counted: s.pmu_sum }
    }

    /// The time since the last lap, less any nested timer's, under `step`.
    #[inline(always)]
    pub fn lap(&mut self, step: Step) {
        if COMPILED && self.on {
            self.lap_timed(step);
        }
    }

    fn lap_timed(&mut self, step: Step) {
        let read = now();
        let s = scope();
        let now = read.map(|(ticks, hz)| {
            s.hz = hz;
            ticks
        });
        match (self.at, now) {
            (Some(a), Some(b)) => {
                let nested = s.sum.wrapping_sub(self.counted);
                let own = b.saturating_sub(a).saturating_sub(nested);
                s.stats.ns[step as usize] = s.stats.ns[step as usize].wrapping_add(own);
                s.sum = s.sum.wrapping_add(own);
            }
            _ => s.stats.untimed = s.stats.untimed.wrapping_add(1),
        }
        self.at = now;
        self.counted = s.sum;
        /* without a PMU the counts are not touched */
        if self.pmu_at.is_some() || !off_for(&PMU_OFF_FOR) {
            self.lap_pmu(step);
        }
    }

    /// [`Timer::lap`]'s PMU counts. Apart from the lap, which without a PMU
    /// then keeps no room for the counters.
    #[inline(never)]
    fn lap_pmu(&mut self, step: Step) {
        let pmu = pmu_now();
        let s = scope();
        match (self.pmu_at, pmu) {
            (None, None) => {}
            (Some(a), Some(b)) if a.cpu == b.cpu => {
                let row = &mut s.pmu.count[step as usize];
                for (c, total) in row.iter_mut().enumerate() {
                    let nested = s.pmu_sum[c].wrapping_sub(self.pmu_counted[c]);
                    let own = pmu_delta(c, a.count[c], b.count[c]).saturating_sub(nested);
                    *total = total.wrapping_add(own);
                    s.pmu_sum[c] = s.pmu_sum[c].wrapping_add(own);
                }
                s.pmu_any = true;
            }
            _ => {
                s.pmu.unread = s.pmu.unread.wrapping_add(1);
                s.pmu_any = true;
            }
        }
        self.pmu_at = pmu;
        self.pmu_counted = s.pmu_sum;
    }
}

/// Times one upload call as a whole, from [`Call::start`] to the end of the
/// guard's scope, whichever way the call returns: less what nested timers
/// counted, under its step.
pub struct Call {
    timer: Timer,
    step: Step,
}

impl Call {
    pub fn start(step: Step) -> Call {
        let timer = Timer::start();
        let s = scope();
        if COMPILED && s.depth == 1 {
            s.stats.upload = 1;
        }
        Call { timer, step }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        /* the timer's own drop, which reports, follows */
        self.timer.lap(self.step);
    }
}

impl Drop for Timer {
    #[inline(always)]
    fn drop(&mut self) {
        if COMPILED {
            self.end();
        }
    }
}

impl Timer {
    /// The end of a timer: the outermost one reports the scope.
    fn end(&mut self) {
        let s = scope();
        s.depth -= 1;
        if s.depth != 0 {
            return;
        }
        s.sum = 0;
        let hz = core::mem::take(&mut s.hz);
        let pmu_any = core::mem::take(&mut s.pmu_any);
        /* reported where they are summed, then cleared for the next scope */
        if !off() {
            if hz != 0 {
                for ns in s.stats.ns.iter_mut().filter(|ns| **ns != 0) {
                    *ns = ticks_to_ns(*ns, hz);
                }
            }
            /* an OSAL that keeps no totals answers -ENOTSUP: stop timing */
            if osal::report_draw_stats(&mut s.stats) == -crate::util::ENOTSUP {
                OFF_FOR.store(ops_id(), Ordering::Relaxed);
            }
            if pmu_any && osal::report_draw_pmu(&mut s.pmu) == -crate::util::ENOTSUP {
                PMU_OFF_FOR.store(ops_id(), Ordering::Relaxed);
            }
        }
        s.stats = OsalDrawStats::default();
        /* the PMU counts are large: cleared only when a lap wrote them */
        if pmu_any {
            s.pmu = OsalDrawPmu::default();
            s.pmu_sum = [0; PMU_COUNTERS];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{pmu_delta, ticks_to_ns};

    /// Ticks to nanoseconds, rounded down, at a rate that does not divide a
    /// second (54 MHz), past the point where ticks times 1e9 overflow.
    #[test]
    fn ticks_convert_to_nanoseconds_rounded_down() {
        assert_eq!(ticks_to_ns(1, 54_000_000), 18);
        assert_eq!(ticks_to_ns(27, 54_000_000), 500);
        let hour = 3600 * 54_000_000u64;
        assert_eq!(ticks_to_ns(hour + 1, 54_000_000), 3_600_000_000_018);
    }

    /// The cycle counter wraps at 2^64, an event counter at 2^32: a read
    /// past the wrap is the count since, not a huge number.
    #[test]
    fn a_counters_lap_wraps_at_its_width() {
        assert_eq!(pmu_delta(0, u64::MAX - 1, 3), 5);
        assert_eq!(pmu_delta(1, 0xFFFF_FFFE, 3), 5);
        assert_eq!(pmu_delta(6, 0xFFFF_FFFE, 0x1_0000_0003), 5, "only the low 32 bits count");
        assert_eq!(pmu_delta(0, 3, 0x1_0000_0003), 0x1_0000_0000, "the cycle counter keeps 64 bits");
        assert_eq!(pmu_delta(1, 3, 0x1_0000_0003), 0);
    }
}
