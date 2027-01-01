// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! OS/platform abstraction (`include/gles_osal.h`).
//!
//! This is the only interface the GL core and the GPU backend use to touch
//! the outside world: GPU-visible memory + MMU, cache maintenance, submit and
//! completion, registers, platform queries, logging. One implementation per
//! platform (in C, `src/osal/*.c`) fills an [`OsalOps`] table; `g_osal`
//! points at the active one.
//!
//! The table is a C ABI: an application (or the on-silicon test suite) may
//! install its own with `osal_set_ops()`.

use core::ffi::{c_char, c_void};
use core::sync::atomic::{AtomicU32, Ordering};

pub mod mali;
pub use crate::osal_render as render;

/// A chunk of GPU-visible memory (`struct osal_gpu_mem`). `cpu` may be null
/// if the platform cannot CPU-map it (then use `gpu_write`/`gpu_read`).
/// `impl_` is the platform's handle: non-null in every descriptor that names
/// memory (an allocation's and a `map_phys` window's alike), because the
/// library takes a null one for no memory (include/gles_osal.h).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OsalGpuMem {
    pub cpu: *mut c_void,
    pub gpu: u64,
    pub phys: u64,
    pub size: usize,
    pub impl_: *mut c_void,
}

impl OsalGpuMem {
    pub const ZERO: OsalGpuMem =
        OsalGpuMem { cpu: core::ptr::null_mut(), gpu: 0, phys: 0, size: 0, impl_: core::ptr::null_mut() };

    /// The CPU mapping as bytes, or `None` when there is none.
    ///
    /// # Safety
    /// The allocation must be live, and the GPU must not be writing it.
    pub unsafe fn bytes_mut<'a>(&self) -> Option<&'a mut [u8]> {
        if self.cpu.is_null() {
            None
        } else {
            Some(core::slice::from_raw_parts_mut(self.cpu as *mut u8, self.size))
        }
    }
}

impl Default for OsalGpuMem {
    fn default() -> Self {
        Self::ZERO
    }
}

/* enum osal_mem_flags */
pub const OSAL_MEM_DATA: u32 = 0;
pub const OSAL_MEM_CPU_CACHED: u32 = 1 << 0;
pub const OSAL_MEM_GPU_RO: u32 = 1 << 1;
pub const OSAL_MEM_UNCACHED: u32 = 1 << 2;
/// The GPU executes it (shader code): an OSAL whose GPU maps data
/// non-executable maps this read-only and executable (the Mali's panthor
/// OSAL); the others ignore it.
pub const OSAL_MEM_GPU_EXEC: u32 = 1 << 3;
/// Where `gpu_alloc`'s flags hold log2 of the alignment the caller needs of
/// the block's GPU address (`OSAL_MEM_ALIGN_SHIFT`, five bits; 0: the OSAL's
/// own is enough). [`gpu_alloc_aligned`] sets it.
pub const OSAL_MEM_ALIGN_SHIFT: u32 = 8;

/// The longest line glog! hands the OSAL's log(), NUL included
/// (`OSAL_LOG_LINE_MAX` in gles_osal.h; the test below pins the two). An OSAL
/// that formats into its own buffer sizes it this (src/osal/osal_log.h).
pub const OSAL_LOG_LINE_MAX: usize = 256;

/* query() ids (osal_internal.h) */
/// out = [`render::PvrRenderStatic`].
pub const OSAL_QUERY_RENDER_STATIC: u32 = 1;
/// out = `u32`: 1 when the PowerVR driver's partial-render knob is on
/// (`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`), else 0.
pub const OSAL_QUERY_PVR_PARTIAL_RENDER: u32 = 29;
/// out = `u32`: the V3D's VPM in bytes, as the OSAL identified it.
pub const OSAL_QUERY_V3D_VPM_BYTES: u32 = 2;
/// in/out = [`OsalV3dCpuOf`]: the CPU view of V3D memory at a GPU address.
pub const OSAL_QUERY_V3D_CPU_OF_GPU: u32 = 3;
/// out = [`OsalV3dBinPool`]: the binner's pool after the last job's binning.
pub const OSAL_QUERY_V3D_BIN_POOL: u32 = 4;
/// out = `u32`: the draws one V3D job is sized for.
pub const OSAL_QUERY_V3D_DRAWS_PER_JOB: u32 = 5;
/// out = `u32`: the bytes of tiled texture copies the V3D may keep.
pub const OSAL_QUERY_V3D_TILED_BUDGET: u32 = 6;
/// in = `u32` through the out pointer: 1 when the V3D backend opens a job, 0
/// when none is open; the OSAL frees at once without an open job.
pub const OSAL_QUERY_V3D_JOB_OPEN: u32 = 7;
/// out = `u32`: 1 when the V3D backend keeps depth and stencil apart
/// (`v3d_split_zs`), read at init.
pub const OSAL_QUERY_V3D_SPLIT_ZS: u32 = 8;
/// in = `u32` through the out pointer: 1 when the GC7000 backend opens a
/// frame, 0 once it has submitted it; without an open frame the OSAL holds a
/// free only for the last submitted kick (osal_internal.h).
pub const OSAL_QUERY_GC_FRAME_OPEN: u32 = 9;
/// out = `u64`: a monotonic clock in nanoseconds ([`clock_ns`]); the V3D
/// backend times its CPU texture tiling with it (`v3d_tiling_time`), the GL
/// core and the GC7000 backend the steps of a draw (`draw_steps`).
pub const OSAL_QUERY_CLOCK_NS: u32 = 10;
/// out = [`crate::draw_steps::OsalCycles`]: the raw counter behind
/// [`OSAL_QUERY_CLOCK_NS`] and its rate, which a draw step's lap reads so
/// that it converts nothing (`draw_steps`); -ENOTSUP where the OSAL has none.
pub const OSAL_QUERY_CYCLES: u32 = 27;
/// out = `u32`: the smallest tiled image the V3D backend hands to the TFU
/// (0 or no answer: none; the CPU tiles everything).
pub const OSAL_QUERY_V3D_TFU_MIN_BYTES: u32 = 11;
/// in/out = [`OsalV3dTfu`]: run one TFU job; -ENOTSUP without TFU jobs.
pub const OSAL_QUERY_V3D_TFU_RUN: u32 = 12;
/// out = `u32`: 1 when the V3D backend keeps stencil halves in S8 buffers
/// (`V3dState::s8_stencil`), read at init.
pub const OSAL_QUERY_V3D_S8_STENCIL: u32 = 13;
/// in/out = [`OsalV3dTfuQueue`]: run one TFU job after the job of fence
/// `after` without the caller waiting for it (osal_internal.h); -EBUSY when
/// the OSAL's queue is full, -ENOTSUP without TFU jobs.
pub const OSAL_QUERY_V3D_TFU_QUEUE: u32 = 17;
/// out = two `u32` (8 bytes): the V3D 7.1 hub's HUB_IDENT1, then HUB_IDENT3,
/// as the OSAL read them at init (`v3d_identify`). The 7.1 table's init needs
/// both (docs/notes/v3d71-table71.md, F1). Answered by the 7.1 OSAL only;
/// -ENOTSUP elsewhere.
pub const OSAL_QUERY_V3D_HUB_IDENT: u32 = 20;

