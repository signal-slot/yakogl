// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Orange Pi Zero 2W's board entries (driver/zephyr/lib/board/
//! orangepi_zero2w/, tools/probes/orangepi_zero2w/; issue #33058):
//!
//! - the SoC watchdog ([`yd_h618_wdt_arm`], [`yd_h618_wdt_feed`],
//!   [`yd_h618_wdt_alive`], [`yd_h618_wdt_stop`]; soc::h618);
//! - the GPU powered, clocked and out of reset ([`yd_h618_gpu_up`]);
//! - with `mali`, the G31's identity read with no write
//!   ([`yd_h618_gpu_ident`]) and the job manager's bring-up: reset, quirk
//!   writes, L2, shader cores, tiler ([`yd_h618_gpu_probe`];
//!   gpu::mali::jm::probe), then an address space, a first job and a
//!   triangle ([`yd_h618_gpu_tri`]; board::orangepi_zero2w_tri).
//!
//! The image hands in where it mapped each block (`device_map`); the
//! physical addresses are the `YD_H618_*_PHYS` of the header.

use crate::errno::{EINVAL, EIO};
use crate::mmio::Hw;
use crate::soc::h618::{self, Bases, GpuUp, GpuUpRefusal};
use core::mem::size_of;

/// `struct yd_h618_bases`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618Bases {
    pub ccu: usize,
    pub prcm: usize,
}

/// `struct yd_h618_gpu_up`: [`GpuUp`], and the refusal (0 none, 1 the PLL
/// did not lock).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618GpuUp {
    pub on: u32,
    pub refusal: u32,
    pub ppu_before: u32,
    pub pll_before: u32,
    pub gpu0_before: u32,
    pub bgr_before: u32,
    pub lock_us: u32,
    pub pll: u32,
    pub gpu0: u32,
    pub bgr: u32,
    /// The GPU clock the words written make (`soc::h618::gpu_hz`), 0 when
    /// not on.
    pub hz: u32,
}

const _: () = assert!(size_of::<YdH618GpuUp>() == 44);

pub const YD_H618_GPU_UP_PLL_NO_LOCK: u32 = 1;

fn up_record(o: &GpuUp, refusal: Option<GpuUpRefusal>) -> YdH618GpuUp {
    let on = refusal.is_none();
    YdH618GpuUp {
        on: on as u32,
        refusal: match refusal {
            None => 0,
            Some(GpuUpRefusal::PllNoLock(_)) => YD_H618_GPU_UP_PLL_NO_LOCK,
        },
        ppu_before: o.ppu_before,
        pll_before: o.pll_before,
        gpu0_before: o.gpu0_before,
        bgr_before: o.bgr_before,
        lock_us: o.lock_us,
        pll: o.pll,
        gpu0: o.gpu0,
        bgr: o.bgr,
        hz: if on { h618::gpu_hz(o.pll, o.gpu0).unwrap_or(0) as u32 } else { 0 },
    }
}

fn gpu_up_into(
    m: &impl crate::mmio::Mmio,
    b: &YdH618Bases,
    div: u32,
    delay_us: &mut impl FnMut(u32),
    out: &mut YdH618GpuUp,
) -> i32 {
    match h618::gpu_up_at(m, Bases { ccu: b.ccu, prcm: b.prcm }, div, delay_us) {
        Ok(o) => {
            *out = up_record(&o, None);
            0
        }
        Err((why, o)) => {
            *out = up_record(&o, Some(why));
            -EIO
        }
    }
}

/// Arm the watchdog mapped at `base` to reset the SoC after `seconds`
/// (1-16; more is 16) without a feed. Returns the MODE word written last.
///
/// # Safety
/// `base` maps the watchdog's 0x20 bytes.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_wdt_arm(base: usize, seconds: u32) -> u32 {
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    h618::wdt_arm(&hw, base, seconds)
}

/// Restart the watchdog's count: one write. Any context.
///
/// # Safety
/// As [`yd_h618_wdt_arm`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_wdt_feed(base: usize) {
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    h618::wdt_feed(&hw, base);
}

/// The main loop is alive at `uptime_ms`: the count is restarted and 1
/// returned below `lifetime_s` seconds of uptime; 0 from there on, with no
/// write. A `lifetime_s` of 0: 1, with no write (soc::h618::wdt_alive).
///
/// # Safety
/// As [`yd_h618_wdt_arm`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_wdt_alive(base: usize, uptime_ms: u64, lifetime_s: u32) -> i32 {
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    h618::wdt_alive(&hw, base, uptime_ms, lifetime_s).into()
}

/// Disable the watchdog.
///
/// # Safety
/// As [`yd_h618_wdt_arm`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_wdt_stop(base: usize) {
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    h618::wdt_stop(&hw, base);
}

/// The GPU's power domain on, PLL_GPU at 432 MHz and locked, the reset
/// deasserted, `gpu0` at 216 MHz, the bus gate open (soc::h618::gpu_up).
/// No GPU register is touched. 0 (`out->on` 1), `-EIO` (the PLL did not
/// lock: the reset stays asserted), `-EINVAL` (a null argument or base).
///
/// # Safety
/// `b` points at the bases, each a mapping of its block; `out` is valid for
/// a write; `delay_us` busy-waits.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_gpu_up(
    b: *const YdH618Bases,
    delay_us: Option<extern "C" fn(u32)>,
    out: *mut YdH618GpuUp,
) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { gpu_up_c(b, h618::GPU0_DIV, delay_us, out) }
}

