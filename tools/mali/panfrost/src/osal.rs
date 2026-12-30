// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `OsalOps` table of the job-manager development OSAL
//! (docs/notes/mali-arch7-backend.md, section 4): YakoGL's GL core and its
//! `gpu-mali` back end (src/mali/backend.rs, the arch-7 builder
//! src/mali/jm/) reach a job-manager Mali (the Mali-G31 of the Orange Pi
//! Zero 2W) through panfrost with it, as `yakogl_mali_panthor::osal` does
//! the Mali-G610 through panthor.
//!
//! The library is linked as a crate (no `osal-*` feature, so `g_osal`
//! starts null) and [`install`] points `g_osal` at [`OPS`]; the C OSALs of
//! src/osal/ are not built.
//!
//! What each op does, on the objects `init` makes once (the device and the
//! tiler heap):
//!
//! | op | panfrost |
//! | --- | --- |
//! | `gpu_alloc` | a BO (CREATE_BO, then MMAP_BO), at the address the kernel chose; `OSAL_MEM_GPU_EXEC` without NOEXEC, else NOEXEC (`to_panfrost_bo_flags`, Mesa 26.2.1 src/panfrost/lib/kmod/panfrost_kmod.c:291-313) |
//! | `gpu_alloc` (`phys`) | the BO's own GPU address: a development OSAL has no physical addresses, so the address the OSAL's own buffers go by is this identity, as the panthor OSAL's. Only this OSAL gives it meaning, and only `map_phys` reads it |
//! | `map_phys` | a window onto pool memory the caller owns (a gles_native_window's `phys`, which a caller takes from its own `gpu_alloc`): the live BO that holds `[phys, phys + size)`, at `phys` itself and the BO's CPU mapping plus the offset. panfrost gives a buffer one GPU address per open file and no second mapping (README.md, "Addresses are the kernel's"), so a window is not a mapping of its own, as the panthor OSAL's is: it holds its BO instead, which stays open (and listed in every SUBMIT) until its last window is gone, whatever happens to the caller's free. A `phys` no live BO holds is refused |
//! | `gpu_free` | held until the kick being recorded has completed (the OSAL contract, include/gles_osal.h), then unmapped and closed; a BO a window still holds stays until that window is freed |
//! | `submit` | an [`OsalMaliJobKick`]: SUBMIT of the vertex/tiler chain, then SUBMIT of the fragment job with `PANFROST_JD_REQ_FS`, both while this OSAL's lock is held, each listing every live buffer and the heap (`GENX(jm_submit_batch)` and `jm_submit_jc`, src/gallium/drivers/panfrost/pan_jm.c:66-230); the fence is a counter |
//! | `wait` | the last chain's syncobj |
//! | `completed` | the highest fence whose syncobj and every earlier one signalled (a zero-timeout wait) |
//! | `query` | `OSAL_QUERY_MALI_GPU` and `OSAL_QUERY_MALI_THREADS` from GET_PARAM (with Mesa's arch-7 thread count when the kernel gives none, panfrost_kmod.c:98-174), `OSAL_QUERY_MALI_JM_HEAP` the heap |
//! | `cache_flush` / `cache_invd` | a fence: the mapping is write-combined and the kernel cleans the GPU caches around each job |
//! | `log` | a line on stdout, "yakogl: ..." |
//!
//! The two chains: Mesa leaves the fragment chain's order after the
//! vertex/tiler chain to the buffers' implicit fences (both list the target
//! and the heap); here the fragment SUBMIT also waits on the first chain's
//! syncobj, which states it (as `pf_tri` does).
//!
//! `init` also lends the in-process compiler its scratch and keep regions
//! (the library's default sizes), as a Zephyr OSAL does at boot.
//!
//! Single-threaded, as the library's contract is: the state lives behind a
//! mutex only so that a second thread is caught, not served; the mutex is
//! also the submit lock Mesa takes around a batch's two chains.

