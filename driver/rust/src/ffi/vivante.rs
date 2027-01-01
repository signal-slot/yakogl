// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! C entry points of the GC7000 kernel side (gpu::vivante); the shim is
//! driver/drivers/gpu/gpu_vivante_gc_rust.c, which implements the
//! `gc_internal.h` / `gc.h` functions the composition code calls on top of
//! these. Declarations: include/yakogl_drivers.h ("Vivante GC7000").
//!
//! `core` is the shim's `struct gc_dev` (its prefix is [`GcCore`], pinned
//! here and in the shim); `id` is a `struct gc_identity`; `env` the shim's
//! `struct yd_env`. The shim serialises calls the way the C did: the submit
//! mutex around the ring, the spinlock around [`yd_gc_event_claim`] and
//! [`yd_gc_irq_handle`].

use crate::env::YdEnv;
use crate::gpu::vivante::{self as gc, cmdbuf, hw, irq, mmu, power, GcCore, GcIdentity, GcSubmit};
use crate::mmio::Hw;
use core::ffi::c_void;
use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

fn hwio() -> Hw {
    // SAFETY: every address the entry points touch is a register of a block
    // the shim device_map()ed: the GPU's (core->regs / regs), the GPC's and
    // the CCM's.
    unsafe { Hw::new() }
}

fn rc(r: Result<(), i32>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => e,
    }
}

/// Clocks and power domains (gpu::vivante::power). 0 or a negative errno.
/// `mark`, when not null, is called with `ctx` and a `power::step` number
/// before each sub-step (`power::power_on_marked`); it must not touch the
/// CCM, the GPC or the GPU.
///
/// # Safety
/// `ccm` and `gpc` are the mapped CCM and GPC blocks, `env` a valid table,
/// `mark` null or callable with `ctx`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_power_on(
    ccm: usize,
    gpc: usize,
    env: *const YdEnv,
    mark: Option<unsafe extern "C" fn(ctx: *mut c_void, step: u32)>,
    ctx: *mut c_void,
) -> i32 {
    // SAFETY: the caller's contract.
    let env = unsafe { &*env };
    let mut call = |n: u32| {
        if let Some(f) = mark {
            // SAFETY: the caller's contract.
            unsafe { f(ctx, n) }
        }
    };
    match power::power_on_marked(&hwio(), ccm, gpc, env, &mut call) {
        Ok(_) => 0,
        Err(e) => e,
    }
}

/// The core and shader roots of every later [`yd_gc_power_on_imx8mn`] at
/// 400 MHz; off until [`yd_gc_imx8mn_clock_400`] sets it.
#[cfg(any(feature = "imx8mn", test))]
static IMX8MN_CLOCK_400: AtomicBool = AtomicBool::new(false);

/// Choose, before the power-up, the i.MX 8M Nano's GPU core and shader
/// clock: 400 MHz when `on` (a diagnosis of the GPU hang, issue #36745),
/// else the default 600 MHz. Returns the rate the roots are then set to, Hz
/// (`soc::imx8mn::gpu_power::core_hz`).
#[cfg(any(feature = "imx8mn", test))]
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_imx8mn_clock_400(on: bool) -> u32 {
    IMX8MN_CLOCK_400.store(on, Ordering::Relaxed);
    crate::soc::imx8mn::gpu_power::core_hz(on)
}

