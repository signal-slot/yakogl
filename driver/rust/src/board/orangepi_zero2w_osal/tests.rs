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
    let mut r = Rig { g, osal: Osal::new(), mem };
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
        // SAFETY: the OSAL gives addresses inside the carve-out, the
        // model's memory
        let mut read = |at: usize| unsafe { (at as *const u32).read_unaligned() };
        self.osal.submit(&*self.g, vertex_tiler, fragment, &mut || {}, &mut no_delay, &mut read)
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
    assert_eq!(r.submit(a, b), 1);
    assert_eq!(*r.g.ran.borrow(), [(1, a, JOB_TYPE_WRITE_VALUE), (0, b, JOB_TYPE_WRITE_VALUE)]);
    assert_eq!((r.cell(&am), r.cell(&bm)), (0x11, 0x22));
    assert_eq!((r.osal.completed(), r.osal.wait(1), r.osal.wait(2)), (1, 0, -EINVAL));
    // a frame with nothing to draw is a fragment job alone
    assert_eq!(r.submit(0, b), 2);
    assert_eq!(r.osal.counts().chains, [2, 1]);
    // no chain, a header off its alignment, one outside the carve-out
    for (v, f) in [(0, 0), (a + 8, b), (a, HEAP_VA), (CARVE_VA + r.mem.carve_bytes, 0)] {
        assert_eq!(r.submit(v, f), -i64::from(EINVAL));
    }
    assert_eq!(r.g.ran.borrow().len(), 3);
}

#[test]
fn a_free_waits_for_the_frame_being_recorded_and_no_longer() {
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
    assert_eq!(r.submit(job, 0), 1);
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
    assert_eq!(r.submit(bad.gpu, good), -i64::from(EIO));
    let f = *r.osal.fault();
    assert_eq!((f.kick, f.job.slot, f.job.head, f.job.mmu_address), (1, 1, bad.gpu, 0x7000_0000));
    assert_eq!(f.header[4], u32::from_le_bytes(b[16..20].try_into().unwrap()));
    assert_eq!(r.cell(&cell), 0, "the fragment chain did not run");
    let c = *r.osal.counts();
    assert_eq!((c.lost, c.restarts, c.held_pages, r.osal.is_dead()), (1, 1, 0, false));
    assert_eq!(r.submit(good, 0), 2);
    assert_eq!(r.cell(&cell), 7);
}

#[test]
fn a_chain_that_hangs_is_stopped_and_restarts_end() {
    let mut r = rig();
    let (job, _) = r.job(7);
    r.g.hang = true;
    for n in 1..=MAX_RESTARTS {
        assert_eq!(r.submit(job, 0), -i64::from(EIO));
        assert!(r.osal.fault().job.timed_out);
        assert_eq!((r.osal.counts().restarts, r.osal.is_dead()), (n, false));
    }
    assert_eq!(r.submit(job, 0), -i64::from(EIO));
    assert!(r.osal.is_dead());
    let kicks = r.osal.counts().kicks;
    r.g.hang = false;
    assert_eq!(r.submit(job, 0), -i64::from(EIO), "dead");
    assert_eq!(r.osal.counts().kicks, kicks);
}

#[test]
fn a_shutdown_leaves_the_memory_and_the_next_up_draws() {
    let mut r = rig();
    let (job, cell) = r.job(9);
    assert!(r.osal.shutdown(&*r.g, &mut no_delay));
    assert!(!r.osal.shutdown(&*r.g, &mut no_delay));
    assert_eq!(r.osal.alloc(1, false), Err(-EINVAL));
    assert_eq!(r.submit(job, 0), -i64::from(EIO));
    r.up().unwrap();
    assert_eq!(r.submit(job, 0), 1);
    assert_eq!(r.cell(&cell), 9);
}

mod gl;
