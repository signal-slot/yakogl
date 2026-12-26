// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The logic of the Zephyr OSAL of a job-manager Mali (src/osal/
//! zephyr_mali_jm.c forwards each op here; the Orange Pi Zero 2W's Mali-G31,
//! issue #33058 stage 6): GPU memory, the frees a frame holds, the kick.
//! docs/notes/orange-pi-zero-2w-gl.md has the design and the memory map.
//!
//! - One address space (AS0), Mali's LPAE tables, built once by [`Osal::up`]:
//!   the tiler heap at [`HEAP_VA`] and the carve-out at [`CARVE_VA`], both
//!   mapped whole, so nothing is mapped or flushed afterwards.
//! - An allocation is a run of the carve-out's pages ([`PageRuns`]). One
//!   that will be executed does not cross a 16 MiB boundary of the VA
//!   ([`EXEC_SPAN`]).
//! - A kick is synchronous ([`jm::run_kick`]): the vertex/tiler chain on slot
//!   1 waited for, then the fragment chain on slot 0. A fence that was given
//!   out is therefore complete, and a free has only the frame being recorded
//!   to wait for: it is held until the next kick has run, or goes back at
//!   once when no frame is open.
//! - A kick that fails is lost (`-EIO`) and its [`Fault`] kept; the GPU is
//!   then brought up again from its reset over the same tables, at most
//!   [`MAX_RESTARTS`] times; after that, or when a bring-up fails, every
//!   later kick is `-EIO`.
//! - The heap does not grow: Linux maps it on the tiler's translation faults
//!   (panfrost_mmu.c:544-655); here a frame that needs more than its size
//!   faults past its end, or ends out of memory, and is lost.

use crate::errno::{EINVAL, EIO, ENOMEM, ENOTSUP};
use crate::gpu::mali::jm::{self, AsConfig, AsRefusal, JmIdent, JmModel, JmProbe, JmStop, JobFault, Kick, PtFormat};
use crate::gpu::mali::pages::PageRuns;
use crate::gpu::mali::pgtable::{Prot, Table, PAGE};
use crate::gpu::mali::MaliRefusal;
use crate::mmio::Mmio;

/// The tiler heap's GPU address, 2 MiB aligned, and the most it may have.
pub const HEAP_VA: u64 = 0x0800_0000;
pub const HEAP_MAX: u64 = 0x0800_0000;
/// The carve-out's GPU address, and the most it may have.
pub const CARVE_VA: u64 = 0x1000_0000;
pub const CARVE_MAX: u64 = 0x1000_0000;
const _: () = assert!(HEAP_VA + HEAP_MAX <= CARVE_VA && CARVE_VA + CARVE_MAX <= jm::VA_END);

/// A buffer of programs lies inside one such span of the VA: Bifrost's
/// program counter has 24 bits (panfrost aligns every executable object to
/// its size for it, `panfrost_gem_open` in panfrost_gem.c).
pub const EXEC_SPAN: u64 = 16 << 20;
const _: () = assert!(CARVE_VA.is_multiple_of(EXEC_SPAN));

/// The GPU's restarts in one image.
pub const MAX_RESTARTS: u32 = 16;

const AS0: u32 = 0;
const WORDS: usize = (CARVE_MAX / PAGE / 64) as usize;
/// [`Alloc::handle`] of a window, which no free gives back.
pub const WINDOW: usize = usize::MAX;

/// Read, written and executed: the carve-out is one mapping and holds the
/// programs too. The heap is not executed.
const CARVE_PROT: Prot = Prot { write: true, exec: true, cached: true };
const HEAP_PROT: Prot = Prot { write: true, exec: false, cached: true };

/// The page tables' pages for a heap and a carve-out of these sizes: a root,
/// a level 1, a level 2 (both lie in the first GiB), a level 3 per 2 MiB.
pub const fn table_pages(heap: u64, carve: u64) -> usize {
    (3 + heap.div_ceil(2 << 20) + carve.div_ceil(2 << 20)) as usize
}

/// The GPU's registers and the image's memory for it, all of the memory uncached on the CPU's side, page aligned
/// and zeroed once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mem {
    /// Where the CPU has the GPU's registers.
    pub regs: usize,
    pub tables_pa: u64,
    pub heap_pa: u64,
    pub heap_bytes: u64,
    pub carve_pa: u64,
    pub carve_cpu: usize,
    pub carve_bytes: u64,
    /// The carve-out's last bytes, the display's: never allocated.
    pub window_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alloc {
    pub cpu: usize,
    pub gpu: u64,
    pub phys: u64,
    pub size: usize,
    /// The allocation's pages, or [`WINDOW`]; never 0.
    pub handle: usize,
}