/// The i.MX 8M Nano's GPU power-up (`soc::imx8mn::gpu_power`: the GPU
/// PLL, four clock roots, two gates, GPUMIX, the optional `SRC_GPU_RCR` pulse, the two
/// ADB400 bridges), for the board layer's `gc_board_power_on`
/// (driver/zephyr/lib/board/imx8mn/gc_power_imx8mn.c): the 8M Nano's GPU
/// node carries no "gpc" and "ccm" ranges, so the shim never runs
/// [`yd_gc_power_on`] (the i.MX 8M Plus's sequence) on it. `anatop` is the
/// mapped CCM_ANALOG block (the GPU PLL); `src` is the
/// mapped SRC block, or 0 for no reset pulse. `mark`, when not null, is
/// called with `ctx` and a `soc::imx8mn::gpu_power::step` number (1..6)
/// before each sub-step; it must not touch the CCM, the GPC, the SRC or the
/// GPU. 0 or a negative errno; the report is logged through `env`.
///
/// Only in a build with the `imx8mn` feature (and in the host tests): an
/// image that asks for it without the feature fails to link instead of
/// running another SoC's sequence.
///
/// # Safety
/// `anatop`, `ccm`, `gpc` and a non-zero `src` are the mapped CCM_ANALOG,
/// CCM, GPC and SRC blocks, `env` a valid table, `mark` null or callable with `ctx`.
#[cfg(any(feature = "imx8mn", test))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_power_on_imx8mn(
    anatop: usize,
    ccm: usize,
    gpc: usize,
    src: usize,
    env: *const YdEnv,
    mark: Option<unsafe extern "C" fn(ctx: *mut c_void, step: u32)>,
    ctx: *mut c_void,
) -> i32 {
    // SAFETY: the caller's contract.
    unsafe {
        let clock_400 = IMX8MN_CLOCK_400.load(Ordering::Relaxed);
        gc_power_on_imx8mn(&hwio(), anatop, ccm, gpc, src, &*env, mark, ctx, clock_400)
    }
}

/// [`yd_gc_power_on_imx8mn`] over any bus and environment (the host tests
/// run it on a model of the 8M Nano's blocks).
///
/// # Safety
/// `mark` null or callable with `ctx`.
#[cfg(any(feature = "imx8mn", test))]
#[allow(clippy::too_many_arguments)] // yd_gc_power_on_imx8mn's, with the bus
pub(crate) unsafe fn gc_power_on_imx8mn(
    m: &impl crate::mmio::Mmio,
    anatop: usize,
    ccm: usize,
    gpc: usize,
    src: usize,
    env: &impl crate::env::Env,
    mark: Option<unsafe extern "C" fn(ctx: *mut c_void, step: u32)>,
    ctx: *mut c_void,
    clock_400: bool,
) -> i32 {
    let mut call = |n: u32| {
        if let Some(f) = mark {
            // SAFETY: the caller's contract.
            unsafe { f(ctx, n) }
        }
    };
    let src = (src != 0).then_some(src);
    let up = crate::soc::imx8mn::gpu_power::power_on_marked_at(m, anatop, ccm, gpc, src, env, &mut call, clock_400);
    match up {
        Ok(r) => {
            crate::ylog!(
                env,
                Inf,
                "imx8mn gpu power: roots {:#x} gates {:#x} was_down {:#x} adb_no_ack {} reset {}",
                r.roots_written,
                r.gates_opened,
                r.was_down,
                r.adb_no_ack,
                src.is_some()
            );
            0
        }
        Err(e) => e,
    }
}

/// Identify the GPU at `regs` into `*id`.
///
/// # Safety
/// `regs` is the mapped GPU block; `id` and `env` are valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_identify(regs: usize, env: *const YdEnv, id: *mut GcIdentity) -> i32 {
    // SAFETY: the caller's contract.
    let (env, id) = unsafe { (&*env, &mut *id) };
    match hw::identify(&hwio(), regs, env) {
        Ok(v) => {
            *id = v;
            0
        }
        Err(e) => e,
    }
}

/// [`hw::HwOptions::ahb_reset_release`] for every later [`yd_gc_reset`]
/// and [`yd_gc_hw_init`]; off until [`yd_gc_ahb_reset_release`] sets it.
static AHB_RESET_RELEASE: AtomicBool = AtomicBool::new(false);

/// [`hw::HwOptions::rev6203_gating`] for every later [`yd_gc_hw_init`]; both
/// off until [`yd_gc_rev6203_gating`] sets them.
static REV6203_GPIPE_CG_OFF: AtomicBool = AtomicBool::new(false);
static REV6203_MODULE_CG_OFF: AtomicBool = AtomicBool::new(false);

/// [`hw::HwOptions::rev6203_init_as_galcore`] for every later [`yd_gc_reset`],
/// [`yd_gc_hw_init`] and [`yd_gc_mmu_enable`]; off until
/// [`yd_gc_rev6203_init_as_galcore`] sets it.
static REV6203_INIT_AS_GALCORE: AtomicBool = AtomicBool::new(false);

