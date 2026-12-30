// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The STM32MP257F GPU's operating-point sweep for C: what the mp2_bootstate
//! probe calls to set each SCMI performance level in turn inside one boot
//! (CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP; issues #7 and #1281).
//! Declarations: driver/zephyr/lib/board/stm32mp2/include/stm32mp2_gpu.h.
//!
//! - `yd_mp2_gpu_levels`: OP-TEE opened, [`power::describe_levels`]
//!   (read-only: PROTOCOL_VERSION, DESCRIBE_LEVELS of performance domain 1),
//!   the session closed.
//! - `yd_mp2_gpu_power_off`: OP-TEE opened, [`power::power_down`] (the RCC
//!   reset asserted and the gate off, then power domain 0 read and, when on,
//!   switched off and read back), the session closed. With it, the existing
//!   `yd_mp2_gpu_power_on_level` sets a new level: OP-TEE refuses a level
//!   change while the GPU's supply is on (`stm32_gpu_opp.c`).
//!
//! Its own module under the crate feature `stm32mp2-bootstate-sweep`, so
//! that every image without the option builds `gpu_ffi` and its archive as
//! before. The host tests (in `gpu_ffi`'s, which has the OP-TEE fake) run the
//! generic functions whatever the features.

use super::gpu_ffi::{
    power_err, CLog, LoggedSmc, YdMp2GpuErr, YD_MP2_GPU_ERR_OPTEE, YD_MP2_GPU_OPTEE_CLOSE, YD_MP2_GPU_OPTEE_OPEN,
};
use super::power::{self, Config};
use super::rcc::GpuRcc;
use crate::errno::{EINVAL, EIO};
use crate::firmware::optee::{self, Client, Shm, Smc};
use crate::mmio::Mmio;