use crate::dev::{Bo, BoKind, Device, Error, GpuAddr, Submit, Syncobj, Waited};
use crate::uapi::{
    DRM_PANFROST_PARAM_CORE_FEATURES, DRM_PANFROST_PARAM_MAX_THREADS, DRM_PANFROST_PARAM_SHADER_PRESENT,
    DRM_PANFROST_PARAM_THREAD_TLS_ALLOC, DRM_PANFROST_PARAM_TILER_FEATURES, PANFROST_JD_REQ_FS,
};
use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::sync::atomic::{fence, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use yakogl::osal::mali::{
    OsalMaliGpu, OsalMaliJmHeap, OsalMaliJobKick, OsalMaliThreads, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_JM_HEAP,
    OSAL_QUERY_MALI_THREADS,
};
use yakogl::osal::{OsalGpuMem, OsalOps, OSAL_MEM_GPU_EXEC};

/// Mesa's tiler heap: 128 MiB, grown by the kernel on the tiler's faults
/// (`panfrost_bo_create(dev, 128 * 1024 * 1024, PAN_BO_INVISIBLE |
/// PAN_BO_GROWABLE, "Tiler heap")`, src/gallium/drivers/panfrost/
/// pan_device.c:101-102).
pub const HEAP_BYTES: u32 = 128 << 20;

/// The compiler's scratch region both of this tool's OSALs lend (this one
/// and `mock_g31.rs`, so that the mock refuses what the board refuses): the
/// tool's own choice. The arch-7 link holds both stages' NIR at once, as
/// Mesa's link does (docs/notes/mali-arch7-backend.md section 5), and the
/// library's default is sized for one stage at a time.
pub const SCRATCH_BYTES: usize = 16 * 1024 * 1024;

/// The threads a core of an arch-7 GPU when panfrost gives no
/// `MAX_THREADS` (Mesa 26.2.1 panfrost_kmod.c:119-122).
pub const ARCH7_MAX_THREADS: u32 = 768;

/// The facts the OSAL answers from, read once at `init`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Props {
    /// GET_PARAM GPU_PROD_ID << 16 | GPU_REVISION (Mesa's `gpu_id`,
    /// panfrost_kmod.c:186-188).
    pub gpu_id: u64,
    pub tiler_features: u64,
    pub core_features: u64,
    pub shader_present: u64,
    /// GET_PARAM MAX_THREADS, 0 when the kernel gives none.
    pub max_threads: u64,
    pub tls_alloc: u64,
}

impl Props {
    /// `OSAL_QUERY_MALI_GPU`'s answer: the GPU_ID register's 32 bits, no
    /// command-stream registers (a job-manager GPU).
    pub fn gpu(&self) -> OsalMaliGpu {
        OsalMaliGpu {
            gpu_id: self.gpu_id as u32,
            tiler_features: self.tiler_features as u32,
            cs_reg_count: 0,
            unpreserved_cs_reg_count: 0,
            core_features: self.core_features as u32,
        }
    }

    /// `OSAL_QUERY_MALI_THREADS`'s answer: Mesa's `max_threads_per_core`
    /// with its per-arch default (panfrost_kmod.c:104-130, arch 7: 768)
    /// and `max_tls_instance_per_core` as the kernel gives it (0: none,
    /// the library then takes the threads a core, `pan_query_thread_tls_alloc`).
    pub fn threads(&self) -> OsalMaliThreads {
        /* `pan_arch` of an id from arch 6 on: its arch major, bits 31:28
         * (src/panfrost/model/pan_model.h:25, :101-118) */
        let arch = (self.gpu_id >> 28) & 0xf;
        let max_threads = match (self.max_threads, arch) {
            (0, 7) => ARCH7_MAX_THREADS,
            (n, _) => n as u32,
        };
        OsalMaliThreads { max_threads, tls_alloc: self.tls_alloc as u32, shader_present: self.shader_present }
    }
}

/// One kick's fences: the vertex/tiler chain's syncobj (when it had one)
/// and the last chain's, which is the kick's.
struct Fence {
    _vtc: Option<Syncobj<'static>>,
    done: Syncobj<'static>,
    /// The first job of each chain, read back when the kick has completed
    /// ([`job_faults`]).
    heads: Vec<u64>,
}

struct State {
    dev: &'static Device,
    props: Props,
    heap: Bo<'static>,
    bos: BTreeMap<usize, Bo<'static>>,
    /// Buffers freed while a kick that may read them has not completed.
    pending: Vec<(Bo<'static>, i64)>,
    /// The `map_phys` windows, by their own ids (from `next_bo`): the id of
    /// the BO each holds.
    windows: BTreeMap<usize, usize>,
    /// BOs freed by their owner while a window still holds them, by their
    /// ids: listed in every SUBMIT, until their last window is freed.
    windowed: BTreeMap<usize, Bo<'static>>,
    next_bo: usize,
    fences: BTreeMap<i64, Fence>,
    submitted: i64,
    completed: i64,
    /// What the completed kicks' Job Headers said ([`JobHealth`]).
    health: JobHealth,
}

/// The Job Headers of the completed kicks, read back ([`job_faults`]):
/// panfrost signals a kick's syncobj when its jobs are over, however they
/// ended, and says why in the kernel log only.
///
/// - A **faulted** job: its header holds a fault, an exception status past
///   0x3f, the kernel's own rule (`panfrost_exception_is_fault`, Linux
///   v6.18 drivers/gpu/drm/panfrost/panfrost_device.h:319-322, the codes at
///   :247-257): a page fault, an invalid descriptor, ..., the kernel's `js
///   fault` line. Every job of a kick that has one counts here (a later job
///   of its chain is not reached).
/// - A **stopped** job: a kick with no fault and a job whose header is not
///   DONE (0x01) but one of the kernel's non-fault statuses (0x00 never
///   written, 0x02 INTERRUPTED, 0x03 STOPPED, 0x04 TERMINATED, 0x08
///   ACTIVE): the job did not end. Under panfrost that is the job its
///   scheduler stopped at the job timeout (panfrost_job.c:25
///   `JOB_TIMEOUT_MS` 500, the scheduler's `.timeout` at :843;
///   `panfrost_job_timedout`, :746-790, logs `gpu sched timeout` with the
///   slot's JS_STATUS, 0x8 ACTIVE for a job still running, and
///   `panfrost_reset` soft-stops the slots, resets the GPU and cancels the
///   job, :636-744): a job that ran too long, not a fault.
/// - `last_done`: the last completed kick whose every job read DONE, and
///   `first_bad`: the first kick with a faulted or stopped job since
///   [`mark`]; a DONE kick after it is the GPU working again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JobHealth {
    pub faulted: u32,
    pub stopped: u32,
    /// The first faulted or stopped job, described.
    pub first: Option<String>,
    pub last_done: i64,
    pub first_bad: Option<i64>,
}

