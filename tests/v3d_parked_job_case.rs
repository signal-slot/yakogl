// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gl_test case 283 `parkedjob` (driver/tools/pvrlab/gl_test.c): each of its
//! frames parks a V3D job and queues a TFU chain behind a running render, and
//! its expected pixels are the ones its own draws make.
//!
//! The case's C is cut out of gl_test.c, built with `cc` and run as it is, its
//! GL calls going to the real GL core, the real in-process compiler and the
//! real V3D 4.2 back end. The job builder is stood in for, and the platform
//! keeps the order of src/osal/zephyr_v3d.c: one job runs, one is parked
//! behind it, the TFU jobs queued behind a job run at its end, before the
//! parked one starts. A job ends only when a wait or a submit needs it to, so
//! a job submitted with no wait since the one before is parked.
//!
//! There is no GPU, so `glReadPixels` answers with a picture worked out here
//! from the vertex data the case drew: its cells and the checkerboard at level
//! 0, the box-filtered chain, and the level and texel each pixel's texture
//! coordinates select. The case must pass on that picture, and fail on the
//! previous frame's chain, on level 0 in place of the chain, on a picture not
//! rendered yet, and with the interrupt's counters at 0.
//!
//! Whether the hardware orders the jobs is the board's to show.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_parked_job_case
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "gpu-v3d",
    feature = "shaderc-online",
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]
/* the fakes and trampolines take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};

use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf, OsalV3dTfu};
use yakogl::v3d::backend::*;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the real layout code, built from driver/src/v3d/v3d_tex.c ------------- */

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `driver/src/v3d/v3d_tex.c` and the Mesa tiling it includes, as a shared
/// object of this test's own, reached through the handle only (RTLD_LOCAL).
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_parked_job_case");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_tex-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args(["driver/src/v3d/v3d_tex.c", "driver/src/v3d/v3d_tiling_mesa.c", "-lm", "-o"])
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "driver/src/v3d/v3d_tex.c builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the layout code loads");
        let _ = std::fs::remove_file(&so);
        h as usize
    }) as *mut c_void
}

fn sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in v3d_tex.c");
    p
}

/// The trampolines: the library's `extern "C"` texture functions
/// (src/v3d/ffi.rs), each handed to the real C.
macro_rules! trampoline {
    ($name:ident ( $($arg:ident : $ty:ty),* ) $(-> $ret:ty)?) => {
        #[no_mangle]
        unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the C function's own signature, as src/v3d/ffi.rs declares it.
            let f: unsafe extern "C" fn($($ty),*) $(-> $ret)? =
                unsafe { std::mem::transmute(sym(stringify!($name))) };
            // SAFETY: the library's call, passed on.
            unsafe { f($($arg),*) }
        }
    };
}

/* The signatures are src/v3d/ffi.rs's, kept as written (see
 * tests/depth_resolve_v3d.rs: rustfmt releases wrap these differently). */
#[rustfmt::skip]
mod trampolines {
    use super::*;

