// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Orange Pi Zero 2W's first jobs from Zephyr (issue #33058, stages
//! 3 and 4; tools/probes/orangepi_zero2w/opi_gpu_tri), over a GPU
//! `gpu::mali::jm::probe` has brought up:
//!
//! - stage 3, steps 31-34: an address space. The probe's memory cleared and
//!   mapped, `AS_TRANSTAB`/`AS_MEMATTR`/`AS_TRANSCFG` latched into AS0, the
//!   lock, flush and unlock protocol, the registers and the fault words read
//!   back;
//! - stage 4, steps 41-43: one write-value job on slot 1, at a virtual
//!   address that is not its physical one, and its value read from memory.
//!
//! Stage 5, the triangle, comes with the arch-7 frame builder that generates
//! its frame.
//!
//! The run stops at the first failure and returns its step. A step's number
//! is recorded ([`Host::step`]) and its line printed before anything in it
//! can hang, since the board has no other output: after a hang the last
//! number is what is left.
//!
//! The memory is one arena the image gives, uncached on the CPU's side (the
//! GPU is not coherent, `COHERENCY_FEATURES` 0), so what the CPU stores needs
//! a barrier before the GPU's registers are written and nothing else; the
//! job's own configuration cleans the GPU's caches at its end
//! (`gpu::mali::jm::js_config`).

use core::fmt::{self, Write};

use crate::gpu::mali::jm::{
    self, access_name, as_enable, exception_name, flush_range, gpu_fault, js, map, run_kick, write_value_job, AsConfig,
    AsRefusal, JmModel, JobFault, Kick, PtFormat, EXCEPTION_DONE, JOB_INT_RAWSTAT, JS_COMMAND_NEXT, JS_STATUS,
    SHADER_PWRTRANS, SHADER_READY, TILER_PWRTRANS, TILER_READY, WRITE_VALUE_JOB_BYTES,
};
use crate::gpu::mali::mmu::{
    mmu_as, AS_FAULTADDRESS, AS_FAULTSTATUS, AS_MEMATTR, AS_STATUS, AS_TRANSCFG, AS_TRANSTAB, MMU_INT_RAWSTAT,
};
use crate::gpu::mali::pgtable::{Prot, Table, PAGE};
use crate::gpu::mali::{GPU_STATUS, L2_PWRTRANS, L2_READY};
use crate::mmio::Mmio;

/// The address space the probe uses.
const AS0: u32 = 0;

/// The page tables' pages: a root, a level 1, a level 2, and a level 3 per
/// 2 MiB of VA touched.
pub const TABLE_PAGES: usize = 16;

/// The arena, by offset: the tables, the write-value job, the cell it writes.
const TABLES_AT: usize = 0;
const JOB_AT: usize = TABLE_PAGES * PAGE as usize;
const CELL_AT: usize = JOB_AT + PAGE as usize;
/// The arena's size; it is 4 KiB aligned.
pub const ARENA_BYTES: usize = CELL_AT + PAGE as usize;

const JOB_VA: u64 = 0x0200_0000;
const CELL_VA: u64 = 0x0201_0000;
/// The value the job writes, and the byte its page holds before.
const VALUE: u64 = 0x5a4b_3034_3331_3631;
const BEFORE: u8 = 0xee;

/// Read and written by the GPU, not executed (panfrost maps every object read-write
/// and all but the code no-execute).
const DATA: Prot = Prot { write: true, exec: false, cached: true };

/// What is mapped: name, VA, offset in the arena, bytes, protection.
pub const MAPS: [(&str, u64, usize, usize, Prot); 2] =
    [("job", JOB_VA, JOB_AT, PAGE as usize, DATA), ("cell", CELL_VA, CELL_AT, PAGE as usize, DATA)];

/// The image under the probe: its record, its console, its clock and the
/// arena's memory (by offset; the CPU's uncached view of it).
pub trait Host {
    /// Record that `step` is about to run.
    fn step(&mut self, step: u32);
    /// Print one line.
    fn line(&mut self, line: &str);
    fn delay_us(&mut self, us: u32);
    /// Every store so far reaches memory before the next register write.
    fn barrier(&mut self);
    fn fill(&mut self, at: usize, len: usize, byte: u8);
    fn write(&mut self, at: usize, bytes: &[u8]);
    fn read(&mut self, at: usize, out: &mut [u8]);
    /// `build` run on the tables' pages, at the arena's start.
    fn tables(&mut self, build: &mut dyn FnMut(&mut [Table]));
}