impl JobHealth {
    /// Faulted and stopped jobs together (`pf_gltest`'s `job_faults`).
    pub fn bad(&self) -> u32 {
        self.faulted + self.stopped
    }

    /// Whether the GPU completed a kick whose jobs all read DONE after the
    /// first bad one since [`mark`] (true when there was none).
    pub fn recovered(&self) -> bool {
        self.first_bad.is_none_or(|b| self.last_done > b)
    }
}

/// `State` holds raw CPU mappings; it is only ever touched under the mutex
/// by the one thread the library allows.
struct Cell(Option<State>);
// SAFETY: see above; the mutex serialises every access.
unsafe impl Send for Cell {}

static STATE: Mutex<Cell> = Mutex::new(Cell(None));

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    g.0.as_mut().map(f)
}

const EIO: i32 = libc::EIO;
const EINVAL: i32 = libc::EINVAL;
const ENODEV: i32 = libc::ENODEV;
const ENOTSUP: i32 = libc::ENOTSUP;

fn say(what: &str, e: &Error) {
    println!("yakogl-mali-panfrost: {what}: {e}");
}

fn props(dev: &Device) -> Result<Props, Error> {
    let p = |n| dev.param(n).map(|v| v.unwrap_or(0));
    Ok(Props {
        gpu_id: dev.gpu_id()?,
        tiler_features: p(DRM_PANFROST_PARAM_TILER_FEATURES)?,
        core_features: p(DRM_PANFROST_PARAM_CORE_FEATURES)?,
        shader_present: p(DRM_PANFROST_PARAM_SHADER_PRESENT)?,
        max_threads: p(DRM_PANFROST_PARAM_MAX_THREADS)?,
        tls_alloc: p(DRM_PANFROST_PARAM_THREAD_TLS_ALLOC)?,
    })
}

unsafe extern "C" fn o_init(_arg: *mut c_void) -> i32 {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if g.0.is_some() {
        return 0;
    }
    let path = crate::dev::default_path();
    let made = (|| -> Result<State, Error> {
        let dev: &'static Device = Box::leak(Box::new(Device::open(&path)?));
        let props = props(dev)?;
        let heap = dev.bo("tiler heap", HEAP_BYTES, BoKind::Heap)?;
        Ok(State {
            dev,
            props,
            heap,
            bos: BTreeMap::new(),
            pending: Vec::new(),
            windows: BTreeMap::new(),
            windowed: BTreeMap::new(),
            next_bo: 1,
            fences: BTreeMap::new(),
            submitted: 0,
            completed: 0,
            health: JobHealth::default(),
        })
    })();
    /* the in-process compiler's two regions, lent once as a Zephyr OSAL
     * lends its statics at boot; the keep region is the library's default
     * size */
    let made = made.and_then(|s| {
        use yakogl::shaderc::online::store;
        let scratch: &'static mut [u8] = Box::leak(vec![0u8; SCRATCH_BYTES].into_boxed_slice());
        let keep: &'static mut [u64] = Box::leak(vec![0u64; store::KEEP_BYTES / 8].into_boxed_slice());
        // SAFETY: both are leaked, so they outlive every compile, and only
        // the compiler touches them.
        let (rs, rk) = unsafe {
            (
                store::shc_online_lend_scratch(scratch.as_mut_ptr(), scratch.len()),
                store::shc_online_lend_keep(keep.as_mut_ptr().cast(), store::KEEP_BYTES),
            )
        };
        if rs != 0 || rk != 0 {
            return Err(Error::Refused(format!("the compiler refused its regions (scratch {rs}, keep {rk})")));
        }
        Ok(s)
    });
    match made {
        Ok(s) => {
            let t = s.props.threads();
            println!(
                "yakogl-mali-panfrost: {} {} {}.{}.{}, gpu_id {:#010x}, tiler_features {:#x}, core_features {:#x}, shader_present {:#x}, max_threads {}, tls_alloc {}; tiler heap {:#x} of {:#x}",
                path,
                s.dev.driver.name,
                s.dev.driver.major,
                s.dev.driver.minor,
                s.dev.driver.patch,
                s.props.gpu_id,
                s.props.tiler_features,
                s.props.core_features,
                s.props.shader_present,
                t.max_threads,
                t.tls_alloc,
                s.heap.gpu().get(),
                s.heap.size
            );
            g.0 = Some(s);
            0
        }
        Err(e) => {
            say("init", &e);
            -ENODEV
        }
    }
}