    trampoline!(v3d_tex_layout(width: u32, height: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_layout_msaa(width: u32, height: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_store_level(image: *mut u8, l: *const V3dTexLayout, level: u32, src: *const u8, stride: u32));
    trampoline!(v3d_tex_tfu_pack(l: *const V3dTexLayout, ttype: u32, src: u32, stride: u32, dst: u32,
                                 j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_tfu_pack_mipmap(l: *const V3dTexLayout, ttype: u32, image: u32, j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_layer_stride(l: *const V3dTexLayout) -> u32);
    trampoline!(v3d_tex_layers_size(l: *const V3dTexLayout, layers: u32, out: *mut u32) -> bool);
    trampoline!(v3d_tex_store_box(image: *mut u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                  src: *const u8, stride: u32) -> bool);
    trampoline!(v3d_tex_load_box(image: *const u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                 dst: *mut u8, stride: u32) -> bool);
    trampoline!(v3d_tex_state_from_layout(s: *mut V3dTexState, l: *const V3dTexLayout));
    trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
    trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
    trampoline!(v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool);
}

/* ---- the job builder, stood in for (driver/src/v3d/v3d_job.c) -------------- */

#[no_mangle]
unsafe extern "C" fn v3d_job_begin(
    j: *mut V3dJob,
    t: *const V3dJobTarget,
    bcl: *mut V3dCl,
    rcl: *mut V3dCl,
    ind: *mut V3dCl,
) -> bool {
    // SAFETY: the backend passes its live job, target and lists.
    let (j, t) = unsafe { (&mut *j, *t) };
    *j = V3dJob { bcl, rcl, ind, t, draws: 0, defaults: 0, broken: false, pack: V3dJobPack::ZERO };
    // SAFETY: as above.
    unsafe {
        (*bcl).used = 16;
        (*ind).used = 256;
    }
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job, whose BCL is live.
    unsafe {
        (*j).draws += 1;
        (*(*j).bcl).used += 120;
    }
    V3D_JOB_OK
}

#[no_mangle]
unsafe extern "C" fn v3d_job_end(
    j: *mut V3dJob,
    _c: *const V3dJobClear,
    _tile_list_start: *mut u32,
    _tile_list_end: *mut u32,
) -> bool {
    // SAFETY: the backend passes its live job; its lists are live.
    unsafe {
        (*(*j).bcl).used += 1;
        (*(*j).rcl).used = 200;
    }
    true
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling) {
    // SAFETY: the backend's out-parameter, passed on.
    unsafe { v3d_frame_tiling_bpp(width, height, 1, false, 0, t) }
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling) {
    // SAFETY: the backend's out-parameter, passed on.
    unsafe { v3d_frame_tiling_bpp(width, height, rts, false, 0, t) }
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling) {
    // SAFETY: the backend's out-parameter, passed on.
    unsafe { v3d_frame_tiling_bpp(width, height, rts, msaa, 0, t) }
}

/// The tile-size table of v3d_frame.c (Mesa's v3d_choose_tile_size), as
/// the backend's unit tests fake it.
#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_bpp(
    width: u32,
    height: u32,
    rts: u32,
    msaa: bool,
    max_bpp: u32,
    t: *mut V3dTiling,
) {
    const SIZES: [(u32, u32); 7] = [(64, 64), (64, 32), (32, 32), (32, 16), (16, 16), (16, 8), (8, 8)];
    let idx = match rts {
        0 | 1 => 0,
        2 => 1,
        _ => 2,
    } + if msaa { 2 } else { 0 }
        + max_bpp.min(2) as usize;
    let (tw, th) = SIZES[idx];
    let tiles = V3dTiling {
        tile_w: tw,
        tile_h: th,
        tiles_x: width.div_ceil(tw),
        tiles_y: height.div_ceil(th),
        supertile_w: 1,
        supertile_h: 1,
        frame_w_supertiles: width.div_ceil(tw),
        frame_h_supertiles: height.div_ceil(th),
    };
    // SAFETY: the backend's out-parameter.
    unsafe { *t = tiles };
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_alloc_sizes(t: *const V3dTiling, _draws: u32, _page: u32, ta: *mut u32, ts: *mut u32) {
    // SAFETY: the backend's parameters.
    unsafe {
        let n = (*t).tiles_x * (*t).tiles_y;
        *ta = n * 128 + 8192;
        *ts = n * 256;
    }
}

/* ---- the platform ------------------------------------------------------------ */

/// osal_internal.h's OSAL_QUERY_V3D_TFU_QUEUE and struct osal_v3d_tfu_queue,
/// named here so the test builds against a library without them.
const QUERY_V3D_TFU_QUEUE: u32 = 17;
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct TfuQueue {
    tfu: OsalV3dTfu,
    after: i64,
    fence: i64,
}
const _: () = assert!(size_of::<TfuQueue>() == 56);

/// The answer to OSAL_QUERY_V3D_TFU_MIN_BYTES: the TFU on
/// (CONFIG_YAKOGL_V3D_TFU).
const TFU_MIN_BYTES: u32 = 65536;

/// What the platform saw, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ev {
    /// A job submitted; `parked`: behind a job that runs.
    Submit { fence: usize, parked: bool },
    /// A wait() the GPU had not got to yet.
    Wait(i64),
    /// A TFU job queued behind job `behind` (0: nothing ran, it ran at once).
    TfuQueued { behind: usize },
    /// The case read the window back: a frame's end.
    Read,
}

const GPU_BASE: u64 = 0x0100_0000;

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    next: u64,
    allocs: BTreeMap<u64, Alloc>,
    submitted: usize,
    /// The highest completed fence, the running job and the parked one.
    completed: usize,
    running: Option<usize>,
    parked: Option<usize>,
    /// The fences the queued TFU jobs follow.
    tfu: Vec<usize>,
    /// As the OSAL's interrupt counts them: parked jobs started, queued TFU
    /// jobs run.
    started: u32,
    tfu_ran: u32,
    events: Vec<Ev>,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The running job ends: the TFU jobs queued behind it run, its fence
/// completes, the parked job starts.
fn finish(p: &mut Platform) {
    if let Some(f) = p.running.take() {
        let before = p.tfu.len();
        p.tfu.retain(|&behind| behind != f);
        p.tfu_ran += (before - p.tfu.len()) as u32;
        p.completed = f;
        p.running = p.parked.take();
        p.started += u32::from(p.running.is_some());
    }
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if size == 0 || size > 256 << 20 {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = GPU_BASE + p.next;
        p.next += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    0
}

unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if m.cpu.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        return -22;
    }
    // SAFETY: inside the allocation (checked above).
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (m.cpu as *mut u8).add(off), n) };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// One job runs and one is parked; a third ends the running one first
/// (zephyr_v3d.c `z_submit`).
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if kick.is_null() || len != size_of::<V3dKick>() {
        return -22;
    }
    with_platform(|p| {
        if p.parked.is_some() {
            finish(p);
        }
        p.submitted += 1;
        let (fence, parked) = (p.submitted, p.running.is_some());
        *(if parked { &mut p.parked } else { &mut p.running }) = Some(fence);
        p.events.push(Ev::Submit { fence, parked });
        fence as i64
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        if fence > p.completed as i64 {
            p.events.push(Ev::Wait(fence));
        }
        while p.running.is_some() && fence > p.completed as i64 {
            finish(p);
        }
        0
    })
}