/// What to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub format: PtFormat,
    /// 3 or 4: the last stage to run.
    pub last_stage: u32,
}

/// One line of the log; a longer one is cut.
struct Line {
    b: [u8; 240],
    n: usize,
}

impl Line {
    const fn new() -> Line {
        Line { b: [0; 240], n: 0 }
    }
    fn text(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("(not text)")
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.bytes().filter(u8::is_ascii) {
            if self.n == self.b.len() {
                return Err(fmt::Error);
            }
            self.b[self.n] = c;
            self.n += 1;
        }
        Ok(())
    }
}

macro_rules! say {
    ($h:expr, $($a:tt)*) => {{
        let mut l = Line::new();
        // a line cut at the buffer's end is printed as far as it goes
        let _ = write!(l, $($a)*);
        $h.line(l.text());
    }};
}

/// The mapped buffer `va` lies in, and the offset.
fn place(va: u64) -> (&'static str, u64) {
    for (name, at, _, len, _) in MAPS {
        if va >= at && va < at + len as u64 {
            return (name, va - at);
        }
    }
    ("nothing mapped", 0)
}

fn read64(m: &impl Mmio, at: usize) -> u64 {
    u64::from(m.read32(at)) | u64::from(m.read32(at + 4)) << 32
}

fn read_u32(h: &mut impl Host, at: usize) -> u32 {
    let mut b = [0; 4];
    h.read(at, &mut b);
    u32::from_le_bytes(b)
}

/// The level an address-space exception names: bits 2:0 of a translation or
/// address-size fault (7: no walk; an address-size fault's bit 2 says the
/// output), bits 1:0 of the others.
fn fault_level(code: u32) -> u32 {
    if matches!(code, 0xc0..=0xc7) {
        code & 7
    } else {
        code & 3
    }
}

/// `AS_FAULTSTATUS` and `AS_FAULTADDRESS` in words.
fn say_as_fault(h: &mut impl Host, status: u32, address: u64) {
    let (name, off) = place(address);
    say!(
        h,
        "  AS0 FAULTSTATUS 0x{status:08x}: {} level {}, {}, source 0x{:04x}; address 0x{address:x}: {name} +0x{off:x}",
        exception_name(status & 0xff),
        fault_level(status & 0xff),
        access_name(status),
        status >> 16
    );
}

/// The GPU's own state, for a stop of any kind.
fn say_gpu(m: &impl Mmio, base: usize, h: &mut impl Host) {
    let (status, address, raw) = gpu_fault(m, base);
    say!(
        h,
        "  GPU_STATUS 0x{:08x} GPU_INT_RAWSTAT 0x{raw:08x} GPU_FAULT 0x{status:08x} {} at 0x{address:x}",
        m.read32(base + GPU_STATUS),
        exception_name(status & 0xff)
    );
    say!(
        h,
        "  JOB_INT_RAWSTAT 0x{:08x} MMU_INT_RAWSTAT 0x{:08x} AS_STATUS 0x{:x}; READY L2 0x{:x} SHADER 0x{:x} TILER 0x{:x}, PWRTRANS 0x{:x} 0x{:x} 0x{:x}",
        m.read32(base + JOB_INT_RAWSTAT),
        m.read32(base + MMU_INT_RAWSTAT),
        m.read32(base + mmu_as(AS0) + AS_STATUS),
        m.read32(base + L2_READY),
        m.read32(base + SHADER_READY),
        m.read32(base + TILER_READY),
        m.read32(base + L2_PWRTRANS),
        m.read32(base + SHADER_PWRTRANS),
        m.read32(base + TILER_PWRTRANS)
    );
    for slot in [jm::SLOT_FRAGMENT, jm::SLOT_VERTEX_TILER] {
        let s = base + js(slot);
        say!(
            h,
            "  JS{slot} STATUS 0x{:08x} COMMAND_NEXT 0x{:x}",
            m.read32(s + JS_STATUS),
            m.read32(s + JS_COMMAND_NEXT)
        );
    }
}

