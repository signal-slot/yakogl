// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! draw_steps.rs stops timing once the OSAL has answered -ENOTSUP to a draw
//! stats report (F1 of docs/notes/gl-draw-fixed-cost.md): after that first
//! report a `Timer` makes no clock read and no report. An OSAL that keeps
//! totals is still reported to and its laps counted, and installing another
//! OSAL asks again. With a raw counter (OSAL_QUERY_CYCLES) the laps sum its
//! ticks and the report is their sum in nanoseconds, converted once.
//!
//! The OSAL here is a query hook that counts clock reads and reports.
//!
//! gate: test host-test,gpu-vivante

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use yakogl::draw_steps::{OsalCycles, OsalDrawStats, Step, Timer, STEPS};
use yakogl::osal::{osal_set_ops, OsalOps, OSAL_QUERY_CLOCK_NS, OSAL_QUERY_CYCLES, OSAL_QUERY_DRAW_STATS};

/// The tests share the process-wide OSAL and the counters below.
static SERIAL: Mutex<()> = Mutex::new(());

static CLOCK_READS: AtomicU32 = AtomicU32::new(0);
static REPORTS: AtomicU32 = AtomicU32::new(0);
static CLOCK: AtomicU64 = AtomicU64::new(0);
static LAST_STEP_NS: AtomicU64 = AtomicU64::new(0);

const ENOTSUP: i32 = 95;

/// The raw counter's rate, one that does not divide a second (the Pi 4's).
const HZ: u64 = 54_000_000;
/// The counter of [`CYCLES`], the ticks each read moves it on by, and what it
/// was last reported.
static TICKS: AtomicU64 = AtomicU64::new(0);
static TICK_STEP: AtomicU64 = AtomicU64::new(1);
static REPORTED: Mutex<[u64; STEPS]> = Mutex::new([0; STEPS]);

unsafe extern "C" fn q(what: u32, out: *mut c_void, out_sz: usize, keeps: bool) -> i32 {
    if what == OSAL_QUERY_CLOCK_NS && out_sz == 8 {
        CLOCK_READS.fetch_add(1, Ordering::Relaxed);
        let ns = CLOCK.fetch_add(1000, Ordering::Relaxed);
        // SAFETY: a u64 out-parameter of the size given.
        unsafe { *(out as *mut u64) = ns };
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS && out_sz == core::mem::size_of::<OsalDrawStats>() {
        REPORTS.fetch_add(1, Ordering::Relaxed);
        if !keeps {
            return -ENOTSUP;
        }
        // SAFETY: the library's report of the size checked above.
        let d = unsafe { *(out as *const OsalDrawStats) };
        LAST_STEP_NS.store(d.ns[Step::GlState as usize], Ordering::Relaxed);
        return 0;
    }
    -ENOTSUP
}

unsafe extern "C" fn q_no_totals(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    // SAFETY: forwarded as given.
    unsafe { q(what, out, out_sz, false) }
}

unsafe extern "C" fn q_totals(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    // SAFETY: forwarded as given.
    unsafe { q(what, out, out_sz, true) }
}

const NONE: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: None,
    gpu_free: None,
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: None,
    cache_invd: None,
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};
/// An OSAL with a raw counter, that keeps totals.
unsafe extern "C" fn q_cycles(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    if what == OSAL_QUERY_CYCLES && out_sz == core::mem::size_of::<OsalCycles>() {
        let cycles = TICKS.fetch_add(TICK_STEP.load(Ordering::Relaxed), Ordering::Relaxed);
        // SAFETY: an out-parameter of the size given.
        unsafe { *(out as *mut OsalCycles) = OsalCycles { cycles, hz: HZ } };
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS && out_sz == core::mem::size_of::<OsalDrawStats>() {
        // SAFETY: the library's report of the size checked above.
        let d = unsafe { *(out as *const OsalDrawStats) };
        assert_eq!(d.untimed, 0);
        *REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = d.ns;
        return 0;
    }
    /* the nanosecond clock is counted, and not to be read */
    // SAFETY: forwarded as given.
    unsafe { q(what, out, out_sz, true) }
}

static CYCLES: OsalOps = OsalOps { query: Some(q_cycles), ..NONE };
static NO_TOTALS: OsalOps = OsalOps { query: Some(q_no_totals), ..NONE };
static TOTALS: OsalOps = OsalOps { query: Some(q_totals), ..NONE };

fn install(ops: &'static OsalOps) {
    // SAFETY: serialised by SERIAL; the tables are statics. A draw with
    // no OSAL in between forgets an earlier answer, as another table would.
    unsafe {
        osal_set_ops(core::ptr::null());
        draw(0);
        osal_set_ops(ops);
    }
    CLOCK_READS.store(0, Ordering::Relaxed);
    REPORTS.store(0, Ordering::Relaxed);
}

/// One draw's worth of timer use: a start, `laps` laps, a drop.
fn draw(laps: u32) {
    let mut t = Timer::start();
    for _ in 0..laps {
        t.lap(Step::GlState);
    }
}

fn counts() -> (u32, u32) {
    (CLOCK_READS.load(Ordering::Relaxed), REPORTS.load(Ordering::Relaxed))
}

#[test]
fn after_the_first_enotsup_report_there_are_no_clock_reads_or_reports() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    install(&NO_TOTALS);
    draw(5);
    /* the first draw is timed (start + 5 laps) and its report is refused */
    assert_eq!(counts(), (6, 1));
    for _ in 0..10 {
        draw(5);
    }
    assert_eq!(counts(), (6, 1), "no further clock read or report");
    /* a nested scope is silent too */
    let mut outer = Timer::start();
    draw(3);
    outer.lap(Step::GlProgram);
    drop(outer);
    assert_eq!(counts(), (6, 1));
}