/// The GPU never finishes on its own: only what a wait or a submit finished.
unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed as i64)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{
        OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_TFU_MIN_BYTES,
        OSAL_QUERY_V3D_TFU_RUN, OSAL_QUERY_V3D_VPM_BYTES,
    };
    if what == OSAL_QUERY_V3D_VPM_BYTES && out_sz == 4 {
        // SAFETY: a u32 out-parameter.
        unsafe { *(out as *mut u32) = 65536 };
        return 0;
    }
    if what == OSAL_QUERY_V3D_TFU_MIN_BYTES && out_sz == 4 {
        // SAFETY: a u32 out-parameter.
        unsafe { *(out as *mut u32) = TFU_MIN_BYTES };
        return 0;
    }
    if what == OSAL_QUERY_V3D_TFU_RUN && out_sz == size_of::<OsalV3dTfu>() {
        /* zephyr_v3d.c osal_v3d_tfu: every job finished first */
        // SAFETY: the backend's in/out struct of that size.
        let q = unsafe { &mut *(out as *mut OsalV3dTfu) };
        with_platform(|p| {
            while p.running.is_some() {
                finish(p);
            }
        });
        q.rc = 0;
        return 0;
    }
    if what == QUERY_V3D_TFU_QUEUE && out_sz == size_of::<TfuQueue>() {
        // SAFETY: the backend's in/out struct of that size.
        let q = unsafe { &mut *(out as *mut TfuQueue) };
        return with_platform(|p| {
            if q.after < 0 || q.after as usize > p.submitted {
                return -22;
            }
            let behind = p.parked.or(p.running).unwrap_or(0);
            if behind != 0 {
                p.tfu.push(behind);
            }
            p.events.push(Ev::TfuQueued { behind });
            (q.fence, q.tfu.rc) = (behind as i64, 0);
            0
        });
    }
    if what == OSAL_QUERY_V3D_CPU_OF_GPU && out_sz == size_of::<OsalV3dCpuOf>() {
        // SAFETY: the backend's in/out struct of that size.
        let q = unsafe { &mut *(out as *mut OsalV3dCpuOf) };
        return with_platform(|p| match p.allocs.range(..=q.gpu).next_back() {
            Some((base, a)) if q.gpu + q.bytes <= base + a.size as u64 => {
                // SAFETY: inside the allocation.
                q.cpu = unsafe { (a.mem.as_ptr() as *mut u8).add((q.gpu - base) as usize) } as *mut c_void;
                0
            }
            _ => -22,
        });
    }
    if what == OSAL_QUERY_V3D_JOB_OPEN && out_sz == 4 {
        return 0;
    }
    if what == OSAL_QUERY_V3D_BIN_POOL {
        return -61; /* ENODATA, as zephyr_v3d.c answers before the first job */
    }
    -22 /* the default budgets, no clock */
}

/// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
/// two-pointer function takes it (see tests/depth_resolve_v3d.rs).
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(s));
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

unsafe extern "C" fn p_init(_platform_arg: *mut c_void) -> i32 {
    0
}

fn osal() -> &'static OsalOps {
    // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
    let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
    Box::leak(Box::new(OsalOps {
        init: Some(p_init),
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: Some(p_gpu_write),
        gpu_read: None,
        cache_flush: Some(p_cache),
        cache_invd: Some(p_cache),
        submit: Some(p_submit),
        wait: Some(p_wait),
        completed: Some(p_completed),
        reg_read: None,
        reg_write: None,
        query: Some(p_query),
        log: Some(log),
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }))
}

/* ---- the context ------------------------------------------------------------- */

/// gl_test's own surface.
const W: i32 = 64;
const H: i32 = 64;

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// The backend once, a fresh GL context for each test (the previous one is
/// destroyed with its textures), so no test inherits another's texture
/// names or render-into marks.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
        }
    });
    // SAFETY: statics under the lock; plain GL calls.
    unsafe {
        if !CTX.is_null() {
            glFinish();
            context::gl_context_destroy(CTX);
        }
        CTX = context::gl_context_create(W as u32, H as u32);
        assert!(!CTX.is_null(), "{:?}", logs());
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

/* ---- the case, built from gl_test.c --------------------------------------------- */

const GL_TEST_C: &str = include_str!("../driver/tools/pvrlab/gl_test.c");

/// gl_test.c from `from` up to the next `to` after it.
fn cut(from: &str, to: &str) -> &'static str {
    let at = GL_TEST_C.find(from).unwrap_or_else(|| panic!("gl_test.c has no {from:?}"));
    let end = GL_TEST_C[at..].find(to).unwrap_or_else(|| panic!("no {to:?} after {from:?}"));
    &GL_TEST_C[at..at + end]
}

/// The GL functions the case calls: the names, and the library's or this
/// test's function for each, in one order.
macro_rules! gl_table {
    ($($name:ident => $f:path),* $(,)?) => {
        const GL_NAMES: &[&str] = &[$(stringify!($name)),*];
        fn gl_pointers() -> Vec<*const ()> {
            vec![$($f as *const ()),*]
        }
    };
}

gl_table! {
    glAttachShader => glAttachShader,
    glBindBuffer => yakogl::gl::buffer::glBindBuffer,
    glBindFramebuffer => glBindFramebuffer,
    glBindTexture => glBindTexture,
    glBlendFunc => glBlendFunc,
    glBufferData => h_buffer_data,
    glCheckFramebufferStatus => glCheckFramebufferStatus,
    glClear => glClear,
    glClearColor => glClearColor,
    glCompileShader => glCompileShader,
    glCreateProgram => glCreateProgram,
    glCreateShader => glCreateShader,
    glDeleteBuffers => yakogl::gl::buffer::glDeleteBuffers,
    glDeleteFramebuffers => glDeleteFramebuffers,
    glDeleteProgram => glDeleteProgram,
    glDeleteTextures => glDeleteTextures,
    glDisable => glDisable,
    glDisableVertexAttribArray => glDisableVertexAttribArray,
    glDrawArrays => h_draw_arrays,
    glEnable => glEnable,
    glEnableVertexAttribArray => glEnableVertexAttribArray,
    glFinish => glFinish,
    glFramebufferTexture2D => glFramebufferTexture2D,
    glGenBuffers => yakogl::gl::buffer::glGenBuffers,
    glGenFramebuffers => glGenFramebuffers,
    glGenTextures => glGenTextures,
    glGenerateMipmap => glGenerateMipmap,
    glGetAttribLocation => glGetAttribLocation,
    glGetError => glGetError,
    glGetProgramiv => glGetProgramiv,
    glGetUniformLocation => glGetUniformLocation,
    glLinkProgram => glLinkProgram,
    glReadPixels => h_read_pixels,
    glShaderSource => glShaderSource,
    glTexImage2D => glTexImage2D,
    glTexParameteri => glTexParameteri,
    glUniform1f => glUniform1f,
    glUniform4f => glUniform4f,
    glUseProgram => glUseProgram,
    glVertexAttribPointer => h_vertex_attrib_pointer,
    glViewport => glViewport,
}