/// OP-TEE opened on `channel` with every SMC and frame on `log`, `f` run on
/// the session, the session closed (also after a failure of `f`). `f`'s
/// code, or `-EINVAL` / `-EIO` for the channel or OP-TEE (`err`).
fn session<S: Smc>(
    smc: S,
    shm: &mut Shm,
    shm_pa: u64,
    channel: u32,
    log: CLog,
    err: &mut YdMp2GpuErr,
    f: impl FnOnce(&mut Client<'_, LoggedSmc<S>>, &mut YdMp2GpuErr) -> i32,
) -> i32 {
    *err = YdMp2GpuErr::default();
    if channel != power::SCMI_CHANNEL {
        log.fmt(format_args!("optee channel {} refused: only {} carries the GPU", channel, power::SCMI_CHANNEL));
        let a = optee::Error::Unsupported.code() as u32;
        *err = YdMp2GpuErr { kind: YD_MP2_GPU_ERR_OPTEE, step: YD_MP2_GPU_OPTEE_OPEN, a, b: channel };
        return -EINVAL;
    }
    let mut c = Client::new(LoggedSmc { smc, log }, shm, shm_pa);
    if let Err(e) = c.open(0, channel) {
        log.fmt(format_args!("optee open failed: {:?} (code {})", e, e.code()));
        *err = YdMp2GpuErr { kind: YD_MP2_GPU_ERR_OPTEE, step: YD_MP2_GPU_OPTEE_OPEN, a: e.code() as u32, b: 0 };
        let _ = c.close();
        return -EIO;
    }
    let rc = f(&mut c, err);
    let closed = c.close();
    if rc != 0 {
        return rc;
    }
    if let Err(e) = closed {
        log.fmt(format_args!("optee close failed: {:?} (code {})", e, e.code()));
        *err = YdMp2GpuErr { kind: YD_MP2_GPU_ERR_OPTEE, step: YD_MP2_GPU_OPTEE_CLOSE, a: e.code() as u32, b: 0 };
        return -EIO;
    }
    0
}

/// The GPU powered off over `smc`: [`power::power_down`] in an OP-TEE
/// session. 0, `-EIO` (the reason in `err`), `-EINVAL` for another channel.
#[allow(clippy::too_many_arguments)]
pub fn power_off_with<S: Smc, R: Mmio>(
    smc: S,
    shm: &mut Shm,
    shm_pa: u64,
    channel: u32,
    rcc: &R,
    rcc_base: usize,
    log: CLog,
    err: &mut YdMp2GpuErr,
) -> i32 {
    session(smc, shm, shm_pa, channel, log, err, |c, err| {
        let mut l = log;
        match power::power_down(c, &GpuRcc::new(rcc, rcc_base), &mut l, &Config::DK) {
            Ok(()) => 0,
            Err(e) => {
                let (e, rc) = power_err(e);
                *err = e;
                rc
            }
        }
    })
}

/// The performance levels over `smc`: [`power::describe_levels`] in an
/// OP-TEE session, into `levels` (the firmware's values, Hz on the DK); `*n`
/// the number written. 0 (also when none was read: `*n` is 0 and the `fw !`
/// line says why), `-EIO` (OP-TEE: `err`), `-EINVAL` for another channel.
#[allow(clippy::too_many_arguments)]
pub fn levels_with<S: Smc>(
    smc: S,
    shm: &mut Shm,
    shm_pa: u64,
    channel: u32,
    log: CLog,
    levels: &mut [u32],
    n: &mut u32,
    err: &mut YdMp2GpuErr,
) -> i32 {
    *n = 0;
    session(smc, shm, shm_pa, channel, log, err, |c, _| {
        let mut l = log;
        *n = power::describe_levels(c, &mut l, &Config::DK, levels) as u32;
        0
    })
}

/// The C entry points: the hardware conduit and buses.
#[cfg(target_arch = "aarch64")]
mod abi {
    use super::super::gpu_ffi::{YdMp2Gpu, YD_MP2_GPU_SHM_ALIGN};
    use super::*;
    use crate::firmware::optee::HwSmc;
    use crate::mmio::Hw;

    /// `g`'s shared memory as the [`Shm`], or `None` when it is null or
    /// misaligned.
    ///
    /// # Safety
    /// `g->shm` is null or [`super::super::gpu_ffi::YD_MP2_GPU_SHM_SIZE`]
    /// bytes owned by the caller for the call.
    unsafe fn shm_of<'a>(g: &YdMp2Gpu) -> Option<&'a mut Shm> {
        let p = g.shm as *mut Shm;
        if p.is_null()
            || !(p as usize).is_multiple_of(YD_MP2_GPU_SHM_ALIGN)
            || !g.shm_pa.is_multiple_of(YD_MP2_GPU_SHM_ALIGN as u64)
        {
            return None;
        }
        // SAFETY: the caller's contract; aligned and sized as Shm (any bytes
        // are a valid Shm).
        Some(unsafe { &mut *p })
    }

    fn clog(g: &YdMp2Gpu) -> CLog {
        CLog { f: g.log, ctx: g.log_ctx }
    }

    /// # Safety
    /// `g` and `err` valid; `g->rcc_base` mapped device memory (the RCC's page
    /// with `RCC_GPUCFGR`); `g->shm` as for `yd_mp2_gpu_power_on`; the secure
    /// monitor routes OP-TEE's SMCs. Nothing may access the GPU's registers
    /// from the call on until it is powered on again.
    #[no_mangle]
    pub unsafe extern "C" fn yd_mp2_gpu_power_off(g: *const YdMp2Gpu, err: *mut YdMp2GpuErr) -> i32 {
        // SAFETY: the caller's contract.
        let (Some(g), Some(err)) = (unsafe { g.as_ref() }, unsafe { err.as_mut() }) else {
            return -EINVAL;
        };
        // SAFETY: the caller's contract.
        let Some(shm) = (unsafe { shm_of(g) }) else {
            return -EINVAL;
        };
        // SAFETY: the caller's contract.
        let (smc, hw) = unsafe { (HwSmc::new(), Hw::new()) };
        power_off_with(smc, shm, g.shm_pa, g.channel, &hw, g.rcc_base, clog(g), err)
    }

    /// # Safety
    /// `g`, `n` and `err` valid, `levels` valid for `max` words; `g->shm` as for
    /// `yd_mp2_gpu_power_on`; the secure monitor routes OP-TEE's SMCs. No
    /// register is touched.
    #[no_mangle]
    pub unsafe extern "C" fn yd_mp2_gpu_levels(
        g: *const YdMp2Gpu,
        levels: *mut u32,
        max: u32,
        n: *mut u32,
        err: *mut YdMp2GpuErr,
    ) -> i32 {
        // SAFETY: the caller's contract.
        let (Some(g), Some(n), Some(err)) = (unsafe { g.as_ref() }, unsafe { n.as_mut() }, unsafe { err.as_mut() })
        else {
            return -EINVAL;
        };
        if levels.is_null() {
            return -EINVAL;
        }
        // SAFETY: the caller's contract: `levels` holds `max` words.
        let out = unsafe { core::slice::from_raw_parts_mut(levels, max as usize) };
        // SAFETY: the caller's contract.
        let Some(shm) = (unsafe { shm_of(g) }) else {
            return -EINVAL;
        };
        // SAFETY: the caller's contract.
        let smc = unsafe { HwSmc::new() };
        levels_with(smc, shm, g.shm_pa, g.channel, clog(g), out, n, err)
    }
}