/// [`hw::HwOptions::rev6204_gpipe_cg_off`] for every later [`yd_gc_hw_init`];
/// off until [`yd_gc_rev6204_gpipe_cg_off`] sets it.
static REV6204_GPIPE_CG_OFF: AtomicBool = AtomicBool::new(false);

/// [`hw::HwOptions::flop_reset`] for every later [`yd_gc_ring_init`]; off
/// until [`yd_gc_flop_reset`] sets it.
static FLOP_RESET: AtomicBool = AtomicBool::new(false);

/// [`hw::HwOptions::sh_eu_cg_off`] for every later [`yd_gc_hw_init`]; off
/// until [`yd_gc_sh_eu_cg_off`] sets it.
static SH_EU_CG_OFF: AtomicBool = AtomicBool::new(false);

/// The clock gating a measurement turned off ([`hw::PerfUngate`]); off until
/// [`yd_gc_perf_ungate`] sets a mode.
static PERF_UNGATE: hw::PerfUngate = hw::PerfUngate::new();

fn hw_options() -> hw::HwOptions {
    hw::HwOptions {
        ahb_reset_release: AHB_RESET_RELEASE.load(Ordering::Relaxed),
        flop_reset: FLOP_RESET.load(Ordering::Relaxed),
        sh_eu_cg_off: SH_EU_CG_OFF.load(Ordering::Relaxed),
        clock_gate_part: None,
        rev6203_gating: hw::Rev6203Gating {
            gpipe_cg_off: REV6203_GPIPE_CG_OFF.load(Ordering::Relaxed),
            module_cg_off: REV6203_MODULE_CG_OFF.load(Ordering::Relaxed),
        },
        rev6204_gpipe_cg_off: REV6204_GPIPE_CG_OFF.load(Ordering::Relaxed),
        rev6203_init_as_galcore: REV6203_INIT_AS_GALCORE.load(Ordering::Relaxed),
    }
}

/// Switch galcore's secure-AHB soft-reset release on (`true`) or off
/// ([`hw::HwOptions::ahb_reset_release`]: the reset writes 0x3A8 = 0x0 after
/// its 0x3A8 = 0x1, the init writes 0x3A8 = 0x2). Off by default. A board
/// that wants it calls this before the device's reset, in its
/// `gc_board_power_on` (the STM32MP257F-DK: `gc_power_mp2.c`).
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_ahb_reset_release(on: bool) {
    AHB_RESET_RELEASE.store(on, Ordering::Relaxed);
}

/// Switch the STM32MP257F's PPU flop reset on (`true`) or off
/// ([`hw::HwOptions::flop_reset`]: every ring init on model 0x8000
/// revision 0x6205 runs the job and waits for it). Off in the driver until
/// a board calls this before the device's init, in its `gc_board_power_on`.
/// The STM32MP257F-DK does (`gc_power_mp2.c`, Kconfig
/// `YAKOGL_STM32MP2_GC_FLOP_RESET`, default y).
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_flop_reset(on: bool) {
    FLOP_RESET.store(on, Ordering::Relaxed);
}

/// The two clock-gating diagnostics of the i.MX 8M Nano's GC7000UL revision
/// 0x6203 ([`hw::HwOptions::rev6203_gating`]): `gpipe_cg_off` sets
/// PM_MODULE_CONTROLS bit 22, `module_cg_off` leaves PM_POWER_CONTROLS bit 0
/// clear, in every later init. Both off by default. The board layer calls
/// this before the device's init, in its `gc_board_power_on`
/// (`gc_power_imx8mn.c`).
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_rev6203_gating(gpipe_cg_off: bool, module_cg_off: bool) {
    REV6203_GPIPE_CG_OFF.store(gpipe_cg_off, Ordering::Relaxed);
    REV6203_MODULE_CG_OFF.store(module_cg_off, Ordering::Relaxed);
}

/// The i.MX 8M Nano's GC7000UL revision 0x6203 initialised as NXP's galcore
/// does it ([`hw::HwOptions::rev6203_init_as_galcore`]), in every later reset,
/// init and MMU enable. Off by default. A diagnostic for issue #36745, not a
/// known fix. The board layer calls this before the device's reset, in its
/// `gc_board_power_on` (`gc_power_imx8mn.c`).
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_rev6203_init_as_galcore(on: bool) {
    REV6203_INIT_AS_GALCORE.store(on, Ordering::Relaxed);
}