/// What gl_test.c gives the case around it, and the entries the test calls.
/// `now_ms` makes every slow render 25 ms long.
const PRELUDE: &str = r#"
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <GLES3/gl3.h>
#define GL_TEST_V3D 1
#define TW 64u
#define TH 64u
void *pj_gl_table[64];
void (*pj_line)(const char *);
void (*pj_mip)(uint32_t *, uint32_t *, uint32_t *);
int (*pj_self_start)(uint32_t *, uint32_t *);
__attribute__((format(printf, 1, 2))) static void pr_info(const char *fmt, ...)
{
	char line[512];
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(line, sizeof(line), fmt, ap);
	va_end(ap);
	pj_line(line);
}
#define pr_err pr_info
static uint32_t now_ms(void) { static uint32_t t; return t += 25; }
static void free_all_objects(void) {}
bool osal_v3d_self_start_counts(uint32_t *s, uint32_t *t) { return pj_self_start(s, t) != 0; }
void v3d_mip_counters(uint32_t *r, uint32_t *q, uint32_t *f) { pj_mip(r, q, f); }
"#;
const HELPERS: &str = r#"
static GLuint link_program(const char *vs, const char *fs)
{
	const GLuint p = glCreateProgram();
	GLint ok = 0;
	for (int i = 0; i < 2; i++) {
		const GLuint s = glCreateShader(i ? GL_FRAGMENT_SHADER : GL_VERTEX_SHADER);
		glShaderSource(s, 1, i ? &fs : &vs, NULL);
		glCompileShader(s);
		glAttachShader(p, s);
	}
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	return ok ? p : 0;
}
static bool check_gl_error(const char *where)
{
	const GLenum e = glGetError();
	if (e != GL_NO_ERROR)
		pr_err("GL error 0x%x after %s\n", (unsigned)e, where);
	return e == GL_NO_ERROR;
}
static GLuint upload_vbo(const void *data, size_t bytes)
{
	GLuint vbo = 0;
	glGenBuffers(1, &vbo);
	glBindBuffer(GL_ARRAY_BUFFER, vbo);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)bytes, data, GL_STATIC_DRAW);
	return vbo;
}
"#;
const ENTRIES: &str = r#"
int pj_case(void) { return case_parkedjob(); }
uint32_t pj_want_at(uint32_t f, uint32_t x, uint32_t y) { return pj_want(f, x, y); }
"#;

/// The case's shared object: gl_test.c's own text between the stand-ins.
fn case_lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_parked_job_case");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let at = |ext: &str| dir.join(format!("case-{}.{ext}", std::process::id()));
        let (c, so) = (at("c"), at("so"));
        let mut text = String::from(PRELUDE);
        for (i, n) in GL_NAMES.iter().enumerate() {
            text += &format!("#define {n} ((__typeof__(&{n}))pj_gl_table[{i}])\n");
        }
        text += HELPERS;
        text += cut("static const char vor_slow_vs[] =", "static const char vor_one_vs[] =");
        text += cut("/* ---- case 283: V3D jobs parked", "/* ---- parkedjob: end");
        text += ENTRIES;
        std::fs::write(&c, text).expect("the case's C is written");
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=gnu11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror", "-Iinclude"])
            /* a GL call missing from the table fails the link by name */
            .args(["-Wl,-z,defs", "-Wl,-Bsymbolic"])
            .arg(&c)
            .arg("-o")
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "the case builds: {}", c.display());
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the case loads");
        let _ = (std::fs::remove_file(&so), std::fs::remove_file(&c));
        h as usize
    }) as *mut c_void
}