/// A job that did not complete, in words. `head_at` is where the arena has
/// the chain's first header.
fn say_job_fault(m: &impl Mmio, base: usize, h: &mut impl Host, step: u32, f: &JobFault, head_at: usize) {
    if let Some(cmd) = f.busy {
        say!(h, "{step} FAIL: slot {} is taken before the submit, JS_COMMAND_NEXT 0x{cmd:x}", f.slot);
    } else if f.timed_out {
        say!(h, "{step} FAIL: slot {} timed out and was hard-stopped, {} us", f.slot, f.waited_us);
    } else {
        say!(h, "{step} FAIL: slot {} ended with an error after {} us", f.slot, f.waited_us);
    }
    let (name, off) = place(f.head);
    say!(
        h,
        "  JS_STATUS 0x{:08x} {}, JS_HEAD 0x{:x} ({name} +0x{off:x}), JS_TAIL 0x{:x}",
        f.js_status,
        exception_name(f.exception()),
        f.head,
        f.tail
    );
    if f.mmu_raw != 0 {
        say!(h, "  MMU_INT_RAWSTAT had 0x{:x}", f.mmu_raw);
        say_as_fault(h, f.mmu_status, f.mmu_address);
    } else {
        say!(h, "  no fault of the address space");
    }
    if let Some(s) = f.as_disable_refused {
        say!(h, "  AS0 could not be disabled: AS_STATUS 0x{s:x}");
    }
    say_header(h, head_at);
    say_gpu(m, base, h);
}

/// A job header as memory has it: the GPU writes the exception status, the
/// first incomplete task and the fault pointer (v7.xml "Job Header").
fn say_header(h: &mut impl Host, at: usize) {
    let mut b = [0u8; 32];
    h.read(at, &mut b);
    let w = |i: usize| u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
    say!(
        h,
        "  header: exception 0x{:08x} {}, first incomplete task {}, fault pointer 0x{:x}, control 0x{:08x} 0x{:08x}",
        w(0),
        exception_name(w(0) & 0xff),
        w(1),
        u64::from(w(2)) | u64::from(w(3)) << 32,
        w(4),
        w(5)
    );
}

/// The arena at physical `pa` through stages 3 to `plan.last_stage` on the
/// GPU mapped at `base`, which `jm::probe` brought up. `Err`: the step that
/// failed, its reason printed.
pub fn run(m: &impl Mmio, base: usize, pa: u64, plan: &Plan, h: &mut impl Host) -> Result<(), u32> {
    stage3(m, base, pa, plan.format, h)?;
    if plan.last_stage >= 4 {
        stage4(m, base, h)?;
    }
    Ok(())
}

fn stage3(m: &impl Mmio, base: usize, pa: u64, format: PtFormat, h: &mut impl Host) -> Result<(), u32> {
    h.step(31);
    say!(h, "31 tables: {} in AS0, arena 0x{pa:x} +0x{ARENA_BYTES:x}", format.name());
    let ident = jm::ident(m, base);
    if let Err(why) = ident.model() {
        say!(h, "31 FAIL: GPU_ID 0x{:08x}: {why:?}", ident.gpu_id);
        return Err(31);
    }
    h.fill(0, ARENA_BYTES, 0);
    let mut built: Result<usize, (&str, AsRefusal)> = Ok(0);
    h.tables(&mut |pages| {
        built = (|| {
            let mut t = format.tables(pages, pa + TABLES_AT as u64, ident.mmu_features).map_err(|e| ("root", e))?;
            for (name, va, at, len, prot) in MAPS {
                map(&mut t, va, pa + at as u64, len as u64, prot).map_err(|e| (name, e))?;
            }
            Ok(t.used())
        })();
    });
    let cfg = AsConfig::new(format, pa + TABLES_AT as u64);
    let (used, cfg) = match (built, cfg) {
        (Ok(u), Ok(c)) => (u, c),
        (Err((name, e)), _) => {
            say!(h, "31 FAIL: mapping {name}: {e:?}");
            return Err(31);
        }
        (_, Err(e)) => {
            say!(h, "31 FAIL: the configuration: {e:?}");
            return Err(31);
        }
    };
    for (name, va, at, len, _) in MAPS {
        say!(h, "  {name}: VA 0x{va:08x} PA 0x{:08x} +0x{len:x}", pa + at as u64);
    }
    h.barrier();

    h.step(32);
    say!(
        h,
        "32 enable AS0: {used} table pages, TRANSTAB 0x{:x} MEMATTR 0x{:x} TRANSCFG 0x{:x}",
        cfg.transtab,
        cfg.memattr,
        cfg.transcfg
    );
    match as_enable(m, base, AS0, &cfg, &mut |us| h.delay_us(us)) {
        Ok(o) => {
            say!(
                h,
                "  LOCKADDR 0x{:x}, polls lock {:?} flush {:?} update {:?}",
                o.flush.lockaddr,
                o.flush.lock_polls,
                o.flush.op_polls,
                o.update_polls
            );
        }
        Err((why, status)) => {
            say!(h, "32 FAIL: {why:?}, AS_STATUS 0x{status:x}");
            say_gpu(m, base, h);
            return Err(32);
        }
    }

    h.step(33);
    say!(h, "33 lock, FLUSH_PT, unlock over the window");
    match flush_range(m, base, AS0, JOB_VA, CELL_VA + PAGE - JOB_VA, &mut |us| h.delay_us(us)) {
        Ok(o) => say!(h, "  LOCKADDR 0x{:x}, polls lock {:?} flush {:?}", o.lockaddr, o.lock_polls, o.op_polls),
        Err((why, status)) => {
            say!(h, "33 FAIL: {why:?}, AS_STATUS 0x{status:x}");
            say_gpu(m, base, h);
            return Err(33);
        }
    }

    h.step(34);
    let a = base + mmu_as(AS0);
    let (tt, ma, tc) = (read64(m, a + AS_TRANSTAB), read64(m, a + AS_MEMATTR), read64(m, a + AS_TRANSCFG));
    let (raw, fs, fa) =
        (m.read32(base + MMU_INT_RAWSTAT), m.read32(a + AS_FAULTSTATUS), read64(m, a + AS_FAULTADDRESS));
    say!(
        h,
        "34 read back: TRANSTAB 0x{tt:x} MEMATTR 0x{ma:x} TRANSCFG 0x{tc:x}, STATUS 0x{:x}, MMU_INT_RAWSTAT 0x{raw:x} FAULTSTATUS 0x{fs:x} FAULTADDRESS 0x{fa:x}",
        m.read32(a + AS_STATUS)
    );
    if (tt, ma, tc) != (cfg.transtab, cfg.memattr, cfg.transcfg) {
        // no driver reads these back, so what they return is not a verdict:
        // stage 4's job is
        say!(h, "  NOTE: not the words written");
    }
    if raw != 0 {
        say!(h, "34 FAIL: a fault with no job run");
        say_as_fault(h, fs, fa);
        say_gpu(m, base, h);
        return Err(34);
    }
    say!(h, "stage 3 PASS");
    Ok(())
}