/// in = `u32`: the site of the next `wait` (one of `OSAL_WAIT_SITE_*`), so
/// the render service's 20 ms re-post line names the wait it met. Only the
/// log differs; -ENOTSUP where the OSAL keeps no such line.
pub const OSAL_QUERY_WAIT_SITE: u32 = 18;
pub const OSAL_WAIT_SITE_SHUTDOWN: u32 = 1;
pub const OSAL_WAIT_SITE_VIS_SLOT: u32 = 2;
pub const OSAL_WAIT_SITE_FRAME_SET: u32 = 3;
pub const OSAL_WAIT_SITE_MIP_ERR: u32 = 4;
pub const OSAL_WAIT_SITE_MIP_TAIL: u32 = 5;
pub const OSAL_WAIT_SITE_SETTLE: u32 = 6;
pub const OSAL_WAIT_SITE_DS_DUMP: u32 = 7;
pub const OSAL_WAIT_SITE_FINISH: u32 = 8;
pub const OSAL_WAIT_SITE_SWAP: u32 = 9;
/// The backend's wait for one kick (`YakoglBackend::wait_kick`): a window
/// swap's wait for its previous frame, a sync wait. 10 and 11 are the
/// OSAL's own (src/osal/osal_internal.h).
pub const OSAL_WAIT_SITE_KICK: u32 = 12;

/// in = [`crate::draw_steps::OsalDrawStats`] through the out pointer: one
/// timed scope's draw steps, added to the OSAL's totals; -ENOTSUP where the
/// OSAL keeps none.
pub const OSAL_QUERY_DRAW_STATS: u32 = 14;
/// out = [`crate::draw_steps::OsalPmuRead`]: the CPU's PMU counters now,
/// read at each lap of a draw step; -ENOTSUP where the OSAL reads none
/// (Zephyr without CONFIG_YAKOGL_DRAW_STEP_PMU, Linux).
pub const OSAL_QUERY_PMU_READ: u32 = 21;
/// in = [`crate::draw_steps::OsalDrawPmu`] through the out pointer: one
/// timed scope's PMU counts per draw step, added to the OSAL's totals;
/// -ENOTSUP where the OSAL keeps none.
pub const OSAL_QUERY_DRAW_PMU: u32 = 22;
/// in/out = [`OsalPvrTqChain`]: make a glGenerateMipmap chain's levels with
/// transfer-queue blits behind render kick `after` without waiting for
/// them; the caller submits no render kick until `fence` is reached
/// (osal_internal.h). Answered by the PowerVR Zephyr OSAL of an image built
/// with CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP; -ENOTSUP elsewhere. The PowerVR
/// backend asks only with the feature `pvr-tq-mipmap`.
pub const OSAL_QUERY_PVR_TQ_CHAIN: u32 = 24;
/// in/out = [`OsalPvrTqWait`]: wait for a transfer fence, or look once.
pub const OSAL_QUERY_PVR_TQ_WAIT: u32 = 25;
/// out = [`mali::OsalMaliGpu`] (a `gpu-mali` OSAL only).
pub const OSAL_QUERY_MALI_GPU: u32 = mali::OSAL_QUERY_MALI_GPU;
/// out = [`mali::OsalMaliHeap`] (a `gpu-mali` OSAL only).
pub const OSAL_QUERY_MALI_TILER_HEAP: u32 = mali::OSAL_QUERY_MALI_TILER_HEAP;
/// in = `u32`: whether the Mali backend records a frame (a `gpu-mali` OSAL only).
pub const OSAL_QUERY_MALI_FRAME_OPEN: u32 = mali::OSAL_QUERY_MALI_FRAME_OPEN;

/// `struct osal_v3d_tfu` (osal_internal.h): one TFU job's registers, in
/// `struct v3d_tfu_job`'s order, and its result and time.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OsalV3dTfu {
    pub icfg: u32,
    pub iia: u32,
    pub iis: u32,
    pub ica: u32,
    pub iua: u32,
    pub ioa: u32,
    pub ios: u32,
    pub coef0: u32,
    pub rc: i32,
    pub us: u32,
}
const _: () = assert!(core::mem::size_of::<OsalV3dTfu>() == 40);

/// `struct osal_v3d_tfu_queue` (osal_internal.h): a TFU job, the fence of
/// the job it runs after (0: none), and the fence that completes after it
/// (0: it ran within the query, `tfu.rc` its result).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OsalV3dTfuQueue {
    pub tfu: OsalV3dTfu,
    pub after: i64,
    pub fence: i64,
}
const _: () = assert!(core::mem::size_of::<OsalV3dTfuQueue>() == 56);

/// The levels [`OsalPvrTqChain`] holds (`PVR_TQ_MIP_MAX_LEVELS`): the longest
/// chain, 4096 texels a side.
pub const OSAL_PVR_TQ_MAX_LEVELS: usize = 13;

/// `struct pvr_tq_mip_level` (driver/src/pvr_tq_mip.h): one level of a 2D
/// RGBA8 chain, `off` bytes from level 0, the GL extent `w` x `h` in the
/// top-left of a `pitch` x `rows` texel level.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalPvrTqLevel {
    pub off: u32,
    pub w: u32,
    pub h: u32,
    pub pitch: u32,
    pub rows: u32,
}

/// `struct pvr_tq_mip_chain` (driver/src/pvr_tq_mip.h): `levels` entries of
/// `lv`, level 0 first, each level made from the one before; `base_gpu` is
/// level 0's device address, `after` the render kick the chain runs after,
/// and `fence` the answer, the transfer fence of the last level's blit.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalPvrTqChain {
    pub base_gpu: u64,
    pub levels: u32,
    pub after: u32,
    pub lv: [OsalPvrTqLevel; OSAL_PVR_TQ_MAX_LEVELS],
    pub fence: u32,
}
const _: () = assert!(core::mem::size_of::<OsalPvrTqChain>() == 280);

