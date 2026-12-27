// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OSAL against the G31 model (`gpu::mali::jm::mock`), whose job chains
//! run through the page tables the OSAL built.

use super::*;
use crate::gpu::mali::jm::mock::{Access, JmGpu, BASE};
use crate::gpu::mali::jm::{write_value_job, JOB_TYPE_WRITE_VALUE, WRITE_VALUE_JOB_BYTES};
use crate::gpu::mali::pgtable::ENTRIES;

const PA: u64 = 0x4100_0000;
const HEAP: u64 = 2 << 20;
/// The carve-out's place in the model's memory, after the tables.
const CARVE_AT: u64 = 0x10_0000;

struct Rig {
    g: Box<JmGpu>,
    osal: Osal,
    mem: Mem,
    clock: Clock,
}

/// Microseconds that go by only in the OSAL's own waits, and in the tests'.
#[derive(Clone, Copy)]
struct Clock(u64);

impl Env for Clock {
    fn barrier(&mut self) {}
    fn now_us(&mut self) -> u64 {
        self.0
    }
    fn delay_us(&mut self, us: u32) {
        self.0 += u64::from(us);
    }
    fn read(&mut self, cpu: usize) -> u32 {
        // SAFETY: the OSAL gives addresses inside the carve-out, the model's
        // memory
        unsafe { (cpu as *const u32).read_unaligned() }
    }
}

fn no_delay(_: u32) {}

fn rig_with(heap: u64, carve: u64, window: u64) -> Rig {
    let g = Box::new(JmGpu::g31(1, PA, (CARVE_AT + carve) as usize));
    let mem = Mem {
        regs: BASE,
        tables_pa: PA,
        // nothing here reads the heap: it is mapped, not backed
        heap_pa: 0x8000_0000,
        heap_bytes: heap,
        carve_pa: PA + CARVE_AT,
        carve_cpu: g.mem.borrow_mut()[CARVE_AT as usize..].as_mut_ptr() as usize,
        carve_bytes: carve,
        window_bytes: window,
    };
    let mut r = Rig { g, osal: Osal::new(), mem, clock: Clock(1) };
    r.up().unwrap();
    r
}

fn rig() -> Rig {
    rig_with(HEAP, 20 << 20, 0x1000)
}

impl Rig {
    fn up(&mut self) -> Result<(), UpStop> {
        let mut pages = vec![[0u64; ENTRIES]; table_pages(self.mem.heap_bytes, self.mem.carve_bytes)];
        assert!(pages.len() as u64 * PAGE <= CARVE_AT);
        let r = self.osal.up(&*self.g, &self.mem, &mut pages, &mut || {}, &mut no_delay, &mut JmProbe::default());
        self.g.load(PA, &pages.iter().flatten().flat_map(|d| d.to_le_bytes()).collect::<Vec<u8>>());
        r
    }
    fn submit(&mut self, vertex_tiler: u64, fragment: u64) -> i64 {
        self.osal.submit(&*self.g, Kick { vertex_tiler, fragment }, &mut self.clock)
    }
    fn poll(&mut self, fence: i64) -> i32 {
        self.osal.poll(&*self.g, fence, &mut self.clock)
    }
    fn completed(&mut self) -> i64 {
        self.osal.completed(&*self.g, &mut self.clock)
    }
    fn irq(&mut self) -> bool {
        self.osal.irq(&*self.g, self.clock.0)
    }
    /// The image's wait: a look every 10 us.
    fn wait(&mut self, fence: i64) -> i32 {
        loop {
            match self.poll(fence) {
                1 => self.clock.0 += 10,
                rc => return rc,
            }
        }
    }
    /// A kick and the wait for it: its fence, or why it has none.
    fn run(&mut self, vertex_tiler: u64, fragment: u64) -> i64 {
        let f = self.submit(vertex_tiler, fragment);
        match f {
            1.. if self.wait(f) != 0 => i64::from(self.poll(f)),
            _ => f,
        }
    }
    /// A write-value job in a page of its own: its address, and the address
    /// of the cell it writes.
    fn job(&mut self, value: u64) -> (u64, Alloc) {
        let a = self.osal.alloc(1, false).unwrap();
        let mut b = [0; WRITE_VALUE_JOB_BYTES];
        write_value_job(&mut b, 1, 0, a.gpu + 0x100, value);
        self.g.load(a.phys, &b);
        (a.gpu, a)
    }
    fn cell(&self, a: &Alloc) -> u64 {
        u64::from_le_bytes(self.g.peek(a.phys + 0x100, 8).try_into().unwrap())
    }
}