/// [`yd_h618_gpu_up`] with `gpu0` at 432 MHz (soc::h618::GPU0_DIV_FULL): for a
/// supply that [`yd_h618_gpu_rail`] found high enough.
///
/// # Safety
/// As [`yd_h618_gpu_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_gpu_up_432(
    b: *const YdH618Bases,
    delay_us: Option<extern "C" fn(u32)>,
    out: *mut YdH618GpuUp,
) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { gpu_up_c(b, h618::GPU0_DIV_FULL, delay_us, out) }
}

/// `struct yd_h618_gpu_rail`: [`h618::GpuRail`], and why it is not known (0:
/// it is).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618GpuRail {
    pub mv: u32,
    pub control: u32,
    pub output: u32,
    pub version: u32,
    /// 1: the supply is on and high enough for 432 MHz.
    pub full_rate: u32,
    /// 1 the bus's clock, 2 the bus, 3 the PMIC.
    pub refusal: u32,
    /// The clock's register; the step (ip::sunxi_twi::Step) at bit 8 and the
    /// status, 0xff for a step that did not end; the PMIC's version.
    pub detail: u32,
}

const _: () = assert!(size_of::<YdH618GpuRail>() == 28);

fn rail_record(r: Result<h618::GpuRail, h618::RailRefusal>) -> YdH618GpuRail {
    use crate::ip::sunxi_twi::Refusal;
    let not = |refusal, detail| YdH618GpuRail { refusal, detail, ..YdH618GpuRail::default() };
    match r {
        Ok(g) => YdH618GpuRail {
            mv: g.mv,
            control: g.control.into(),
            output: g.output.into(),
            version: g.version.into(),
            full_rate: g.takes_full_rate().into(),
            ..YdH618GpuRail::default()
        },
        Err(h618::RailRefusal::Clock(v)) => not(1, v),
        Err(h618::RailRefusal::Bus(Refusal::Timeout(s))) => not(2, (s as u32) << 8 | 0xff),
        Err(h618::RailRefusal::Bus(Refusal::Status(s, got))) => not(2, (s as u32) << 8 | u32::from(got)),
        Err(h618::RailRefusal::Pmic(v)) => not(3, v.into()),
    }
}