/// `struct pvr_tq_mip_wait` (driver/src/pvr_tq_mip.h): the transfer fence
/// waited for, for how long (0: one look), and the last fence the firmware
/// wrote.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsalPvrTqWait {
    pub fence: u32,
    pub timeout_us: u32,
    pub completed: u32,
}
const _: () = assert!(core::mem::size_of::<OsalPvrTqWait>() == 12);

/// `struct osal_v3d_bin_pool` (osal_internal.h): the raw registers after the
/// last job that binned without error, and the pool it was given.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OsalV3dBinPool {
    pub jobs: u32,
    pub pool: u32,
    pub pool_size: u32,
    pub bpca: u32,
    pub bpcs: u32,
    pub qma: u32,
    pub qms: u32,
    /// Overflow blocks the job took (each time the pool ran out); with any
    /// taken, `bpca` points into the last one, not into the pool.
    pub overflow_used: u32,
    /// The overflow blocks there are, and their size.
    pub overflow_blocks: u32,
    pub overflow_block_size: u32,
}
const _: () = assert!(core::mem::size_of::<OsalV3dBinPool>() == 40);

/// `struct osal_v3d_cpu_of` (osal_internal.h).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OsalV3dCpuOf {
    pub gpu: u64,
    pub bytes: u64,
    pub cpu: *mut core::ffi::c_void,
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<OsalV3dCpuOf>() == 24);

/* GPU-MMU L0 (leaf) PTE flags (osal_internal.h) */
pub const OSAL_L0_SLC_BYPASS: u64 = 0x0000_0000_0000_0008;
pub const OSAL_L0_PM_META_PROTECT: u64 = 0x4000_0000_0000_0000;
pub const OSAL_L0_FLAGS_DATA: u64 = OSAL_L0_SLC_BYPASS;

/// `struct osal_ops`. Functions return 0 on success and a negative errno on
/// failure unless noted. Optional entries may be `None`.
#[repr(C)]
pub struct OsalOps {
    pub init: Option<unsafe extern "C" fn(platform_arg: *mut c_void) -> i32>,
    pub shutdown: Option<unsafe extern "C" fn()>,
    pub gpu_alloc: Option<unsafe extern "C" fn(heap_base: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32>,
    /// 0, or a negative errno when the OSAL refused the free (see [`gpu_free`]).
    pub gpu_free: Option<unsafe extern "C" fn(mem: *mut OsalGpuMem) -> i32>,
    pub mmu_map: Option<unsafe extern "C" fn(gpu_va: u64, phys: u64, size: usize, flags: u32) -> i32>,
    pub map_phys:
        Option<unsafe extern "C" fn(heap_base: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32>,
    pub gpu_write: Option<unsafe extern "C" fn(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32>,
    pub gpu_read: Option<unsafe extern "C" fn(mem: *mut OsalGpuMem, off: usize, dst: *mut c_void, n: usize) -> i32>,
    pub cache_flush: Option<unsafe extern "C" fn(cpu: *mut c_void, n: usize)>,
    pub cache_invd: Option<unsafe extern "C" fn(cpu: *mut c_void, n: usize)>,
    /// Returns a fence id (>= 0) or a negative errno.
    pub submit: Option<unsafe extern "C" fn(kick_desc: *const c_void, kick_desc_len: usize) -> i64>,
    /// 0 on completion, > 0 on timeout, < 0 on error/HWR.
    pub wait: Option<unsafe extern "C" fn(fence: i64, timeout_us: i64) -> i32>,
    /// The highest completed fence, without waiting (0: none yet).
    pub completed: Option<unsafe extern "C" fn() -> i64>,
    pub reg_read: Option<unsafe extern "C" fn(off: u32) -> u32>,
    pub reg_write: Option<unsafe extern "C" fn(off: u32, val: u32)>,
    pub query: Option<unsafe extern "C" fn(what: u32, out: *mut c_void, out_sz: usize) -> i32>,
    /// printf-style. Rust callers only ever pass `"%s"` + one string (see
    /// [`log_str`]); the variadic type is the C contract.
    pub log: Option<unsafe extern "C" fn(fmt: *const c_char, ...)>,
    /// Block until the display starts a new scan-out period, so that
    /// `eglSwapBuffers` can honour its swap interval (EGL 1.5 3.10.3; the
    /// default is one vertical period per swap). 0, -ETIMEDOUT or -ENOTSUP.
    ///
    /// None on a platform with no vertical sync: presentation is then
    /// immediate, as it was everywhere before this op.
    pub wait_vblank: Option<unsafe extern "C" fn(timeout_us: i64) -> i32>,
    /// Show a finished colour buffer (a window surface's) on the display:
    /// `width` x `height` pixels of `stride_bytes` a row in the native
    /// window's format. May wait a vertical period. 0 when shown, 1 when
    /// shown after waiting for a vertical period (the swap counts it against
    /// its interval), -ENOTSUP when the platform cannot show it. None: window surfaces are
    /// single-buffered and the application shows them (`gles_osal.h`).
    pub present: Option<
        unsafe extern "C" fn(mem: *const OsalGpuMem, width: u32, height: u32, stride_bytes: u32, format: u32) -> i32,
    >,
    /// A mutex the library takes around each EGL entry point. It does NOT
    /// make a second thread safe: one thread issues every GL and EGL call
    /// (`gles_osal.h`, "threads"), and no GL entry point takes it. Not
    /// recursive. None on the Zephyr and bare-metal OSALs, together with
    /// `unlock`; a table with only one of the two is treated as having
    /// neither.
    pub lock: Option<unsafe extern "C" fn()>,
    pub unlock: Option<unsafe extern "C" fn()>,
    /// A non-zero number that names the calling thread, the same number
    /// every time on one thread and different on two live threads; 0 when
    /// the platform cannot tell. The library uses it only to refuse calls
    /// from a second thread (see `gl::context::foreign_thread`).
    /// None: the check is off.
    pub thread_id: Option<unsafe extern "C" fn() -> u32>,
    /// Which of a window's `n` colour buffers (their `phys` addresses, n <=
    /// 32) the display may still scan: bit k for `phys[k]`. Too large is
    /// allowed, too small is not. Never waits. For a display whose
    /// `present` does not wait (the AM62P); with it EGL keeps four buffers
    /// and picks a free one. None: EGL rotates three buffers.
    pub display_busy: Option<unsafe extern "C" fn(phys: *const u64, n: usize) -> u32>,
}

/// `out` = [`OsalScanoutOps`]: the board's pair that lends window buffers
/// (`include/gles_osal.h`). An OSAL without it answers -ENOTSUP, as to any
/// query it does not know.
pub const OSAL_QUERY_SCANOUT: u32 = 28;
/// The buffers a board lends, at most (`OSAL_SCANOUT_MAX`).
pub const OSAL_SCANOUT_MAX: usize = 4;

/// `struct osal_scanout`: buffers the board owns and its display scans.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct OsalScanout {
    /// From row to row, in every buffer.
    pub stride_bytes: u32,
    /// The buffers in `phys`.
    pub count: u32,
    /// The window's first pixel in each.
    pub phys: [u64; OSAL_SCANOUT_MAX],
}

/// `struct osal_scanout_ops`: lend the buffers of a double-buffered window,
/// and take them back. The contract is in `include/gles_osal.h`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OsalScanoutOps {
    pub scanout_acquire:
        Option<unsafe extern "C" fn(width: u32, height: u32, format: u32, out: *mut OsalScanout) -> i32>,
    pub scanout_release: Option<unsafe extern "C" fn()>,
}

/* The platform OSALs stay in C (src/osal/{zephyr,baremetal,linux}.c): they
 * are thin glue over C APIs (Zephyr macros and inlines, weak board hooks, a
 * variadic log) that stable Rust cannot define. Each exports its ops table;
 * the build selects one as the compile-time default of g_osal. With none
 * selected g_osal starts null and the application calls osal_set_ops() first.
 * Under host-test it starts null too: cargo test compiles none of the C, so
 * a default (osal-linux) feature set would leave the symbol undefined. */
#[allow(dead_code)]
extern "C" {
    static osal_zephyr_ops: OsalOps;
    static osal_baremetal_ops: OsalOps;
    static osal_linux_ops: OsalOps;
}

#[cfg(all(feature = "osal-zephyr", not(feature = "host-test")))]
const DEFAULT_OPS: *const OsalOps = &raw const osal_zephyr_ops;
#[cfg(all(feature = "osal-baremetal", not(feature = "osal-zephyr"), not(feature = "host-test")))]
const DEFAULT_OPS: *const OsalOps = &raw const osal_baremetal_ops;
#[cfg(all(
    feature = "osal-linux",
    not(feature = "osal-zephyr"),
    not(feature = "osal-baremetal"),
    not(feature = "host-test")
))]
const DEFAULT_OPS: *const OsalOps = &raw const osal_linux_ops;
#[cfg(any(
    feature = "host-test",
    not(any(feature = "osal-zephyr", feature = "osal-baremetal", feature = "osal-linux"))
))]
const DEFAULT_OPS: *const OsalOps = core::ptr::null();

