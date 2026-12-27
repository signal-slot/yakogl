// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ops of the Zephyr OSAL of a job-manager Mali (src/osal/
//! zephyr_mali_jm.c), each one method of board::orangepi_zero2w_osal over the
//! GPU's registers.

use core::ffi::c_void;
use core::mem::size_of;

use super::h618::mali::{barrier, probe_record, Traced, YdH618GpuProbe};
use super::OsalGpuMem;
#[cfg(any(feature = "h618-inject", test))]
use crate::board::orangepi_zero2w_osal::{inject, CARVE_MAX, CARVE_VA};
use crate::board::orangepi_zero2w_osal::{Alloc, Env, Mem, Osal, UpStop};
#[cfg(any(feature = "h618-inject", test))]
use crate::errno::EAGAIN;
use crate::errno::{EINVAL, EIO};
use crate::gpu::mali::jm::{JmProbe, Kick};
use crate::gpu::mali::pgtable::{Table, PAGE};
use crate::mmio::Hw;

/// `struct yd_h618_osal_mem`: the image's memory for the GPU, uncached,
/// page aligned.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct YdH618OsalMem {
    pub tables: *mut c_void,
    pub tables_pa: u64,
    pub table_pages: u64,
    pub heap_pa: u64,
    pub heap_bytes: u64,
    pub carve: *mut c_void,
    pub carve_pa: u64,
    pub carve_bytes: u64,
    pub window_bytes: u64,
}

/// `struct yd_h618_osal_up`: where [`yd_h618_osal_up`] stopped.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618OsalUp {
    pub stop: u32,
    /// AS_STATUS of a stop at the MMU.
    pub detail: u32,
    pub probe: YdH618GpuProbe,
}

pub const YD_H618_OSAL_STOP_NONE: u32 = 0;
pub const YD_H618_OSAL_STOP_MEMORY: u32 = 1;
pub const YD_H618_OSAL_STOP_PROBE: u32 = 2;
pub const YD_H618_OSAL_STOP_TABLES: u32 = 3;
pub const YD_H618_OSAL_STOP_MMU: u32 = 4;

/// `struct yd_h618_osal_threads`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618OsalThreads {
    pub max_threads: u32,
    pub tls_alloc: u32,
    pub shader_present: u64,
}

/// `struct yd_h618_osal_counts`; the pairs: the fragment slot (0), the
/// vertex/tiler slot (1).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618OsalCounts {
    pub kicks: u64,
    pub lost: u64,
    pub total_us: [u64; 2],
    pub last_us: [u32; 2],
    pub chains: [u32; 2],
    pub live_pages: u32,
    pub live_pages_high: u32,
    pub held_pages: u32,
    pub refused_frees: u32,
    pub restarts: u32,
    pub dead: u32,
    pub idle_us: u64,
    pub overlapped: u32,
    pub ends_irq: u32,
    pub ends_poll: u32,
    pub spurious: u32,
    pub irq_on: u32,
    pub reserved: u32,
}

/// `struct yd_h618_osal_fault`: the last kick that failed.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618OsalFault {
    /// 0: none.
    pub kick: u64,
    pub head: u64,
    pub tail: u64,
    pub mmu_address: u64,
    pub slot: u32,
    pub js_status: u32,
    pub mmu_raw: u32,
    pub mmu_status: u32,
    pub timed_out: u32,
    pub busy: u32,
    pub waited_us: u32,
    /// `GPU_FAULT_STATUS`.
    pub gpu_status: u32,
    /// The words of the job header at `head`.
    pub header: [u32; 8],
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<YdH618OsalMem>() == 72);
    assert!(size_of::<YdH618OsalUp>() == 180);
    assert!(size_of::<YdH618OsalThreads>() == 16);
    assert!(size_of::<YdH618OsalCounts>() == 104);
    assert!(size_of::<YdH618OsalFault>() == 96);
};