fn stage4(m: &impl Mmio, base: usize, h: &mut impl Host) -> Result<(), u32> {
    h.step(41);
    say!(h, "41 a write-value job at VA 0x{JOB_VA:x}: 0x{VALUE:x} to VA 0x{CELL_VA:x}");
    let mut job = [0u8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut job, 1, 0, CELL_VA, VALUE);
    h.write(JOB_AT, &job);
    h.fill(CELL_AT, PAGE as usize, BEFORE);
    h.barrier();

    h.step(42);
    say!(h, "42 slot 1 runs it");
    let kick = Kick { vertex_tiler: JOB_VA, fragment: 0 };
    let us = match kick_one(m, base, h, kick) {
        Ok(us) => us,
        Err(f) => {
            say_job_fault(m, base, h, 42, &f, JOB_AT);
            say_cell(h);
            return Err(42);
        }
    };

    h.step(43);
    say!(h, "43 slot 1 DONE after {us} us");
    let mut cell = [0u8; 16];
    h.read(CELL_AT, &mut cell);
    let mut want = [BEFORE; 16];
    want[..8].copy_from_slice(&VALUE.to_le_bytes());
    if cell != want {
        say!(h, "43 FAIL: the slot says DONE, memory does not");
        say_cell(h);
        say_header(h, JOB_AT);
        say_gpu(m, base, h);
        return Err(43);
    }
    say_header(h, JOB_AT);
    if read_u32(h, JOB_AT) & 0xff != EXCEPTION_DONE {
        // the value is the proof; whether a write-value job's header is
        // written back was never read on this GPU
        say!(h, "  NOTE: the header does not say DONE");
    }
    say!(h, "stage 4 PASS: the value is in memory");
    Ok(())
}

fn say_cell(h: &mut impl Host) {
    let mut b = [0u8; 16];
    h.read(CELL_AT, &mut b);
    say!(h, "  cell: {b:02x?}, 0x{BEFORE:x} before the job");
}

/// Run one chain and say how long it took.
fn kick_one(m: &impl Mmio, base: usize, h: &mut impl Host, kick: Kick) -> Result<u32, JobFault> {
    // the G31 is the only model run() takes
    let (cores, quirks) = (jm::ident(m, base).core_mask(), JmModel::G31.quirks());
    let d = run_kick(m, base, AS0, kick, cores, &quirks, &mut |us| h.delay_us(us))?;
    Ok(d.vertex_tiler.or(d.fragment).map_or(0, |d| d.waited_us))
}

#[cfg(test)]
mod tests;