/// Why [`Osal::up`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpStop {
    /// A size or an address of [`Mem`], or the tables' page count.
    Memory,
    Probe(JmStop),
    Space(AsRefusal),
    Mmu(MaliRefusal, u32),
}

/// A kick that failed: which, the slot's record, and the header of the job
/// the slot stopped at (0 when it lies outside the carve-out).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fault {
    pub kick: u64,
    pub job: JobFault,
    pub header: [u32; 8],
}

/// What the kicks did: chains run and microseconds polled, by slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub kicks: u64,
    pub lost: u64,
    pub chains: [u32; 2],
    pub last_us: [u32; 2],
    pub total_us: [u64; 2],
    pub live_pages: u32,
    pub live_pages_high: u32,
    pub held_pages: u32,
    pub refused_frees: u32,
    pub restarts: u32,
}

struct Gpu {
    base: usize,
    model: JmModel,
    ident: JmIdent,
}

pub struct Osal {
    mem: Mem,
    /// The pages allocations come from: the carve-out's without the window's.
    pages: usize,
    runs: PageRuns<WORDS>,
    held: [u64; WORDS],
    frame_open: bool,
    gpu: Option<Gpu>,
    dead: bool,
    fault: Fault,
    counts: Counts,
}

impl Default for Osal {
    fn default() -> Self {
        Self::new()
    }
}

impl Osal {
    pub const fn new() -> Osal {
        Osal {
            mem: Mem {
                regs: 0,
                tables_pa: 0,
                heap_pa: 0,
                heap_bytes: 0,
                carve_pa: 0,
                carve_cpu: 0,
                carve_bytes: 0,
                window_bytes: 0,
            },
            pages: 0,
            runs: PageRuns::EMPTY,
            held: [0; WORDS],
            frame_open: false,
            gpu: None,
            dead: false,
            fault: Fault {
                kick: 0,
                job: JobFault {
                    slot: 0,
                    busy: None,
                    js_status: 0,
                    head: 0,
                    tail: 0,
                    mmu_status: 0,
                    mmu_address: 0,
                    mmu_raw: 0,
                    timed_out: false,
                    as_disabled: false,
                    as_disable_refused: None,
                    waited_us: 0,
                },
                header: [0; 8],
            },
            counts: Counts {
                kicks: 0,
                lost: 0,
                chains: [0; 2],
                last_us: [0; 2],
                total_us: [0; 2],
                live_pages: 0,
                live_pages_high: 0,
                held_pages: 0,
                refused_frees: 0,
                restarts: 0,
            },
        }
    }

    /// The GPU at `mem.regs`, powered and clocked, brought up with `mem`
    /// mapped: `jm::probe`, the tables, AS0. `tables` is `mem.tables_pa`'s
    /// memory. `barrier` completes the CPU's stores before the GPU's
    /// registers are written. `probe` is filled up to where it stopped. The
    /// allocations of a run before a [`Osal::shutdown`] stay.
    pub fn up(
        &mut self,
        m: &impl Mmio,
        mem: &Mem,
        tables: &mut [Table],
        barrier: &mut impl FnMut(),
        delay_us: &mut impl FnMut(u32),
        probe: &mut JmProbe,
    ) -> Result<(), UpStop> {
        let whole = |v: u64| v.is_multiple_of(PAGE);
        if !(whole(mem.tables_pa) && whole(mem.heap_pa) && whole(mem.heap_bytes) && whole(mem.carve_pa))
            || !(whole(mem.carve_bytes) && whole(mem.window_bytes))
            || !(1..=HEAP_MAX).contains(&mem.heap_bytes)
            || !(1..=CARVE_MAX).contains(&mem.carve_bytes)
            || mem.window_bytes >= mem.carve_bytes
            || tables.len() < table_pages(mem.heap_bytes, mem.carve_bytes)
        {
            return Err(UpStop::Memory);
        }
        let base = mem.regs;
        self.gpu = None;
        self.mem = *mem;
        self.pages = ((mem.carve_bytes - mem.window_bytes) / PAGE) as usize;
        let model = jm::probe(m, base, delay_us, probe).map_err(UpStop::Probe)?;
        let ident = probe.ident_after_reset;
        for t in tables.iter_mut() {
            t.fill(0);
        }
        let mut t = PtFormat::MaliLpae.tables(tables, mem.tables_pa, ident.mmu_features).map_err(UpStop::Space)?;
        jm::map(&mut t, HEAP_VA, mem.heap_pa, mem.heap_bytes, HEAP_PROT).map_err(UpStop::Space)?;
        jm::map(&mut t, CARVE_VA, mem.carve_pa, mem.carve_bytes, CARVE_PROT).map_err(UpStop::Space)?;
        barrier();
        self.space(m, base, delay_us)?;
        self.gpu = Some(Gpu { base, model, ident });
        self.dead = false;
        Ok(())
    }