/// The image's one OSAL, the trace its register accesses are recorded in, the
/// delay and the clock it polls with. The library calls the ops one at a time
/// (include/gles_osal.h, "threads"), and the image locks its interrupts round
/// every entry, so [`yd_h618_osal_irq`] runs between two of them.
struct Cell(core::cell::UnsafeCell<State>);

struct State {
    osal: Osal,
    gpu: usize,
    trace: *mut u32,
    clock: Option<Clock>,
    /// What [`yd_h618_osal_inject`] asked for the next kick.
    #[cfg(any(feature = "h618-inject", test))]
    inject: Option<inject::Inject>,
}

/// The image's busy wait and its microseconds.
#[derive(Clone, Copy)]
struct Clock {
    delay_us: extern "C" fn(u32),
    now_us: extern "C" fn() -> u64,
}

impl Env for Clock {
    fn barrier(&mut self) {
        barrier();
    }
    fn now_us(&mut self) -> u64 {
        (self.now_us)()
    }
    fn delay_us(&mut self, us: u32) {
        (self.delay_us)(us);
    }
    fn read(&mut self, cpu: usize) -> u32 {
        // SAFETY: the OSAL gives the address of a word of the carve-out.
        unsafe { (cpu as *const u32).read_volatile() }
    }
}

// SAFETY: see [`Cell`]; only the entries below reach it.
unsafe impl Sync for Cell {}

static STATE: Cell = Cell(core::cell::UnsafeCell::new(State {
    osal: Osal::new(),
    gpu: 0,
    trace: core::ptr::null_mut(),
    clock: None,
    #[cfg(any(feature = "h618-inject", test))]
    inject: None,
}));

/// # Safety
/// One thread, and no other reference alive.
unsafe fn state() -> &'static mut State {
    // SAFETY: the caller's contract.
    unsafe { &mut *STATE.0.get() }
}

impl State {
    /// # Safety
    /// `gpu` and `trace` are what [`yd_h618_osal_up`] was given.
    unsafe fn regs(&self) -> Traced<Hw> {
        // SAFETY: the caller's contract.
        unsafe { Traced::new(Hw::new(), self.gpu, self.trace) }
    }
}

fn fill(out: &mut OsalGpuMem, a: &Alloc) {
    *out = OsalGpuMem {
        cpu: a.cpu as *mut c_void,
        gpu: a.gpu,
        phys: a.phys,
        size: a.size,
        impl_: a.handle as *mut c_void,
    };
}