#[test]
fn the_heap_and_the_carve_out_are_mapped_whole_and_nothing_else_is() {
    let r = rig();
    let pa = |va, how| r.g.translate(0, va, how);
    for off in [0, HEAP - 1] {
        assert_eq!(pa(HEAP_VA + off, Access::Write), Ok(r.mem.heap_pa + off));
        assert!(pa(HEAP_VA + off, Access::Execute).is_err(), "the heap is not executed");
    }
    for off in [0, r.mem.carve_bytes - 1] {
        assert_eq!(pa(CARVE_VA + off, Access::Write), Ok(r.mem.carve_pa + off));
        assert_eq!(pa(CARVE_VA + off, Access::Execute), Ok(r.mem.carve_pa + off));
    }
    for va in [0, HEAP_VA - 1, HEAP_VA + HEAP, CARVE_VA - 1, CARVE_VA + r.mem.carve_bytes] {
        assert!(pa(va, Access::Read).is_err(), "{va:#x}");
    }
    assert_eq!(r.osal.heap(), Some((HEAP_VA, HEAP)));
    assert_eq!(r.osal.ident().unwrap().thread_max_threads, 512);
}

#[test]
fn memory_that_does_not_fit_is_refused_before_a_register_is_written() {
    let good = rig().mem;
    for bad in [
        Mem { heap_bytes: 0, ..good },
        Mem { heap_bytes: HEAP_MAX + PAGE, ..good },
        Mem { carve_bytes: CARVE_MAX + PAGE, ..good },
        Mem { carve_pa: good.carve_pa + 8, ..good },
        Mem { window_bytes: good.carve_bytes, ..good },
    ] {
        let g = JmGpu::g31(1, PA, 4096);
        let mut pages = vec![[0u64; ENTRIES]; 256];
        let r = Osal::new().up(&g, &bad, &mut pages, &mut || {}, &mut no_delay, &mut JmProbe::default());
        assert_eq!(r, Err(UpStop::Memory), "{bad:x?}");
        assert!(g.writes.borrow().is_empty());
    }
    let (g, mut few) = (JmGpu::g31(1, PA, 4096), vec![[0u64; ENTRIES]; 4]);
    let r = Osal::new().up(&g, &good, &mut few, &mut || {}, &mut no_delay, &mut JmProbe::default());
    assert_eq!(r, Err(UpStop::Memory));
}

#[test]
fn a_kick_runs_the_vertex_tiler_chain_then_the_fragment_chain() {
    let mut r = rig();
    let ((a, am), (b, bm)) = (r.job(0x11), r.job(0x22));
    assert_eq!(r.run(a, b), 1);
    assert_eq!(*r.g.ran.borrow(), [(1, a, JOB_TYPE_WRITE_VALUE), (0, b, JOB_TYPE_WRITE_VALUE)]);
    assert_eq!((r.cell(&am), r.cell(&bm)), (0x11, 0x22));
    assert_eq!((r.completed(), r.poll(1), r.poll(2), r.poll(-1)), (1, 0, -EINVAL, -EINVAL));
    // a frame with nothing to draw is a fragment job alone
    assert_eq!(r.run(0, b), 2);
    assert_eq!(r.osal.counts().chains, [2, 1]);
    // no chain, a header off its alignment, one outside the carve-out
    for (v, f) in [(0, 0), (a + 8, b), (a, HEAP_VA), (CARVE_VA + r.mem.carve_bytes, 0)] {
        assert_eq!(r.run(v, f), -i64::from(EINVAL));
    }
    assert_eq!(r.g.ran.borrow().len(), 3);
}