    /// AS0 given the tables, then what the GPU may hold of them flushed.
    fn space(&self, m: &impl Mmio, base: usize, delay_us: &mut impl FnMut(u32)) -> Result<(), UpStop> {
        let cfg = AsConfig::new(PtFormat::MaliLpae, self.mem.tables_pa).map_err(UpStop::Space)?;
        jm::as_enable(m, base, AS0, &cfg, delay_us).map_err(|(w, v)| UpStop::Mmu(w, v))?;
        let end = CARVE_VA + self.mem.carve_bytes;
        jm::flush_range(m, base, AS0, HEAP_VA, end - HEAP_VA, delay_us).map_err(|(w, v)| UpStop::Mmu(w, v))?;
        Ok(())
    }

    /// The identity read after the reset; `None` before [`Osal::up`].
    pub fn ident(&self) -> Option<&JmIdent> {
        self.gpu.as_ref().map(|g| &g.ident)
    }

    /// The tiler heap (`OSAL_QUERY_MALI_JM_HEAP`): its GPU address and bytes.
    pub fn heap(&self) -> Option<(u64, u64)> {
        self.gpu.as_ref().map(|_| (HEAP_VA, self.mem.heap_bytes))
    }

    /// Whether the backend records a frame (`OSAL_QUERY_MALI_FRAME_OPEN`).
    /// With none open nothing can read what was freed any more.
    pub fn frame_open(&mut self, open: bool) {
        self.frame_open = open;
        if !open {
            self.drain();
        }
    }

    /// `size` bytes in whole pages; `exec`: programs ([`EXEC_SPAN`]).
    pub fn alloc(&mut self, size: usize, exec: bool) -> Result<Alloc, i32> {
        if self.gpu.is_none() || size == 0 {
            return Err(-EINVAL);
        }
        let n = size.div_ceil(PAGE as usize);
        // CARVE_VA is a multiple of EXEC_SPAN, so the page index is as good
        let span = if exec { (EXEC_SPAN / PAGE) as usize } else { usize::MAX };
        let first = self.runs.alloc_within(self.pages, n, span).ok_or(-ENOMEM)?;
        let c = &mut self.counts;
        c.live_pages += n as u32;
        c.live_pages_high = c.live_pages_high.max(c.live_pages);
        let off = first as u64 * PAGE;
        Ok(Alloc {
            cpu: self.mem.carve_cpu + off as usize,
            gpu: CARVE_VA + off,
            phys: self.mem.carve_pa + off,
            size: n * PAGE as usize,
            handle: n,
        })
    }

    /// Gives an allocation back: now, or after the frame being recorded has
    /// run. A window's gives nothing back.
    pub fn free(&mut self, gpu: u64, handle: usize) -> i32 {
        if handle == WINDOW {
            return 0;
        }
        let off = gpu.wrapping_sub(CARVE_VA);
        let first = (off / PAGE) as usize;
        if handle == 0
            || gpu < CARVE_VA
            || !off.is_multiple_of(PAGE)
            || first >= self.pages
            || handle > self.pages - first
            || !self.runs.is_run(first, handle)
        {
            self.counts.refused_frees += 1;
            return -EINVAL;
        }
        // a second free of the same pages finds the head already gone
        self.runs.unhead(first);
        for p in first..first + handle {
            self.held[p / 64] |= 1 << (p % 64);
        }
        self.counts.held_pages += handle as u32;
        if !self.frame_open {
            self.drain();
        }
        0
    }

    fn drain(&mut self) {
        if self.counts.held_pages == 0 {
            return;
        }
        for w in 0..WORDS {
            let mut bits = core::mem::take(&mut self.held[w]);
            while bits != 0 {
                let p = bits.trailing_zeros() as usize;
                self.runs.release(w * 64 + p, 1);
                bits &= bits - 1;
            }
        }
        self.counts.live_pages -= self.counts.held_pages;
        self.counts.held_pages = 0;
    }