/// The active platform ops (`extern const struct osal_ops *g_osal;`).
#[no_mangle]
pub static mut g_osal: *const OsalOps = DEFAULT_OPS;

#[no_mangle]
pub unsafe extern "C" fn osal_set_ops(ops: *const OsalOps) {
    g_osal = ops;
}

/// The active ops table, or `None` before one is installed.
#[inline]
pub fn ops() -> Option<&'static OsalOps> {
    // SAFETY: g_osal is null or points at a table that outlives its use
    // (a static, per the osal_set_ops contract).
    unsafe { g_osal.as_ref() }
}

/* ---- wrappers the core uses ------------------------------------------------ */

/// What a back end that holds frees itself asks of the wrappers below
/// ([`set_free_hooks`]): `hold` takes a free the GL core makes (true: the
/// back end keeps the block and hands it to [`gpu_free_now`] later; `mem`
/// is cleared), `refused` is told that an allocation failed (true: it let
/// held memory go, so one more try is worth it). None: the OSAL is called
/// at once, as on every back end that keeps one open frame.
#[derive(Clone, Copy)]
struct FreeHooks {
    hold: Option<fn(&mut OsalGpuMem) -> bool>,
    refused: Option<fn() -> bool>,
}

static FREE_HOOKS: crate::util::Global<FreeHooks> = crate::util::Global::new(FreeHooks { hold: None, refused: None });

/// Install (or, with None, remove) the hooks of [`gpu_free`] and
/// [`gpu_alloc`]. The PowerVR back end sets them while it may set an open
/// frame aside (docs/notes/egl-open-frame-across-make-current.md, "Frees
/// held back"); its own allocations and frees use the `_now` forms.
pub fn set_free_hooks(hold: Option<fn(&mut OsalGpuMem) -> bool>, refused: Option<fn() -> bool>) {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { *FREE_HOOKS.get() = FreeHooks { hold, refused } };
}

fn free_hooks() -> FreeHooks {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { *FREE_HOOKS.get() }
}

/// Allocate GPU memory in `heap`. Returns 0 or a negative errno. A refusal
/// is tried once more when the back end let held memory go for it
/// ([`set_free_hooks`]).
pub fn gpu_alloc(heap: u64, size: usize, flags: u32, out: &mut OsalGpuMem) -> i32 {
    let rc = gpu_alloc_now(heap, size, flags, out);
    match free_hooks().refused {
        Some(refused) if rc != 0 && refused() => gpu_alloc_now(heap, size, flags, out),
        _ => rc,
    }
}

/// [`gpu_alloc`] of a block whose GPU address is a multiple of `align` bytes
/// (a power of two; 0 or 1: the OSAL's own alignment is enough). An OSAL that
/// does not know the request answers with its own alignment, so the caller
/// checks the address.
pub fn gpu_alloc_aligned(heap: u64, size: usize, align: u32, flags: u32, out: &mut OsalGpuMem) -> i32 {
    debug_assert!(align == 0 || align.is_power_of_two(), "an alignment of {align} bytes");
    gpu_alloc(heap, size, flags | align.max(1).ilog2() << OSAL_MEM_ALIGN_SHIFT, out)
}

/// [`gpu_alloc`] without the hook: the OSAL's answer as it is.
pub fn gpu_alloc_now(heap: u64, size: usize, flags: u32, out: &mut OsalGpuMem) -> i32 {
    match ops().and_then(|o| o.gpu_alloc) {
        // SAFETY: `out` is a valid exclusive reference.
        Some(f) => unsafe { f(heap, size, flags, out) },
        None => -crate::util::ENODEV,
    }
}