#[test]
fn an_osal_that_keeps_totals_is_timed_and_reported_every_draw() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    install(&TOTALS);
    CLOCK.store(0, Ordering::Relaxed);
    for _ in 0..3 {
        draw(2);
    }
    assert_eq!(counts(), (9, 3), "start + 2 laps and one report, three times");
    /* the clock moves 1000 ns a read: each lap is 1000 ns under its step */
    assert_eq!(LAST_STEP_NS.load(Ordering::Relaxed), 2000);
}

#[test]
fn installing_another_osal_asks_again() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    install(&NO_TOTALS);
    draw(1);
    draw(1);
    assert_eq!(counts(), (2, 1), "off after the first answer");
    install(&TOTALS);
    CLOCK.store(0, Ordering::Relaxed);
    draw(2);
    assert_eq!(counts(), (3, 1), "an OSAL that keeps totals is timed again");
    assert_eq!(LAST_STEP_NS.load(Ordering::Relaxed), 2000);
    /* and back: the earlier table is asked once more, not remembered */
    install(&NO_TOTALS);
    draw(1);
    assert_eq!(counts(), (2, 1));
}

/// `ticks` of the counter in ns, rounded down, computed wide.
fn ns_of(ticks: u64) -> u64 {
    (u128::from(ticks) * 1_000_000_000 / u128::from(HZ)) as u64
}

/// The laps are summed in ticks and converted once: a step's ns is its laps'
/// ticks converted, not a sum of converted laps (a lap of 1 tick is 18.5 ns,
/// so 100 of them are 1851 ns, not 1800), and a nested timer's ticks are
/// still taken out of the outer step.
#[test]
fn a_raw_counters_ticks_are_summed_and_converted_once() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    install(&CYCLES);
    let reported = || *REPORTED.lock().unwrap_or_else(|e| e.into_inner());

    TICK_STEP.store(1, Ordering::Relaxed);
    draw(100);
    assert_eq!(reported()[Step::GlState as usize], ns_of(100));
    assert_eq!(ns_of(100), 1851);

    /* uneven laps under two steps, past where ticks times 1e9 overflow,
     * with a nested timer inside one of the outer laps */
    let big = 1u64 << 40;
    let (mut state, mut program) = (0, 0);
    let mut outer = Timer::start();
    for i in 1..=10u64 {
        TICK_STEP.store(7 * i, Ordering::Relaxed);
        /* the read moves the counter on after answering, so a lap spans the
         * step the read before it set */
        outer.lap(Step::GlState);
        state += if i == 1 { 1 } else { 7 * (i - 1) };
    }
    TICK_STEP.store(big, Ordering::Relaxed);
    outer.lap(Step::GlState);
    state += 70;
    {
        /* its start reads `big` after the outer lap; its two laps, `big`
         * each, are its own */
        let mut inner = Timer::start();
        inner.lap(Step::GlProgram);
        inner.lap(Step::GlProgram);
        program += 2 * big;
    }
    TICK_STEP.store(1, Ordering::Relaxed);
    outer.lap(Step::GlState);
    /* the outer span since its last lap less the nested laps: the read that
     * started the inner timer, and the inner's last lap to this one */
    state += 2 * big;
    drop(outer);
    let got = reported();
    assert_eq!(got[Step::GlState as usize], ns_of(state), "{got:?}");
    assert_eq!(got[Step::GlProgram as usize], ns_of(program), "{got:?}");
    assert_eq!(got.iter().filter(|&&ns| ns != 0).count(), 2, "{got:?}");
    assert_eq!(counts().0, 0, "the nanosecond clock is not read");
}