/// The GPIPE clock-gating diagnostic of the i.MX8MP's GC7000UL revision 0x6204
/// ([`hw::HwOptions::rev6204_gpipe_cg_off`]): `on` sets PM_MODULE_CONTROLS bit
/// 22 in every later init. Off by default. The board layer calls this before
/// the device's init, in its `gc_board_gpu_powered` (`gc_diag_imx8mp.c`).
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_rev6204_gpipe_cg_off(on: bool) {
    REV6204_GPIPE_CG_OFF.store(on, Ordering::Relaxed);
}

/// Switch the SH_EU module clock gating off on the STM32MP257F's part
/// ([`hw::HwOptions::sh_eu_cg_off`]: the init ORs PM_MODULE_CONTROLS bit 10
/// in). Off by default. A board that wants it calls this before the
/// device's init, in its `gc_board_power_on` (`gc_power_mp2.c`).
#[unsafe(no_mangle)]
pub extern "C" fn yd_gc_sh_eu_cg_off(on: bool) {
    SH_EU_CG_OFF.store(on, Ordering::Relaxed);
}

/// Reset the GPU at `regs` to idle (`gc_bringup_reset`), with the opt-ins
/// [`yd_gc_ahb_reset_release`] set.
///
/// # Safety
/// As [`yd_gc_identify`]; `id` points at an identity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_reset(regs: usize, env: *const YdEnv, id: *const GcIdentity) -> i32 {
    // SAFETY: the caller's contract.
    let (env, id) = unsafe { (&*env, &*id) };
    rc(hw::reset_with(&hwio(), regs, env, id, hw_options()))
}

/// `gc_hw_init`, with the opt-ins [`yd_gc_ahb_reset_release`] set.
///
/// # Safety
/// `core` is the shim's `struct gc_dev` with `regs` set; `env` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_hw_init(core: *mut GcCore, env: *const YdEnv) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&*core, &*env) };
    let m = hwio();
    let opts = hw::HwOptions { clock_gate_part: Some(hw::part_of(&m, c.regs)), ..hw_options() };
    hw::init_with(&m, c.regs, env, opts);
    PERF_UNGATE.after_init(&m, c.regs, env);
    0
}

/// Set the [`hw::PerfUngate`] mode (`gc_render_perf_ungate`); every later
/// [`yd_gc_hw_init`] applies it again. 0, or -EINVAL for an unknown mode.
///
/// # Safety
/// As [`yd_gc_hw_init`], after it; the caller holds the submit mutex and no
/// kick is in flight.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_perf_ungate(core: *const GcCore, env: *const YdEnv, mode: u32) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&*core, &*env) };
    rc(PERF_UNGATE.set(&hwio(), c.regs, env, mode))
}

/// `gc_rd_fe`.
///
/// # Safety
/// As [`yd_gc_hw_init`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_rd_fe(core: *const GcCore, off: u32) -> u32 {
    // SAFETY: the caller's contract.
    let c = unsafe { &*core };
    hw::rd_fe(&hwio(), c.regs, off)
}

/// `gc_idle_state_decode`.
///
/// # Safety
/// `env` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_idle_state_decode(env: *const YdEnv, idle: u32) {
    // SAFETY: the caller's contract.
    hw::log_idle_state(unsafe { &*env }, idle)
}

/// `gc_mmu_init`.
///
/// # Safety
/// `core` has the carveout set (CPU view valid for `carveout_size` bytes,
/// 8-byte aligned); `env` valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_mmu_init(core: *mut GcCore, env: *const YdEnv) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&mut *core, &*env) };
    rc(mmu::init(c, env))
}

/// `gc_mmu_map`.
///
/// # Safety
/// As [`yd_gc_mmu_init`], after it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_mmu_map(
    core: *mut GcCore,
    env: *const YdEnv,
    gpu_va: u32,
    phys: u64,
    size: usize,
) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&mut *core, &*env) };
    rc(mmu::map(c, env, gpu_va, phys, size))
}