/// The GPU's supply read from the PMIC over `r_i2c` (soc::h618::gpu_rail);
/// the PMIC is not written. 0, `-EIO` (`out->refusal`), `-EINVAL` (a null
/// argument or base).
///
/// # Safety
/// `prcm`, `r_pio` and `r_twi` map their blocks; `out` is valid for a write;
/// `delay_us` busy-waits.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_gpu_rail(
    prcm: usize,
    r_pio: usize,
    r_twi: usize,
    delay_us: Option<extern "C" fn(u32)>,
    out: *mut YdH618GpuRail,
) -> i32 {
    // SAFETY: the caller's contract.
    let (Some(out), Some(delay_us)) = (unsafe { out.as_mut() }, delay_us) else { return -EINVAL };
    if prcm == 0 || r_pio == 0 || r_twi == 0 {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    *out = rail_record(h618::gpu_rail(&hw, h618::RailBases { prcm, r_pio, r_twi }, &mut |us| delay_us(us)));
    if out.refusal == 0 {
        0
    } else {
        -EIO
    }
}

/// # Safety
/// As [`yd_h618_gpu_up`]'s.
unsafe fn gpu_up_c(
    b: *const YdH618Bases,
    div: u32,
    delay_us: Option<extern "C" fn(u32)>,
    out: *mut YdH618GpuUp,
) -> i32 {
    // SAFETY: the caller's contract.
    let (Some(b), Some(out), Some(delay_us)) = (unsafe { b.as_ref() }, unsafe { out.as_mut() }, delay_us) else {
        return -EINVAL;
    };
    if b.ccu == 0 || b.prcm == 0 {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    gpu_up_into(&hw, b, div, &mut |us| delay_us(us), out)
}

#[cfg(any(feature = "mali", test))]
pub(super) mod mali {
    use super::*;
    use crate::board::orangepi_zero2w_enlarged as enlarged;
    use crate::board::orangepi_zero2w_frame as frame;
    use crate::board::orangepi_zero2w_tri::{self as tri, Host, Plan};
    use crate::ffi::h618_display::mode_of;
    use crate::gpu::mali::jm::{self, JmIdent, JmModel, JmProbe, JmStop, PtFormat};
    use crate::gpu::mali::pgtable::{Table, PAGE};
    #[cfg(test)]
    use crate::gpu::mali::MaliRefusal;
    use crate::mmio::Mmio;

    /// `struct yd_h618_gpu_ident`: the job manager's identity words in
    /// [`JmIdent`]'s order, the 64-bit ones lo, hi; `model` 1 for the G31,
    /// 0 for a GPU `gpu::mali::jm` does not take.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct YdH618GpuIdent {
        pub gpu_id: u32,
        pub l2_features: u32,
        pub core_features: u32,
        pub tiler_features: u32,
        pub mem_features: u32,
        pub mmu_features: u32,
        pub as_present: u32,
        pub js_present: u32,
        pub thread_max_threads: u32,
        pub thread_max_workgroup_size: u32,
        pub thread_max_barrier_size: u32,
        pub thread_features: u32,
        pub thread_tls_alloc: u32,
        pub coherency_features: u32,
        pub afbc_features: u32,
        pub texture_features: [u32; 4],
        pub js_features: [u32; 3],
        pub shader_present: [u32; 2],
        pub tiler_present: [u32; 2],
        pub l2_present: [u32; 2],
        pub stack_present: [u32; 2],
        pub model: u32,
    }

    const _: () = assert!(size_of::<YdH618GpuIdent>() == 4 * 31);

    pub const YD_H618_MODEL_NONE: u32 = 0;
    pub const YD_H618_MODEL_G31: u32 = 1;

    fn lo_hi(v: u64) -> [u32; 2] {
        [v as u32, (v >> 32) as u32]
    }

    pub(super) fn ident_record(i: &JmIdent) -> YdH618GpuIdent {
        YdH618GpuIdent {
            gpu_id: i.gpu_id,
            l2_features: i.l2_features,
            core_features: i.core_features,
            tiler_features: i.tiler_features,
            mem_features: i.mem_features,
            mmu_features: i.mmu_features,
            as_present: i.as_present,
            js_present: i.js_present,
            thread_max_threads: i.thread_max_threads,
            thread_max_workgroup_size: i.thread_max_workgroup_size,
            thread_max_barrier_size: i.thread_max_barrier_size,
            thread_features: i.thread_features,
            thread_tls_alloc: i.thread_tls_alloc,
            coherency_features: i.coherency_features,
            afbc_features: i.afbc_features,
            texture_features: i.texture_features,
            js_features: i.js_features,
            shader_present: lo_hi(i.shader_present),
            tiler_present: lo_hi(i.tiler_present),
            l2_present: lo_hi(i.l2_present),
            stack_present: lo_hi(i.stack_present),
            model: match i.model() {
                Ok(JmModel::G31) => YD_H618_MODEL_G31,
                Err(_) => YD_H618_MODEL_NONE,
            },
        }
    }

    /// `struct yd_h618_gpu_probe`: where [`jm::probe`] stopped and what it
    /// did up to there. `stop` 0 none, 1 the GPU is not taken (nothing
    /// written), 2 the reset, 3 the power-on; `refusal` the
    /// `YD_MALI_*` number of 2 and 3, `detail` its value (lo, hi).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct YdH618GpuProbe {
        pub stop: u32,
        pub refusal: u32,
        pub detail: [u32; 2],
        /// The soft and the hard reset's waits in µs, `u32::MAX` for one
        /// that did not complete or did not run.
        pub soft_reset_us: u32,
        pub hard_reset_us: u32,
        /// `SHADER_CONFIG` as written (`u32::MAX`: not written),
        /// `TILER_CONFIG` as read and as written back.
        pub shader_config: u32,
        pub tiler_config_read: u32,
        pub tiler_config: u32,
        /// `L2_READY`, `SHADER_READY`, `TILER_READY` after the power-on
        /// (lo words; the G31 has one of each).
        pub ready: [u32; 3],
        /// The identity read after the reset.
        pub ident: YdH618GpuIdent,
    }

    const _: () = assert!(size_of::<YdH618GpuProbe>() == 4 * (12 + 31));

    pub const YD_H618_PROBE_STOP_NONE: u32 = 0;
    pub const YD_H618_PROBE_STOP_UNSUPPORTED: u32 = 1;
    pub const YD_H618_PROBE_STOP_RESET: u32 = 2;
    pub const YD_H618_PROBE_STOP_POWER: u32 = 3;

    pub(in crate::ffi) fn probe_record(p: &JmProbe, r: Result<JmModel, JmStop>) -> YdH618GpuProbe {
        let (stop, refusal, detail) = match r {
            Ok(_) => (YD_H618_PROBE_STOP_NONE, 0, 0),
            Err(JmStop::Unsupported(_)) => (YD_H618_PROBE_STOP_UNSUPPORTED, 0, 0),
            Err(JmStop::Reset(w, v)) => (YD_H618_PROBE_STOP_RESET, w as u32, u64::from(v)),
            Err(JmStop::Power(w, v)) => (YD_H618_PROBE_STOP_POWER, w as u32, v),
        };
        YdH618GpuProbe {
            stop,
            refusal,
            detail: lo_hi(detail),
            soft_reset_us: p.reset.soft.map_or(u32::MAX, |r| r.waited_us),
            hard_reset_us: p.reset.hard.map_or(u32::MAX, |r| r.waited_us),
            shader_config: p.quirks.shader_config.unwrap_or(u32::MAX),
            tiler_config_read: p.quirks.tiler_config_read,
            tiler_config: p.quirks.tiler_config,
            ready: [p.power.l2.ready as u32, p.power.shader.ready as u32, p.power.tiler.ready as u32],
            ident: ident_record(&p.ident_after_reset),
        }
    }

    /// The refusals a probe stop can carry, by their names in the header.
    #[cfg(test)]
    pub(super) const REFUSALS: [(&str, MaliRefusal); 7] = [
        ("YD_H618_MALI_L2_TRANS_TIMEOUT", MaliRefusal::L2TransTimeout),
        ("YD_H618_MALI_L2_READY_TIMEOUT", MaliRefusal::L2ReadyTimeout),
        ("YD_H618_MALI_HARD_RESET_TIMEOUT", MaliRefusal::HardResetTimeout),
        ("YD_H618_MALI_SHADER_TRANS_TIMEOUT", MaliRefusal::ShaderTransTimeout),
        ("YD_H618_MALI_SHADER_READY_TIMEOUT", MaliRefusal::ShaderReadyTimeout),
        ("YD_H618_MALI_TILER_TRANS_TIMEOUT", MaliRefusal::TilerTransTimeout),
        ("YD_H618_MALI_TILER_READY_TIMEOUT", MaliRefusal::TilerReadyTimeout),
    ];

    /// The identity registers of the GPU mapped at `gpu`, read with no
    /// write. The caller has brought the GPU up ([`yd_h618_gpu_up`]
    /// returned 0). 0, `-EINVAL`.
    ///
    /// # Safety
    /// `gpu` maps the GPU's registers; `out` is valid for a write.
    #[no_mangle]
    pub unsafe extern "C" fn yd_h618_gpu_ident(gpu: usize, out: *mut YdH618GpuIdent) -> i32 {
        // SAFETY: the caller's contract.
        let Some(out) = (unsafe { out.as_mut() }) else { return -EINVAL };
        if gpu == 0 {
            return -EINVAL;
        }
        // SAFETY: the caller's contract.
        let hw = unsafe { Hw::new() };
        *out = ident_record(&jm::ident(&hw, gpu));
        0
    }

    /// The job manager's bring-up of the GPU mapped at `gpu`
    /// (gpu::mali::jm::probe): the identity (a GPU other than the G31 is
    /// refused before any write), the soft reset (the hard one after its
    /// timeout), the G31's quirk writes, L2, shader cores, tiler, the job
    /// and MMU interrupts masked and cleared. 0, `-EIO` (`out->stop`),
    /// `-EINVAL`.
    ///
    /// # Safety
    /// As [`yd_h618_gpu_ident`]'s; `delay_us` busy-waits.
    #[no_mangle]
    pub unsafe extern "C" fn yd_h618_gpu_probe(
        gpu: usize,
        delay_us: Option<extern "C" fn(u32)>,
        out: *mut YdH618GpuProbe,
    ) -> i32 {
        // SAFETY: the caller's contract.
        let (Some(out), Some(delay_us)) = (unsafe { out.as_mut() }, delay_us) else { return -EINVAL };
        if gpu == 0 {
            return -EINVAL;
        }
        // SAFETY: the caller's contract.
        let hw = unsafe { Hw::new() };
        let mut p = JmProbe::default();
        let r = jm::probe(&hw, gpu, &mut |us| delay_us(us), &mut p);
        *out = probe_record(&p, r);
        if r.is_ok() {
            0
        } else {
            -EIO
        }
    }

    /// `struct yd_h618_tri`: the memory and the callbacks of
    /// [`yd_h618_gpu_tri`].
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct YdH618Tri {
        /// [`YD_H618_TRI_ARENA_BYTES`] of memory, 4 KiB aligned, uncached
        /// (Normal non-cacheable), and its physical address.
        pub arena: *mut u8,
        pub arena_pa: u64,
        /// [`YD_H618_TRI_FORMAT_LPAE`] or [`YD_H618_TRI_FORMAT_AARCH64`].
        pub format: u32,
        /// 3, 4 or 5: the last stage run.
        pub last_stage: u32,
        /// The step about to run.
        pub step: Option<extern "C" fn(u32)>,
        /// A line of the log, NUL-terminated, without its end of line.
        pub line: Option<extern "C" fn(*const core::ffi::c_char)>,
        pub delay_us: Option<extern "C" fn(u32)>,
        /// Where each GPU access is recorded before it is made ([`Traced`]),
        /// or null.
        pub trace: *mut u32,
    }

    /// The GPU's registers with the last access recorded in memory that
    /// outlives a reset: a register access that never completes stops the
    /// CPU, and then this names it. Four words: the accesses begun, the last
    /// one's register offset (bit 31: a write), its value (a read: 0), the
    /// accesses completed.
    pub(in crate::ffi) struct Traced<M> {
        hw: M,
        gpu: usize,
        at: *mut u32,
    }

    impl<M: Mmio> Traced<M> {
        /// # Safety
        /// `at` is null or four aligned words, uncached on the board.
        pub(in crate::ffi) unsafe fn new(hw: M, gpu: usize, at: *mut u32) -> Traced<M> {
            Traced { hw, gpu, at }
        }
        fn put(&self, word: usize, v: u32) {
            // SAFETY: `new`'s contract; `word` is below 4.
            unsafe { self.at.add(word).write_volatile(v) }
        }
        fn around<R>(&self, what: u32, val: u32, access: impl FnOnce() -> R) -> R {
            if self.at.is_null() {
                return access();
            }
            // SAFETY: `new`'s contract.
            let n = unsafe { self.at.read_volatile() }.wrapping_add(1);
            self.put(1, what);
            self.put(2, val);
            self.put(0, n);
            barrier();
            let r = access();
            self.put(3, n);
            r
        }
    }

    impl<M: Mmio> Mmio for Traced<M> {
        fn read32(&self, addr: usize) -> u32 {
            self.around((addr - self.gpu) as u32, 0, || self.hw.read32(addr))
        }
        fn write32(&self, addr: usize, val: u32) {
            self.around((addr - self.gpu) as u32 | 1 << 31, val, || self.hw.write32(addr, val))
        }
        fn read8(&self, addr: usize) -> u8 {
            self.hw.read8(addr)
        }
        fn write8(&self, addr: usize, val: u8) {
            self.hw.write8(addr, val)
        }
        // one record, the value's low half in it
        fn read64(&self, addr: usize) -> u64 {
            self.around((addr - self.gpu) as u32, 0, || self.hw.read64(addr))
        }
        fn write64(&self, addr: usize, val: u64) {
            self.around((addr - self.gpu) as u32 | 1 << 31, val as u32, || self.hw.write64(addr, val))
        }
    }

    /// Completes the stores before it.
    pub(in crate::ffi) fn barrier() {
        #[cfg(target_arch = "aarch64")]
        // SAFETY: a barrier.
        unsafe {
            core::arch::asm!("dsb sy", options(nostack, preserves_flags));
        }
    }

    /// `struct yd_h618_quiet`: what [`yd_h618_gpu_off`] saw
    /// ([`jm::Quiesced`]); `u32::MAX` in the last two: nothing refused.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct YdH618Quiet {
        pub js_before: u32,
        pub js_after: u32,
        pub as_status: u32,
        pub reset_raw: u32,
    }

    /// The GPU mapped at `gpu` stopped (jobs, address space 0, reset;
    /// gpu::mali::jm::quiesce), then its bus gate, its clock, its reset and
    /// its power domain off (soc::h618::gpu_down). Only after
    /// [`yd_h618_gpu_up`] returned 0: a register read of an unpowered GPU may
    /// never complete. At most about 40 ms. 0, `-EINVAL`.
    ///
    /// # Safety
    /// As [`yd_h618_gpu_probe`]'s; `trace` as [`YdH618Tri`]'s; any context.
    #[no_mangle]
    pub unsafe extern "C" fn yd_h618_gpu_off(
        b: *const YdH618Bases,
        gpu: usize,
        delay_us: Option<extern "C" fn(u32)>,
        trace: *mut u32,
        out: *mut YdH618Quiet,
    ) -> i32 {
        // SAFETY: the caller's contract.
        let (Some(b), Some(delay_us), Some(out)) = (unsafe { b.as_ref() }, delay_us, unsafe { out.as_mut() }) else {
            return -EINVAL;
        };
        if gpu == 0 || b.ccu == 0 || b.prcm == 0 {
            return -EINVAL;
        }
        // SAFETY: the caller's contract.
        let (t, hw) = unsafe { (Traced::new(Hw::new(), gpu, trace), Hw::new()) };
        let q = jm::quiesce(&t, gpu, 0, &mut |us| delay_us(us));
        h618::gpu_down(&hw, Bases { ccu: b.ccu, prcm: b.prcm });
        *out = YdH618Quiet {
            js_before: q.js_before,
            js_after: q.js_after,
            as_status: q.as_stuck.unwrap_or(u32::MAX),
            reset_raw: q.reset_refused.map_or(u32::MAX, |(_, raw)| raw),
        };
        0
    }

    pub const YD_H618_TRI_ARENA_BYTES: usize = 0x0101_b000;
    const _: () = assert!(tri::ARENA_BYTES == YD_H618_TRI_ARENA_BYTES);
    /// The render target in the arena: R, G, B, A bytes, its first line
    /// GL's bottom one.
    pub const YD_H618_TRI_TARGET_OFFSET: usize = 0x1_7000;
    pub const YD_H618_TRI_TARGET_BYTES: usize = 0x4000;
    pub const YD_H618_TRI_TARGET_WIDTH: usize = 64;
    pub const YD_H618_TRI_TARGET_HEIGHT: usize = 64;
    pub const YD_H618_TRI_TARGET_PITCH: usize = 256;
    const _: () = {
        assert!(tri::TARGET_AT == YD_H618_TRI_TARGET_OFFSET);
        assert!(enlarged::TARGET_BYTES == YD_H618_TRI_TARGET_BYTES);
        assert!(frame::WIDTH == YD_H618_TRI_TARGET_WIDTH && frame::HEIGHT == YD_H618_TRI_TARGET_HEIGHT);
        assert!(frame::ROW_STRIDE == YD_H618_TRI_TARGET_PITCH);
    };
    pub const YD_H618_TRI_FORMAT_LPAE: u32 = 0;
    pub const YD_H618_TRI_FORMAT_AARCH64: u32 = 1;

    /// The image under the triangle: its arena and its callbacks.
    struct Image {
        arena: *mut u8,
        step: extern "C" fn(u32),
        line: extern "C" fn(*const core::ffi::c_char),
        delay_us: extern "C" fn(u32),
    }

    impl Image {
        /// `len` bytes at `at` are in the arena.
        fn at(&self, at: usize, len: usize) -> *mut u8 {
            assert!(at <= tri::ARENA_BYTES && len <= tri::ARENA_BYTES - at);
            // SAFETY: inside the arena, whose size the caller vouched for.
            unsafe { self.arena.add(at) }
        }
    }

    impl Host for Image {
        fn step(&mut self, step: u32) {
            (self.step)(step);
        }
        fn line(&mut self, line: &str) {
            let mut b = [0u8; 256];
            let n = line.len().min(b.len() - 1);
            b[..n].copy_from_slice(&line.as_bytes()[..n]);
            (self.line)(b.as_ptr().cast());
        }
        fn delay_us(&mut self, us: u32) {
            (self.delay_us)(us);
        }
        fn barrier(&mut self) {
            barrier();
        }
        fn fill(&mut self, at: usize, len: usize, byte: u8) {
            // SAFETY: `at` checked the range; the GPU runs no job meanwhile.
            unsafe { self.at(at, len).write_bytes(byte, len) }
        }
        fn write(&mut self, at: usize, bytes: &[u8]) {
            // SAFETY: as in `fill`; `bytes` is not in the arena.
            unsafe { self.at(at, bytes.len()).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) }
        }
        fn read(&mut self, at: usize, out: &mut [u8]) {
            // SAFETY: as in `write`.
            unsafe { self.at(at, out.len()).copy_to_nonoverlapping(out.as_mut_ptr(), out.len()) }
        }
        fn tables(&mut self, build: &mut dyn FnMut(&mut [Table])) {
            let p = self.at(0, tri::TABLE_PAGES * PAGE as usize).cast::<Table>();
            // SAFETY: the arena's first pages, 4 KiB aligned, zeroed by the
            // run before this; the slice ends with the call, before the
            // tables are given to the GPU.
            build(unsafe { core::slice::from_raw_parts_mut(p, tri::TABLE_PAGES) });
        }
    }

    /// An address space (stage 3), a write-value job (4) and the triangle
    /// (5) on the GPU mapped at `gpu` that [`yd_h618_gpu_probe`] brought up:
    /// board::orangepi_zero2w_tri::run. 0, the step that failed (its reason
    /// is in the lines), `-EINVAL`.
    ///
    /// # Safety
    /// As [`yd_h618_gpu_probe`]'s; `t` points at the record, whose arena is
    /// as [`YdH618Tri`] says and used by nothing else.
    #[no_mangle]
    pub unsafe extern "C" fn yd_h618_gpu_tri(gpu: usize, t: *const YdH618Tri) -> i32 {
        // SAFETY: the caller's contract.
        let Some(t) = (unsafe { t.as_ref() }) else { return -EINVAL };
        let (Some(step), Some(line), Some(delay_us)) = (t.step, t.line, t.delay_us) else { return -EINVAL };
        let format = match t.format {
            YD_H618_TRI_FORMAT_LPAE => PtFormat::MaliLpae,
            YD_H618_TRI_FORMAT_AARCH64 => PtFormat::Aarch64_4k,
            _ => return -EINVAL,
        };
        let aligned = (t.arena as u64 | t.arena_pa) & (PAGE - 1) == 0;
        if gpu == 0 || t.arena.is_null() || !aligned || !(3..=5).contains(&t.last_stage) {
            return -EINVAL;
        }
        // SAFETY: the caller's contract.
        let hw = unsafe { Traced::new(Hw::new(), gpu, t.trace) };
        let mut h = Image { arena: t.arena, step, line, delay_us };
        match tri::run(&hw, gpu, t.arena_pa, &Plan { format, last_stage: t.last_stage }, &mut h) {
            Ok(()) => 0,
            Err(step) => step as i32,
        }
    }

    /// The pixels of the target that are not the picture Linux's run drew,
    /// read again after [`yd_h618_gpu_tri`]; `u32::MAX` for a bad argument.
    ///
    /// # Safety
    /// As [`yd_h618_gpu_tri`]'s; no job runs.
    #[no_mangle]
    pub unsafe extern "C" fn yd_h618_tri_differing(t: *const YdH618Tri) -> u32 {
        // SAFETY: the caller's contract.
        let Some(t) = (unsafe { t.as_ref() }) else { return u32::MAX };
        let (Some(step), Some(line), Some(delay_us)) = (t.step, t.line, t.delay_us) else { return u32::MAX };
        if t.arena.is_null() {
            return u32::MAX;
        }
        tri::differing(&mut Image { arena: t.arena, step, line, delay_us })
    }

    /// The target enlarged (board::orangepi_zero2w_enlarged) into `fb`, a
    /// framebuffer of `mode`'s size (ffi::h618_display), XRGB8888, on
    /// `background`, then read back: the pixels that read wrong, `u32::MAX`
    /// for a bad argument. `write` 0: only read.
    ///
    /// # Safety
    /// `target` is null or [`YD_H618_TRI_TARGET_BYTES`] bytes, `fb` null or
    /// the mode's width x height x 4 bytes; nothing writes to either
    /// meanwhile, and they do not overlap.
    #[no_mangle]
    pub unsafe extern "C" fn yd_h618_tri_enlarge(
        target: *const u8,
        mode: u32,
        fb: *mut u32,
        background: u32,
        write: u32,
    ) -> u32 {
        let Some(v) = mode_of(mode) else { return u32::MAX };
        if target.is_null() || fb.is_null() || !fb.is_aligned() {
            return u32::MAX;
        }
        let size = (v.hactive, v.vactive);
        // SAFETY: the caller's contract.
        let (target, fb) = unsafe {
            (
                core::slice::from_raw_parts(target, YD_H618_TRI_TARGET_BYTES),
                core::slice::from_raw_parts_mut(fb, (size.0 * size.1) as usize),
            )
        };
        if write != 0 {
            enlarged::fill(fb, target, size, background);
        }
        enlarged::wrong(fb, target, size, background)
    }
}

