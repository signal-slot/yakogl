// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A register-level model of a job-manager Mali for the host tests: the
//! Mali-G31 as the Orange Pi Zero 2W's unit reads it (the identity words of
//! [`G31`]), with memory, so that a job chain really runs through the page
//! tables the kernel side built.
//!
//! What it models, and what it holds the driver to (a breach is a test
//! failure, not a register value):
//!
//! - reset: `GPU_CMD` 0x1 / 0x2 raise `RESET_COMPLETED` after `lag` reads of
//!   `GPU_INT_RAWSTAT`; a reset powers every block off, forgets every
//!   address space and empties the slots. `soft_reset_hangs` makes the soft
//!   reset never complete (the hard one does). Any other `GPU_CMD` (a CSF
//!   cache flush) fails the test.
//! - power: `*_PWRON` raises the block's `*_READY` after `lag` reads; the
//!   shader cores and the tiler only after the L2 is ready.
//! - address spaces: an `AS_COMMAND` while `AS_ACTIVE` is set fails the
//!   test; every command keeps `AS_ACTIVE` for `lag` reads of `AS_STATUS`;
//!   `LOCK` needs `AS_LOCKADDR` written since the last lock; `FLUSH_MEM` and
//!   `FLUSH_PT` need a `LOCK` before them, `UNLOCK` ends the lock; `UPDATE`
//!   latches `AS_TRANSTAB`, `AS_MEMATTR`, `AS_TRANSCFG`. The commands are
//!   logged per space ([`JmGpu::as_log`]).
//! - job slots: `JS_COMMAND_NEXT` = START runs the chain at `JS_HEAD_NEXT`
//!   in the space `JS_CONFIG_NEXT` names, walking each header through the
//!   latched tables (Mali's LPAE format in the legacy address mode, or
//!   VMSAv8-64 stage 1 with a 4 KiB granule; walked here from the descriptors
//!   in the model's memory, not through the table builder): a write-value job
//!   writes its value, a null job nothing, any other type does what the test
//!   gives ([`JmGpu::other_job`]); all are logged ([`JmGpu::ran`]); each
//!   header gets exception status DONE. The slot's done bit rises after
//!   `lag` reads of `JOB_INT_RAWSTAT`.
//! - faults: a header, payload or target the walk cannot translate (or a
//!   write to a read-only page) stops the chain: `AS_FAULTSTATUS` (the
//!   exception code with its level, the access type in bits 9:8),
//!   `AS_FAULTADDRESS` (the address that faulted), `MMU_INT_RAWSTAT` bit n; the slot stays active
//!   until the space is disabled (`UPDATE` with `ADRMODE_UNMAPPED`), then
//!   its error bit rises with the fault's code in `JS_STATUS`, `JS_HEAD` and
//!   `JS_TAIL` at the faulting header. This order (fault, space disabled,
//!   slot error) is the model's reading of panfrost's fault path
//!   (panfrost_mmu.c:871-874: "Disable the MMU to kill jobs on this AS"),
//!   not a measurement of the G31.
//! - `hang`: a started chain never ends until `JS_COMMAND` HARD_STOP, which
//!   ends it with `TERMINATED`.

use super::super::mmu::{
    mmu_as, AS_COMMAND, AS_COMMAND_FLUSH_MEM, AS_COMMAND_FLUSH_PT, AS_COMMAND_LOCK, AS_COMMAND_UNLOCK,
    AS_COMMAND_UPDATE, AS_FAULTADDRESS, AS_FAULTSTATUS, AS_LOCKADDR, AS_MEMATTR, AS_STATUS, AS_STATUS_AS_ACTIVE,
    AS_TRANSCFG, AS_TRANSCFG_ADRMODE_AARCH64_4K, AS_TRANSCFG_ADRMODE_UNMAPPED, AS_TRANSTAB, MMU_INT_CLEAR,
    MMU_INT_RAWSTAT,
};
use super::super::{
    GPU_AS_PRESENT, GPU_CMD, GPU_COHERENCY_FEATURES, GPU_CORE_FEATURES, GPU_ID, GPU_INT_CLEAR, GPU_INT_RAWSTAT,
    GPU_L2_FEATURES, GPU_L2_PRESENT, GPU_MEM_FEATURES, GPU_MMU_FEATURES, GPU_SHADER_PRESENT, GPU_TILER_FEATURES,
    GPU_TILER_PRESENT, IRQ_RESET_COMPLETED, L2_PWRON, L2_READY,
};
use super::*;
use crate::mmio::Mmio;
use std::cell::RefCell;
use std::collections::HashMap;