/// Frees the OSAL refused since the library loaded (see [`gpu_free`]).
static REFUSED_FREES: AtomicU32 = AtomicU32::new(0);

/// Release an allocation (no-op for an empty `mem`); `mem` is cleared.
///
/// The OSAL may refuse the free with a negative errno: its pending-free
/// queue was full and the bounded wait for the oldest kick failed, or was not
/// opted in (`src/osal/pending_frees.h`). The memory is then kept for good.
/// The GL object is deleted all the same (a delete has no error to report),
/// and every caller here is such a delete, so the refusal stops here: it is
/// counted ([`refused_frees`]) and the first one is logged. The OSAL counts
/// it too and prints its queue's counters at close.
pub fn gpu_free(mem: &mut OsalGpuMem) {
    if let Some(hold) = free_hooks().hold {
        if !mem.impl_.is_null() && hold(mem) {
            return;
        }
    }
    gpu_free_now(mem);
}

/// [`gpu_free`] without the hook: the block goes to the OSAL now.
pub fn gpu_free_now(mem: &mut OsalGpuMem) {
    if let Some(f) = ops().and_then(|o| o.gpu_free) {
        let size = mem.size;
        // SAFETY: `mem` is a valid exclusive reference.
        let rc = unsafe { f(mem) };
        if rc < 0 && REFUSED_FREES.fetch_add(1, Ordering::Relaxed) == 0 {
            crate::glog!(
                "osal: a free of {size} bytes was refused ({rc}); the memory is kept, later refusals are only counted"
            );
        }
    }
}

/// Live pool memory of one owner, for the run-end owner lines
/// (`CONFIG_YAKOGL_PVR_POOL_OWNERS`,
/// docs/notes/pvr-render-pool.md): blocks and page-rounded
/// bytes per device-VA heap, the heap read from the block's address (the
/// backend's GLES_HEAP_* bases, each a 1 GiB window).
#[derive(Clone, Copy, Default)]
pub struct OwnerTally {
    pub blocks: u32,
    /// [data (general), program (pds), shader (usc), elsewhere]
    pub bytes: [u64; 4],
}

impl OwnerTally {
    /// Count `m` when it is a live allocation of the pool's (callers pass
    /// only memory the library allocated, not a mapped window).
    pub fn add(&mut self, m: &OsalGpuMem) {
        if m.impl_.is_null() || m.size == 0 {
            return;
        }
        let pages = (m.size as u64).div_ceil(4096) * 4096;
        let heaps =
            [crate::backend::GLES_HEAP_DATA, crate::backend::GLES_HEAP_PROGRAM, crate::backend::GLES_HEAP_SHADER];
        let i = heaps
            .iter()
            .position(|&h| {
                let base = crate::backend::heap_base(h);
                base != 0 && m.gpu >= base && m.gpu - base < 0x4000_0000
            })
            .unwrap_or(3);
        self.blocks += 1;
        self.bytes[i] += pages;
    }

    /// Fold another tally into this one.
    pub fn merge(&mut self, o: &OwnerTally) {
        self.blocks += o.blocks;
        for (a, b) in self.bytes.iter_mut().zip(o.bytes) {
            *a += b;
        }
    }

    pub fn kib(&self) -> u64 {
        self.bytes.iter().sum::<u64>() / 1024
    }

    /// The owner's line, "pool owner <name>: N blocks, K KiB (general a,
    /// pds b, usc c, elsewhere d)"; returns K.
    pub fn report(&self, name: &str) -> u64 {
        let k = |i: usize| self.bytes[i] / 1024;
        crate::glog!(
            "pool owner {}: {} blocks, {} KiB (general {}, pds {}, usc {}, elsewhere {})",
            name,
            self.blocks,
            self.kib(),
            k(0),
            k(1),
            k(2),
            k(3)
        );
        self.kib()
    }
}

/// How many frees the OSAL refused (see [`gpu_free`]).
pub fn refused_frees() -> u32 {
    REFUSED_FREES.load(Ordering::Relaxed)
}

/// The lock and unlock pair, when the platform has both (see [`OsalOps`]).
/// A table with one of the two is treated as having neither: half a mutex
/// deadlocks the first thread that meets it.
fn lock_ops() -> Option<(unsafe extern "C" fn(), unsafe extern "C" fn())> {
    let o = ops()?;
    Some((o.lock?, o.unlock?))
}

/// Whether this platform supplies the EGL entry-point lock.
pub fn is_locking() -> bool {
    lock_ops().is_some()
}

/// Take the shared-state lock. Prefer [`Lock::take`], which releases it.
pub fn lock() {
    if let Some((f, _)) = lock_ops() {
        // SAFETY: the platform's mutex; the library never holds it twice.
        unsafe { f() };
    }
}

/// Release the shared-state lock taken by [`lock`].
pub fn unlock() {
    if let Some((_, f)) = lock_ops() {
        // SAFETY: as above; called once per `lock`.
        unsafe { f() };
    }
}

/// The calling thread's id from the OSAL, or 0 when the platform has no
/// `thread_id` or cannot tell (the thread check is then off).
#[inline]
pub fn thread_id() -> u32 {
    match ops().and_then(|o| o.thread_id) {
        // SAFETY: the platform's function; it takes nothing and has no
        // precondition.
        Some(f) => unsafe { f() },
        None => 0,
    }
}

/// Name the next wait's call site to the OSAL ([`OSAL_QUERY_WAIT_SITE`]); the
/// answer is not needed, a log line is all it changes.
pub fn set_wait_site(site: u32) {
    if let Some(query) = ops().and_then(|o| o.query) {
        let mut v = site;
        // SAFETY: a u32 in-parameter of the size passed.
        let _ = unsafe { query(OSAL_QUERY_WAIT_SITE, &mut v as *mut u32 as *mut c_void, 4) };
    }
}

/// The OSAL's monotonic clock in ns ([`OSAL_QUERY_CLOCK_NS`]), or `None`
/// where the OSAL has none: a caller counts that time as not measured.
pub fn clock_ns() -> Option<u64> {
    let query = ops().and_then(|o| o.query)?;
    let mut ns = 0u64;
    // SAFETY: a u64 out-parameter of the size passed.
    let rc = unsafe { query(OSAL_QUERY_CLOCK_NS, &mut ns as *mut u64 as *mut c_void, 8) };
    (rc == 0).then_some(ns)
}