unsafe extern "C" fn o_alloc(_heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if out.is_null() || size == 0 {
        return -EINVAL;
    }
    let Ok(size32) = u32::try_from(size) else { return -libc::ENOMEM };
    let kind = if flags & OSAL_MEM_GPU_EXEC != 0 { BoKind::Code } else { BoKind::Data };
    let r = with(|s| {
        let bo = s.dev.bo(if kind == BoKind::Code { "osal code" } else { "osal data" }, size32, kind)?;
        let id = s.next_bo;
        s.next_bo += 1;
        let m = OsalGpuMem {
            cpu: bo.cpu_ptr().cast(),
            gpu: bo.gpu().get(),
            /* a development OSAL has no physical addresses: the GPU address
             * is the buffer's identity, as the panthor OSAL's */
            phys: bo.gpu().get(),
            size: bo.size as usize,
            impl_: id as *mut c_void,
        };
        s.bos.insert(id, bo);
        Ok::<_, Error>(m)
    });
    match r {
        Some(Ok(m)) => {
            // SAFETY: the caller's out-parameter.
            unsafe { *out = m };
            0
        }
        Some(Err(e)) => {
            say(&format!("gpu_alloc of {size} bytes"), &e);
            -libc::ENOMEM
        }
        None => -ENODEV,
    }
}

unsafe extern "C" fn o_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let Some(m) = (unsafe { mem.as_mut() }) else { return -EINVAL };
    if m.impl_.is_null() {
        return 0;
    }
    let id = m.impl_ as usize;
    /* held until the kick being recorded now (the newest that may read it)
     * has completed, as the panthor OSAL holds it */
    let freed = with(|s| {
        if let Some(owner) = s.windows.remove(&id) {
            /* a window: its BO goes once its owner freed it and no other
             * window holds it, held as a freed BO is */
            if !s.windows.values().any(|&o| o == owner) {
                if let Some(bo) = s.windowed.remove(&owner) {
                    s.pending.push((bo, s.submitted + 1));
                }
            }
            drain_pending(s);
            return Some(());
        }
        s.bos.remove(&id).map(|bo| {
            if s.windows.values().any(|&o| o == id) {
                s.windowed.insert(id, bo);
            } else {
                s.pending.push((bo, s.submitted + 1));
            }
            drain_pending(s);
        })
    });
    *m = OsalGpuMem::ZERO;
    match freed {
        Some(Some(())) => 0,
        _ => -EINVAL,
    }
}

/// The part of a buffer at `[gpu, gpu + len)` that holds `[phys, phys +
/// size)`: `phys`'s offset in it. None when the buffer does not hold the
/// whole range.
pub fn window_in(gpu: u64, len: u64, phys: u64, size: u64) -> Option<u64> {
    let end = phys.checked_add(size)?;
    (size != 0 && phys >= gpu && end <= gpu.checked_add(len)?).then(|| phys - gpu)
}

unsafe extern "C" fn o_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if out.is_null() || size == 0 {
        return -EINVAL;
    }
    let r = with(|s| {
        /* `phys` is a `gpu_alloc`'s own GPU address (the module's table) */
        let Some((&owner, at, cpu)) = s
            .bos
            .iter()
            .find_map(|(id, b)| Some((id, window_in(b.gpu().get(), b.size, phys, size as u64)?, b.cpu_ptr())))
        else {
            return Err(Error::Refused(format!(
                "no live buffer holds [{phys:#x}, +{size:#x}) (a phys here is a gpu_alloc's own address)"
            )));
        };
        let id = s.next_bo;
        s.next_bo += 1;
        s.windows.insert(id, owner);
        Ok(OsalGpuMem {
            // SAFETY: `at` is inside the BO's mapping (window_in).
            cpu: unsafe { cpu.add(at as usize) }.cast(),
            gpu: phys,
            phys,
            size,
            impl_: id as *mut c_void,
        })
    });
    match r {
        Some(Ok(m)) => {
            // SAFETY: the caller's out-parameter.
            unsafe { *out = m };
            0
        }
        Some(Err(e)) => {
            say(&format!("map_phys of [{phys:#x}, +{size:#x})"), &e);
            -EINVAL
        }
        None => -ENODEV,
    }
}