pub const BASE: usize = 0x0180_0000;

/// The unit's reads (docs/notes/pre-study-orange-pi-zero-2w.md, section 6,
/// through `DRM_IOCTL_PANFROST_GET_PARAM` under Armbian; issue #31625).
pub const G31_GPU_ID: u32 = 0x7093_0000;
pub const G31: [(usize, u32); 24] = [
    (GPU_ID, G31_GPU_ID),
    (GPU_L2_FEATURES, 0x0710_0206),
    (GPU_CORE_FEATURES, 0),
    (GPU_TILER_FEATURES, 0x209),
    (GPU_MEM_FEATURES, 0x1),
    (GPU_MMU_FEATURES, 0x2821),
    (GPU_AS_PRESENT, 0xff),
    (GPU_JS_PRESENT, 0x7),
    (GPU_THREAD_MAX_THREADS, 512),
    (GPU_THREAD_MAX_WORKGROUP_SIZE, 256),
    (GPU_THREAD_MAX_BARRIER_SIZE, 256),
    (GPU_THREAD_FEATURES, 0x0a04_4000),
    (GPU_THREAD_TLS_ALLOC, 0),
    (GPU_COHERENCY_FEATURES, 0),
    (GPU_AFBC_FEATURES, 0x10001),
    (0xb0, 0xf7ff_fffe),
    (0xb4, 0xc3ff_f7ff),
    (0xb8, 0xbfe1_ff9f),
    (0xbc, 0x10f6),
    (0xc0, 0x20e),
    (0xc4, 0x4fe),
    (0xc8, 0x7e),
    (GPU_SHADER_PRESENT, 1),
    (GPU_TILER_PRESENT, 1),
];
/// `L2_PRESENT` and `STACK_PRESENT` 1 (one core group) are set by
/// [`JmGpu::g31`] beside the table.
pub const G31_PRESENT: [(usize, u32); 2] = [(GPU_L2_PRESENT, 1), (GPU_STACK_PRESENT, 1)];

/// A GPU access, by its number in `AS_FAULTSTATUS` bits 9:8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Execute = 1,
    Read = 2,
    Write = 3,
}

/// What a job of a type this model does not run itself does (address space,
/// header VA, job type), or the fault it takes: `AS_FAULTSTATUS` and
/// the address.
pub type OtherJob = Box<dyn Fn(&JmGpu, u32, u64, u32) -> Result<(), (u32, u64)>>;

/// One address space: the words written, what `UPDATE` latched, the lock
/// state, reads left while active.
#[derive(Clone, Copy, Debug, Default)]
struct Space {
    latched: Option<(u64, u64, u64)>,
    lockaddr_written: bool,
    locked: bool,
    active: u32,
}

/// A slot's chain: its done bit after `left` more reads, unless it waits
/// for its space's disable after a fault, or hangs.
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    left: u32,
    /// The chain faulted and waits for its space to be disabled.
    fault_wait: Option<u32>,
    hung: bool,
}