/// `gc_mmu_enable`.
///
/// # Safety
/// As [`yd_gc_mmu_map`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_mmu_enable(core: *mut GcCore, env: *const YdEnv) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&mut *core, &*env) };
    rc(mmu::enable_with(c, &hwio(), env, hw_options()))
}

/// `gc_mmu_dump`.
///
/// # Safety
/// As [`yd_gc_hw_init`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_mmu_dump(core: *const GcCore, env: *const YdEnv) {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&*core, &*env) };
    mmu::dump(c, &hwio(), env)
}

/// `gc_fe_start`.
///
/// # Safety
/// As [`yd_gc_hw_init`]; `core->id` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_fe_start(core: *const GcCore, address: u32, prefetch: u32) {
    // SAFETY: the caller's contract.
    cmdbuf::fe_start(unsafe { &*core }, &hwio(), address, prefetch)
}

/// `gc_fe_wait_idle`.
///
/// # Safety
/// As [`yd_gc_hw_init`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_fe_wait_idle(core: *const GcCore, env: *const YdEnv, timeout_ms: u32) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&*core, &*env) };
    rc(cmdbuf::fe_wait_idle(c, &hwio(), env, timeout_ms))
}

/// `gc_cmd_build_pta_config`.
///
/// # Safety
/// As [`yd_gc_mmu_init`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_cmd_build_pta_config(core: *const GcCore, index: u32) -> u32 {
    // SAFETY: the caller's contract.
    mmu::build_pta_config(unsafe { &*core }, index)
}

/// `gc_ring_init`; `clock_hz` is the core clock (devicetree). With
/// [`yd_gc_flop_reset`] on, on the ST part, the flop-reset job runs on the
/// new ring before this returns (-ETIMEDOUT when it does not finish).
///
/// # Safety
/// As [`yd_gc_mmu_init`]; `core->id` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_ring_init(core: *mut GcCore, env: *const YdEnv, clock_hz: u32) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&mut *core, &*env) };
    rc(cmdbuf::ring_init_with(c, &hwio(), env, clock_hz, hw_options()))
}

/// `gc_ring_submit`.
///
/// # Safety
/// As [`yd_gc_ring_init`], after it; `s` valid; the caller holds the submit
/// mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_ring_submit(
    core: *mut GcCore,
    env: *const YdEnv,
    s: *const GcSubmit,
    event: u32,
    fence: u32,
    clock_hz: u32,
) -> i32 {
    // SAFETY: the caller's contract.
    let (c, env, s) = unsafe { (&mut *core, &*env, &*s) };
    rc(cmdbuf::ring_submit(c, env, s, event, fence, clock_hz))
}

/// `gc_ring_dump`.
///
/// # Safety
/// As [`yd_gc_hw_init`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_ring_dump(core: *const GcCore, env: *const YdEnv) {
    // SAFETY: the caller's contract.
    let (c, env) = unsafe { (&*core, &*env) };
    cmdbuf::ring_dump(c, &hwio(), env)
}

/// Claim an event for `fence` under the caller's lock: the id, -EAGAIN when
/// all are in flight, -EIO for a corrupt bitmap.
///
/// # Safety
/// `core` valid; the caller holds the spinlock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_event_claim(core: *mut GcCore, fence: u32) -> i32 {
    // SAFETY: the caller's contract.
    match irq::claim(unsafe { &mut *core }, fence) {
        Ok(Some(id)) => id as i32,
        Ok(None) => -crate::errno::EAGAIN,
        Err(e) => e,
    }
}

/// The interrupt's work under the caller's lock; `*freed` gets the number of
/// events freed (the shim gives the semaphore that often). True when this
/// GPU raised the interrupt.
///
/// # Safety
/// `core` valid with `regs` mapped; `freed` valid; the caller holds the
/// spinlock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_irq_handle(core: *mut GcCore, now_ns: u64, freed: *mut u32) -> bool {
    // SAFETY: the caller's contract.
    let (c, freed) = unsafe { (&mut *core, &mut *freed) };
    let hook = RETIRE_HOOK.load(Ordering::Relaxed);
    let h = if hook.is_null() {
        irq::handle(c, &hwio(), now_ns)
    } else {
        // SAFETY: a non-null RETIRE_HOOK is a RetireHook (yd_gc_set_retire_hook).
        let hook = unsafe { core::mem::transmute::<*mut c_void, RetireHook>(hook) };
        irq::handle_with(
            c,
            &hwio(),
            now_ns,
            Some(&mut |r: &irq::Retired| {
                // SAFETY: the setter's contract; the counters outlive the call.
                unsafe { hook(r.fence, r.submit_ns, r.retire_ns, r.kicks, r.counters.as_ptr()) }
            }),
        )
    };
    *freed = h.freed;
    h.ours
}

