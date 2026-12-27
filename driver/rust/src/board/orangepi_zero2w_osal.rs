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
//! - A kick is submitted and returns ([`Osal::submit`]): one runs, one more
//!   may wait behind it. The kicks run one after the other, never two at a
//!   time, because they share the one tiler heap: the vertex/tiler chain on
//!   slot 1, then the fragment chain on slot 0, then the next kick. Each step
//!   is one look at the registers ([`Osal::pump`], which waits for nothing),
//!   made by the job interrupt ([`Osal::irq`]) and by every call that asks
//!   for a fence. Without the interrupt the steps only come later.
//! - A free waits for the kicks that may read what is freed: made while a
//!   frame is recorded, for that frame's kick; else for the last one
//!   submitted. So each kick outstanding has its own set of held pages.
//! - A kick that fails is lost: its fence completes and [`Osal::poll`] gives
//!   `-EIO` for it, its [`Fault`] is kept. The interrupt only takes note; the
//!   next call brings the GPU up again from its reset over the same tables, and
//!   the kick behind it then runs. After [`MAX_RESTARTS`] of them with no kick
//!   complete in between, or when a bring-up fails, every kick is lost.
//! - Nothing here is re-entrant: the caller keeps the interrupt out of every
//!   other call.
//! - The heap does not grow: Linux maps it on the tiler's translation faults
//!   (panfrost_mmu.c:544-655); here a frame that needs more than its size
//!   faults past its end, or ends out of memory, and is lost.

use crate::errno::{EAGAIN, EINVAL, EIO, ENOMEM, ENOTSUP};
use crate::gpu::mali::jm::{
    self, AsConfig, AsRefusal, JmIdent, JmModel, JmProbe, JmStop, JobFault, Kick, Look, PtFormat, SlotJob,
    SLOT_FRAGMENT, SLOT_VERTEX_TILER,
};
use crate::gpu::mali::pages::PageRuns;
use crate::gpu::mali::pgtable::{Prot, Table, PAGE};
use crate::gpu::mali::MaliRefusal;
use crate::mmio::Mmio;

#[cfg(any(feature = "h618-inject", test))]
pub mod inject;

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

/// The GPU's restarts in a row, no kick complete in between: one more and the
/// GPU is given up. Any number is allowed over an image's life, as on Linux,
/// which counts no resets (panfrost_job.c:636-745, `panfrost_reset`, sets no
/// limit and each loss costs its job alone: `:666`, `:838-846` no
/// `hang_limit`, `:929-931` no `guilty` flag for an entity). Linux never gives
/// up; here an application whose every frame is lost learns that the GPU does
/// not come back, after 8 s when each takes its [`jm::JOB_WAIT_US`].
pub const MAX_RESTARTS: u32 = 16;

/// The interrupts in a row that found nothing to do before the interrupt is
/// given up: the kicks then go on by the calls' looks alone.
pub const MAX_SPURIOUS: u32 = 64;

const AS0: u32 = 0;
/// The last losses, which [`Osal::poll`] knows: the caller asks for a fence
/// at the latest two kicks after it (at most two are outstanding).
const LOSSES: usize = 32;
/// The held sets: a kick's is its number's low bit (at most two consecutive
/// kicks are outstanding), and the frame being recorded has the third.
const RECORDING: usize = 2;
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
    /// `GPU_FAULT_STATUS`: a bus error outside every job; 0 none.
    pub gpu_status: u32,
}

/// What the kicks did: chains run and microseconds from a chain's start to
/// its end being seen, by slot.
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
    /// Microseconds the GPU had no kick, from the first one's end on.
    pub idle_us: u64,
    /// Kicks submitted while another was still running.
    pub overlapped: u32,
    /// Chain ends seen by the interrupt, and by a call.
    pub ends_irq: u32,
    pub ends_poll: u32,
    /// Interrupts with nothing to do.
    pub spurious: u32,
}