/// The OSAL's raw counter ([`OSAL_QUERY_CYCLES`]), or the query's error:
/// -ENOTSUP where the OSAL has none, -ENODEV without a query op.
pub fn cycles() -> Result<crate::draw_steps::OsalCycles, i32> {
    let Some(query) = ops().and_then(|o| o.query) else { return Err(-crate::util::ENODEV) };
    let mut c = crate::draw_steps::OsalCycles::default();
    // SAFETY: the struct's C layout and size (draw_steps.rs pins it).
    let rc = unsafe {
        query(
            OSAL_QUERY_CYCLES,
            &mut c as *mut crate::draw_steps::OsalCycles as *mut c_void,
            core::mem::size_of::<crate::draw_steps::OsalCycles>(),
        )
    };
    if rc == 0 {
        Ok(c)
    } else {
        Err(rc)
    }
}

/// Hand one timed scope's draw steps to the OSAL (OSAL_QUERY_DRAW_STATS),
/// which adds them to its totals. The query's return: -ENOTSUP where the
/// OSAL keeps none, -ENODEV without a query op.
pub fn report_draw_stats(stats: &mut crate::draw_steps::OsalDrawStats) -> i32 {
    let Some(query) = ops().and_then(|o| o.query) else { return -crate::util::ENODEV };
    // SAFETY: the struct's C layout and size (draw_steps.rs pins it).
    unsafe {
        query(
            OSAL_QUERY_DRAW_STATS,
            stats as *mut crate::draw_steps::OsalDrawStats as *mut c_void,
            core::mem::size_of::<crate::draw_steps::OsalDrawStats>(),
        )
    }
}

/// The CPU's PMU counters ([`OSAL_QUERY_PMU_READ`]), or the query's error:
/// -ENOTSUP where the OSAL reads none, -ENODEV without a query op.
pub fn pmu_read() -> Result<crate::draw_steps::OsalPmuRead, i32> {
    let Some(query) = ops().and_then(|o| o.query) else { return Err(-crate::util::ENODEV) };
    let mut r = crate::draw_steps::OsalPmuRead::default();
    // SAFETY: the struct's C layout and size (draw_steps.rs pins it).
    let rc = unsafe {
        query(
            OSAL_QUERY_PMU_READ,
            &mut r as *mut crate::draw_steps::OsalPmuRead as *mut c_void,
            core::mem::size_of::<crate::draw_steps::OsalPmuRead>(),
        )
    };
    if rc == 0 {
        Ok(r)
    } else {
        Err(rc)
    }
}

/// Hand one timed scope's PMU counts to the OSAL ([`OSAL_QUERY_DRAW_PMU`]),
/// which adds them to its totals; the query's return, as
/// [`report_draw_stats`].
pub fn report_draw_pmu(pmu: &mut crate::draw_steps::OsalDrawPmu) -> i32 {
    let Some(query) = ops().and_then(|o| o.query) else { return -crate::util::ENODEV };
    // SAFETY: the struct's C layout and size (draw_steps.rs pins it).
    unsafe {
        query(
            OSAL_QUERY_DRAW_PMU,
            pmu as *mut crate::draw_steps::OsalDrawPmu as *mut c_void,
            core::mem::size_of::<crate::draw_steps::OsalDrawPmu>(),
        )
    }
}

/// Holds the shared-state lock for a scope. An entry point starts with
/// `let _lock = Lock::take();`, and the lock goes when it returns -- by any
/// path, including a `?` or an early return in the middle of an error check.
pub struct Lock;

impl Lock {
    pub fn take() -> Lock {
        lock();
        Lock
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unlock();
    }
}

/// An observer of [`cache_flush`] ([`set_write_hook`]).
pub type WriteHook = fn(cpu: *const c_void, n: usize);

static WRITE_HOOK: crate::util::Global<Option<WriteHook>> = crate::util::Global::new(None);

/// Install (or, with None, remove) an observer of [`cache_flush`]: it is
/// told every range the library publishes to the GPU, before the platform
/// flushes it. A CPU write the GPU is to see ends in a flush of its range
/// (the OSAL's contract), so the observer sees every such write to mapped
/// memory. The PowerVR back end's index reuse sets it to drop an index list
/// made from bytes that were written since (src/pvr/vertex_reuse.rs). The
/// observer must not flush or allocate.
pub fn set_write_hook(hook: Option<WriteHook>) {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { *WRITE_HOOK.get() = hook };
}

/// CPU writes -> memory, before the GPU reads them.
///
/// # Safety
/// `cpu..cpu+n` must be inside a live CPU mapping (or `cpu` null / `n` 0).
pub unsafe fn cache_flush(cpu: *mut c_void, n: usize) {
    if cpu.is_null() || n == 0 {
        return;
    }
    if let Some(seen) = *WRITE_HOOK.get() {
        seen(cpu, n);
    }
    if let Some(f) = ops().and_then(|o| o.cache_flush) {
        f(cpu, n);
    }
}

/// Memory -> CPU, before the CPU reads what the GPU wrote.
///
/// # Safety
/// As [`cache_flush`].
pub unsafe fn cache_invd(cpu: *mut c_void, n: usize) {
    if cpu.is_null() || n == 0 {
        return;
    }
    if let Some(f) = ops().and_then(|o| o.cache_invd) {
        f(cpu, n);
    }
}

/// Log one already-formatted line.
/// Wait for the display to start a new scan-out period. Returns 0 when one
/// passed, or a negative errno; -ENOTSUP when the platform has no vertical
/// sync, which is what tells `gl::egl` that presentation is
/// immediate and the swap interval cannot be honoured.
pub fn wait_vblank(timeout_us: i64) -> i32 {
    match ops().and_then(|o| o.wait_vblank) {
        // SAFETY: the platform's own function pointer, called as declared.
        Some(f) => unsafe { f(timeout_us) },
        None => -crate::util::ENOTSUP,
    }
}

/// Whether the platform can show a colour buffer on its display
/// ([`OsalOps::present`]): then a window surface is double-buffered.
pub fn has_present() -> bool {
    ops().is_some_and(|o| o.present.is_some())
}

/// Whether the display can say which buffers it may still scan
/// ([`OsalOps::display_busy`]): then a window surface keeps four buffers.
pub fn has_display_busy() -> bool {
    ops().is_some_and(|o| o.display_busy.is_some())
}