#[test]
fn a_free_waits_for_the_kick_that_may_read_it_and_no_longer() {
    let mut r = rig();
    let (job, _) = r.job(1);
    let a = r.osal.alloc(3 * 4096, false).unwrap();
    assert_eq!((a.handle, a.size, a.cpu), (3, 3 * 4096, r.mem.carve_cpu + (a.gpu - CARVE_VA) as usize));
    // no frame open: back at once
    assert_eq!(r.osal.free(a.gpu, a.handle), 0);
    assert_eq!(r.osal.alloc(1, false).unwrap().gpu, a.gpu);
    assert_eq!(r.osal.free(a.gpu, 1), 0);
    // a frame open: held until its kick has run
    r.osal.frame_open(true);
    let b = r.osal.alloc(1, false).unwrap();
    assert_eq!(r.osal.free(b.gpu, b.handle), 0);
    assert_eq!(r.osal.free(b.gpu, b.handle), -EINVAL, "freed twice");
    assert_ne!(r.osal.alloc(1, false).unwrap().gpu, b.gpu);
    assert_eq!(r.osal.counts().held_pages, 1);
    assert_eq!(r.run(job, 0), 1);
    assert_eq!(r.osal.counts().held_pages, 0);
    assert_eq!(r.osal.alloc(1, false).unwrap().gpu, b.gpu);
    // or until it turns out that none is submitted
    assert_eq!(r.osal.free(b.gpu, b.handle), 0);
    r.osal.frame_open(false);
    assert_eq!((r.osal.counts().held_pages, r.osal.counts().live_pages), (0, 2));
    for (gpu, n) in [(b.gpu + 1, 1), (b.gpu, 0), (0, 1), (CARVE_VA + r.mem.carve_bytes, 1)] {
        assert_eq!(r.osal.free(gpu, n), -EINVAL);
    }
}

#[test]
fn programs_do_not_cross_16_mib() {
    let mut r = rig();
    let edge = CARVE_VA + EXEC_SPAN;
    r.osal.alloc((EXEC_SPAN - 0x2000) as usize, false).unwrap();
    let code = r.osal.alloc(0x4000, true).unwrap();
    assert_eq!(code.gpu, edge, "past the two pages before the boundary");
    assert_eq!(r.osal.alloc(0x2000, true).unwrap().gpu, edge - 0x2000);
    assert_eq!(r.osal.alloc(EXEC_SPAN as usize + 1, true), Err(-ENOMEM));
}

#[test]
fn the_window_is_seen_and_never_allocated() {
    let mut r = rig();
    let at = r.mem.carve_pa + r.mem.carve_bytes - 0x1000;
    let w = r.osal.window(at, 0x1000).unwrap();
    assert_eq!((w.gpu, w.phys, w.handle), (CARVE_VA + r.mem.carve_bytes - 0x1000, at, WINDOW));
    assert_eq!(r.osal.free(w.gpu, w.handle), 0);
    assert_eq!(r.osal.window(at, 0x1001), Err(-ENOTSUP));
    assert_eq!(r.osal.window(PA, 0x1000), Err(-ENOTSUP), "the tables");
    let all = r.osal.alloc((r.mem.carve_bytes - 0x1000) as usize, false).unwrap();
    assert_eq!(all.gpu, CARVE_VA);
    assert_eq!(r.osal.alloc(1, false), Err(-ENOMEM));
}

#[test]
fn a_kick_that_faults_is_lost_and_the_next_one_runs() {
    let mut r = rig();
    let (good, cell) = r.job(7);
    // a job that writes to an address nothing maps
    let bad = r.osal.alloc(1, false).unwrap();
    let mut b = [0; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut b, 1, 0, 0x7000_0000, 1);
    r.g.load(bad.phys, &b);
    r.osal.frame_open(true);
    r.osal.free(bad.gpu, bad.handle);
    assert_eq!(r.run(bad.gpu, good), -i64::from(EIO));
    let f = *r.osal.fault();
    assert_eq!((f.kick, f.job.slot, f.job.head, f.job.mmu_address), (1, 1, bad.gpu, 0x7000_0000));
    assert_eq!(f.header[4], u32::from_le_bytes(b[16..20].try_into().unwrap()));
    assert_eq!(r.cell(&cell), 0, "the fragment chain did not run");
    let c = *r.osal.counts();
    assert_eq!((c.lost, c.restarts, c.held_pages, r.osal.is_dead()), (1, 1, 0, false));
    assert_eq!(r.run(good, 0), 2);
    assert_eq!(r.cell(&cell), 7);
}

#[test]
fn a_chain_that_hangs_is_stopped_and_restarts_end() {
    let mut r = rig();
    let (job, _) = r.job(7);
    r.g.hang = true;
    for n in 1..=MAX_RESTARTS {
        assert_eq!(r.run(job, 0), -i64::from(EIO));
        assert!(r.osal.fault().job.timed_out);
        assert_eq!((r.osal.counts().restarts, r.osal.is_dead()), (n, false));
    }
    assert_eq!(r.run(job, 0), -i64::from(EIO));
    assert!(r.osal.is_dead());
    let kicks = r.osal.counts().kicks;
    r.g.hang = false;
    assert_eq!(r.run(job, 0), -i64::from(EIO), "dead");
    assert_eq!(r.osal.counts().kicks, kicks);
}