pub struct JmGpu {
    pub regs: RefCell<HashMap<usize, u32>>,
    pub writes: RefCell<Vec<(usize, u32)>>,
    pub lag: u32,
    pub soft_reset_hangs: bool,
    pub hang: bool,
    /// Physical memory: from `mem_base`, `mem.len()` bytes.
    pub mem_base: u64,
    pub mem: RefCell<Vec<u8>>,
    /// (slot, header VA, job type) of every header a chain ran, in order.
    pub ran: RefCell<Vec<(u32, u64, u32)>>,
    /// Every `AS_COMMAND` per space, in order.
    pub as_log: RefCell<Vec<(u32, u32)>>,
    /// Every other job type, when a test models it.
    pub other_job: Option<OtherJob>,
    reset_left: RefCell<Option<u32>>,
    power_left: RefCell<[Option<u32>; 3]>,
    spaces: RefCell<[Space; 8]>,
    runs: RefCell<[Option<Run>; 3]>,
}

/// The power blocks in the order of `power_left`: L2, shader, tiler.
const BLOCKS: [(usize, usize); 3] = [(L2_PWRON, L2_READY), (SHADER_PWRON, SHADER_READY), (TILER_PWRON, TILER_READY)];

impl JmGpu {
    /// The G31 with `mem_bytes` of memory at `mem_base`; every wait takes
    /// `lag` reads.
    pub fn g31(lag: u32, mem_base: u64, mem_bytes: usize) -> JmGpu {
        let mut regs: HashMap<usize, u32> = G31.iter().copied().collect();
        regs.extend(G31_PRESENT);
        // a TILER_CONFIG left with a bit set, so that a write that does not
        // carry it back shows
        regs.insert(GPU_TILER_CONFIG, 0x10);
        JmGpu {
            regs: RefCell::new(regs),
            writes: RefCell::new(vec![]),
            lag,
            soft_reset_hangs: false,
            hang: false,
            mem_base,
            mem: RefCell::new(vec![0; mem_bytes]),
            ran: RefCell::new(vec![]),
            as_log: RefCell::new(vec![]),
            other_job: None,
            reset_left: RefCell::new(None),
            power_left: RefCell::new([None; 3]),
            spaces: RefCell::new([Space::default(); 8]),
            runs: RefCell::new([None; 3]),
        }
    }

    fn reg(&self, off: usize) -> u32 {
        *self.regs.borrow().get(&off).unwrap_or(&0)
    }
    fn reg64(&self, off: usize) -> u64 {
        u64::from(self.reg(off)) | u64::from(self.reg(off + 4)) << 32
    }
    fn or(&self, off: usize, bits: u32) {
        *self.regs.borrow_mut().entry(off).or_insert(0) |= bits;
    }

    /// Copy `bytes` into memory at physical `pa`.
    pub fn load(&self, pa: u64, bytes: &[u8]) {
        let o = (pa - self.mem_base) as usize;
        self.mem.borrow_mut()[o..o + bytes.len()].copy_from_slice(bytes);
    }
    /// `n` bytes at physical `pa`.
    pub fn peek(&self, pa: u64, n: usize) -> Vec<u8> {
        let o = (pa - self.mem_base) as usize;
        self.mem.borrow()[o..o + n].to_vec()
    }
    fn phys_u64(&self, pa: u64) -> Option<u64> {
        let o = pa.checked_sub(self.mem_base)? as usize;
        let m = self.mem.borrow();
        let b = m.get(o..o + 8)?;
        Some(u64::from_le_bytes(b.try_into().unwrap()))
    }

    /// The register writes, without `GPU_INT_CLEAR`, `JOB_INT_CLEAR` and
    /// `MMU_INT_CLEAR`.
    pub fn sequence(&self) -> Vec<(usize, u32)> {
        self.writes
            .borrow()
            .iter()
            .copied()
            .filter(|w| ![GPU_INT_CLEAR, JOB_INT_CLEAR, MMU_INT_CLEAR].contains(&w.0))
            .collect()
    }