/// The buffers of `phys` the display may still scan, bit k for `phys[k]`
/// (`OsalOps::display_busy`). 0 without the op. At most 32 buffers.
pub fn display_busy(phys: &[u64]) -> u32 {
    debug_assert!(phys.len() <= 32);
    match ops().and_then(|o| o.display_busy) {
        // SAFETY: the platform's own function pointer, called as declared;
        // `phys` is valid for `phys.len()` reads during the call.
        Some(f) => unsafe { f(phys.as_ptr(), phys.len()) },
        None => 0,
    }
}

/// Borrow the board's window buffers for a window of this size and native
/// format ([`OsalScanoutOps::scanout_acquire`]), with the call that gives
/// them back. `None` where the platform lends none or refuses these.
pub fn scanout_acquire(width: u32, height: u32, format: u32) -> Option<(OsalScanout, unsafe extern "C" fn())> {
    let query = ops().and_then(|o| o.query)?;
    let mut pair = OsalScanoutOps { scanout_acquire: None, scanout_release: None };
    // SAFETY: the platform's own function pointer, called as declared; `pair`
    // is writable for the size passed.
    let rc = unsafe { query(OSAL_QUERY_SCANOUT, &raw mut pair as *mut c_void, core::mem::size_of::<OsalScanoutOps>()) };
    let (0, Some(acquire), Some(release)) = (rc, pair.scanout_acquire, pair.scanout_release) else {
        return None;
    };
    let mut lent = OsalScanout::default();
    // SAFETY: as above; `lent` is a valid out-parameter.
    (unsafe { acquire(width, height, format, &mut lent) } == 0).then_some((lent, release))
}

/// Show `mem` on the display (`OsalOps::present`). -ENOTSUP without the op.
pub fn present(mem: &OsalGpuMem, width: u32, height: u32, stride_bytes: u32, format: u32) -> i32 {
    match ops().and_then(|o| o.present) {
        // SAFETY: the platform's own function pointer, called as declared;
        // `mem` is a valid reference for the call.
        Some(f) => unsafe { f(mem, width, height, stride_bytes, format) },
        None => -crate::util::ENOTSUP,
    }
}

pub fn log_str(line: &core::ffi::CStr) {
    if let Some(f) = ops().and_then(|o| o.log) {
        // SAFETY: "%s" consumes exactly the one string argument passed.
        unsafe { f(c"%s".as_ptr(), line.as_ptr()) };
    }
}

/// `glog!("fmt {}", args)`: format with `core::fmt` and hand the line to the
/// OSAL's log hook (lines longer than [`OSAL_LOG_LINE_MAX`]` - 1` bytes are
/// truncated).
#[macro_export]
macro_rules! glog {
    ($($arg:tt)*) => {{
        use core::fmt::Write as _;
        let mut line = $crate::util::FmtBuf::<{ $crate::osal::OSAL_LOG_LINE_MAX }>::new();
        let _ = write!(line, $($arg)*);
        $crate::osal::log_str(line.as_cstr());
    }};
}

/// glog! for a line on a path a draw can run (the draw, its state, the
/// command stream, a submit or wait): each call site logs its first
/// occurrence and counts every later one in [`log_repeats`], whose total the
/// close record prints ([`yakogl_log_repeats_report`]). A line per draw is
/// never right there: the i.MX8MP logs to its panel, and four lines a draw
/// were 2.7 s of the cluster's frame 2 (2026-10-05).
#[macro_export]
macro_rules! glog_once {
    ($($arg:tt)*) => {{
        /* the epoch this site last logged in ([`log_epoch`]) */
        static SEEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        let epoch = $crate::osal::log_epoch();
        if SEEN.swap(epoch, core::sync::atomic::Ordering::Relaxed) == epoch {
            $crate::osal::note_log_repeat();
        } else {
            $crate::osal::note_log_cause();
            $crate::glog!($($arg)*);
        }
    }};
}

/// [`glog_once!`]'s epoch: 1 for the life of a product; a test starts a new
/// one ([`new_log_epoch`]) so a line another test logged first is logged
/// again in it.
static LOG_EPOCH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

#[doc(hidden)]
pub fn log_epoch() -> u32 {
    LOG_EPOCH.load(core::sync::atomic::Ordering::Relaxed)
}