/// A GPU that comes back every time is never given up, however often it
/// failed: only the restarts with no kick complete in between count.
#[test]
fn losses_with_good_kicks_between_them_never_end_the_restarts() {
    let mut r = rig();
    let (job, cell) = r.job(7);
    let mut lost = 0;
    for in_a_row in core::iter::repeat_n(1, 3 * MAX_RESTARTS as usize).chain([MAX_RESTARTS; 3]) {
        r.g.hang = true;
        for _ in 0..in_a_row {
            assert_eq!(r.run(job, 0), -i64::from(EIO));
            lost += 1;
        }
        r.g.hang = false;
        r.g.load(cell.phys + 0x100, &[0; 8]);
        assert!(r.run(job, 0) > 0, "after {lost} losses");
        assert_eq!((r.cell(&cell), r.osal.counts().restarts, r.osal.is_dead()), (7, lost, false));
    }
}

#[test]
fn a_shutdown_leaves_the_memory_and_the_next_up_draws() {
    let mut r = rig();
    let (job, cell) = r.job(9);
    assert!(r.osal.shutdown(&*r.g, &mut no_delay));
    assert!(!r.osal.shutdown(&*r.g, &mut no_delay));
    assert_eq!(r.osal.alloc(1, false), Err(-EINVAL));
    assert_eq!(r.run(job, 0), -i64::from(EIO));
    r.up().unwrap();
    assert_eq!(r.run(job, 0), 1);
    assert_eq!(r.cell(&cell), 9);
}

/// Frame after frame as the back end submits them: the second kick waits
/// behind the first, and each chain starts at the end of the one before it.
#[test]
fn a_second_kick_waits_for_the_first_and_a_third_is_told_to() {
    let mut r = rig();
    r.g.lag = 8;
    r.osal.irq_on(&*r.g);
    let jobs: Vec<_> = (1..=6).map(|v| r.job(v)).collect();
    let at = |i: usize| jobs[i].0;
    assert_eq!((r.submit(at(0), at(1)), r.submit(at(2), at(3))), (1, 2));
    assert_eq!(r.osal.outstanding(), Some(1));
    assert_eq!(r.submit(at(4), at(5)), -i64::from(EAGAIN), "nothing is taken of it");
    assert!(r.g.ran.borrow().len() < 4);
    // the interrupt alone carries both kicks to their end
    while r.osal.outstanding().is_some() {
        r.clock.0 += 5;
        // the model's lag: an interrupt whose bit is not up yet
        r.irq();
    }
    assert_eq!((r.poll(1), r.poll(2)), (0, 0));
    assert_eq!(r.submit(at(4), at(5)), 3);
    assert_eq!(r.wait(3), 0);
    let order: Vec<_> = r.g.ran.borrow().iter().map(|j| (j.0, j.1)).collect();
    assert_eq!(order, (0..6).map(|i| (u32::from(i % 2 == 0), at(i))).collect::<Vec<_>>());
    let c = *r.osal.counts();
    assert_eq!((c.kicks, c.overlapped, c.chains, c.lost), (3, 1, [3, 3], 0));
    assert!(c.ends_irq >= 3 && c.ends_poll >= 1 && c.ends_irq + c.ends_poll == 6, "{c:?}");
}

/// While a kick runs its frame's pages, and the ones freed after it, stay.
#[test]
fn each_kick_outstanding_holds_what_was_freed_while_it_was_recorded() {
    let mut r = rig();
    r.g.lag = 8;
    let ((a, _), (b, _)) = (r.job(1), r.job(2));
    r.osal.frame_open(true);
    let x = r.osal.alloc(4096, false).unwrap();
    r.osal.free(x.gpu, x.handle);
    assert_eq!(r.submit(a, 0), 1);
    let y = r.osal.alloc(4096, false).unwrap();
    assert_ne!(y.gpu, x.gpu, "kick 1 may read it");
    r.osal.free(y.gpu, y.handle);
    assert_eq!(r.submit(b, 0), 2);
    r.osal.frame_open(false);
    // no frame is open: the last kick's
    let z = r.osal.alloc(4096, false).unwrap();
    r.osal.free(z.gpu, z.handle);
    assert_eq!(r.osal.counts().held_pages, 3);
    assert_eq!(r.wait(1), 0);
    assert_eq!((r.completed(), r.osal.counts().held_pages), (1, 2), "kick 1's only");
    assert_eq!(r.osal.alloc(4096, false).unwrap().gpu, x.gpu);
    assert_eq!(r.wait(2), 0);
    assert_eq!(r.osal.counts().held_pages, 0);
}