#[cfg(test)]
mod tests {
    use super::mali::*;
    use super::*;
    use crate::gpu::mali::jm::mock::{JmGpu, BASE, G31_GPU_ID};
    use crate::gpu::mali::jm::{probe, JmProbe};
    use crate::mmio::Mmio;

    const H: &str = include_str!("../../include/yakogl_drivers.h");

    fn def(name: &str) -> u32 {
        let l = H.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
        l.split_whitespace().nth(2).expect(name).trim_end_matches('u').parse().unwrap_or_else(|_| panic!("{name}"))
    }

    #[test]
    fn the_c_header_has_the_same_numbers_and_sizes() {
        for (name, v) in [
            ("YD_H618_GPU_UP_PLL_NO_LOCK", YD_H618_GPU_UP_PLL_NO_LOCK),
            ("YD_H618_MODEL_NONE", YD_H618_MODEL_NONE),
            ("YD_H618_MODEL_G31", YD_H618_MODEL_G31),
            ("YD_H618_PROBE_STOP_NONE", YD_H618_PROBE_STOP_NONE),
            ("YD_H618_PROBE_STOP_UNSUPPORTED", YD_H618_PROBE_STOP_UNSUPPORTED),
            ("YD_H618_PROBE_STOP_RESET", YD_H618_PROBE_STOP_RESET),
            ("YD_H618_PROBE_STOP_POWER", YD_H618_PROBE_STOP_POWER),
            ("YD_H618_TRI_FORMAT_LPAE", YD_H618_TRI_FORMAT_LPAE),
            ("YD_H618_TRI_FORMAT_AARCH64", YD_H618_TRI_FORMAT_AARCH64),
            ("YD_H618_TRI_TARGET_WIDTH", YD_H618_TRI_TARGET_WIDTH as u32),
            ("YD_H618_TRI_TARGET_HEIGHT", YD_H618_TRI_TARGET_HEIGHT as u32),
            ("YD_H618_TRI_TARGET_PITCH", YD_H618_TRI_TARGET_PITCH as u32),
        ] {
            assert_eq!(def(name), v, "{name}");
        }
        for (name, r) in mali::REFUSALS {
            assert_eq!(def(name), r as u32, "{name}");
        }
        for (name, v) in [
            ("YD_H618_CCU_PHYS", h618::CCU_BASE),
            ("YD_H618_PRCM_PHYS", h618::PRCM_BASE),
            ("YD_H618_WDT_PHYS", h618::WDT_BASE),
            ("YD_H618_GPU_PHYS", h618::GPU_BASE),
            ("YD_H618_R_PIO_PHYS", h618::R_PIO_BASE),
            ("YD_H618_R_TWI_PHYS", h618::R_TWI_BASE),
            ("YD_H618_TRI_ARENA_BYTES", YD_H618_TRI_ARENA_BYTES),
            ("YD_H618_TRI_TARGET_OFFSET", YD_H618_TRI_TARGET_OFFSET),
            ("YD_H618_TRI_TARGET_BYTES", YD_H618_TRI_TARGET_BYTES),
        ] {
            let l = H.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
            let hex = l.split_whitespace().nth(2).unwrap().trim_start_matches("0x").trim_end_matches('u');
            assert_eq!(usize::from_str_radix(hex, 16).unwrap(), v, "{name}");
        }
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_gpu_up) == 44,"));
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_gpu_rail) == 28,"));
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_gpu_ident) == 124,"));
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_gpu_probe) == 172,"));
        assert_eq!((size_of::<YdH618Tri>(), size_of::<YdH618Quiet>()), (56, 16));
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_tri) == 56,"));
    }

    #[test]
    fn a_null_argument_is_einval() {
        extern "C" fn d(_: u32) {}
        let mut up = YdH618GpuUp::default();
        let b = YdH618Bases { ccu: 0, prcm: 1 };
        // SAFETY: nothing is mapped and nothing is touched: each call returns
        // before its first access.
        unsafe {
            assert_eq!(yd_h618_gpu_up(core::ptr::null(), Some(d), &mut up), -EINVAL);
            assert_eq!(yd_h618_gpu_up(&b, Some(d), &mut up), -EINVAL);
            assert_eq!(yd_h618_gpu_up(&YdH618Bases { ccu: 1, prcm: 1 }, None, &mut up), -EINVAL);
            assert_eq!(yd_h618_gpu_ident(0, &mut YdH618GpuIdent::default()), -EINVAL);
            assert_eq!(yd_h618_gpu_probe(1, Some(d), core::ptr::null_mut()), -EINVAL);
            assert_eq!(yd_h618_gpu_tri(1, core::ptr::null()), -EINVAL);
            extern "C" fn l(_: *const core::ffi::c_char) {}
            let good = YdH618Tri {
                arena: 0x1000 as *mut u8,
                arena_pa: 0x1000,
                format: YD_H618_TRI_FORMAT_LPAE,
                last_stage: 5,
                step: Some(d),
                line: Some(l),
                delay_us: Some(d),
                trace: core::ptr::null_mut(),
            };
            let (b1, mut q) = (YdH618Bases { ccu: 1, prcm: 1 }, YdH618Quiet::default());
            let none = core::ptr::null_mut();
            assert_eq!(yd_h618_gpu_off(&b, 1, Some(d), none, &mut q), -EINVAL);
            assert_eq!(yd_h618_gpu_off(&b1, 0, Some(d), none, &mut q), -EINVAL);
            assert_eq!(yd_h618_gpu_off(&b1, 1, None, none, &mut q), -EINVAL);
            assert_eq!(yd_h618_gpu_off(&b1, 1, Some(d), none, core::ptr::null_mut()), -EINVAL);
            for bad in [
                YdH618Tri { arena: core::ptr::null_mut(), ..good },
                YdH618Tri { arena_pa: 0x1010, ..good },
                YdH618Tri { format: 2, ..good },
                YdH618Tri { last_stage: 2, ..good },
                YdH618Tri { last_stage: 6, ..good },
                YdH618Tri { line: None, ..good },
            ] {
                assert_eq!(yd_h618_gpu_tri(1, &bad), -EINVAL);
            }
            assert_eq!(yd_h618_tri_differing(core::ptr::null()), u32::MAX);
            assert_eq!(yd_h618_tri_differing(&YdH618Tri { arena: core::ptr::null_mut(), ..good }), u32::MAX);
            let (t, mut fb) = ([0u8; 4], [0u32; 1]);
            assert_eq!(yd_h618_tri_enlarge(core::ptr::null(), 0, fb.as_mut_ptr(), 0, 1), u32::MAX);
            assert_eq!(yd_h618_tri_enlarge(t.as_ptr(), 0, core::ptr::null_mut(), 0, 1), u32::MAX);
            assert_eq!(yd_h618_tri_enlarge(t.as_ptr(), 2, fb.as_mut_ptr(), 0, 1), u32::MAX);
        }
    }

    #[test]
    fn the_records_carry_the_g31_s_bring_up() {
        let g = JmGpu::g31(1, 0x4000_0000, 4096);
        let mut p = JmProbe::default();
        let r = probe(&g, BASE, &mut |_| {}, &mut p);
        let o = mali::probe_record(&p, r);
        assert_eq!((o.stop, o.refusal), (YD_H618_PROBE_STOP_NONE, 0));
        assert_eq!((o.soft_reset_us, o.hard_reset_us), (10, u32::MAX));
        assert_eq!((o.shader_config, o.ready), (1 << 17, [1, 1, 1]));
        assert_eq!((o.ident.gpu_id, o.ident.model, o.ident.mmu_features), (G31_GPU_ID, YD_H618_MODEL_G31, 0x2821));
        assert_eq!(o.ident.js_features, [0x20e, 0x4fe, 0x7e]);
    }

    /// A register whose access never completes, seen from after the reset:
    /// the words name it, and say that it did not complete.
    #[test]
    fn the_trace_names_the_access_before_it_is_made() {
        struct Stuck;
        impl Mmio for Stuck {
            fn read32(&self, a: usize) -> u32 {
                assert_ne!(a, 0x1_0024, "stuck");
                7
            }
            fn write32(&self, _: usize, _: u32) {}
            fn read8(&self, _: usize) -> u8 {
                unreachable!()
            }
            fn write8(&self, _: usize, _: u8) {
                unreachable!()
            }
        }
        let mut w = [0u32; 4];
        // SAFETY: `w` is four words.
        let t = unsafe { Traced::new(Stuck, 0x1_0000, w.as_mut_ptr()) };
        t.write32(0x1_0020, 3);
        assert_eq!(t.read32(0x1_0028), 7);
        let hung = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.read32(0x1_0024)));
        assert!(hung.is_err());
        assert_eq!(w, [3, 0x24, 0, 2]);
        // SAFETY: no trace.
        let t = unsafe { Traced::new(Stuck, 0x1_0000, core::ptr::null_mut()) };
        t.write32(0x1_0020, 3);
    }

    #[test]
    fn the_up_record_says_the_rate() {
        use crate::soc::h618::{GPU0_VALUE, PLL_GPU_VALUE};
        let o = GpuUp { pll: PLL_GPU_VALUE | h618::PLL_LOCK, gpu0: GPU0_VALUE, ..GpuUp::default() };
        assert_eq!(up_record(&o, None).hz, 216_000_000);
        let n = up_record(&o, Some(GpuUpRefusal::PllNoLock(0)));
        assert_eq!((n.on, n.refusal, n.hz), (0, YD_H618_GPU_UP_PLL_NO_LOCK, 0));
    }
}