/// The highest fence whose kick and every earlier one completed.
fn completed_now(s: &mut State) -> i64 {
    loop {
        let Some((&id, f)) = s.fences.iter().next() else {
            s.completed = s.submitted;
            break;
        };
        match f.done.wait(Duration::ZERO) {
            Ok(Waited::Done(_)) => {
                if let Some(f) = s.fences.remove(&id) {
                    job_faults(s, id, &f.heads);
                }
            }
            _ => {
                s.completed = id - 1;
                break;
            }
        }
    }
    s.completed
}

/// The job chains of completed kick `id` from `heads`, header by header
/// (each job's `next`), into [`JobHealth`]: as Mesa's `PAN_MESA_DEBUG=sync`
/// reads a kick back (pan_jm.c:179, `pandecode_abort_on_fault`,
/// src/panfrost/genxml/decode_jm.c:677), and a header the GPU never wrote
/// told from one it wrote a fault into. A job whose header lies in no live
/// or held buffer ends the walk.
fn job_faults(s: &mut State, id: i64, heads: &[u64]) {
    let mut jobs = Vec::new();
    for &head in heads {
        let mut at = head;
        for _ in 0..4096 {
            let inside = |b: &&Bo<'static>| at >= b.gpu().get() && at - b.gpu().get() + 32 <= b.size;
            let Some(b) =
                s.bos.values().chain(s.windowed.values()).chain(s.pending.iter().map(|(b, _)| b)).find(inside)
            else {
                break;
            };
            /* a word a load, and the five that are read: the memory is
             * uncached, and a frame has a job a draw */
            let Ok(h) = b.words(at - b.gpu().get(), [0, 2, 3, 6, 7]) else { break };
            jobs.push((at, h[0], u64::from(h[1]) | u64::from(h[2]) << 32));
            let next = u64::from(h[3]) | u64::from(h[4]) << 32;
            if next == 0 {
                break;
            }
            at = next;
        }
    }
    read_back(&mut s.health, id, &jobs);
}

/// [`JobHealth`] after completed kick `id` whose jobs' headers read
/// `jobs`: (address, exception status, fault pointer).
pub fn read_back(h: &mut JobHealth, id: i64, jobs: &[(u64, u32, u64)]) {
    const DONE: u32 = 0x01;
    /* DRM_PANFROST_EXCEPTION_MAX_NON_FAULT */
    const MAX_NON_FAULT: u32 = 0x3f;
    let faulted = jobs.iter().any(|&(_, st, _)| st > MAX_NON_FAULT);
    let bad: Vec<_> = jobs.iter().filter(|&&(_, st, _)| st != DONE).collect();
    let Some(&&(at, status, pointer)) = bad.first() else {
        h.last_done = h.last_done.max(id);
        return;
    };
    if faulted {
        h.faulted += bad.len() as u32;
    } else {
        h.stopped += bad.len() as u32;
    }
    h.first_bad.get_or_insert(id);
    h.first.get_or_insert_with(|| {
        let how = if faulted { "" } else { " (not a fault: the job did not end; panfrost's job timeout)" };
        format!("kick {id}: job at {at:#x} exception status {status:#x}{how}, fault pointer {pointer:#x}")
    });
}

/// Give back every held buffer whose fence has completed.
fn drain_pending(s: &mut State) {
    let done = completed_now(s);
    s.pending.retain(|(_, f)| *f > done);
}

unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {
    fence(Ordering::SeqCst);
}

/// The two SUBMITs of a kick, in order (`GENX(jm_submit_batch)`): the
/// vertex/tiler chain with requirements 0, then the fragment job with
/// `PANFROST_JD_REQ_FS`, waiting on the first. `None` for a chain the kick
/// has none of. The list is (first job, requirements, waits on the
/// previous chain).
pub fn chains(k: &OsalMaliJobKick) -> Vec<(u64, u32, bool)> {
    let mut v = Vec::new();
    if k.vertex_tiler != 0 {
        v.push((k.vertex_tiler, 0, false));
    }
    if k.fragment != 0 {
        v.push((k.fragment, PANFROST_JD_REQ_FS, k.vertex_tiler != 0));
    }
    v
}

/// The address `gpu` as a [`GpuAddr`] of the live buffer that holds it.
fn addr_in(s: &State, gpu: u64) -> Option<GpuAddr> {
    s.bos
        .values()
        .find_map(|b| (gpu >= b.gpu().get() && gpu - b.gpu().get() < b.size).then(|| b.at(gpu - b.gpu().get()).ok())?)
}