/// A kick given a fence, which is its number.
#[derive(Clone, Copy, Debug)]
struct Job {
    kick: u64,
    chains: Kick,
}

/// The kick on the GPU: its chain's slot, and when that was started.
#[derive(Clone, Copy, Debug)]
struct Run {
    job: Job,
    slot: u32,
    since_us: u64,
}

/// Why the running chain waits for a call to deal with it.
#[derive(Clone, Copy, Debug)]
enum Halt {
    /// The slot or the address space reports an error.
    Error,
    /// The slot did not take the chain.
    Refused(JobFault),
}

/// What a call needs of the image: the CPU's stores completed, the time, a
/// busy wait, a word of the carve-out by its CPU address.
pub trait Env {
    fn barrier(&mut self);
    fn now_us(&mut self) -> u64;
    fn delay_us(&mut self, us: u32);
    fn read(&mut self, cpu: usize) -> u32;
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
    held: [[u64; WORDS]; 3],
    held_pages: [u32; 3],
    frame_open: bool,
    running: Option<Run>,
    queued: Option<Job>,
    halt: Option<Halt>,
    /// The last kick complete, run or lost.
    done: u64,
    /// The last kicks lost, `0` for none, in order round the array.
    losses: [u64; LOSSES],
    /// When the GPU ran out of kicks.
    idle_since_us: Option<u64>,
    /// The interrupt is wanted, and was not given up.
    irq: bool,
    spurious_in_a_row: u32,
    gpu: Option<Gpu>,
    dead: bool,
    /// The restarts since the last kick that ran to its end.
    restarts_in_a_row: u32,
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
            held: [[0; WORDS]; 3],
            held_pages: [0; 3],
            frame_open: false,
            running: None,
            queued: None,
            halt: None,
            done: 0,
            losses: [0; LOSSES],
            idle_since_us: None,
            irq: false,
            spurious_in_a_row: 0,
            gpu: None,
            dead: false,
            restarts_in_a_row: 0,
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
                gpu_status: 0,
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
                idle_us: 0,
                overlapped: 0,
                ends_irq: 0,
                ends_poll: 0,
                spurious: 0,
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
        self.irq = false;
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
        (self.dead, self.restarts_in_a_row) = (false, 0);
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
    /// With none open, only the kicks submitted can read what was freed.
    pub fn frame_open(&mut self, open: bool) {
        self.frame_open = open;
        if !open {
            self.hand_over();
        }
    }

    /// `size` bytes in whole pages; `exec`: programs ([`EXEC_SPAN`]).
    /// `-ENOMEM` may be the held pages': the caller waits for
    /// [`Osal::outstanding`] and asks again.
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