    /// Translate `va` in space `as_nr`: the physical address, or the fault's
    /// `AS_FAULTSTATUS` (exception code with its level; the access type in
    /// bits 9:8).
    pub fn translate(&self, as_nr: u32, va: u64, access: Access) -> Result<u64, u32> {
        let how = (access as u32) << 8;
        let (transtab, _, transcfg) =
            self.spaces.borrow()[as_nr as usize].latched.ok_or(EXCEPTION_TRANSLATION_FAULT_0 | how)?;
        // the mode, and the levels the walk has: the legacy mode's walk is
        // four levels from a table AS_TRANSTAB's low bits name; the AArch64
        // mode's follows the input size, 48 bits when the field is 0
        let lpae = match transcfg & 0xf {
            AS_TRANSCFG_ADRMODE_LEGACY => {
                assert_eq!(transtab & 3, AS_TRANSTAB_LPAE_ADRMODE_TABLE, "legacy mode: AS_TRANSTAB names no table");
                true
            }
            AS_TRANSCFG_ADRMODE_AARCH64_4K => false,
            m => panic!("address mode {m} not modelled"),
        };
        let va_bits = match (transcfg >> 6) & 0x1f {
            0 => 48,
            ina => 55 - ina as u32,
        };
        let levels = (va_bits as usize - 12).div_ceil(9);
        let first = 4 - levels;
        if va >> va_bits != 0 {
            return Err(EXCEPTION_TRANSLATION_FAULT_0 | first as u32 | how);
        }
        let mut table = transtab & 0x0000_ffff_ffff_f000;
        for level in first..4 {
            let shift = 12 + 9 * (3 - level);
            let idx = (va >> shift) & 0x1ff;
            let d = self.phys_u64(table + idx * 8).ok_or(0xd0 | level as u32 | how)?;
            // a block above the last level is not modelled: the builder makes
            // none
            let want = if level < 3 || !lpae { 3 } else { 1 };
            if d & 3 != want {
                return Err(EXCEPTION_TRANSLATION_FAULT_0 | level as u32 | how);
            }
            if level < 3 {
                table = d & 0x0000_ffff_ffff_f000;
                continue;
            }
            let (readable, writable) = if lpae {
                (d & (1 << 6) != 0, d & (1 << 7) != 0)
            } else {
                if d & (1 << 10) == 0 {
                    return Err(EXCEPTION_ACCESS_FLAG_0 | 3 | how);
                }
                (d & (1 << 6) != 0, d & (1 << 7) == 0)
            };
            let allowed = match access {
                Access::Read => readable,
                Access::Write => writable,
                Access::Execute => readable && d & (1 << 54) == 0,
            };
            if !allowed {
                return Err(EXCEPTION_PERM_FAULT_0 | 3 | how);
            }
            return Ok((d & 0x0000_ffff_ffff_f000) | (va & 0xfff));
        }
        unreachable!()
    }

    /// `n` bytes at `va`, or the fault: its status and the address.
    pub fn read_va(&self, as_nr: u32, va: u64, n: usize) -> Result<Vec<u8>, (u32, u64)> {
        let mut out = Vec::with_capacity(n);
        for i in 0..n as u64 {
            let pa = self.translate(as_nr, va + i, Access::Read).map_err(|s| (s, va + i))?;
            let o = pa.wrapping_sub(self.mem_base) as usize;
            out.push(*self.mem.borrow().get(o).ok_or((0x88u32 | 2 << 8, va + i))?);
        }
        Ok(out)
    }

    pub fn write_va(&self, as_nr: u32, va: u64, bytes: &[u8]) -> Result<(), (u32, u64)> {
        for (i, b) in bytes.iter().enumerate() {
            let at = va + i as u64;
            let pa = self.translate(as_nr, at, Access::Write).map_err(|s| (s, at))?;
            let o = pa.wrapping_sub(self.mem_base) as usize;
            *self.mem.borrow_mut().get_mut(o).ok_or((0x88u32 | 3 << 8, at))? = *b;
        }
        Ok(())
    }