unsafe extern "C" fn o_submit(kick: *const c_void, len: usize) -> i64 {
    if kick.is_null() || len != core::mem::size_of::<OsalMaliJobKick>() {
        return -i64::from(EINVAL);
    }
    // SAFETY: the backend's OsalMaliJobKick of the size checked.
    let k = unsafe { *kick.cast::<OsalMaliJobKick>() };
    let jobs = chains(&k);
    if jobs.is_empty() {
        return -i64::from(EINVAL);
    }
    fence(Ordering::SeqCst);
    let r = with(|s| {
        /* every live buffer (Mesa lists the batch's), the ones held for
         * this kick and the heap (`jm_submit_jc`, pan_jm.c:107-147) */
        let mut list: Vec<&Bo<'static>> = s.bos.values().chain(s.windowed.values()).collect();
        list.extend(s.pending.iter().map(|(b, _)| b));
        list.push(&s.heap);
        /* `PF_KICK_DUMP`: the kick's frame as the GPU is given it */
        if crate::kick_dump::wanted(s.submitted + 1) {
            let mut mem = crate::jm_walk::Memory::new();
            for b in list.iter().filter(|b| !b.cpu_ptr().is_null()) {
                // SAFETY: a live buffer's whole CPU mapping.
                let bytes = unsafe { std::slice::from_raw_parts(b.cpu_ptr(), b.size as usize) };
                mem.add(b.gpu().get(), bytes.to_vec());
            }
            crate::kick_dump::print(s.submitted + 1, &k, &mem);
        }
        let mut prev: Option<Syncobj<'static>> = None;
        let mut vtc = None;
        for (jc, req, after) in jobs {
            let jc = addr_in(s, jc).ok_or_else(|| Error::Refused(format!("job {jc:#x} is in no live buffer")))?;
            let done = s.dev.syncobj()?;
            let ins: Vec<&Syncobj<'static>> = if after { prev.iter().collect() } else { Vec::new() };
            s.dev.submit(&Submit { jc, bos: &list, requirements: req, in_syncs: &ins, out_sync: Some(&done) })?;
            if let Some(p) = prev.replace(done) {
                vtc = Some(p);
            }
        }
        let done = prev.ok_or_else(|| Error::Refused("no chain".into()))?;
        s.submitted += 1;
        let heads = chains(&k).iter().map(|c| c.0).collect();
        s.fences.insert(s.submitted, Fence { _vtc: vtc, done, heads });
        Ok::<_, Error>(s.submitted)
    });
    match r {
        Some(Ok(id)) => id,
        Some(Err(e)) => {
            say(&format!("submit of vertex/tiler {:#x}, fragment {:#x}", k.vertex_tiler, k.fragment), &e);
            -i64::from(EIO)
        }
        None => -i64::from(ENODEV),
    }
}

unsafe extern "C" fn o_wait(id: i64, timeout_us: i64) -> i32 {
    let r = with(|s| {
        let Some(f) = s.fences.get(&id) else {
            /* waited for already, or never submitted */
            return Ok(if id <= s.submitted { 0 } else { -EINVAL });
        };
        let t = Duration::from_micros(timeout_us.max(0) as u64);
        match f.done.wait(t)? {
            Waited::Done(_) => {
                if let Some(f) = s.fences.remove(&id) {
                    job_faults(s, id, &f.heads);
                }
                drain_pending(s);
                Ok(0)
            }
            Waited::TimedOut => Ok(1),
        }
    });
    fence(Ordering::SeqCst);
    match r {
        Some(Ok(rc)) => rc,
        Some(Err(e)) => {
            say(&format!("wait for fence {id}"), &e);
            with(|s| s.fences.remove(&id));
            -EIO
        }
        None => -ENODEV,
    }
}

unsafe extern "C" fn o_completed() -> i64 {
    with(|s| {
        drain_pending(s);
        s.completed
    })
    .unwrap_or(0)
}

unsafe extern "C" fn o_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    if out.is_null() {
        return -EINVAL;
    }
    let r = with(|s| match what {
        OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => {
            // SAFETY: an out-parameter of this size.
            unsafe { *out.cast::<OsalMaliGpu>() = s.props.gpu() };
            0
        }
        OSAL_QUERY_MALI_JM_HEAP if sz == core::mem::size_of::<OsalMaliJmHeap>() => {
            let h = OsalMaliJmHeap { gpu: s.heap.gpu().get(), size: s.heap.size };
            // SAFETY: as above.
            unsafe { *out.cast::<OsalMaliJmHeap>() = h };
            0
        }
        OSAL_QUERY_MALI_THREADS if sz == core::mem::size_of::<OsalMaliThreads>() => {
            // SAFETY: as above.
            unsafe { *out.cast::<OsalMaliThreads>() = s.props.threads() };
            0
        }
        _ => -ENOTSUP,
    });
    r.unwrap_or(-ENODEV)
}