    /// The GPU's view of `size` bytes at `phys`, which lie in the carve-out
    /// (the display's window, a buffer): no mapping is made.
    pub fn window(&self, phys: u64, size: usize) -> Result<Alloc, i32> {
        if self.gpu.is_none() || size == 0 {
            return Err(-EINVAL);
        }
        let off = phys.wrapping_sub(self.mem.carve_pa);
        if phys < self.mem.carve_pa || off >= self.mem.carve_bytes || size as u64 > self.mem.carve_bytes - off {
            return Err(-ENOTSUP);
        }
        Ok(Alloc { cpu: self.mem.carve_cpu + off as usize, gpu: CARVE_VA + off, phys, size, handle: WINDOW })
    }

    /// The two chains run, one after the other: the kick's fence, already
    /// complete, or `-EIO` ([`Osal::fault`]). `read` gives a word of the
    /// carve-out by its CPU address (the failed job's header).
    pub fn submit(
        &mut self,
        m: &impl Mmio,
        vertex_tiler: u64,
        fragment: u64,
        barrier: &mut impl FnMut(),
        delay_us: &mut impl FnMut(u32),
        read: &mut impl FnMut(usize) -> u32,
    ) -> i64 {
        let inside = |h: u64| h == 0 || (h.is_multiple_of(64) && self.header_at(h).is_some());
        if vertex_tiler | fragment == 0 || !inside(vertex_tiler) || !inside(fragment) {
            return -i64::from(EINVAL);
        }
        let Some(g) = self.gpu.as_ref().filter(|_| !self.dead) else {
            self.counts.lost += 1;
            return -i64::from(EIO);
        };
        let (base, quirks, affinity) = (g.base, g.model.quirks(), g.ident.shader_present);
        barrier();
        let ran = jm::run_kick(m, base, AS0, Kick { vertex_tiler, fragment }, affinity, &quirks, delay_us);
        self.counts.kicks += 1;
        let r = match ran {
            Ok(d) => {
                for (i, done) in [d.fragment, d.vertex_tiler].into_iter().enumerate() {
                    self.counts.last_us[i] = done.map_or(0, |d| d.waited_us);
                    self.counts.total_us[i] += u64::from(self.counts.last_us[i]);
                    self.counts.chains[i] += u32::from(done.is_some());
                }
                self.counts.kicks as i64
            }
            Err(job) => {
                let mut header = [0; 8];
                if let Some(cpu) = self.header_at(job.head) {
                    for (i, w) in header.iter_mut().enumerate() {
                        *w = read(cpu + 4 * i);
                    }
                }
                self.fault = Fault { kick: self.counts.kicks, job, header };
                self.counts.lost += 1;
                self.restart(m, base, delay_us);
                -i64::from(EIO)
            }
        };
        // no job runs: what the frame held is free
        self.drain();
        r
    }

    /// The CPU's address of a job header at `va`.
    fn header_at(&self, va: u64) -> Option<usize> {
        let off = va.checked_sub(CARVE_VA)?;
        (off.is_multiple_of(4) && off + 32 <= self.mem.carve_bytes).then(|| self.mem.carve_cpu + off as usize)
    }

    /// After a fault: the reset stops whatever runs, then the power, the
    /// quirks and AS0 again, over the tables as they are.
    fn restart(&mut self, m: &impl Mmio, base: usize, delay_us: &mut impl FnMut(u32)) {
        self.dead = self.counts.restarts >= MAX_RESTARTS
            || jm::probe(m, base, delay_us, &mut JmProbe::default()).is_err()
            || self.space(m, base, delay_us).is_err();
        if !self.dead {
            self.counts.restarts += 1;
        }
    }

    /// The last kick given a fence, complete.
    pub fn completed(&self) -> i64 {
        self.counts.kicks as i64
    }

    /// 0: `fence` is complete, as every fence given out is; `-EINVAL` for
    /// one that was not.
    pub fn wait(&self, fence: i64) -> i32 {
        if (0..=self.completed()).contains(&fence) {
            0
        } else {
            -EINVAL
        }
    }

    /// The last kick that failed; `kick` 0: none.
    pub fn fault(&self) -> &Fault {
        &self.fault
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    /// No later kick runs.
    pub fn is_dead(&self) -> bool {
        self.dead
    }

    /// The GPU stopped, its address space disabled, reset. The memory stays.
    /// `false`: it was not up.
    pub fn shutdown(&mut self, m: &impl Mmio, delay_us: &mut impl FnMut(u32)) -> bool {
        self.frame_open(false);
        let Some(g) = self.gpu.take() else { return false };
        jm::quiesce(m, g.base, AS0, delay_us);
        true
    }
}

#[cfg(test)]
mod tests;
