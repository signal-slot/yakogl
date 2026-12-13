// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Forlinx OK3572-C's Mali bring-up for the Zephyr Mali OSAL
//! (driver/zephyr/lib/board/ok3572_c/ok3572_c_mali.c) and for the board's
//! GPU probe (tools/probes/ok3572_c/ok3572_gpu):
//!
//! - [`yd_rk3572_osal_up`]: the RK3572's [`ok3572_c_gpu::Rk3572Power`] (PD_GPU, the CRU
//!   gates, the SCMI clock over SMC), then the same OSAL bring-up as the
//!   NanoPC-T6's [`super::rk3588::yd_t6_osal_up`]
//!   ([`super::rk3588::osal_up_on`]). After it the OSAL ops are the
//!   `yd_t6_osal_*` entries, which touch the GPU and the OSAL's memory only.
//! - [`yd_rk3572_gpu_power_on`], [`yd_rk3572_gpu_clock_rate`],
//!   [`yd_rk3572_gpu_ident`], [`yd_rk3572_fw_up`]: the same steps one at a
//!   time, for the probe.
//!
//! The image hands in where it mapped the SoC's blocks
//! ([`YdRk3572Bases`]), its SMC conduit and a progress hook.

use super::rk3588::{ident_words, lo_hi, YdT6GpuUp};
use crate::board::ok3572_c_gpu::{self, clock_message, GpuUp, PowerError, PowerUp, Step};
use crate::soc::rk3572::{self, ClockError};
use core::mem::{offset_of, size_of};

/// `struct yd_rk3572_bases`: where the image mapped each block (Device
/// memory; the physical addresses are the `YD_RK3572_*_PHYS` of the
/// header). `qos` and `shaping` are the addresses of the QoS block and of
/// the shaping word themselves, which share a page.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdRk3572Bases {
    pub cru: usize,
    pub pmu: usize,
    pub grf: usize,
    pub qos: usize,
    pub shaping: usize,
    /// The SCMI channel's shared memory.
    pub shmem: usize,
}

impl YdRk3572Bases {
    fn soc(&self) -> rk3572::Bases {
        rk3572::Bases { cru: self.cru, pmu: self.pmu, grf: self.grf, qos: self.qos, shaping: self.shaping }
    }

    fn mapped(&self) -> bool {
        ![self.cru, self.pmu, self.grf, self.qos, self.shaping, self.shmem].contains(&0)
    }
}

/// `struct yd_rk3572_gpu_power`: what the power-on read and did
/// ([`PowerUp`]), each part valid once its `*_done` is 1. A 64-bit value is
/// two words, lo first.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdRk3572GpuPower {
    /// 1 when every step ran.
    pub on: u32,
    /// PD_GPU's words as found: `PWR`, `MEM_STATUS`, `CHAIN_STATUS`, `REQ`,
    /// `ACK`, `IDLE` (each + 4), `REPAIR_STATUS`, `CLK_UNGATE` + 4, and
    /// SYS_GRF's firmware shift status.
    pub pd_before: [u32; 9],
    /// `CLKSEL_CON(202)`, `CLKSEL_CON(203)`, `CLKGATE_CON(84)` as found.
    pub cru_before: [u32; 3],
    /// PD_GPU's switch: 1 when it read on; whether it already was
    /// (nothing written), whether the memory reset ran, the microseconds
    /// of the power, idle acknowledge, idle state and firmware shift waits.
    pub pd_done: u32,
    pub pd_was_there: u32,
    pub pd_mem_reset: u32,
    pub pd_waited_us: [u32; 4],
    /// The CRU gates: 1 when all read open; the `CLKGATE_CON(84)` bits
    /// opened.
    pub gates_done: u32,
    pub opened: u32,
    /// The SCMI clock: 1 when it answered an accepted rate; the rate asked
    /// for and the rate CLOCK_RATE_GET read after the enable.
    pub clock_done: u32,
    pub asked_hz: [u32; 2],
    pub rate_hz: [u32; 2],
    /// 1 when `soc::rk3572::MEASURED_RATE_HZ` holds a value (`measured_hz`)
    /// and every other rate is refused; 0 while the board has not measured
    /// it: `rate_hz` is then the value to put there.
    pub measured: u32,
    pub measured_hz: [u32; 2],
    /// The three CRU words after the clock was on.
    pub cru_after: [u32; 3],
    /// x0 of the last SMC.
    pub smc_x0: [u32; 2],
    /// Where the power-on stopped: the refusal number
    /// ([`PowerError::code`]; 0 when it did not), the SCMI clock message
    /// of a clock refusal (0 otherwise), the SCMI status of refusal 31 (0
    /// otherwise), and the refusal's detail.
    pub refusal: u32,
    pub message: u32,
    pub status: i32,
    pub detail: [u32; 2],
}