    /// Gives an allocation back once no kick can read it (the module's
    /// comment). A window's gives nothing back.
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
            self.held[RECORDING][p / 64] |= 1 << (p % 64);
        }
        self.held_pages[RECORDING] += handle as u32;
        self.counts.held_pages += handle as u32;
        if !self.frame_open {
            self.hand_over();
        }
        0
    }

    /// What the frame being recorded held becomes the last submitted kick's,
    /// or goes back when that has completed.
    fn hand_over(&mut self) {
        let n = core::mem::take(&mut self.held_pages[RECORDING]);
        if n == 0 {
            return;
        }
        let k = (self.counts.kicks & 1) as usize;
        let (kicks, recording) = self.held.split_at_mut(RECORDING);
        for (to, from) in kicks[k].iter_mut().zip(recording[0].iter_mut()) {
            *to |= core::mem::take(from);
        }
        self.held_pages[k] += n;
        self.settle();
    }

    /// The held pages of every kick that has completed go back.
    fn settle(&mut self) {
        for kick in [self.counts.kicks, self.counts.kicks.wrapping_sub(1)] {
            let k = (kick & 1) as usize;
            // before the first kick, `kicks - 1` wraps: nothing is its
            let over = kick <= self.done || kick == u64::MAX;
            if !over || self.held_pages[k] == 0 {
                continue;
            }
            for w in 0..WORDS {
                let mut bits = core::mem::take(&mut self.held[k][w]);
                while bits != 0 {
                    let p = bits.trailing_zeros() as usize;
                    self.runs.release(w * 64 + p, 1);
                    bits &= bits - 1;
                }
            }
            let n = core::mem::take(&mut self.held_pages[k]);
            self.counts.live_pages -= n;
            self.counts.held_pages -= n;
        }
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

    /// The kick given its fence, and started when no other runs. `-EAGAIN`:
    /// one runs and one waits already; the caller waits for a fence and asks
    /// again. `-EIO`: the GPU is dead ([`Osal::is_dead`]). `barrier` completes
    /// the CPU's stores before the GPU may read them.
    pub fn submit(&mut self, m: &impl Mmio, chains: Kick, env: &mut impl Env) -> i64 {
        let inside = |h: u64| h == 0 || (h.is_multiple_of(64) && self.header_at(h).is_some());
        let Kick { vertex_tiler, fragment } = chains;
        if vertex_tiler | fragment == 0 || !inside(vertex_tiler) || !inside(fragment) {
            return -i64::from(EINVAL);
        }
        self.service(m, env);
        if self.gpu.is_none() || self.dead {
            self.counts.lost += 1;
            return -i64::from(EIO);
        }
        if self.queued.is_some() {
            return -i64::from(EAGAIN);
        }
        env.barrier();
        self.counts.kicks += 1;
        self.counts.overlapped += u32::from(self.running.is_some());
        // the pages freed while it was recorded are now held by this kick,
        // whose set the kick two before it left empty
        self.hand_over();
        self.queued = Some(Job { kick: self.counts.kicks, chains });
        self.pump(m, env.now_us());
        self.counts.kicks as i64
    }

    /// Every step the GPU's state allows now, without a wait: a chain that
    /// ended noted, the next one started. Returns the chain ends seen. After
    /// an error nothing moves until [`Osal::service`].
    fn pump(&mut self, m: &impl Mmio, now_us: u64) -> u32 {
        let mut ends = 0;
        let Some(base) = self.gpu.as_ref().map(|g| g.base) else { return 0 };
        while self.halt.is_none() {
            let Some(run) = self.running else {
                let Some(job) = self.queued.take() else { break };
                if let Some(t) = self.idle_since_us.take() {
                    self.counts.idle_us += now_us.saturating_sub(t);
                }
                let slot = if job.chains.vertex_tiler != 0 { SLOT_VERTEX_TILER } else { SLOT_FRAGMENT };
                self.start(m, job, slot, now_us);
                continue;
            };
            match jm::look(m, base, run.slot, AS0) {
                Look::Running => break,
                Look::Stopped => {
                    self.halt = Some(Halt::Error);
                    // its bits stay set until a call reads them
                    jm::job_irqs(m, base, false);
                }
                Look::Done(_) => {
                    ends += 1;
                    self.ended(m, run, now_us);
                }
            }
        }
        ends
    }

    /// `job`'s chain on `slot` started.
    fn start(&mut self, m: &impl Mmio, job: Job, slot: u32, now_us: u64) {
        let Some(g) = self.gpu.as_ref() else { return };
        let head = if slot == SLOT_FRAGMENT { job.chains.fragment } else { job.chains.vertex_tiler };
        let s = SlotJob { slot, head, affinity: g.ident.shader_present, as_nr: AS0, chain_flag: false };
        self.running = Some(Run { job, slot, since_us: now_us });
        if let Err(f) = jm::submit(m, g.base, &s, &g.model.quirks()) {
            self.halt = Some(Halt::Refused(f));
        }
    }

    /// `run`'s chain ended well: the kick's fragment chain is next, or the
    /// kick is complete.
    fn ended(&mut self, m: &impl Mmio, run: Run, now_us: u64) {
        let i = run.slot as usize;
        let us = now_us.saturating_sub(run.since_us);
        self.counts.last_us[i] = us as u32;
        self.counts.total_us[i] += us;
        self.counts.chains[i] += 1;
        if run.slot == SLOT_VERTEX_TILER && run.job.chains.fragment != 0 {
            self.start(m, run.job, SLOT_FRAGMENT, now_us);
        } else {
            self.restarts_in_a_row = 0;
            self.complete(run.job.kick, now_us);
        }
    }

    fn complete(&mut self, kick: u64, now_us: u64) {
        self.running = None;
        self.done = kick;
        self.idle_since_us = Some(now_us);
    }

    fn lose(&mut self, kick: u64, now_us: u64) {
        self.losses[self.counts.lost as usize % LOSSES] = kick;
        self.counts.lost += 1;
        self.complete(kick, now_us);
    }

    /// The job interrupt: [`Osal::pump`]. `false`: the interrupt is given up
    /// ([`MAX_SPURIOUS`] with nothing to do, or no GPU), and the caller turns
    /// its line off.
    pub fn irq(&mut self, m: &impl Mmio, now_us: u64) -> bool {
        let Some(base) = self.gpu.as_ref().map(|g| g.base) else { return false };
        let halted = self.halt.is_some();
        let ends = self.pump(m, now_us);
        self.counts.ends_irq += ends;
        if ends != 0 || self.halt.is_some() != halted {
            self.spurious_in_a_row = 0;
            return true;
        }
        self.counts.spurious += 1;
        self.spurious_in_a_row += 1;
        jm::job_irqs_clear(m, base, self.running.map(|r| r.slot));
        if self.spurious_in_a_row >= MAX_SPURIOUS {
            self.irq = false;
            jm::job_irqs(m, base, false);
        }
        self.irq
    }

    /// The job interrupt on at the GPU; its handler is [`Osal::irq`].
    pub fn irq_on(&mut self, m: &impl Mmio) {
        if let Some(g) = &self.gpu {
            self.irq = true;
            self.spurious_in_a_row = 0;
            jm::job_irqs(m, g.base, true);
        }
    }

    /// The interrupt takes the chains' ends.
    pub fn irq_is_on(&self) -> bool {
        self.irq
    }

    /// [`Osal::pump`], and what an interrupt cannot do: a chain that failed or
    /// ran longer than [`jm::JOB_WAIT_US`] read out and the GPU restarted, the
    /// held pages of the completed kicks given back.
    fn service(&mut self, m: &impl Mmio, env: &mut impl Env) {
        loop {
            let ends = self.pump(m, env.now_us());
            self.counts.ends_poll += ends;
            if ends != 0 {
                self.spurious_in_a_row = 0;
            }
            let Some(run) = self.running else { break };
            let late = env.now_us().saturating_sub(run.since_us) >= u64::from(jm::JOB_WAIT_US);
            if self.halt.is_none() && !late {
                break;
            }
            self.recover(m, run, env);
        }
        self.settle();
    }

    /// The running chain failed or hangs: read out, its kick lost, the GPU
    /// restarted. Bounded: a stop's wait, a reset's and a bring-up's.
    fn recover(&mut self, m: &impl Mmio, run: Run, env: &mut impl Env) {
        let Some(base) = self.gpu.as_ref().map(|g| g.base) else { return };
        let read_out = match self.halt.take() {
            Some(Halt::Refused(f)) => Err(f),
            halt => {
                let budget = if halt.is_some() { jm::STOP_WAIT_US } else { 0 };
                jm::wait(m, base, run.slot, AS0, budget, &mut |us| env.delay_us(us))
            }
        };
        let now = env.now_us();
        let mut job = match read_out {
            // it ended between the look and the stop
            Ok(_) => return self.ended(m, run, now),
            Err(job) => job,
        };
        job.waited_us = now.saturating_sub(run.since_us) as u32;
        let mut header = [0; 8];
        if let Some(cpu) = self.header_at(job.head) {
            for (i, w) in header.iter_mut().enumerate() {
                *w = env.read(cpu + 4 * i);
            }
        }
        // the restart's reset clears it
        let (gpu_status, ..) = jm::gpu_fault(m, base);
        self.fault = Fault { kick: run.job.kick, job, header, gpu_status };
        self.lose(run.job.kick, now);
        self.restart(m, base, &mut |us| env.delay_us(us));
        if self.dead {
            if let Some(q) = self.queued.take() {
                self.lose(q.kick, now);
            }
        } else if self.irq {
            jm::job_irqs(m, base, true);
        }
    }

    /// The CPU's address of a job header at `va`.
    fn header_at(&self, va: u64) -> Option<usize> {
        let off = va.checked_sub(CARVE_VA)?;
        (off.is_multiple_of(4) && off + 32 <= self.mem.carve_bytes).then(|| self.mem.carve_cpu + off as usize)
    }

    /// The CPU's address of a word of the carve-out at `va`.
    #[cfg(any(feature = "h618-inject", test))]
    pub fn word_at(&self, va: u64) -> Option<usize> {
        let off = va.checked_sub(CARVE_VA)?;
        (off.is_multiple_of(4) && off < self.mem.carve_bytes).then(|| self.mem.carve_cpu + off as usize)
    }

    /// After a fault: the reset stops whatever runs, then the power, the
    /// quirks and AS0 again, over the tables as they are.
    fn restart(&mut self, m: &impl Mmio, base: usize, delay_us: &mut impl FnMut(u32)) {
        self.dead = self.restarts_in_a_row >= MAX_RESTARTS
            || jm::probe(m, base, delay_us, &mut JmProbe::default()).is_err()
            || self.space(m, base, delay_us).is_err();
        if !self.dead {
            self.restarts_in_a_row += 1;
            self.counts.restarts += 1;
        }
    }

    /// The last fence complete, now. A kick after a lost one completes after
    /// it, so every fence up to it is.
    pub fn completed(&mut self, m: &impl Mmio, env: &mut impl Env) -> i64 {
        self.service(m, env);
        self.done as i64
    }

    /// One look at `fence`: 0 complete, 1 not yet, `-EIO` its kick was lost,
    /// `-EINVAL` never given out.
    pub fn poll(&mut self, m: &impl Mmio, fence: i64, env: &mut impl Env) -> i32 {
        self.service(m, env);
        match u64::try_from(fence) {
            Ok(f) if f > self.counts.kicks => -EINVAL,
            Err(_) => -EINVAL,
            Ok(f) if f > self.done => 1,
            Ok(f) if f != 0 && self.losses.contains(&f) => -EIO,
            Ok(_) => 0,
        }
    }

    /// The oldest fence not yet seen complete, or `None`.
    pub fn outstanding(&self) -> Option<i64> {
        (self.done < self.counts.kicks).then_some(self.done as i64 + 1)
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

    /// The GPU stopped, its address space disabled, reset; a kick still
    /// outstanding is lost (the caller waits for it first). The memory stays.
    /// `false`: it was not up.
    pub fn shutdown(&mut self, m: &impl Mmio, delay_us: &mut impl FnMut(u32)) -> bool {
        self.frame_open(false);
        let Some(g) = self.gpu.take() else { return false };
        self.irq = false;
        jm::quiesce(m, g.base, AS0, delay_us);
        let left = (self.running.take().map(|r| r.job), self.queued.take());
        for job in [left.0, left.1].into_iter().flatten() {
            self.lose(job.kick, 0);
        }
        (self.halt, self.idle_since_us) = (None, None);
        self.settle();
        true
    }
}

#[cfg(test)]
mod tests;