/// The GPU mapped at `gpu`, which `yd_h618_gpu_up` powered, brought up with
/// `mem` in its address space (board::orangepi_zero2w_osal::Osal::up). 0,
/// `-EIO` (`out->stop`), `-EINVAL`.
///
/// # Safety
/// `gpu` maps the GPU's registers for as long as the OSAL is used; `mem`'s
/// areas are as [`YdH618OsalMem`] says, the GPU's alone from here on;
/// `trace` is null or four aligned words, uncached; `delay_us` busy-waits,
/// `now_us` does not go back; `out` is valid for a write. One call at a time
/// for this and every entry below, with interrupts locked.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_up(
    gpu: usize,
    mem: *const YdH618OsalMem,
    delay_us: Option<extern "C" fn(u32)>,
    now_us: Option<extern "C" fn() -> u64>,
    trace: *mut u32,
    out: *mut YdH618OsalUp,
) -> i32 {
    // SAFETY: the caller's contract.
    let (Some(mem), Some(out)) = (unsafe { mem.as_ref() }, unsafe { out.as_mut() }) else { return -EINVAL };
    let (Some(delay), Some(now_us)) = (delay_us, now_us) else { return -EINVAL };
    *out = YdH618OsalUp { stop: YD_H618_OSAL_STOP_MEMORY, ..YdH618OsalUp::default() };
    if gpu == 0 || mem.tables.is_null() || mem.carve.is_null() || mem.tables as u64 & (PAGE - 1) != 0 {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    (s.gpu, s.trace, s.clock) = (gpu, trace, Some(Clock { delay_us: delay, now_us }));
    // SAFETY: `gpu` and `trace` as just given.
    let regs = unsafe { s.regs() };
    // SAFETY: the caller's contract: `table_pages` pages nothing else uses.
    let tables = unsafe { core::slice::from_raw_parts_mut(mem.tables.cast::<Table>(), mem.table_pages as usize) };
    let m = Mem {
        regs: gpu,
        tables_pa: mem.tables_pa,
        heap_pa: mem.heap_pa,
        heap_bytes: mem.heap_bytes,
        carve_pa: mem.carve_pa,
        carve_cpu: mem.carve as usize,
        carve_bytes: mem.carve_bytes,
        window_bytes: mem.window_bytes,
    };
    let mut p = JmProbe::default();
    let r = s.osal.up(&regs, &m, tables, &mut barrier, &mut |us| delay(us), &mut p);
    let probed = match r {
        Err(UpStop::Probe(why)) => Err(why),
        _ => p.ident.model().map_err(crate::gpu::mali::jm::JmStop::Unsupported),
    };
    (out.stop, out.detail) = match r {
        Ok(()) => (YD_H618_OSAL_STOP_NONE, 0),
        Err(UpStop::Memory) => return -EINVAL,
        Err(UpStop::Probe(_)) => (YD_H618_OSAL_STOP_PROBE, 0),
        Err(UpStop::Space(_)) => (YD_H618_OSAL_STOP_TABLES, 0),
        Err(UpStop::Mmu(_, status)) => (YD_H618_OSAL_STOP_MMU, status),
    };
    out.probe = probe_record(&p, probed);
    if r.is_ok() {
        0
    } else {
        -EIO
    }
}

/// `gpu_alloc`: 0 and `*out`, or a negative errno. `exec` not 0: programs.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s; `out` null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_alloc(size: usize, exec: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's contract.
    let (s, Some(out)) = (unsafe { state() }, unsafe { out.as_mut() }) else { return -EINVAL };
    match s.osal.alloc(size, exec != 0) {
        Ok(a) => {
            fill(out, &a);
            0
        }
        Err(e) => e,
    }
}

/// `gpu_free`: `*mem` cleared either way; 0 for an empty one.
///
/// # Safety
/// As [`yd_h618_osal_alloc`]'s; `mem` a descriptor this OSAL filled.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's contract.
    let (s, Some(m)) = (unsafe { state() }, unsafe { mem.as_mut() }) else { return -EINVAL };
    let rc = if m.impl_.is_null() { 0 } else { s.osal.free(m.gpu, m.impl_ as usize) };
    *m = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };
    rc
}

/// `map_phys`: a range inside the carve-out; `-ENOTSUP` for any other.
///
/// # Safety
/// As [`yd_h618_osal_alloc`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_map_phys(phys: u64, size: usize, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's contract.
    let (s, Some(out)) = (unsafe { state() }, unsafe { out.as_mut() }) else { return -EINVAL };
    match s.osal.window(phys, size) {
        Ok(a) => {
            fill(out, &a);
            0
        }
        Err(e) => e,
    }
}

/// `submit` of a `struct osal_mali_job_kick`: its fence; the kick runs, or
/// waits for the one before it. `-EAGAIN`: one runs and one waits; ask again
/// after a wait for `yd_h618_osal_oldest`. `-EIO`: the GPU is dead.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s; the chains are the back end's.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_submit(vertex_tiler: u64, fragment: u64) -> i64 {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    let Some(mut clock) = s.clock else { return -i64::from(EINVAL) };
    // SAFETY: `up` stored them.
    let regs = unsafe { s.regs() };
    #[cfg(any(feature = "h618-inject", test))]
    if let Some(kind) = s.inject {
        if inject::apply(kind, vertex_tiler, fragment, CARVE_VA + CARVE_MAX, &mut Carve(&s.osal)).is_none() {
            return -i64::from(EINVAL);
        }
    }
    let fence = s.osal.submit(&regs, Kick { vertex_tiler, fragment }, &mut clock);
    #[cfg(any(feature = "h618-inject", test))]
    if fence != -i64::from(EAGAIN) {
        s.inject = None;
    }
    fence
}