const _: () = assert!(size_of::<YdRk3572GpuPower>() == 4 * 40);
const _: () = assert!(offset_of!(YdRk3572GpuPower, pd_done) == 4 * 13);
const _: () = assert!(offset_of!(YdRk3572GpuPower, clock_done) == 4 * 22);
const _: () = assert!(offset_of!(YdRk3572GpuPower, refusal) == 4 * 35);

impl From<&PowerUp> for YdRk3572GpuPower {
    fn from(p: &PowerUp) -> YdRk3572GpuPower {
        let r = &p.pd_before;
        let cru = |c: &rk3572::GpuCru| [c.sel202, c.sel203, c.gate84];
        let mut o = YdRk3572GpuPower {
            on: p.on() as u32,
            pd_before: [
                r.pwr,
                r.mem_status,
                r.chain_status,
                r.idle_req,
                r.idle_ack,
                r.idle_st,
                r.repair,
                r.ungate,
                r.fw_status,
            ],
            cru_before: cru(&p.cru_before),
            cru_after: cru(&p.cru_after),
            smc_x0: lo_hi(p.smc_x0),
            measured: rk3572::MEASURED_RATE_HZ.is_some() as u32,
            measured_hz: lo_hi(rk3572::MEASURED_RATE_HZ.unwrap_or_default()),
            ..YdRk3572GpuPower::default()
        };
        if let Some(pd) = p.pd {
            o.pd_done = 1;
            o.pd_was_there = pd.was_there as u32;
            o.pd_mem_reset = pd.mem_reset as u32;
            o.pd_waited_us = pd.waited_us;
        }
        if let Some(opened) = p.opened {
            o.gates_done = 1;
            o.opened = opened;
        }
        if let Some(c) = p.clock {
            o.clock_done = 1;
            o.asked_hz = lo_hi(c.asked_hz);
            o.rate_hz = lo_hi(c.rate_hz);
        }
        if let Some(e) = p.error {
            let (refusal, detail) = e.code();
            o.refusal = refusal;
            o.detail = lo_hi(detail);
            if let PowerError::Clock(c) = e {
                match c {
                    ClockError::Scmi(step, err) => {
                        o.message = u32::from(clock_message(step));
                        if let crate::firmware::scmi::Error::Status(s) = err {
                            o.status = s;
                        }
                    }
                    ClockError::Rate(hz) => {
                        o.message = u32::from(crate::firmware::scmi::CLOCK_RATE_GET);
                        o.asked_hz = lo_hi(rk3572::DEFAULT_RATE_HZ);
                        o.rate_hz = lo_hi(hz);
                    }
                }
            }
        }
        o
    }
}

/// The RK3572's record in the OSAL's `struct yd_t6_gpu_up`: the GPU's own
/// part (the identity before and after the reset, the reset, the L2) and
/// where the run stopped; the RK3588's words (its PMU, CRU, RK806, SPI2,
/// QoS, take-over) stay 0. The RK3572's part is [`YdRk3572GpuPower`].
impl From<&GpuUp> for YdT6GpuUp {
    fn from(g: &GpuUp) -> YdT6GpuUp {
        YdT6GpuUp {
            ident: ident_words(&g.ident),
            reset: [g.reset.raw_before, g.reset.raw_cleared, g.reset.waited_us],
            ident_after_reset: ident_words(&g.ident_after_reset),
            l2_mask: lo_hi(g.l2.mask),
            l2_ready_before: lo_hi(g.l2.ready_before),
            l2_ready: lo_hi(g.l2.ready),
            l2_waited_us: g.l2.waited_us,
            stop: g.stop as u32,
            refusal: g.refusal,
            detail: lo_hi(g.detail),
            ..YdT6GpuUp::default()
        }
    }
}

/// The image's conduits as the Rust side takes them: the SMC (x0 = the
/// function id, x1..x7 = 0; returns x0) and the progress hook, called
/// before step `YD_RK3572_GPU_STEP_*` with the record so far.
type CSmc = extern "C" fn(u32) -> u64;
type COnStep = extern "C" fn(u32, *const YdRk3572GpuPower);

fn step_hook(on_step: COnStep) -> impl FnMut(Step, &PowerUp) {
    move |s, p| {
        let p = YdRk3572GpuPower::from(p);
        on_step(s as u32, &p);
    }
}