/// The interrupt only takes note of a fault; the next call restarts the GPU.
#[test]
fn a_fault_the_interrupt_finds_waits_for_a_call() {
    let mut r = rig();
    r.osal.irq_on(&*r.g);
    let ((good, cell), (bad, at)) = (r.job(7), r.job(0));
    let mut b = [0; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut b, 1, 0, 0x7000_0000, 1);
    r.g.load(at.phys, &b);
    r.g.lag = 8;
    assert_eq!((r.submit(good, 0), r.submit(bad, good)), (1, 2));
    while r.osal.halt.is_none() {
        r.clock.0 += 10;
        assert!(r.irq());
    }
    let w = |r: &Rig| *r.g.writes.borrow().last().unwrap();
    assert_eq!(w(&r), (jm::JOB_INT_MASK, 0), "or its line stays up");
    let n = r.g.writes.borrow().len();
    r.osal.pump(&*r.g, 0);
    assert_eq!((r.g.writes.borrow().len(), r.osal.outstanding()), (n, Some(2)), "nothing moves");
    r.g.load(r.mem.carve_pa + (good - CARVE_VA) + 0x100, &[0; 8]);
    r.clock.0 += 300;
    assert_eq!(r.submit(good, 0), 3);
    assert_eq!((r.wait(3), r.poll(2), r.poll(1), r.cell(&cell)), (0, -EIO, 0, 7));
    let (c, f) = (*r.osal.counts(), *r.osal.fault());
    assert_eq!((c.lost, c.restarts, c.chains, f.kick), (1, 1, [0, 2], 2));
    assert!(f.job.waited_us >= 300 && !f.job.timed_out);
    let on = r.g.writes.borrow().iter().rev().find(|w| w.0 == jm::JOB_INT_MASK).unwrap().1;
    assert_eq!(on, 0x3_0003, "on again after the restart");
}

#[test]
fn a_kick_behind_one_that_hangs_runs_after_the_restart() {
    let mut r = rig();
    let ((a, _), (b, cell)) = (r.job(1), r.job(2));
    r.g.hang = true;
    assert_eq!((r.submit(a, 0), r.submit(b, 0)), (1, 2));
    r.g.hang = false;
    assert_eq!((r.wait(2), r.poll(1), r.cell(&cell)), (0, -EIO, 2));
    assert_eq!((r.osal.counts().restarts, r.osal.fault().kick), (1, 1));
}

/// A hang is nobody's interrupt: a call finds the time over. A dead GPU loses
/// the kick that waits, too.
#[test]
fn a_hang_is_found_by_the_clock_and_a_dead_gpu_ends_every_wait() {
    let mut r = rig();
    let (job, _) = r.job(7);
    r.g.hang = true;
    r.osal.restarts_in_a_row = MAX_RESTARTS;
    assert_eq!((r.submit(job, 0), r.submit(job, 0)), (1, 2));
    r.clock.0 += u64::from(jm::JOB_WAIT_US) - 1;
    assert_eq!((r.poll(1), r.osal.is_dead()), (1, false));
    r.clock.0 += 1;
    assert_eq!((r.poll(1), r.poll(2), r.completed()), (-EIO, -EIO, 2));
    assert!(r.osal.is_dead() && r.osal.fault().job.timed_out);
    assert_eq!((r.submit(job, 0), r.osal.outstanding()), (-i64::from(EIO), None));
}

#[test]
fn an_interrupt_with_nothing_to_do_is_given_up() {
    let mut r = rig();
    let (job, _) = r.job(7);
    assert!(!Osal::new().irq(&*r.g, 0), "before the up");
    r.osal.irq_on(&*r.g);
    for _ in 1..MAX_SPURIOUS {
        assert!(r.irq());
    }
    // a chain's end starts the count again
    assert_eq!(r.run(job, 0), 1);
    for _ in 1..MAX_SPURIOUS {
        assert!(r.irq());
    }
    assert!(!r.irq());
    assert_eq!(r.g.regs.borrow()[&jm::JOB_INT_MASK], 0);
    assert_eq!((r.run(job, 0), r.osal.irq_is_on()), (2, false), "the calls carry it");
}