/// The carve-out's words by their GPU address.
#[cfg(any(feature = "h618-inject", test))]
struct Carve<'a>(&'a Osal);

#[cfg(any(feature = "h618-inject", test))]
impl inject::Words for Carve<'_> {
    fn get(&mut self, va: u64) -> Option<u32> {
        // SAFETY: a word of the carve-out, which the image keeps mapped.
        self.0.word_at(va).map(|p| unsafe { (p as *const u32).read_volatile() })
    }
    fn set(&mut self, va: u64, v: u32) {
        if let Some(p) = self.0.word_at(va) {
            // SAFETY: as in `get`; the GPU does not have the kick yet.
            unsafe { (p as *mut u32).write_volatile(v) }
        }
    }
}

/// The next kick is to fail on the GPU as `kind` says
/// (board::orangepi_zero2w_osal::inject::Inject; 0: no longer). 0;
/// `-EINVAL`: no such kind. A kick that has no such job is refused with
/// `-EINVAL` by its submit.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[cfg(any(feature = "h618-inject", test))]
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_inject(kind: u32) -> i32 {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    s.inject = inject::Inject::from_u32(kind);
    if kind != 0 && s.inject.is_none() {
        -EINVAL
    } else {
        0
    }
}

/// One look at `fence`: 0 complete, 1 not yet, `-EIO`: its kick was lost
/// ([`yd_h618_osal_fault`]), `-EINVAL`: never given out. A look that finds a
/// fault, or a chain past its time, restarts the GPU before it returns.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_poll(fence: i64) -> i32 {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    let Some(mut clock) = s.clock else { return -EINVAL };
    // SAFETY: `up` stored them.
    let regs = unsafe { s.regs() };
    s.osal.poll(&regs, fence, &mut clock)
}

/// `completed`: the last fence complete, after one look at the GPU.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_completed() -> i64 {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    let Some(mut clock) = s.clock else { return 0 };
    // SAFETY: `up` stored them.
    let regs = unsafe { s.regs() };
    s.osal.completed(&regs, &mut clock)
}

/// The oldest fence not yet seen complete; 0: none.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_oldest() -> i64 {
    // SAFETY: the caller's contract.
    unsafe { state() }.osal.outstanding().unwrap_or(0)
}

/// The job interrupt's bits on at the GPU; the image has connected its line
/// to a handler that calls [`yd_h618_osal_irq`].
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_irq_on() {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    // SAFETY: `up` stored them; without an `up` nothing is written.
    let regs = unsafe { s.regs() };
    s.osal.irq_on(&regs);
}

/// The job interrupt's handler: 1, or 0 when the line is to be turned off
/// for good (board::orangepi_zero2w_osal::Osal::irq).
///
/// # Safety
/// As [`yd_h618_osal_up`]'s, in the interrupt.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_irq() -> u32 {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    let Some(mut clock) = s.clock else { return 0 };
    // SAFETY: `up` stored them.
    let regs = unsafe { s.regs() };
    u32::from(s.osal.irq(&regs, clock.now_us()))
}

/// `OSAL_QUERY_MALI_FRAME_OPEN`.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_frame_open(open: u32) {
    // SAFETY: the caller's contract.
    unsafe { state() }.osal.frame_open(open != 0);
}