/// The GPU powered and clocked and nothing else
/// ([`ok3572_c_gpu::power_up`]: PD_GPU on, the CRU gates, the SCMI clock at
/// 300 MHz and its rate read), for a probe that then reads the GPU's
/// identity itself. No GPU register is touched. `on_step` is called before
/// each step. 0 (`out->on` 1), `-EIO` (`out` says where it stopped; what was
/// switched on stays on), `-EINVAL` (a null argument or an unmapped base).
///
/// # Safety
/// `b` points at the bases, each a mapping of its block; `out` is valid
/// for a write; `smc`, `delay_us` and `on_step` are safe to call.
#[no_mangle]
pub unsafe extern "C" fn yd_rk3572_gpu_power_on(
    b: *const YdRk3572Bases,
    smc: Option<CSmc>,
    delay_us: Option<extern "C" fn(u32)>,
    on_step: Option<COnStep>,
    out: *mut YdRk3572GpuPower,
) -> i32 {
    use crate::errno::{EINVAL, EIO};
    let (Some(smc), Some(delay_us), Some(on_step)) = (smc, delay_us, on_step) else { return -EINVAL };
    // SAFETY: the caller's contract.
    let (Some(b), Some(out)) = (unsafe { b.as_ref() }, unsafe { out.as_mut() }) else { return -EINVAL };
    if !b.mapped() {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let hw = unsafe { crate::mmio::Hw::new() };
    let p = ok3572_c_gpu::power_up(
        &hw,
        &b.soc(),
        b.shmem,
        &mut |fid| smc(fid),
        &mut |us| delay_us(us),
        &mut step_hook(on_step),
    );
    *out = YdRk3572GpuPower::from(&p);
    if p.on() {
        0
    } else {
        -EIO
    }
}

/// CLOCK_RATE_GET of the GPU's SCMI clock, with nothing set or switched:
/// the rate the BL31 holds at the moment, into `hz` (lo, hi). 0, `-EIO`
/// (`out->refusal`, `message`, `status`, `detail` and `smc_x0` say why; the
/// rest of `out` is 0), `-EINVAL`.
///
/// # Safety
/// As [`yd_rk3572_gpu_power_on`]'s; `hz` is valid for a write of two words.
#[no_mangle]
pub unsafe extern "C" fn yd_rk3572_gpu_clock_rate(
    b: *const YdRk3572Bases,
    smc: Option<CSmc>,
    hz: *mut [u32; 2],
    out: *mut YdRk3572GpuPower,
) -> i32 {
    use crate::errno::{EINVAL, EIO};
    let Some(smc) = smc else { return -EINVAL };
    // SAFETY: the caller's contract.
    let (Some(b), Some(hz), Some(out)) = (unsafe { b.as_ref() }, unsafe { hz.as_mut() }, unsafe { out.as_mut() })
    else {
        return -EINVAL;
    };
    if b.shmem == 0 {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let hw = unsafe { crate::mmio::Hw::new() };
    let mut x0 = 0;
    let r = ok3572_c_gpu::clock_rate(&hw, b.shmem, &mut |fid| {
        x0 = smc(fid);
        x0
    });
    let (rate, error) = match r {
        Ok(v) => (v, None),
        Err(e) => (0, Some(e)),
    };
    *hz = lo_hi(rate);
    *out = YdRk3572GpuPower::from(&PowerUp { smc_x0: x0, error, ..PowerUp::default() });
    if error.is_none() {
        0
    } else {
        -EIO
    }
}

/// `struct yd_rk3572_gpu_ident`: the identity block ([`crate::gpu::mali::ident`],
/// reads only) and what the kernel side makes of it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdRk3572GpuIdent {
    pub gpu_id: u32,
    pub l2_features: u32,
    pub core_features: u32,
    pub tiler_features: u32,
    pub mem_features: u32,
    pub mmu_features: u32,
    pub as_present: u32,
    pub csf_id: u32,
    pub shader_present: [u32; 2],
    pub tiler_present: [u32; 2],
    pub l2_present: [u32; 2],
    pub coherency_features: u32,
    pub gpu_status: u32,
    pub mcu_status: u32,
    /// [`crate::gpu::mali::identify`]: `YD_RK3572_GPU_MODEL_*`, 0 when the
    /// kernel side does not take this `GPU_ID`.
    pub model: u32,
    /// `CORE_FEATURES & 0xff`, the variant the back end's model table is
    /// keyed by beside the product (src/mali/model.rs).
    pub variant: u32,
    /// The firmware directory panthor names for this `GPU_ID`
    /// (`arm/mali/arch<major>.<minor>`).
    pub fw_arch: [u32; 2],
    /// 1 when [`crate::gpu::mali::pgtable::Shape`] serves `MMU_FEATURES`.
    pub mmu_served: u32,
}

const _: () = assert!(size_of::<YdRk3572GpuIdent>() == 4 * 22);
const _: () = assert!(offset_of!(YdRk3572GpuIdent, model) == 4 * 17);

/// The numbers of `model`.
pub const MODEL_NONE: u32 = 0;
pub const MODEL_G710: u32 = 1;
pub const MODEL_G510: u32 = 2;
pub const MODEL_G310: u32 = 3;
pub const MODEL_G610: u32 = 4;

fn ident_record(i: &crate::gpu::mali::Ident) -> YdRk3572GpuIdent {
    use crate::gpu::mali::{fw_arch, Model};
    let (major, minor) = fw_arch(i.gpu_id);
    YdRk3572GpuIdent {
        gpu_id: i.gpu_id,
        l2_features: i.l2_features,
        core_features: i.core_features,
        tiler_features: i.tiler_features,
        mem_features: i.mem_features,
        mmu_features: i.mmu_features,
        as_present: i.as_present,
        csf_id: i.csf_id,
        shader_present: lo_hi(i.shader_present),
        tiler_present: lo_hi(i.tiler_present),
        l2_present: lo_hi(i.l2_present),
        coherency_features: i.coherency_features,
        gpu_status: i.status,
        mcu_status: i.mcu_status,
        model: match i.model() {
            Ok(Model::G710) => MODEL_G710,
            Ok(Model::G510) => MODEL_G510,
            Ok(Model::G310) => MODEL_G310,
            Ok(Model::G610) => MODEL_G610,
            Err(_) => MODEL_NONE,
        },
        variant: i.core_features & 0xff,
        fw_arch: [major, minor],
        mmu_served: i.mmu_shape().is_some() as u32,
    }
}

/// The identity registers of the GPU mapped at `gpu`, read with no write.
/// The caller has powered and clocked the GPU ([`yd_rk3572_gpu_power_on`]
/// returned 0): a read with PD_GPU off is an external abort. 0, `-EINVAL`.
///
/// # Safety
/// `gpu` maps the GPU's registers; `out` is valid for a write.
#[cfg(any(feature = "mali", test))]
#[no_mangle]
pub unsafe extern "C" fn yd_rk3572_gpu_ident(gpu: usize, out: *mut YdRk3572GpuIdent) -> i32 {
    // SAFETY: the caller's contract.
    let Some(out) = (unsafe { out.as_mut() }) else { return -crate::errno::EINVAL };
    if gpu == 0 {
        return -crate::errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    let hw = unsafe { crate::mmio::Hw::new() };
    *out = ident_record(&crate::gpu::mali::ident(&hw, gpu));
    0
}

/// Bring the Mali OSAL up on the RK3572: the GPU powered and clocked
/// ([`ok3572_c_gpu::power_up`] over `b` and `smc`, `on_step` before each
/// step), its identity, reset and L2, then the CSF firmware and the group
/// as [`super::rk3588::yd_t6_osal_up`] does, over the GPU mapped at `gpu`
/// for `gpu_len` bytes (at least [`ok3572_c_gpu::GPU_MAP_MIN`]). `blob`,
/// `timer_hz`, `mem`, `clean`, `delay_us`, `out` are `yd_t6_osal_up`'s;
/// `on_handover` sees `z1` once the GPU is powered, before its first
/// register is read. `z1` gets the GPU's part of the record and the stop
/// (`YD_RK3572_GPU_STOP_POWER` for the power-on, the NanoPC-T6's numbers
/// for the GPU's own steps), `power` what the power-on read and did. 0 when
/// up (or already up), `-EIO` when a step stopped (`out->step`, as for
/// `yd_t6_osal_up`), `-EINVAL` for a null or misaligned argument, an
/// unmapped base, a short `gpu_len`, a firmware that does not parse or does
/// not fit `mem->fw` (nothing sent, nothing touched).
///
/// # Safety
/// As [`super::rk3588::yd_t6_osal_up`]'s; `b` as
/// [`yd_rk3572_gpu_power_on`]'s; `power` valid for a write. One thread only.
#[cfg(feature = "mali")]
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn yd_rk3572_osal_up(
    b: *const YdRk3572Bases,
    smc: Option<CSmc>,
    on_step: Option<COnStep>,
    gpu: usize,
    gpu_len: usize,
    blob: *const u8,
    blob_len: usize,
    timer_hz: u32,
    mem: *const super::rk3588::YdT6OsalMem,
    clean: Option<extern "C" fn(usize, usize) -> i32>,
    delay_us: Option<extern "C" fn(u32)>,
    on_handover: Option<extern "C" fn(*const YdT6GpuUp)>,
    z1: *mut YdT6GpuUp,
    power: *mut YdRk3572GpuPower,
    out: *mut super::rk3588::YdT6SubmitUp,
) -> i32 {
    use crate::board::nanopc_t6_submit::SubmitUp;
    use crate::board::ok3572_c_gpu::Rk3572Power;
    use crate::errno::{EINVAL, EIO};
    let (Some(smc), Some(on_step), Some(clean), Some(delay), Some(on_handover)) =
        (smc, on_step, clean, delay_us, on_handover)
    else {
        return -EINVAL;
    };
    if gpu == 0 || gpu_len < ok3572_c_gpu::GPU_MAP_MIN || timer_hz == 0 {
        return -EINVAL;
    }
    if b.is_null() || out.is_null() || z1.is_null() || power.is_null() || blob.is_null() || mem.is_null() {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let (b, z, blob) = unsafe { (*b, *mem, core::slice::from_raw_parts(blob, blob_len)) };
    if !b.mapped() {
        return -EINVAL;
    }
    let mut p = Rk3572Power { b: b.soc(), shmem: b.shmem, smc: |fid| smc(fid), on_step: step_hook(on_step) };
    let mut o = SubmitUp::default();
    let mut g = GpuUp::default();
    let mut handover = |h: &GpuUp| {
        let h = YdT6GpuUp::from(h);
        on_handover(&h);
    };
    // SAFETY: the caller's contract.
    let r = unsafe {
        super::rk3588::osal_up_on(&mut p, gpu, blob, timer_hz, z, clean, delay, &mut handover, &mut g, &mut o)
    };
    let Ok(r) = r else { return -EINVAL };
    // SAFETY: the caller's contract.
    unsafe {
        *z1 = YdT6GpuUp::from(&g);
        *power = YdRk3572GpuPower::from(&g.power);
        *out = o;
    }
    if r.is_ok() {
        0
    } else {
        -EIO
    }
}

/// The pre-study's B3 and B4 in one call
/// ([`crate::board::nanopc_t6_fw::fw_up_on`] over [`ok3572_c_gpu::Rk3572Power`]): the GPU
/// powered and clocked, its identity, soft reset and L2, AS0 over the
/// firmware's sections, the load, the MCU's boot, the global configuration
/// and one `PING`, as `yd_t6_fw_up` runs them after its own power-on.
/// Nothing after: no group, no queue. The arguments are `yd_t6_fw_up`'s
/// with `b`, `smc` and `on_step` (as [`yd_rk3572_osal_up`]'s) for the
/// RK3588's four bases; `gpu` maps the GPU's block for `gpu_len`, at least
/// `YD_RK3572_GPU_MAP_MIN`. `z1` and `power` as [`yd_rk3572_osal_up`] writes
/// them. 0 when every step ran (`out->step` `YD_T6_FW_STEP_NONE`), `-EIO`
/// when one stopped, `-EINVAL` for a null or misaligned argument.
///
/// # Safety
/// As `yd_t6_fw_up`'s; `b` as [`yd_rk3572_gpu_power_on`]'s; `power` is
/// valid for a write.
#[cfg(feature = "mali")]
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn yd_rk3572_fw_up(
    b: *const YdRk3572Bases,
    smc: Option<CSmc>,
    on_step: Option<COnStep>,
    gpu: usize,
    gpu_len: usize,
    blob: *const u8,
    blob_len: usize,
    backings: *const super::rk3588::YdT6FwBacking,
    n_backings: u32,
    pool: *mut u8,
    pool_pages: u32,
    tables_pa: u64,
    timer_hz: u32,
    clean: Option<extern "C" fn(usize, usize) -> i32>,
    delay_us: Option<extern "C" fn(u32)>,
    on_handover: Option<extern "C" fn(*const YdT6GpuUp)>,
    z1: *mut YdT6GpuUp,
    power: *mut YdRk3572GpuPower,
    out: *mut super::rk3588::YdT6FwUp,
) -> i32 {
    use crate::board::nanopc_t6_fw::{fw_up_on, STEP_NONE};
    use crate::board::nanopc_t6_sections::Backing;
    use crate::board::ok3572_c_gpu::Rk3572Power;
    use crate::errno::{EINVAL, EIO};
    use crate::gpu::mali::pgtable::{Table, PAGE};
    let (Some(smc), Some(on_step), Some(clean), Some(delay_us), Some(on_handover)) =
        (smc, on_step, clean, delay_us, on_handover)
    else {
        return -EINVAL;
    };
    if gpu == 0 || gpu_len < ok3572_c_gpu::GPU_MAP_MIN || timer_hz == 0 {
        return -EINVAL;
    }
    if b.is_null()
        || out.is_null()
        || z1.is_null()
        || power.is_null()
        || blob.is_null()
        || backings.is_null()
        || pool.is_null()
        || pool_pages == 0
        || n_backings as usize > crate::gpu::mali::fw::MAX_SECTIONS
        || !(pool as usize).is_multiple_of(PAGE as usize)
    {
        return -EINVAL;
    }
    // SAFETY: the caller's contract.
    let (b, blob, given) = unsafe {
        (*b, core::slice::from_raw_parts(blob, blob_len), core::slice::from_raw_parts(backings, n_backings as usize))
    };
    if !b.mapped() {
        return -EINVAL;
    }
    let mut placed = [Backing::default(); crate::gpu::mali::fw::MAX_SECTIONS];
    for (p, k) in placed.iter_mut().zip(given) {
        *p = Backing { pa: k.pa, cpu: k.cpu, size: k.size };
    }
    // SAFETY: the caller's contract; 4 KiB aligned covers u64's alignment.
    let pages = unsafe { core::slice::from_raw_parts_mut(pool.cast::<Table>(), pool_pages as usize) };
    // SAFETY: the caller's contract.
    let hw = unsafe { crate::mmio::Hw::new() };
    let mut p = Rk3572Power { b: b.soc(), shmem: b.shmem, smc: |fid| smc(fid), on_step: step_hook(on_step) };
    let mut g = GpuUp::default();
    let o = fw_up_on(
        &hw,
        gpu,
        &mut p,
        blob,
        &placed[..given.len()],
        pages,
        tables_pa,
        timer_hz,
        &|a, n| clean(a, n),
        &mut |us| delay_us(us),
        &mut |h| {
            let h = YdT6GpuUp::from(h);
            on_handover(&h);
        },
        &mut g,
    );
    // SAFETY: the caller's contract.
    unsafe {
        *z1 = YdT6GpuUp::from(&g);
        *power = YdRk3572GpuPower::from(&g.power);
        *out = o;
    }
    if o.step == STEP_NONE {
        0
    } else {
        -EIO
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::ok3572_c_gpu::{Stop, REFUSAL_RATE, REFUSAL_SCMI_STATUS};
    use crate::firmware::scmi;
    use crate::gpu::mali::Ident;
    use crate::soc::rk3572::{ClockStep, GpuClock, GpuCru, PdError, PdGpuRegs, PdRefusal, PdSwitch};

    const H: &str = include_str!("../../include/yakogl_drivers.h");

    fn def(name: &str) -> u64 {
        let l = H.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
        let v = l.split_whitespace().nth(2).expect(name);
        match v.strip_prefix("0x") {
            Some(h) => u64::from_str_radix(h, 16).unwrap(),
            None => v.parse().unwrap_or_else(|_| panic!("{name}: {v}")),
        }
    }

    /// The header names the stop, the steps, the models, the addresses and
    /// the map minimum as the Rust side has them, and pins the records'
    /// layouts.
    #[test]
    fn the_header_names_the_rk3572_numbers_and_the_records() {
        assert_eq!(def("YD_RK3572_GPU_STOP_POWER"), Stop::Power as u64);
        assert_eq!(def("YD_RK3572_GPU_MAP_MIN"), ok3572_c_gpu::GPU_MAP_MIN as u64);
        for (name, v) in [
            ("YD_RK3572_GPU_REFUSAL_RATE", REFUSAL_RATE),
            ("YD_RK3572_GPU_STEP_DOMAIN", Step::Domain as u32),
            ("YD_RK3572_GPU_STEP_GATES", Step::Gates as u32),
            ("YD_RK3572_GPU_STEP_CLOCK", Step::Clock as u32),
            ("YD_RK3572_GPU_MODEL_NONE", MODEL_NONE),
            ("YD_RK3572_GPU_MODEL_G710", MODEL_G710),
            ("YD_RK3572_GPU_MODEL_G510", MODEL_G510),
            ("YD_RK3572_GPU_MODEL_G310", MODEL_G310),
            ("YD_RK3572_GPU_MODEL_G610", MODEL_G610),
            ("YD_RK3572_GPU_IRQ_GPU", ok3572_c_gpu::IRQ_GPU),
            ("YD_RK3572_GPU_IRQ_MMU", ok3572_c_gpu::IRQ_MMU),
            ("YD_RK3572_GPU_IRQ_JOB", ok3572_c_gpu::IRQ_JOB),
            ("YD_RK3572_SCMI_CLK_GPU", rk3572::SCMI_CLK_GPU),
            ("YD_RK3572_SCMI_SMC_ID", rk3572::SCMI_SMC_ID),
        ] {
            assert_eq!(def(name), u64::from(v), "{name}");
        }
        for (name, v) in [
            ("YD_RK3572_CRU_PHYS", rk3572::CRU_BASE),
            ("YD_RK3572_PMU_PHYS", rk3572::PMU_BASE),
            ("YD_RK3572_SYS_GRF_PHYS", rk3572::SYS_GRF_BASE),
            ("YD_RK3572_QOS_GPU_PHYS", rk3572::QOS_GPU_BASE),
            ("YD_RK3572_SHAPING_GPU_PHYS", rk3572::SHAPING_GPU_BASE),
            ("YD_RK3572_SCMI_SHMEM_PHYS", rk3572::SCMI_SHMEM_BASE),
            ("YD_RK3572_SCMI_SHMEM_SIZE", rk3572::SCMI_SHMEM_SIZE),
            ("YD_RK3572_GPU_PHYS", ok3572_c_gpu::GPU_BASE),
            ("YD_RK3572_GPU_SIZE", ok3572_c_gpu::GPU_SIZE),
        ] {
            assert_eq!(def(name), v as u64, "{name}");
        }
        assert_eq!(def("YD_RK3572_GPU_DEFAULT_RATE_HZ"), rk3572::DEFAULT_RATE_HZ);
        for (what, v) in [
            ("sizeof(struct yd_rk3572_bases)", size_of::<YdRk3572Bases>()),
            ("sizeof(struct yd_rk3572_gpu_power)", size_of::<YdRk3572GpuPower>()),
            ("offsetof(struct yd_rk3572_gpu_power, pd_done)", offset_of!(YdRk3572GpuPower, pd_done)),
            ("offsetof(struct yd_rk3572_gpu_power, clock_done)", offset_of!(YdRk3572GpuPower, clock_done)),
            ("offsetof(struct yd_rk3572_gpu_power, cru_after)", offset_of!(YdRk3572GpuPower, cru_after)),
            ("offsetof(struct yd_rk3572_gpu_power, refusal)", offset_of!(YdRk3572GpuPower, refusal)),
            ("offsetof(struct yd_rk3572_gpu_power, detail)", offset_of!(YdRk3572GpuPower, detail)),
            ("sizeof(struct yd_rk3572_gpu_ident)", size_of::<YdRk3572GpuIdent>()),
            ("offsetof(struct yd_rk3572_gpu_ident, core_features)", offset_of!(YdRk3572GpuIdent, core_features)),
            ("offsetof(struct yd_rk3572_gpu_ident, model)", offset_of!(YdRk3572GpuIdent, model)),
            ("offsetof(struct yd_rk3572_gpu_ident, mmu_served)", offset_of!(YdRk3572GpuIdent, mmu_served)),
        ] {
            let pin = format!("_Static_assert({what} == {v},");
            assert!(H.contains(&pin), "{pin}");
        }
        for f in [
            "int yd_rk3572_gpu_power_on(",
            "int yd_rk3572_gpu_clock_rate(",
            "int yd_rk3572_gpu_ident(",
            "int yd_rk3572_osal_up(",
            "int yd_rk3572_fw_up(",
        ] {
            assert!(H.contains(f), "{f}");
        }
    }

    fn up() -> PowerUp {
        PowerUp {
            pd_before: PdGpuRegs {
                pwr: 1,
                mem_status: 2,
                chain_status: 3,
                idle_req: 4,
                idle_ack: 5,
                idle_st: 6,
                repair: 7,
                ungate: 8,
                fw_status: 9,
            },
            cru_before: GpuCru { sel202: 0x11, sel203: 0x12, gate84: 0x13 },
            pd: Some(PdSwitch { was_there: false, mem_reset: true, waited_us: [1, 2, 3, 4], saved: None }),
            opened: Some(0xea),
            clock: Some(GpuClock { asked_hz: 300_000_000, rate_hz: 0x1_0000_0002 }),
            cru_after: GpuCru { sel202: 0x21, sel203: 0x22, gate84: 0x23 },
            smc_x0: 0,
            error: None,
        }
    }

    /// A whole power-on, word for word, and that the board's unknown is
    /// named in the record: `measured` follows `MEASURED_RATE_HZ`.
    #[test]
    fn a_power_on_becomes_the_c_record() {
        let o = YdRk3572GpuPower::from(&up());
        assert_eq!(o.on, 1);
        assert_eq!(o.pd_before, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!((o.cru_before, o.cru_after), ([0x11, 0x12, 0x13], [0x21, 0x22, 0x23]));
        assert_eq!((o.pd_done, o.pd_was_there, o.pd_mem_reset, o.pd_waited_us), (1, 0, 1, [1, 2, 3, 4]));
        assert_eq!((o.gates_done, o.opened), (1, 0xea));
        assert_eq!((o.clock_done, o.asked_hz, o.rate_hz), (1, [300_000_000, 0], [2, 1]));
        assert_eq!((o.refusal, o.message, o.status, o.detail), (0, 0, 0, [0, 0]));
        match rk3572::MEASURED_RATE_HZ {
            Some(v) => assert_eq!((o.measured, o.measured_hz), (1, lo_hi(v))),
            None => assert_eq!((o.measured, o.measured_hz), (0, [0, 0])),
        }
    }

    /// A stop keeps what was done before it and names its cause: the
    /// domain's poll, a denied enable (the message and the SCMI status), a
    /// refused rate (the rate read).
    #[test]
    fn a_stopped_power_on_names_the_step() {
        let domain = PowerUp {
            pd: None,
            opened: None,
            clock: None,
            error: Some(PowerError::Domain(PdError { why: PdRefusal::FwShiftTimeout, read: 0x55 })),
            ..up()
        };
        let o = YdRk3572GpuPower::from(&domain);
        assert_eq!((o.on, o.pd_done, o.gates_done, o.clock_done), (0, 0, 0, 0));
        assert_eq!((o.refusal, o.message, o.detail), (10, 0, [0x55, 0]));
        assert_eq!(o.pd_before[6], 7, "what was found stays");

        let denied = PowerUp {
            clock: None,
            error: Some(PowerError::Clock(ClockError::Scmi(
                ClockStep::Enable,
                scmi::Error::Status(scmi::STATUS_DENIED),
            ))),
            ..up()
        };
        let o = YdRk3572GpuPower::from(&denied);
        assert_eq!((o.on, o.pd_done, o.gates_done, o.clock_done), (0, 1, 1, 0));
        assert_eq!((o.refusal, o.message, o.status), (REFUSAL_SCMI_STATUS, 0x7, -3));
        assert_eq!(o.detail, [scmi::STATUS_DENIED as u32, 0x7]);

        let rate = PowerUp { clock: None, error: Some(PowerError::Clock(ClockError::Rate(0))), ..up() };
        let o = YdRk3572GpuPower::from(&rate);
        assert_eq!((o.refusal, o.message, o.clock_done), (REFUSAL_RATE, 0x6, 0));
        assert_eq!((o.asked_hz, o.rate_hz), ([300_000_000, 0], [0, 0]));
    }

    /// The identity record: the words, the kernel side's model, the variant
    /// byte of `CORE_FEATURES`, the firmware directory and the page table
    /// shape. The value predicted for this board's G310 (the pre-study's
    /// section 4.1) is a G310 whatever its revision and status.
    #[test]
    fn the_identity_record_names_the_model_and_the_variant() {
        let i = Ident {
            gpu_id: 0xacb4_1000,
            l2_features: 0x0711_0306,
            core_features: 0x0000_0301,
            tiler_features: 0x809,
            mem_features: 1,
            mmu_features: 0x2830,
            as_present: 0xff,
            csf_id: 0x1,
            shader_present: 0x1,
            tiler_present: 0x1,
            l2_present: 0x1,
            coherency_features: 0,
            status: 0,
            mcu_status: 0,
        };
        let o = ident_record(&i);
        assert_eq!((o.gpu_id, o.core_features, o.model, o.variant), (0xacb4_1000, 0x301, MODEL_G310, 1));
        assert_eq!((o.fw_arch, o.mmu_served), ([10, 12], 1));
        assert_eq!((o.shader_present, o.tiler_features, o.l2_features), ([1, 0], 0x809, 0x0711_0306));
        assert_eq!(ident_record(&Ident { gpu_id: 0xa867_0005, ..i }).model, MODEL_G610);
        assert_eq!(ident_record(&Ident { gpu_id: 0xb002_0000, ..i }).model, MODEL_NONE);
        assert_eq!(ident_record(&Ident { mmu_features: 0, ..i }).mmu_served, 0);
    }
}