/// The log hook: the two arguments `osal::log_str` passes (`"%s"`, line).
extern "C" fn o_log(_fmt: *const c_char, line: *const c_char) {
    if line.is_null() {
        return;
    }
    // SAFETY: osal::log_str passes a NUL-terminated line.
    println!("yakogl: {}", unsafe { std::ffi::CStr::from_ptr(line) }.to_string_lossy());
}

/* `log` is a C variadic function, which stable Rust cannot define: the hook
 * is a one-instruction trampoline declared to Rust as the variadic foreign
 * function it is, which tail-jumps to o_log with the argument registers
 * untouched, as tools/mali/panthor/src/osal.rs does (AAPCS64 and x86-64
 * System V pass the leading pointer arguments of a variadic call as a
 * non-variadic one). */
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
core::arch::global_asm!(
    ".pushsection .text.yakogl_panfrost_log,\"ax\",%progbits",
    ".globl yakogl_panfrost_log",
    ".hidden yakogl_panfrost_log",
    ".type yakogl_panfrost_log,%function",
    "yakogl_panfrost_log:",
    "b {log}",
    ".size yakogl_panfrost_log, . - yakogl_panfrost_log",
    ".popsection",
    log = sym o_log,
);
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
core::arch::global_asm!(
    ".pushsection .text.yakogl_panfrost_log,\"ax\",@progbits",
    ".globl yakogl_panfrost_log",
    ".hidden yakogl_panfrost_log",
    ".type yakogl_panfrost_log,@function",
    "yakogl_panfrost_log:",
    "jmp {log}",
    ".size yakogl_panfrost_log, . - yakogl_panfrost_log",
    ".popsection",
    log = sym o_log,
);

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
extern "C" {
    fn yakogl_panfrost_log(fmt: *const c_char, ...);
}

/// The log hook (the mock OSAL's too, src/mock_g31.rs).
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
pub(crate) const LOG: Option<unsafe extern "C" fn(*const c_char, ...)> = Some(yakogl_panfrost_log);
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
pub(crate) const LOG: Option<unsafe extern "C" fn(*const c_char, ...)> = None;