/// The identity words the queries answer: `GPU_ID`, `TILER_FEATURES`,
/// `CORE_FEATURES`, and `*threads`. 0; `-EINVAL` before the up.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s; `words` null or three words, `threads` null or
/// valid for a write.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_gpu(words: *mut u32, threads: *mut YdH618OsalThreads) -> i32 {
    // SAFETY: the caller's contract.
    let Some(i) = unsafe { state() }.osal.ident() else { return -EINVAL };
    // SAFETY: the caller's contract.
    if let Some(w) = unsafe { words.cast::<[u32; 3]>().as_mut() } {
        *w = [i.gpu_id, i.tiler_features, i.core_features];
    }
    // SAFETY: the caller's contract.
    if let Some(t) = unsafe { threads.as_mut() } {
        *t = YdH618OsalThreads {
            max_threads: i.thread_max_threads,
            tls_alloc: i.thread_tls_alloc,
            shader_present: i.shader_present,
        };
    }
    0
}

/// The tiler heap: its GPU address and bytes. 0; `-EINVAL` before the up.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s; both null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_heap(gpu: *mut u64, bytes: *mut u64) -> i32 {
    // SAFETY: the caller's contract.
    let heap = unsafe { state() }.osal.heap();
    // SAFETY: the caller's contract.
    match (heap, unsafe { gpu.as_mut() }, unsafe { bytes.as_mut() }) {
        (Some((va, n)), Some(gpu), Some(bytes)) => {
            (*gpu, *bytes) = (va, n);
            0
        }
        _ => -EINVAL,
    }
}

/// The OSAL's counts.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s; `out` null or valid for a write.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_counts(out: *mut YdH618OsalCounts) -> i32 {
    // SAFETY: the caller's contract.
    let (s, Some(out)) = (unsafe { state() }, unsafe { out.as_mut() }) else { return -EINVAL };
    let c = s.osal.counts();
    *out = YdH618OsalCounts {
        kicks: c.kicks,
        lost: c.lost,
        total_us: c.total_us,
        last_us: c.last_us,
        chains: c.chains,
        live_pages: c.live_pages,
        live_pages_high: c.live_pages_high,
        held_pages: c.held_pages,
        refused_frees: c.refused_frees,
        restarts: c.restarts,
        dead: u32::from(s.osal.is_dead()),
        idle_us: c.idle_us,
        overlapped: c.overlapped,
        ends_irq: c.ends_irq,
        ends_poll: c.ends_poll,
        spurious: c.spurious,
        irq_on: u32::from(s.osal.irq_is_on()),
        reserved: 0,
    };
    0
}

/// The last kick that failed.
///
/// # Safety
/// As [`yd_h618_osal_counts`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_fault(out: *mut YdH618OsalFault) -> i32 {
    // SAFETY: the caller's contract.
    let (s, Some(out)) = (unsafe { state() }, unsafe { out.as_mut() }) else { return -EINVAL };
    let f = s.osal.fault();
    *out = YdH618OsalFault {
        kick: f.kick,
        head: f.job.head,
        tail: f.job.tail,
        mmu_address: f.job.mmu_address,
        slot: f.job.slot,
        js_status: f.job.js_status,
        mmu_raw: f.job.mmu_raw,
        mmu_status: f.job.mmu_status,
        timed_out: u32::from(f.job.timed_out),
        busy: f.job.busy.unwrap_or(0),
        waited_us: f.job.waited_us,
        gpu_status: f.gpu_status,
        header: f.header,
    };
    0
}