/// What [`yd_gc_irq_handle`] calls for each kick it retires
/// (gc_render.h `gc_retire_hook`).
pub type RetireHook =
    unsafe extern "C" fn(fence: u32, submit_ns: u64, retire_ns: u64, kicks: u32, counters: *const u32);

/// The [`RetireHook`] in use; null until [`yd_gc_set_retire_hook`] sets one,
/// and then the interrupt reads no counter. Changed and read under the
/// shim's spinlock.
static RETIRE_HOOK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// Set (or, null, clear) the hook, and read the counters it will be given
/// into `base` when that is not null: under the one lock, so no kick retires
/// between the reading and the hook.
///
/// # Safety
/// `core` valid with `regs` mapped; `hook` callable in the interrupt with the
/// spinlock held; `base` null or valid for `irq::RETIRE_COUNTERS.len()`
/// words; the caller holds the spinlock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn yd_gc_set_retire_hook(core: *const GcCore, hook: Option<RetireHook>, base: *mut u32) {
    if !base.is_null() {
        // SAFETY: the caller's contract.
        unsafe { base.cast::<irq::Counters>().write(irq::read_counters(&*core, &hwio())) }
    }
    RETIRE_HOOK.store(hook.map_or(core::ptr::null_mut(), |f| f as *mut c_void), Ordering::Relaxed);
}

// The layouts include/yakogl_drivers.h and the shim pin (LP64): the shim
// asserts offsetof(struct gc_dev, ...) and offsetof(struct gc_identity,
// ...) to the same numbers.
const _: () = {
    assert!(size_of::<GcIdentity>() == 124);
    assert!(offset_of!(GcIdentity, minor_features) == 32);
    assert!(offset_of!(GcIdentity, secure_ahb) == 80);
    assert!(offset_of!(GcIdentity, from_table) == 81);
    assert!(offset_of!(GcIdentity, stream_count) == 84);
    assert!(offset_of!(GcIdentity, varyings_count) == 120);
    assert!(size_of::<GcSubmit>() == 12);
    assert!(offset_of!(GcCore, regs) == 16);
    assert!(offset_of!(GcCore, carveout) == 24);
    assert!(offset_of!(GcCore, carveout_phys) == 32);
    assert!(offset_of!(GcCore, carveout_size) == 40);
    assert!(offset_of!(GcCore, mtlb) == 48);
    assert!(offset_of!(GcCore, pta) == 56);
    assert!(offset_of!(GcCore, stlb_used) == 64);
    assert!(offset_of!(GcCore, import_va) == 68);
    assert!(offset_of!(GcCore, mmu_on) == 72);
    assert!(offset_of!(GcCore, ring) == 80);
    assert!(offset_of!(GcCore, ring_gpu) == 88);
    assert!(offset_of!(GcCore, ring_pos) == 92);
    assert!(offset_of!(GcCore, wait_pos) == 96);
    assert!(offset_of!(GcCore, fe_running) == 100);
    assert!(offset_of!(GcCore, event_free) == 104);
    assert!(offset_of!(GcCore, event_fence) == 108);
    assert!(offset_of!(GcCore, fence_next) == 228);
    assert!(offset_of!(GcCore, fence_done) == 232);
    assert!(offset_of!(GcCore, irq_errors) == 236);
    assert!(offset_of!(GcCore, event_t0_ns) == 272);
    assert!(offset_of!(GcCore, perf_last_done_ns) == 512);
    assert!(offset_of!(GcCore, perf_busy_ns) == 520);
    assert!(offset_of!(GcCore, perf_kicks_done) == 528);
    assert!(offset_of!(GcCore, dump_seen) == 564);
    let _ = gc::EVENT_ALL;
};