/// The table.
pub static OPS: OsalOps = OsalOps {
    init: Some(o_init),
    shutdown: None,
    gpu_alloc: Some(o_alloc),
    gpu_free: Some(o_free),
    mmu_map: None,
    map_phys: Some(o_map_phys),
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(o_cache),
    cache_invd: Some(o_cache),
    submit: Some(o_submit),
    wait: Some(o_wait),
    completed: Some(o_completed),
    reg_read: None,
    reg_write: None,
    query: Some(o_query),
    log: LOG,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// Point the library's `g_osal` at [`OPS`] (before the first EGL or GL
/// call).
pub fn install() {
    // SAFETY: OPS is a static that outlives every use.
    unsafe { yakogl::osal::osal_set_ops(&OPS) };
}

/// What the completed kicks' Job Headers said so far ([`JobHealth`]);
/// None before `init`.
pub fn faults() -> Option<JobHealth> {
    with(|s| {
        drain_pending(s);
        s.health.clone()
    })
}

/// Forget the first bad kick, so that [`JobHealth::first_bad`] names the
/// first one after this call (a `pf_deqp` case's start).
pub fn mark() {
    with(|s| s.health.first_bad = None);
}

/// The OSAL's counts so far: (submits, fences still unwaited, live BOs,
/// BOs held for a kick); None before `init`.
pub fn counts() -> Option<(i64, usize, usize, usize)> {
    with(|s| {
        drain_pending(s);
        (s.submitted, s.fences.len(), s.bos.len(), s.pending.len())
    })
}

#[cfg(test)]
mod tests {
    use super::{chains, read_back, window_in, JobHealth, Props, ARCH7_MAX_THREADS};
    use crate::uapi::PANFROST_JD_REQ_FS;
    use yakogl::osal::mali::{OsalMaliJobKick, OsalMaliThreads};

    /// A header the GPU wrote a fault into is a faulted job; a kick whose
    /// bad jobs hold no fault (not DONE, a status the kernel calls no fault) has
    /// stopped jobs, the kernel's job timeout; a later kick that is all
    /// DONE is the GPU working again.
    #[test]
    fn job_headers_tell_a_fault_from_a_job_the_kernel_stopped() {
        let mut h = JobHealth::default();
        read_back(&mut h, 1, &[(0x100, 0x01, 0), (0x200, 0x01, 0)]);
        assert_eq!((h.bad(), h.last_done, h.first_bad), (0, 1, None));
        assert!(h.recovered());
        /* a fragment job still ACTIVE when the kernel's timeout fired */
        read_back(&mut h, 2, &[(0x300, 0x01, 0), (0x400, 0x00, 0)]);
        assert_eq!((h.faulted, h.stopped, h.first_bad), (0, 1, Some(2)));
        assert!(!h.recovered());
        assert!(h.first.as_deref().unwrap().contains("not a fault"), "{:?}", h.first);
        read_back(&mut h, 3, &[(0x500, 0x01, 0)]);
        assert!(h.recovered());
        /* a page fault: its job and the one after it not reached */
        read_back(&mut h, 4, &[(0x600, 0xc1, 0xdead), (0x700, 0x00, 0)]);
        assert_eq!((h.faulted, h.stopped, h.last_done, h.first_bad), (2, 1, 3, Some(2)));
        /* kick 3 finished after the first bad one: the GPU ran since */
        assert!(h.recovered());
        /* from a mark (a pf_deqp case's start) on, kick 5 is the first */
        h.first_bad = None;
        read_back(&mut h, 5, &[(0x800, 0x00, 0)]);
        assert_eq!(h.first_bad, Some(5));
        assert!(!h.recovered());
        assert_eq!(
            h.first.as_deref(),
            Some("kick 2: job at 0x400 exception status 0x0 (not a fault: the job did not end; panfrost's job timeout), fault pointer 0x0")
        );
        /* a soft-stopped job (STOPPED) is not a fault either */
        let mut h = JobHealth::default();
        read_back(&mut h, 1, &[(0x100, 0x03, 0)]);
        assert_eq!((h.faulted, h.stopped), (0, 1));
    }

    /// A frame's kick is two SUBMITs in Mesa's order: the vertex/tiler
    /// chain (requirements 0), then the fragment job on the fragment slot,
    /// after the first; a kick of one chain is one SUBMIT.
    #[test]
    fn a_kick_is_the_vertex_tiler_chain_then_the_fragment_job() {
        let k = OsalMaliJobKick { vertex_tiler: 0x1000, fragment: 0x2000 };
        assert_eq!(chains(&k), [(0x1000, 0, false), (0x2000, PANFROST_JD_REQ_FS, true)]);
        assert_eq!(
            chains(&OsalMaliJobKick { vertex_tiler: 0, fragment: 0x2000 }),
            [(0x2000, PANFROST_JD_REQ_FS, false)]
        );
        assert_eq!(chains(&OsalMaliJobKick { vertex_tiler: 0x1000, fragment: 0 }), [(0x1000, 0, false)]);
        assert!(chains(&OsalMaliJobKick::default()).is_empty());
    }

    /// A window is the part of the buffer that holds the whole range, at
    /// the range's own offset; a range that leaves the buffer is in none.
    #[test]
    fn a_window_is_the_range_inside_the_buffer_that_holds_it() {
        assert_eq!(window_in(0x10_0000, 0x4000, 0x10_0000, 0x4000), Some(0));
        assert_eq!(window_in(0x10_0000, 0x4000, 0x10_1040, 0x100), Some(0x1040));
        assert_eq!(window_in(0x10_0000, 0x4000, 0x10_3f00, 0x101), None);
        assert_eq!(window_in(0x10_0000, 0x4000, 0xf_ff00, 0x200), None);
        assert_eq!(window_in(0x10_0000, 0x4000, 0x10_0000, 0), None);
        assert_eq!(window_in(0x10_0000, 0x4000, u64::MAX, 2), None);
    }

    /// The board's answers (issue #31625's identity read: GPU_PROD_ID
    /// 0x7093, revision 0, TILER_FEATURES 0x209, SHADER_PRESENT 0x1,
    /// MAX_THREADS 512, THREAD_TLS_ALLOC 0): the GPU_ID register's form and
    /// no command-stream registers; with no MAX_THREADS from the kernel,
    /// Mesa's arch-7 default.
    #[test]
    fn the_answers_are_the_registers_with_mesas_defaults() {
        let p = Props {
            gpu_id: 0x7093_0000,
            tiler_features: 0x209,
            shader_present: 1,
            max_threads: 512,
            ..Props::default()
        };
        let g = p.gpu();
        assert_eq!(
            (g.gpu_id, g.tiler_features, g.cs_reg_count, g.unpreserved_cs_reg_count),
            (0x7093_0000, 0x209, 0, 0)
        );
        assert_eq!(p.threads(), OsalMaliThreads { max_threads: 512, tls_alloc: 0, shader_present: 1 });
        let p = Props { max_threads: 0, ..p };
        assert_eq!(p.threads(), OsalMaliThreads { max_threads: ARCH7_MAX_THREADS, tls_alloc: 0, shader_present: 1 });
    }
}