/// `shutdown`: the GPU stopped and reset, its address space disabled; the
/// power stays on. 0, `-EINVAL` when it was not up.
///
/// # Safety
/// As [`yd_h618_osal_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_osal_shutdown() -> i32 {
    // SAFETY: the caller's contract.
    let s = unsafe { state() };
    let Some(mut clock) = s.clock else { return -EINVAL };
    // SAFETY: `up` stored them.
    let regs = unsafe { s.regs() };
    if s.osal.shutdown(&regs, &mut |us| clock.delay_us(us)) {
        0
    } else {
        -EINVAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::orangepi_zero2w_osal::{table_pages, HEAP_MAX};

    const H: &str = include_str!("../../include/yakogl_drivers.h");

    #[test]
    fn the_c_header_has_the_same_numbers_and_sizes() {
        for (name, v) in [
            ("YD_H618_OSAL_STOP_NONE", YD_H618_OSAL_STOP_NONE),
            ("YD_H618_OSAL_STOP_MEMORY", YD_H618_OSAL_STOP_MEMORY),
            ("YD_H618_OSAL_STOP_PROBE", YD_H618_OSAL_STOP_PROBE),
            ("YD_H618_OSAL_STOP_TABLES", YD_H618_OSAL_STOP_TABLES),
            ("YD_H618_OSAL_STOP_MMU", YD_H618_OSAL_STOP_MMU),
            ("YD_H618_INJECT_FRAGMENT", inject::Inject::Fragment as u32),
            ("YD_H618_INJECT_TILER", inject::Inject::Tiler as u32),
            ("YD_H618_INJECT_VERTEX", inject::Inject::Vertex as u32),
            ("YD_H618_INJECT_HEAP", inject::Inject::Heap as u32),
        ] {
            let l = H.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
            assert_eq!(l.split_whitespace().nth(2).unwrap().parse::<u32>().unwrap(), v, "{name}");
        }
        for (name, n) in [("mem", 72), ("up", 180), ("threads", 16), ("counts", 104), ("fault", 96)] {
            let want = format!("_Static_assert(sizeof(struct yd_h618_osal_{name}) == {n},");
            assert!(H.contains(&want), "{want}");
        }
    }

    /// The numbers YD_H618_OSAL_TABLE_PAGES (the header's own arithmetic,
    /// which sizes a static array) and `table_pages` give.
    #[test]
    fn the_header_s_table_count_is_the_osal_s() {
        assert!(
            H.contains("#define YD_H618_OSAL_TABLE_PAGES(heap, carve) (3u + ((heap) + 0x1fffffu) / 0x200000u + \\\n")
        );
        assert!(H.contains("((carve) + 0x1fffffu) / 0x200000u)\n"));
        assert_eq!(table_pages(16 << 20, 48 << 20), 3 + 8 + 24);
        assert_eq!(table_pages(4096, (2 << 20) + 4096), 3 + 1 + 2);
        assert!(H.contains("#define YD_H618_OSAL_HEAP_MAX  0x08000000u") && HEAP_MAX == 0x0800_0000);
        assert!(H.contains("#define YD_H618_OSAL_CARVE_MAX 0x10000000u") && CARVE_MAX == 0x1000_0000);
    }

    #[test]
    fn before_the_up_every_entry_refuses() {
        extern "C" fn d(_: u32) {}
        extern "C" fn t() -> u64 {
            0
        }
        let mut up = YdH618OsalUp::default();
        // SAFETY: each call returns before it touches a register.
        unsafe {
            assert_eq!(
                yd_h618_osal_up(1, core::ptr::null(), Some(d), Some(t), core::ptr::null_mut(), &mut up),
                -EINVAL
            );
            assert_eq!(yd_h618_osal_alloc(4096, 0, core::ptr::null_mut()), -EINVAL);
            assert_eq!(yd_h618_osal_submit(0x1000_0000, 0), -i64::from(EINVAL));
            assert_eq!((yd_h618_osal_poll(1), yd_h618_osal_completed(), yd_h618_osal_oldest()), (-EINVAL, 0, 0));
            assert_eq!(yd_h618_osal_irq(), 0);
            assert_eq!((yd_h618_osal_inject(5), yd_h618_osal_inject(4), yd_h618_osal_inject(0)), (-EINVAL, 0, 0));
            assert_eq!(yd_h618_osal_gpu(core::ptr::null_mut(), core::ptr::null_mut()), -EINVAL);
            assert_eq!(yd_h618_osal_shutdown(), -EINVAL);
        }
    }
}