fn case_sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `case_lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(case_lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in the case's object");
    p
}

/// The case's expected pixel.
fn want(f: u32, x: u32, y: u32) -> u32 {
    // SAFETY: the C function's own signature.
    let w: extern "C" fn(u32, u32, u32) -> u32 = unsafe { std::mem::transmute(case_sym("pj_want_at")) };
    w(f, x, y)
}

/* ---- the picture, from the vertex data the case draws --------------------------- */

const TEX: usize = 256;
const OUT: usize = 64;

/// What the stand-in GPU gets wrong.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Fault {
    #[default]
    None,
    /// The second render samples the chain of the frame before.
    PreviousChain,
    /// It samples level 0 whatever the coordinates select.
    LevelZero,
    /// The window's render runs before the second one has drawn anything.
    Black,
    /// The picture is right and the interrupt's counters stay 0.
    NoInterrupt,
}

#[derive(Default)]
struct Model {
    fault: Fault,
    /// The attribute pointers set last: (components, stride, address).
    attribs: Vec<(i32, i32, usize)>,
    /// x, y, u, v of the second render's vertices, as uploaded.
    squares: Vec<[f32; 4]>,
    /// The cells drawn last and the time before: x, y, and the colour.
    cells: Vec<([f32; 2], [u8; 4])>,
    cells_before: Vec<([f32; 2], [u8; 4])>,
    lines: Vec<String>,
}

static MODEL: Mutex<Option<Model>> = Mutex::new(None);

fn with_model<R>(f: impl FnOnce(&mut Model) -> R) -> R {
    let mut g = MODEL.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Model::default))
}

/// The vertices of the 7 squares and of the 8x8 cells, 6 each.
const SQUARE_VERTS: usize = 7 * 6;
const CELL_VERTS: i32 = 8 * 8 * 6;

unsafe extern "C" fn h_buffer_data(target: GLenum, size: GLsizeiptr, data: *const c_void, usage: GLenum) {
    if size as usize == SQUARE_VERTS * 16 {
        // SAFETY: the caller's `size` bytes of floats.
        let v = unsafe { std::slice::from_raw_parts(data as *const [f32; 4], SQUARE_VERTS) }.to_vec();
        with_model(|m| m.squares = v);
    }
    // SAFETY: the call, passed on.
    unsafe { yakogl::gl::buffer::glBufferData(target, size, data, usage) }
}

unsafe extern "C" fn h_vertex_attrib_pointer(
    index: GLuint,
    size: GLint,
    type_: GLenum,
    normalized: GLboolean,
    stride: GLsizei,
    pointer: *const c_void,
) {
    with_model(|m| m.attribs.push((size, stride, pointer as usize)));
    // SAFETY: the call, passed on.
    unsafe { glVertexAttribPointer(index, size, type_, normalized, stride, pointer) }
}

unsafe extern "C" fn h_draw_arrays(mode: GLenum, first: GLint, count: GLsizei) {
    if count == CELL_VERTS {
        with_model(|m| {
            /* the position, then the colour, 12 bytes a vertex in client memory */
            let (pos, col) = (m.attribs[m.attribs.len() - 2], m.attribs[m.attribs.len() - 1]);
            assert_eq!((pos.0, pos.1, col.0, col.1), (2, 12, 4, 12));
            let cells = (0..count as usize)
                // SAFETY: the case's live array of `count` vertices.
                .map(|i| unsafe { (*((pos.2 + i * 12) as *const [f32; 2]), *((col.2 + i * 12) as *const [u8; 4])) })
                .collect();
            m.cells_before = std::mem::replace(&mut m.cells, cells);
        });
    }
    // SAFETY: the call, passed on.
    unsafe { glDrawArrays(mode, first, count) }
}

/// The two triangles of six vertices as a rectangle: (x0, y0, x1, y1).
fn rect(p: impl Iterator<Item = [f32; 2]>) -> [f32; 4] {
    p.fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, [x, y]| [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)])
}

/// The chain of the texture the cells were drawn into: level 0 with the
/// checkerboard `pj_cells_fs` adds, then 2x2 box filters.
fn chain(cells: &[([f32; 2], [u8; 4])]) -> Vec<Vec<[f32; 3]>> {
    let mut l0 = vec![[0f32; 3]; TEX * TEX];
    for quad in cells.chunks(6) {
        let px = |v: f32| ((v + 1.0) * 0.5 * TEX as f32).round() as usize;
        let r = rect(quad.iter().map(|v| v.0));
        for y in px(r[1])..px(r[3]) {
            for x in px(r[0])..px(r[2]) {
                let odd = ((x + y) as f32 * 0.5).fract();
                l0[y * TEX + x] = [0, 1, 2].map(|c| quad[0].1[c] as f32 + (odd * 4.0 - 1.0) * 16.0);
            }
        }
    }
    let mut levels = vec![l0];
    let mut n = TEX / 2;
    while n > 0 {
        let up = levels.last().unwrap();
        let at = |x: usize, y: usize, c: usize| up[y * n * 2 + x][c];
        let next = (0..n * n)
            .map(|i| {
                let (x, y) = (i % n * 2, i / n * 2);
                [0, 1, 2].map(|c| (at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c)) / 4.0)
            })
            .collect();
        levels.push(next);
        n /= 2;
    }
    levels
}

/// The second render, which the window shows pixel for pixel: each square's
/// coordinates select the level (GL_NEAREST_MIPMAP_NEAREST) and the texel.
fn picture(m: &Model) -> Vec<u32> {
    let mut out = vec![0u32; OUT * OUT];
    if m.fault == Fault::Black {
        return out;
    }
    let levels = chain(if m.fault == Fault::PreviousChain { &m.cells_before } else { &m.cells });
    for quad in m.squares.chunks(6) {
        let (p, uv) = (rect(quad.iter().map(|v| [v[0], v[1]])), rect(quad.iter().map(|v| [v[2], v[3]])));
        let [x0, y0, x1, y1] = p.map(|v| (v + 1.0) * 0.5 * OUT as f32);
        let (du, dv) = ((uv[2] - uv[0]) / (x1 - x0), (uv[3] - uv[1]) / (y1 - y0));
        let lod = (du.max(dv) * TEX as f32).log2();
        let level = if m.fault == Fault::LevelZero { 0 } else { lod.round().max(0.0) as usize };
        let n = TEX >> level;
        for y in y0 as usize..y1 as usize {
            for x in x0 as usize..x1 as usize {
                let u = uv[0] + (x as f32 + 0.5 - x0) * du;
                let v = uv[1] + (y as f32 + 0.5 - y0) * dv;
                let t = levels[level][(v * n as f32) as usize * n + (u * n as f32) as usize];
                let b = t.map(|c| c.round() as u32);
                out[y * OUT + x] = b[0] | b[1] << 8 | b[2] << 16 | 0xff00_0000;
            }
        }
    }
    out
}

unsafe extern "C" fn h_read_pixels(
    x: GLint,
    y: GLint,
    w: GLsizei,
    h: GLsizei,
    format: GLenum,
    type_: GLenum,
    out: *mut c_void,
) {
    /* the real call first: it submits the window's job and waits for it */
    // SAFETY: the call, passed on.
    unsafe { glReadPixels(x, y, w, h, format, type_, out) };
    assert_eq!((x, y, w as usize, h as usize), (0, 0, OUT, OUT), "the whole window");
    let px = with_model(|m| picture(m));
    // SAFETY: the caller's w x h RGBA8 pixels.
    unsafe { core::ptr::copy_nonoverlapping(px.as_ptr(), out as *mut u32, px.len()) };
    with_platform(|p| p.events.push(Ev::Read));
}

unsafe extern "C" fn h_line(line: *const c_char) {
    // SAFETY: a NUL-terminated line of the case.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().trim_end().to_owned();
    with_model(|m| m.lines.push(s));
}

/// `osal_v3d_self_start_counts` with the option on.
unsafe extern "C" fn h_self_start(started: *mut u32, tfu: *mut u32) -> c_int {
    let none = with_model(|m| m.fault == Fault::NoInterrupt);
    let (s, t) = with_platform(|p| if none { (0, 0) } else { (p.started, p.tfu_ran) });
    // SAFETY: the case's two counters.
    unsafe { (*started, *tfu) = (s, t) };
    1
}

/// The case run with `fault`: its result, its lines, and what the platform saw.
fn run(fault: Fault) -> (i32, Vec<String>, Vec<Ev>) {
    with_model(|m| *m = Model { fault, ..Model::default() });
    with_platform(|p| p.events.clear());
    // SAFETY: the object's own globals and entry, by their C types; the
    // caller holds `rig`'s lock.
    let rc = unsafe {
        let table = case_sym("pj_gl_table") as *mut *const ();
        for (i, f) in gl_pointers().into_iter().enumerate() {
            *table.add(i) = f;
        }
        *(case_sym("pj_line") as *mut *const ()) = h_line as *const ();
        *(case_sym("pj_mip") as *mut *const ()) = v3d_mip_counters as *const ();
        *(case_sym("pj_self_start") as *mut *const ()) = h_self_start as *const ();
        let case: extern "C" fn() -> c_int = std::mem::transmute(case_sym("pj_case"));
        case()
    };
    (rc, with_model(|m| m.lines.clone()), with_platform(|p| p.events.clone()))
}

fn has(lines: &[String], text: &str) -> bool {
    lines.iter().any(|l| l.contains(text))
}

/* ---- the tests -------------------------------------------------------------------- */

#[test]
fn the_case_passes_on_its_own_picture_and_every_frame_parks_a_job_and_a_chain() {
    let _r = rig();
    let (rc, lines, events) = run(Fault::None);
    assert_eq!(rc, 0, "{lines:#?}\n{:?}", logs());
    assert!(has(&lines, "pixels: PASS: 0 of"), "{lines:#?}");
    assert!(has(&lines, "path: USED"), "{lines:#?}");

    /* frame by frame, from one read-back to the next, past the warm-up */
    let frames: Vec<&[Ev]> = events.split(|e| *e == Ev::Read).collect();
    let (after_the_last, frames) = frames.split_last().unwrap();
    assert!(after_the_last.iter().all(|e| !matches!(e, Ev::Submit { parked: true, .. })));
    assert!(frames.len() > 4, "{} frames", frames.len());
    for (n, f) in frames.iter().enumerate().skip(4) {
        let [Ev::Submit { fence: slow, parked: false }, Ev::TfuQueued { behind }, Ev::Submit { fence, parked: true }, rest @ ..] =
            f
        else {
            panic!("frame {n}: not a render, a chain behind it and a parked job with no wait between: {f:?}");
        };
        assert_eq!((*behind, *fence), (*slow, slow + 1), "frame {n}: {f:?}");
        assert!(rest.iter().any(|e| matches!(e, Ev::Submit { .. })), "frame {n}: the window's job: {f:?}");
    }
}

#[test]
fn the_case_fails_on_a_wrong_picture_and_on_an_unused_path() {
    let _r = rig();
    for (fault, line) in [
        (Fault::PreviousChain, "pixels: FAIL"),
        (Fault::LevelZero, "pixels: FAIL"),
        (Fault::Black, "pixels: FAIL"),
        (Fault::NoInterrupt, "path: FAIL NOT USED"),
    ] {
        let (rc, lines, _) = run(fault);
        assert_eq!(rc, -1, "{fault:?}: {lines:#?}");
        assert!(has(&lines, line), "{fault:?}: {lines:#?}");
        if fault == Fault::PreviousChain {
            /* all of them wrong, and named as the frame before's */
            let l = lines.iter().find(|l| l.contains(line)).unwrap();
            let n: Vec<u32> = l.split(|c: char| !c.is_ascii_digit()).filter_map(|w| w.parse().ok()).collect();
            assert!(n[0] > 0 && n[0] == n[2], "wrong and stale are the same pixels: {l}");
        }
    }
}

#[test]
fn a_frame_differs_from_the_one_before_in_every_pixel_and_channel() {
    for f in 1..=64 {
        for i in 0..(OUT * OUT) as u32 {
            let (x, y) = (i % OUT as u32, i / OUT as u32);
            let (a, b) = (want(f, x, y).to_le_bytes(), want(f - 1, x, y).to_le_bytes());
            for c in 0..3 {
                assert!(a[c].abs_diff(b[c]) > 16, "frame {f} ({x},{y}) channel {c}: {a:?} after {b:?}");
                assert!((32..=223).contains(&a[c]), "the checkerboard would clamp: {a:?}");
            }
        }
    }
}

/// The number this file's first line names is this case's alone, in the name
/// table and in the switch: a number taken twice compiles on some GPUs only.
#[test]
fn the_case_number_is_taken_once() {
    assert_eq!(GL_TEST_C.matches("[283] = ").count(), 1);
    assert_eq!(GL_TEST_C.matches("[283] = \"parkedjob\",").count(), 1);
    assert_eq!(GL_TEST_C.matches("\tcase 283:").count(), 1);
    assert_eq!(GL_TEST_C.matches("\tcase 283: rc = case_parkedjob(); break;").count(), 1);
}