/// Every [`glog_once!`] site logs again (each test rig starts with this,
/// the rig of an integration test under `tests/` too).
#[cfg(any(test, feature = "host-test"))]
pub fn new_log_epoch() {
    LOG_EPOCH.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// Call sites of [`glog_once!`] that have logged, and the lines they did not
/// print since.
static LOG_CAUSES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static LOG_REPEATS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[doc(hidden)]
pub fn note_log_cause() {
    LOG_CAUSES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

#[doc(hidden)]
pub fn note_log_repeat() {
    LOG_REPEATS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// (causes logged once, repeats not printed) so far, both wrapping at 2^32.
pub fn log_repeats() -> (u32, u32) {
    (LOG_CAUSES.load(core::sync::atomic::Ordering::Relaxed), LOG_REPEATS.load(core::sync::atomic::Ordering::Relaxed))
}

/// The close record's line of [`glog_once!`]'s counts into `buf` (`cap`
/// bytes, NUL-terminated, truncated to fit): "log: C causes logged once, R
/// repeats not printed". Each Zephyr OSAL's close print calls it, as it
/// calls the backend's depth/stencil report.
///
/// # Safety
/// `buf` is null or writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn yakogl_log_repeats_report(buf: *mut c_char, cap: usize) {
    use core::fmt::Write as _;
    // SAFETY: the caller's contract.
    let mut w = unsafe { crate::util::CStrWriter::new(buf, cap) };
    let (c, r) = log_repeats();
    /* CStrWriter never fails: it truncates */
    let _ = write!(w, "log: {c} causes logged once, {r} repeats not printed");
}

#[cfg(test)]
mod tests {
    /// glog!'s buffer and the C header's OSAL_LOG_LINE_MAX (which the Zephyr
    /// OSALs size their log line by) are the same number: a smaller C buffer
    /// cut the PowerVR depth/stencil refusal line on the AM62P.
    #[test]
    fn log_line_max_matches_the_c_header() {
        let header = include_str!("../../../include/gles_osal.h");
        let value = header
            .lines()
            .find_map(|l| l.trim().strip_prefix("#define OSAL_LOG_LINE_MAX"))
            .expect("gles_osal.h defines OSAL_LOG_LINE_MAX");
        assert_eq!(value.trim().parse::<usize>(), Ok(super::OSAL_LOG_LINE_MAX));
    }

    /// The alignment bits of gpu_alloc's flags are the C header's.
    #[test]
    fn alignment_bits_match_the_c_header() {
        let header = include_str!("../../../include/gles_osal.h");
        let shift = format!("#define OSAL_MEM_ALIGN_SHIFT {}\n", super::OSAL_MEM_ALIGN_SHIFT);
        assert!(header.contains(&shift), "gles_osal.h has {shift:?}");
    }

    /// Every Zephyr OSAL defines `osal_mem_line` (osal_internal.h) once,
    /// and each words it with its own prefix, so a console line names the
    /// OSAL that printed it (glmark2's "glmark2-mem:" line, one string per
    /// OSAL). The C files are not compiled on the host; this reads them.
    #[test]
    fn each_zephyr_osal_has_its_own_mem_line() {
        let osals = [
            ("zephyr_v3d.c", include_str!("../../osal/zephyr_v3d.c"), "osal(v3d) mem:"),
            ("zephyr.c", include_str!("../../osal/zephyr.c"), "osal(zephyr) mem:"),
            ("zephyr_gc.c", include_str!("../../osal/zephyr_gc.c"), "osal(gc) mem:"),
        ];
        for (name, src, prefix) in osals {
            assert_eq!(src.matches("\nvoid osal_mem_line(char *buf, size_t n)\n").count(), 1, "{name} defines it once");
            let body = &src[src.find("void osal_mem_line(").unwrap()..];
            let body = &body[..body.find("\n}\n").expect("the function's end")];
            assert!(body.contains(&format!("\"{prefix} ")), "{name}: its line starts {prefix:?}");
            for (other, _, p) in osals.iter().filter(|o| o.0 != name) {
                assert!(!body.contains(p), "{name} uses {other}'s prefix {p:?}");
            }
        }
        let header = include_str!("../../osal/osal_internal.h");
        assert!(header.contains("void osal_mem_line(char *buf, size_t n);"));
    }

    /// The close record's line counts glog_once!'s causes and repeats: a
    /// site logs its first line and counts the rest, and the line says how
    /// many there were.
    #[test]
    fn the_close_line_counts_glog_once_causes_and_repeats() {
        let (c0, r0) = super::log_repeats();
        for _ in 0..5 {
            crate::glog_once!("a test line nothing else logs");
        }
        let (c, r) = super::log_repeats();
        /* other tests run in parallel and may add their own; every test rig
        calls new_log_epoch(), so a call of this site between two of ours
        logs again: a repeat becomes a cause. Each of the 5 calls is one or
        the other, the first is always a cause. */
        let (dc, dr) = (c.wrapping_sub(c0), r.wrapping_sub(r0));
        assert!(dc >= 1 && dc.wrapping_add(dr) >= 5, "{c0}/{r0} -> {c}/{r}");
        let mut buf = [0 as core::ffi::c_char; 96];
        // SAFETY: a buffer of the size given.
        unsafe { super::yakogl_log_repeats_report(buf.as_mut_ptr(), buf.len()) };
        let line: String = buf.iter().take_while(|b| **b != 0).map(|b| *b as u8 as char).collect();
        assert!(
            line.starts_with("log: ")
                && line.contains(" causes logged once, ")
                && line.ends_with(" repeats not printed"),
            "{line}"
        );
    }

    /// The clock, the draw stats and their PMU counts: the header's numbers
    /// are these, and every Zephyr OSAL hands the ids to zephyr_timing.c, so the three
    /// answer them alike (a board without the route would report every
    /// draw step as not measured).
    #[test]
    fn every_zephyr_osal_answers_the_clock_and_the_draw_stats_alike() {
        let header = include_str!("../../osal/osal_internal.h");
        for line in [
            format!("#define OSAL_QUERY_CLOCK_NS {}u\n", super::OSAL_QUERY_CLOCK_NS),
            format!("#define OSAL_QUERY_CYCLES {}u\n", super::OSAL_QUERY_CYCLES),
            format!("#define OSAL_QUERY_DRAW_STATS {}u\n", super::OSAL_QUERY_DRAW_STATS),
            format!("#define OSAL_DRAW_STEPS {}u\n", crate::draw_steps::STEPS),
            format!("#define OSAL_QUERY_PMU_READ {}u\n", super::OSAL_QUERY_PMU_READ),
            format!("#define OSAL_QUERY_DRAW_PMU {}u\n", super::OSAL_QUERY_DRAW_PMU),
            format!("#define OSAL_PMU_COUNTERS {}u\n", crate::draw_steps::PMU_COUNTERS),
        ] {
            assert!(header.contains(&line), "osal_internal.h has {line:?}");
        }
        for (name, src) in [
            ("zephyr_v3d.c", include_str!("../../osal/zephyr_v3d.c")),
            ("zephyr.c", include_str!("../../osal/zephyr.c")),
            ("zephyr_gc.c", include_str!("../../osal/zephyr_gc.c")),
        ] {
            let body = &src[src.find("static int z_query(").expect("a query op")..];
            let body = &body[..body.find("\n}\n").expect("the function's end")];
            for id in [
                "OSAL_QUERY_CLOCK_NS",
                "OSAL_QUERY_CYCLES",
                "OSAL_QUERY_DRAW_STATS",
                "OSAL_QUERY_PMU_READ",
                "OSAL_QUERY_DRAW_PMU",
            ] {
                assert!(body.contains(id), "{name}'s z_query names {id}");
            }
            assert_eq!(body.matches("osal_zephyr_timing_query(what, out, out_sz)").count(), 1, "{name}");
        }
        /* the OSALs that read no PMU route the clock and its counter */
        for (name, src) in [
            ("zephyr_v3d71.c", include_str!("../../osal/zephyr_v3d71.c")),
            ("zephyr_mali.c", include_str!("../../osal/zephyr_mali.c")),
            ("zephyr_mali_jm.c", include_str!("../../osal/zephyr_mali_jm.c")),
        ] {
            let body = &src[src.find("static int z_query(").expect("a query op")..];
            let body = &body[..body.find("\n}\n").expect("the function's end")];
            for id in ["OSAL_QUERY_CLOCK_NS", "OSAL_QUERY_CYCLES", "OSAL_QUERY_DRAW_STATS"] {
                assert!(body.contains(id), "{name}'s z_query names {id}");
            }
        }
    }
}