    /// Run the chain from `head` in `as_nr`: `Err((status, address,
    /// header))` at the first header that faults.
    fn run_chain(&self, slot: u32, as_nr: u32, head: u64) -> Result<u64, (u32, u64, u64)> {
        let mut va = head;
        let mut last = head;
        let mut n = 0;
        while va != 0 {
            n += 1;
            assert!(n < 1000, "a chain that does not end");
            let fault = |(s, at): (u32, u64)| (s, at, va);
            let h = self.read_va(as_nr, va, JOB_HEADER_BYTES).map_err(fault)?;
            let w4 = u32::from_le_bytes(h[16..20].try_into().unwrap());
            let job_type = (w4 >> 1) & 0x7f;
            let next = u64::from_le_bytes(h[24..32].try_into().unwrap());
            self.ran.borrow_mut().push((slot, va, job_type));
            if job_type == JOB_TYPE_WRITE_VALUE {
                let p = self.read_va(as_nr, va + 32, 24).map_err(fault)?;
                let target = u64::from_le_bytes(p[0..8].try_into().unwrap());
                let kind = u32::from_le_bytes(p[8..12].try_into().unwrap());
                let value = u64::from_le_bytes(p[16..24].try_into().unwrap());
                let bytes = match kind {
                    WRITE_VALUE_IMMEDIATE_64 => value.to_le_bytes().to_vec(),
                    WRITE_VALUE_IMMEDIATE_32 => (value as u32).to_le_bytes().to_vec(),
                    k => panic!("write-value type {k} not modelled"),
                };
                self.write_va(as_nr, target, &bytes).map_err(fault)?;
            } else if job_type != JOB_TYPE_NULL {
                if let Some(run) = &self.other_job {
                    run(self, as_nr, va, job_type).map_err(fault)?;
                }
            }
            self.write_va(as_nr, va, &EXCEPTION_DONE.to_le_bytes()).map_err(fault)?;
            last = va;
            va = next;
        }
        Ok(last)
    }

    fn start(&self, slot: u32) {
        let s = js(slot);
        let head = self.reg64(s + JS_HEAD_NEXT);
        let config = self.reg(s + JS_CONFIG_NEXT);
        assert_ne!(head, 0, "START with no head");
        assert!(self.runs.borrow()[slot as usize].is_none(), "START on a slot whose chain has not ended");
        for (i, (_, ready)) in BLOCKS.iter().enumerate() {
            assert_ne!(self.reg(*ready), 0, "START with power block {i} not ready");
        }
        let as_nr = config & 0xf;
        for (k, v) in [(JS_HEAD, head as u32), (JS_HEAD + 4, (head >> 32) as u32), (JS_CONFIG, config)] {
            self.regs.borrow_mut().insert(s + k, v);
        }
        self.regs.borrow_mut().insert(s + JS_STATUS, EXCEPTION_ACTIVE);
        self.regs.borrow_mut().insert(s + JS_COMMAND_NEXT, 0);
        let mut run = Run { left: self.lag, ..Run::default() };
        if self.hang {
            run.hung = true;
        } else {
            match self.run_chain(slot, as_nr, head) {
                Ok(last) => {
                    self.regs.borrow_mut().insert(s + JS_TAIL, last as u32);
                    self.regs.borrow_mut().insert(s + JS_TAIL + 4, (last >> 32) as u32);
                }
                Err((status, at, va)) => {
                    let a = mmu_as(as_nr);
                    self.regs.borrow_mut().insert(a + AS_FAULTSTATUS, status);
                    self.regs.borrow_mut().insert(a + AS_FAULTADDRESS, at as u32);
                    self.regs.borrow_mut().insert(a + AS_FAULTADDRESS + 4, (at >> 32) as u32);
                    self.or(MMU_INT_RAWSTAT, 1 << as_nr);
                    for (k, v) in [
                        (JS_HEAD, va as u32),
                        (JS_HEAD + 4, (va >> 32) as u32),
                        (JS_TAIL, va as u32),
                        (JS_TAIL + 4, (va >> 32) as u32),
                    ] {
                        self.regs.borrow_mut().insert(s + k, v);
                    }
                    run.fault_wait = Some(status & 0xff);
                }
            }
        }
        self.runs.borrow_mut()[slot as usize] = Some(run);
    }