#[test]
fn a_shutdown_with_kicks_outstanding_stops_them() {
    let mut r = rig();
    let (job, _) = r.job(7);
    r.g.hang = true;
    assert_eq!((r.submit(job, 0), r.submit(job, 0)), (1, 2));
    assert!(r.osal.shutdown(&*r.g, &mut no_delay));
    assert_eq!((r.osal.outstanding(), r.poll(1), r.poll(2)), (None, -EIO, -EIO));
    r.g.hang = false;
    r.up().unwrap();
    assert_eq!(r.run(job, 0), 3);
}

/// What the image opi_gl_fault does (`inject`), each change through the fault
/// the model takes from it, the restart and the next frame: a vertex job, a
/// tiler job and a fragment job that read what they point to.
#[test]
fn each_injected_fault_loses_its_kick_and_the_next_one_runs() {
    use inject::{apply, Inject, Words};
    struct Mem<'a>(&'a Osal);
    impl Words for Mem<'_> {
        fn get(&mut self, va: u64) -> Option<u32> {
            // SAFETY: the model's memory, which outlives the Osal's use.
            self.0.word_at(va).map(|p| unsafe { (p as *const u32).read_unaligned() })
        }
        fn set(&mut self, va: u64, v: u32) {
            // SAFETY: as in `get`.
            unsafe { (self.0.word_at(va).unwrap() as *mut u32).write_unaligned(v) }
        }
    }
    const UNMAPPED: u64 = CARVE_VA + CARVE_MAX;
    let mut r = rig();
    r.g.other_job = Some(Box::new(|g, space, va, ty| {
        let at = va + [(5, 64 + 64), (7, 72), (9, 40)].iter().find(|t| t.0 == ty).unwrap().1;
        let p = u64::from_le_bytes(g.read_va(space, at, 8)?.try_into().unwrap());
        g.read_va(space, p & !0x3f, 4).map(|_| ())
    }));
    let page = r.osal.alloc(4096, false).unwrap();
    let (vertex, tiler, fragment, data) = (page.gpu, page.gpu + 0x100, page.gpu + 0x200, page.gpu + 0x400);
    let header = |g: &JmGpu, at: u64, ty: u32, next: u64, pointer: u64, value: u64| {
        let pa = page.phys + (at - page.gpu);
        g.load(pa, &[0; 0x100]);
        g.load(pa + 16, &(ty << 1).to_le_bytes());
        g.load(pa + 24, &next.to_le_bytes());
        g.load(pa + pointer, &value.to_le_bytes());
    };
    let mut kick = 0;
    for (kind, slot, head, at) in [
        (Inject::Fragment, 0, fragment, fragment + 40),
        (Inject::Tiler, 1, tiler, tiler + 72),
        (Inject::Vertex, 1, vertex, vertex + 128),
    ] {
        let frame = |r: &Rig| {
            header(&r.g, vertex, 5, tiler, 128, data);
            header(&r.g, tiler, 7, 0, 72, data);
            // the framebuffer's low bits are flags
            header(&r.g, fragment, 9, 0, 40, data | 5);
        };
        frame(&r);
        assert_eq!(apply(kind, vertex, fragment, UNMAPPED, &mut Mem(&r.osal)), Some(at));
        assert_eq!(r.run(vertex, fragment), -i64::from(EIO));
        kick += 1;
        let (f, c) = (*r.osal.fault(), *r.osal.counts());
        assert_eq!((f.kick, f.job.slot, f.job.head, f.job.mmu_address), (kick, slot, head, UNMAPPED), "{kind:?}");
        assert_eq!((f.job.mmu_status & 0xf8, f.job.timed_out, f.gpu_status), (0xc0, false, 0));
        assert_eq!((c.lost, u64::from(c.restarts)), (kick.div_ceil(2), kick.div_ceil(2)));
        frame(&r);
        kick += 1;
        assert_eq!(r.run(vertex, fragment), kick as i64, "the next frame, after {kind:?}");
    }
    assert_eq!(apply(Inject::Vertex, tiler, fragment, UNMAPPED, &mut Mem(&r.osal)), None, "no such job");
}

mod gl;