    fn end(&self, slot: u32, status: u32, error: bool) {
        self.regs.borrow_mut().insert(js(slot) + JS_STATUS, status);
        self.or(JOB_INT_RAWSTAT, if error { job_int_err(slot) } else { job_int_done(slot) });
        self.runs.borrow_mut()[slot as usize] = None;
    }

    fn reset(&self) {
        *self.power_left.borrow_mut() = [None; 3];
        for (_, ready) in BLOCKS {
            self.regs.borrow_mut().insert(ready, 0);
        }
        *self.spaces.borrow_mut() = [Space::default(); 8];
        *self.runs.borrow_mut() = [None; 3];
    }

    fn as_command(&self, n: usize, cmd: u32) {
        self.as_log.borrow_mut().push((n as u32, cmd));
        let a = mmu_as(n as u32);
        let config = (self.reg64(a + AS_TRANSTAB), self.reg64(a + AS_MEMATTR), self.reg64(a + AS_TRANSCFG));
        {
            let mut sp = self.spaces.borrow_mut();
            let s = &mut sp[n];
            assert_eq!(s.active, 0, "AS_COMMAND {cmd} while AS {n} is active");
            match cmd {
                AS_COMMAND_LOCK => {
                    assert!(s.lockaddr_written, "LOCK of AS {n} without AS_LOCKADDR");
                    s.lockaddr_written = false;
                    s.locked = true;
                }
                AS_COMMAND_FLUSH_MEM | AS_COMMAND_FLUSH_PT => {
                    assert!(s.locked, "a flush of AS {n} without its LOCK");
                    s.locked = false;
                }
                AS_COMMAND_UNLOCK => s.locked = false,
                AS_COMMAND_UPDATE if config.2 & 0xf == AS_TRANSCFG_ADRMODE_UNMAPPED => s.latched = None,
                AS_COMMAND_UPDATE => s.latched = Some(config),
                c => panic!("AS_COMMAND {c} not modelled"),
            }
            s.active = self.lag;
        }
        if cmd == AS_COMMAND_UPDATE && config.2 & 0xf == AS_TRANSCFG_ADRMODE_UNMAPPED {
            // a chain stopped by a fault of this space ends now, with the
            // fault's code
            for slot in 0..3u32 {
                let r = self.runs.borrow()[slot as usize];
                if let Some(Run { fault_wait: Some(code), .. }) = r {
                    if self.reg(js(slot) + JS_CONFIG) & 0xf == n as u32 {
                        self.end(slot, code, true);
                    }
                }
            }
        }
    }

    /// The space `n`'s latched (TRANSTAB, MEMATTR, TRANSCFG).
    pub fn latched(&self, n: usize) -> Option<(u64, u64, u64)> {
        self.spaces.borrow()[n].latched
    }
}

impl Mmio for JmGpu {
    fn read32(&self, addr: usize) -> u32 {
        let off = addr - BASE;
        if (0x2400..0x2600).contains(&off) && (off - 0x2400) % 0x40 == AS_STATUS {
            let mut sp = self.spaces.borrow_mut();
            let s = &mut sp[(off - 0x2400) / 0x40];
            if s.active > 0 {
                s.active -= 1;
                return AS_STATUS_AS_ACTIVE;
            }
            return 0;
        }
        match off {
            GPU_INT_RAWSTAT => {
                let mut r = self.reset_left.borrow_mut();
                match *r {
                    Some(0) => {
                        *r = None;
                        drop(r);
                        self.or(GPU_INT_RAWSTAT, IRQ_RESET_COMPLETED);
                    }
                    Some(n) => *r = Some(n - 1),
                    None => {}
                }
            }
            JOB_INT_JS_STATE => {
                let runs = self.runs.borrow();
                return (0..3).filter(|&s| runs[s].is_some()).map(|s| 1 << s).sum();
            }
            JOB_INT_RAWSTAT => {
                for slot in 0..3u32 {
                    let r = self.runs.borrow()[slot as usize];
                    if let Some(mut run) = r {
                        if run.hung || run.fault_wait.is_some() {
                            continue;
                        }
                        if run.left == 0 {
                            self.end(slot, EXCEPTION_DONE, false);
                        } else {
                            run.left -= 1;
                            self.runs.borrow_mut()[slot as usize] = Some(run);
                        }
                    }
                }
            }
            _ => {
                for (i, (_, ready)) in BLOCKS.iter().enumerate() {
                    if off == *ready {
                        let mut p = self.power_left.borrow_mut();
                        match p[i] {
                            Some(0) => {
                                p[i] = None;
                                drop(p);
                                let present = [GPU_L2_PRESENT, GPU_SHADER_PRESENT, GPU_TILER_PRESENT][i];
                                let v = self.reg(present);
                                self.regs.borrow_mut().insert(*ready, v);
                            }
                            Some(n) => p[i] = Some(n - 1),
                            None => {}
                        }
                    }
                }
            }
        }
        self.reg(off)
    }

    fn write32(&self, addr: usize, val: u32) {
        let off = addr - BASE;
        self.writes.borrow_mut().push((off, val));
        let as_reg = |o: usize| (0x2400..0x2600).contains(&o).then(|| ((o - 0x2400) / 0x40, (o - 0x2400) % 0x40));
        match off {
            GPU_INT_CLEAR => {
                *self.regs.borrow_mut().entry(GPU_INT_RAWSTAT).or_insert(0) &= !val;
            }
            JOB_INT_CLEAR => {
                *self.regs.borrow_mut().entry(JOB_INT_RAWSTAT).or_insert(0) &= !val;
            }
            MMU_INT_CLEAR => {
                *self.regs.borrow_mut().entry(MMU_INT_RAWSTAT).or_insert(0) &= !val;
            }
            GPU_CMD => {
                assert!(
                    val == CMD_SOFT_RESET || val == CMD_HARD_RESET,
                    "GPU_CMD {val:#x}: a job-manager GPU takes only its reset commands here"
                );
                assert!(self.reset_left.borrow().is_none(), "a reset while one is pending");
                self.reset();
                if !(val == CMD_SOFT_RESET && self.soft_reset_hangs) {
                    *self.reset_left.borrow_mut() = Some(self.lag);
                }
            }
            _ if as_reg(off).is_some_and(|(_, r)| r == AS_COMMAND) => {
                self.as_command(as_reg(off).unwrap().0, val);
            }
            _ if as_reg(off).is_some_and(|(_, r)| r == AS_LOCKADDR || r == AS_LOCKADDR + 4) => {
                self.spaces.borrow_mut()[as_reg(off).unwrap().0].lockaddr_written = true;
                self.regs.borrow_mut().insert(off, val);
            }
            _ if BLOCKS.iter().any(|(on, _)| off == *on || off == on + 4) => {
                let i = BLOCKS.iter().position(|(on, _)| off == *on || off == on + 4).unwrap();
                if off == BLOCKS[i].0 && val != 0 {
                    if i > 0 {
                        assert_ne!(self.reg(L2_READY), 0, "shader or tiler powered before the L2 is ready");
                    }
                    self.power_left.borrow_mut()[i] = Some(self.lag);
                }
            }
            _ if (0x1800..0x1980).contains(&off) => {
                let (slot, r) = (((off - 0x1800) / 0x80) as u32, (off - 0x1800) % 0x80);
                match r {
                    JS_COMMAND_NEXT if val == JS_COMMAND_START => {
                        self.regs.borrow_mut().insert(off, val);
                        self.start(slot);
                    }
                    JS_COMMAND if val == JS_COMMAND_HARD_STOP => {
                        if self.runs.borrow()[slot as usize].is_some() {
                            self.end(slot, EXCEPTION_TERMINATED, true);
                        }
                    }
                    _ => {
                        self.regs.borrow_mut().insert(off, val);
                    }
                }
            }
            _ => {
                self.regs.borrow_mut().insert(off, val);
            }
        }
    }

    fn read8(&self, _: usize) -> u8 {
        unreachable!()
    }
    fn write8(&self, _: usize, _: u8) {
        unreachable!()
    }
}
