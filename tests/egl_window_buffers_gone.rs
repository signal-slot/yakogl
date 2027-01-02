// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! Destroying a window that EGL double-buffers tells the back end of every
//! one of its colour buffers, once each.
//!
//! A back end keeps what belongs to a surface by its colour buffer: the depth
//! and stencil under `context::ds_window_id` of its address, the samples of a
//! 4x surface by the address itself. A window of EGL_BACK_BUFFER has three or
//! four of them, the caller's own memory and the library's, and is destroyed
//! with any of them current. A buffer the back end is not told of leaves its
//! planes behind, and the next window on the same memory finds them.
//!
//! EGL, the GL core and the back end are the real ones, over a stand-in OSAL
//! that renders nothing but maps the caller's window at one address every
//! time. The back end's table notes what it is told before it passes it on.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test egl_window_buffers_gone
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d", feature = "gpu-mali"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use core::ffi::c_void;
use std::ffi::CString;
use std::sync::Mutex;

use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{self, osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the back ends' rigs: `base()` installs one, its OSAL and its table -----
 * (as in tests/egl_small_surfaces_depth.rs) */

#[cfg(feature = "gpu-powervr")]
#[path = "common/pvr_egl_rig.rs"]
mod pvr_egl_rig;
#[cfg(feature = "gpu-powervr")]
fn base() -> pvr_egl_rig::Rig {
    let r = pvr_egl_rig::rig(pvr_egl_rig::Setup::TODAY);
    /* its contexts make room for the test's own */
    let none = core::ptr::null_mut();
    // SAFETY: live handles; neither is used again.
    unsafe {
        assert_eq!(eglMakeCurrent(r.dpy, none, none, none), 1);
        assert_eq!((eglDestroyContext(r.dpy, r.a), eglDestroyContext(r.dpy, r.b)), (1, 1));
    }
    r
}

#[cfg(feature = "gpu-v3d71")]
mod v3d71_table_rig;
#[cfg(feature = "gpu-v3d71")]
fn base() -> v3d71_table_rig::Rig {
    v3d71_table_rig::rig()
}

/// A plain host OSAL for the back ends with no rig to share.
#[cfg(any(feature = "gpu-vivante", feature = "gpu-mali", all(feature = "gpu-v3d", not(feature = "gpu-v3d71"))))]
mod host {
    use super::*;
    use core::ffi::c_char;
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
    use std::sync::MutexGuard;

    static FENCE: AtomicI64 = AtomicI64::new(0);
    /// 32-bit GPU addresses, never handed out twice.
    static NEXT: AtomicU64 = AtomicU64::new(0x0100_0000);
    /// Every block: its GPU address, CPU address and size. Never given back.
    #[cfg(feature = "gpu-v3d")]
    static BLOCKS: Mutex<Vec<(u64, usize, usize)>> = Mutex::new(Vec::new());

    /// The CPU view of `n` bytes at GPU address `gpu`.
    #[cfg(feature = "gpu-v3d")]
    pub fn cpu_of(gpu: u64, n: usize) -> Option<*mut u8> {
        let b = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        let &(at, cpu, _) =
            b.iter().find(|&&(at, _, size)| gpu >= at && gpu + n as u64 <= at + size.next_multiple_of(4096) as u64)?;
        Some((cpu + (gpu - at) as usize) as *mut u8)
    }

    unsafe extern "C" fn alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        /* whole super-tiled layouts ask for 64 KiB */
        let room = size.next_multiple_of(1 << 16);
        let gpu = NEXT.fetch_add(room as u64, Ordering::Relaxed);
        let cpu = Box::leak(vec![0u64; size.next_multiple_of(4096) / 8].into_boxed_slice()).as_mut_ptr();
        #[cfg(feature = "gpu-v3d")]
        BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).push((gpu, cpu as usize, size));
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu: cpu.cast(), gpu, phys: gpu, size, impl_: cpu.cast() } };
        0
    }
    unsafe extern "C" fn free(mem: *mut OsalGpuMem) -> i32 {
        // SAFETY: the caller's descriptor.
        unsafe { *mem = OsalGpuMem::ZERO };
        0
    }
    unsafe extern "C" fn cache(_cpu: *mut c_void, _n: usize) {}
    unsafe extern "C" fn init(_arg: *mut c_void) -> i32 {
        0
    }
    unsafe extern "C" fn submit(_kick: *const c_void, _len: usize) -> i64 {
        #[cfg(feature = "gpu-v3d")]
        jobs::run();
        FENCE.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "C" fn wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }
    unsafe extern "C" fn completed() -> i64 {
        FENCE.load(Ordering::Relaxed)
    }
    #[cfg(feature = "gpu-v3d")]
    unsafe extern "C" fn query(what: u32, out: *mut c_void, size: usize) -> i32 {
        use yakogl::osal::{
            OsalV3dCpuOf, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_VPM_BYTES,
        };
        match what {
            OSAL_QUERY_V3D_VPM_BYTES if size == 4 => {
                // SAFETY: a u32 out-parameter.
                unsafe { *out.cast::<u32>() = 65536 };
                0
            }
            OSAL_QUERY_V3D_CPU_OF_GPU if size == size_of::<OsalV3dCpuOf>() => {
                // SAFETY: the back end's in/out struct of that size.
                let q = unsafe { &mut *out.cast::<OsalV3dCpuOf>() };
                cpu_of(q.gpu, q.bytes as usize).map_or(-22, |p| {
                    q.cpu = p.cast();
                    0
                })
            }
            OSAL_QUERY_V3D_JOB_OPEN if size == 4 => 0,
            _ => -22,
        }
    }
    /// The G610 of the NanoPC-T6 and a tiler heap (tests/common/mali_ds_rig.rs).
    #[cfg(feature = "gpu-mali")]
    unsafe extern "C" fn query(what: u32, out: *mut c_void, size: usize) -> i32 {
        use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
        let heap = OsalMaliHeap {
            ctx_gpu: 0x8000_0001_5000,
            first_chunk_gpu: 0x8000_00a0_0000,
            chunk_size: 2 << 20,
            reserved: 0,
        };
        match what {
            // SAFETY: the back end's out-parameter of that size.
            OSAL_QUERY_MALI_GPU if size == size_of::<OsalMaliGpu>() => unsafe { *out.cast() = OsalMaliGpu::T6 },
            // SAFETY: as above.
            OSAL_QUERY_MALI_TILER_HEAP if size == size_of::<OsalMaliHeap>() => unsafe { *out.cast() = heap },
            _ => return -yakogl::util::ENOTSUP,
        }
        0
    }
    #[cfg(feature = "gpu-vivante")]
    unsafe extern "C" fn query(_what: u32, _out: *mut c_void, _size: usize) -> i32 {
        -22
    }
    /// The library only calls the log hook as `log("%s", line)`.
    unsafe extern "C" fn log(_fmt: *const c_char, line: *const c_char) {
        // SAFETY: a NUL-terminated line.
        eprintln!("osal log: {}", unsafe { core::ffi::CStr::from_ptr(line) }.to_string_lossy());
    }

    static OSAL: OsalOps = OsalOps {
        init: Some(init),
        shutdown: None,
        gpu_alloc: Some(alloc),
        gpu_free: Some(free),
        mmu_map: None,
        map_phys: None,
        gpu_write: None,
        gpu_read: None,
        cache_flush: Some(cache),
        cache_invd: Some(cache),
        submit: Some(submit),
        wait: Some(wait),
        completed: Some(completed),
        reg_read: None,
        reg_write: None,
        query: Some(query),
        // SAFETY: a two-pointer function has the variadic one's calling
        // convention for the arguments the library passes.
        log: Some(unsafe {
            core::mem::transmute::<
                unsafe extern "C" fn(*const c_char, *const c_char),
                unsafe extern "C" fn(*const c_char, ...),
            >(log)
        }),
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    };

    pub fn install(table: *const yakogl::backend::YakoglBackend) -> MutexGuard<'static, ()> {
        static SERIAL: Mutex<()> = Mutex::new(());
        let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: a static OSAL and a table that is static or leaked; the
        // lock serialises the file's tests.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = table;
        }
        g
    }
}

#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
fn base() -> std::sync::MutexGuard<'static, ()> {
    host::install(&yakogl::v3d::backend::yakogl_backend_v3d)
}

#[cfg(feature = "gpu-mali")]
fn base() -> std::sync::MutexGuard<'static, ()> {
    host::install(&yakogl::mali::backend::yakogl_backend_mali)
}

/// The V3D 4.2's C half, stood in for. The one image a test looks at is a kept
/// depth/stencil buffer, whose layout is row-linear here; a job that stores it
/// leaves its clear depth in every pixel, or [`DRAWN`] when it has a draw.
#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
mod jobs {
    use super::*;
    use yakogl::v3d::ffi::*;

    /// The last job ended: its target, its clear and its draws.
    static ENDED: Mutex<Option<(V3dJobTarget, V3dJobClear, u32)>> = Mutex::new(None);

    /// The job just submitted stores its depth and stencil.
    pub fn run() {
        let Some((t, c, draws)) = *ENDED.lock().unwrap_or_else(|e| e.into_inner()) else { return };
        if !c.zs_store || c.zs_address == 0 {
            return;
        }
        let z = if draws == 0 { c.z } else { DRAWN };
        let word = ((z * 16_777_215.0) as u32) << 8 | c.stencil;
        let n = (t.width * t.height) as usize;
        let at = host::cpu_of(u64::from(c.zs_address), n * 4).expect("a kept buffer").cast::<u32>();
        // SAFETY: `cpu_of` checked the image's bytes.
        unsafe { core::slice::from_raw_parts_mut(at, n) }.fill(word);
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_job_begin(
        j: *mut V3dJob,
        t: *const V3dJobTarget,
        bcl: *mut V3dCl,
        rcl: *mut V3dCl,
        ind: *mut V3dCl,
    ) -> bool {
        // SAFETY: the back end passes its live job, target and lists.
        unsafe {
            *j = V3dJob { bcl, rcl, ind, t: *t, draws: 0, defaults: 0, broken: false, pack: V3dJobPack::ZERO };
            (*bcl).used = 16;
            (*ind).used = 256;
        }
        true
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
        // SAFETY: the back end's live job and lists.
        unsafe {
            (*j).draws += 1;
            (*(*j).bcl).used += 120;
        }
        V3D_JOB_OK
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_job_end(j: *mut V3dJob, c: *const V3dJobClear, _start: *mut u32, _end: *mut u32) -> bool {
        // SAFETY: the back end's live job, lists and clear.
        unsafe {
            (*(*j).bcl).used += 1;
            (*(*j).rcl).used = 200;
            *ENDED.lock().unwrap_or_else(|e| e.into_inner()) = Some(((*j).t, *c, (*j).draws));
        }
        true
    }

    fn one_tile(t: *mut V3dTiling) {
        // SAFETY: the back end's out-parameter.
        unsafe {
            *t = V3dTiling {
                tile_w: 64,
                tile_h: 64,
                tiles_x: 1,
                tiles_y: 1,
                supertile_w: 1,
                supertile_h: 1,
                frame_w_supertiles: 1,
                frame_h_supertiles: 1,
            }
        }
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling(_w: u32, _h: u32, t: *mut V3dTiling) {
        one_tile(t)
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling_rts(_w: u32, _h: u32, _rts: u32, t: *mut V3dTiling) {
        one_tile(t)
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling_ms(_w: u32, _h: u32, _rts: u32, _ms: bool, t: *mut V3dTiling) {
        one_tile(t)
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_frame_tiling_bpp(_w: u32, _h: u32, _rts: u32, _ms: bool, _bpp: u32, t: *mut V3dTiling) {
        one_tile(t)
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_frame_alloc_sizes(
        _t: *const V3dTiling,
        _draws: u32,
        _page: u32,
        alloc: *mut u32,
        state: *mut u32,
    ) {
        // SAFETY: the back end's out-parameters.
        unsafe { (*alloc, *state) = (8192, 256) };
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_layout(w: u32, h: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool {
        assert_eq!(levels, 1, "no texture here has levels");
        let size = w * h * cpp;
        let mut out = V3dTexLayout { width: w, height: h, levels, cpp, size, ..Default::default() };
        out.slices[0] = V3dTexSlice { offset: 0, stride: w * cpp, padded_height: h, size, ..Default::default() };
        // SAFETY: the back end's out-parameter.
        unsafe { *l = out };
        true
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_load_box(
        image: *const u8,
        l: *const V3dTexLayout,
        level: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        dst: *mut u8,
        stride: u32,
    ) -> bool {
        assert_eq!((level, x, y), (0, 0, 0), "whole images only");
        for row in 0..h as usize {
            // SAFETY: the image is row-linear at the layout's stride
            // (`v3d_tex_layout`); `dst` holds `h` rows of `stride` bytes.
            unsafe {
                let from = image.add(row * (*l).slices[0].stride as usize);
                core::ptr::copy_nonoverlapping(from, dst.add(row * stride as usize), (w * (*l).cpp) as usize);
            }
        }
        true
    }

    /// The back end's own white texture, which nothing here samples.
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_store_level(_: *mut u8, _: *const V3dTexLayout, _: u32, _: *const u8, _: u32) {}
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_state_from_layout(_: *mut V3dTexState, _: *const V3dTexLayout) {}
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_pack_state(_: *mut u8, _: *const V3dTexState) -> bool {
        true
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_pack_sampler(_: *mut u8, _: *const V3dSampler) -> bool {
        true
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_tex_layer_stride(l: *const V3dTexLayout) -> u32 {
        // SAFETY: the back end's live layout.
        unsafe { (*l).size }
    }
    #[no_mangle]
    unsafe extern "C" fn v3d_tex_layers_size(l: *const V3dTexLayout, layers: u32, out: *mut u32) -> bool {
        // SAFETY: the back end's live layout and out-parameter.
        unsafe { *out = (*l).size * layers };
        true
    }

    /// The entries no test reaches: no texture and no 4x target is used.
    macro_rules! unreached {
        ($($name:ident($($ty:ty),*) -> $ret:ty;)*) => {
            $(#[no_mangle]
            unsafe extern "C" fn $name($(_: $ty),*) -> $ret {
                panic!(concat!(stringify!($name), " is not stood in for"))
            })*
        };
    }
    unreached! {
        v3d_tex_layout_msaa(u32, u32, u32, *mut V3dTexLayout) -> bool;
        v3d_tex_tfu_pack(*const V3dTexLayout, u32, u32, u32, u32, *mut V3dTexTfuJob) -> bool;
        v3d_tex_tfu_pack_mipmap(*const V3dTexLayout, u32, u32, *mut V3dTexTfuJob) -> bool;
        v3d_tex_store_box(*mut u8, *const V3dTexLayout, u32, u32, u32, u32, u32, *const u8, u32) -> bool;
        v3d_tex_pack_sampler_compare(*mut u8, *const V3dSampler, u32) -> bool;
    }
}

#[cfg(feature = "gpu-vivante")]
fn base() -> std::sync::MutexGuard<'static, ()> {
    host::install(&yakogl::vivante::backend::yakogl_backend_vivante)
}

/* ---- the window's memory, and what is noted ----------------------------------- */

const SIDE: u32 = 64;
const BYTES: usize = (SIDE * SIDE * 4) as usize;
/// The window's memory as the caller names it. It is never read.
const PHYS: u64 = 0x8000_0000;

/// The depth a draw leaves in the V3D 4.2's stand-in.
#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
const DRAWN: f32 = 0.5;

/// What the test notes, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    /// `attachment_gone` of a window's id.
    Gone(u32),
    /// `texture_released`: the address and the bytes.
    Released(u64, u64),
    /// A block goes back to the OSAL.
    Freed(u64),
}

/// Where the window's memory is mapped.
struct Mapping(OsalGpuMem);
// SAFETY: a descriptor of memory the rig never gives back; the tests take turns.
unsafe impl Send for Mapping {}

static EVENTS: Mutex<Vec<Ev>> = Mutex::new(Vec::new());
static WINDOW: Mutex<Option<Mapping>> = Mutex::new(None);
/// The rig's own ops and table, under the noting ones.
static RIG: Mutex<Option<(&'static OsalOps, &'static yakogl::backend::YakoglBackend)>> = Mutex::new(None);

fn note(e: Ev) {
    EVENTS.lock().unwrap_or_else(|e| e.into_inner()).push(e);
}

fn rig_ops() -> &'static OsalOps {
    RIG.lock().unwrap_or_else(|e| e.into_inner()).expect("a rig").0
}

fn rig_table() -> &'static yakogl::backend::YakoglBackend {
    RIG.lock().unwrap_or_else(|e| e.into_inner()).expect("a rig").1
}

unsafe extern "C" fn attachment_gone(id: u32) {
    if context::ds_id_is_window(id) {
        note(Ev::Gone(id));
    }
    if let Some(f) = rig_table().attachment_gone {
        // SAFETY: the back end's own entry, a plain value.
        unsafe { f(id) }
    }
}

unsafe extern "C" fn texture_released(base: u64, bytes: u64) {
    note(Ev::Released(base, bytes));
    if let Some(f) = rig_table().texture_released {
        // SAFETY: the back end's own entry, plain values.
        unsafe { f(base, bytes) }
    }
}

unsafe extern "C" fn free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let gpu = unsafe { (*mem).gpu };
    if gpu != 0 {
        note(Ev::Freed(gpu));
    }
    // SAFETY: the caller's contract, passed on.
    unsafe { rig_ops().gpu_free.expect("a free")(mem) }
}

/// The caller's window, at the same address every time.
unsafe extern "C" fn map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    assert_eq!((phys, size), (PHYS, BYTES), "the test's window");
    let m = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).as_ref().expect("its memory").0;
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { phys, ..m } };
    0
}

unsafe extern "C" fn present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    0
}

/// A display that holds no buffer: the library then makes a ring of four.
unsafe extern "C" fn holds_none(_phys: *const u64, _n: usize) -> u32 {
    0
}

/// eglInitialize wants an `init` entry; the V3D 7.1's rig has none.
unsafe extern "C" fn no_init(_arg: *mut c_void) -> i32 {
    0
}

/// Put the noting ops and table over the rig's, which `base` has just set.
fn note_over_the_rig(ring: usize) {
    let ops = osal::ops().expect("the rig's ops");
    // SAFETY: the rig's table, static or leaked.
    let table = unsafe { &*yakogl::backend::g_backend };
    *RIG.lock().unwrap_or_else(|e| e.into_inner()) = Some((ops, table));
    // SAFETY: tables of plain data and function pointers; the copies are
    // leaked, so they outlive every call through them. The tests take turns.
    unsafe {
        let mut o = core::ptr::read(ops);
        o.gpu_free = Some(free);
        o.map_phys = Some(map_phys);
        o.present = Some(present);
        o.display_busy = if ring == 4 { Some(holds_none) } else { None };
        o.init = o.init.or(Some(no_init));
        osal_set_ops(Box::leak(Box::new(o)));
        let mut t = core::ptr::read(table);
        t.attachment_gone = Some(attachment_gone);
        t.texture_released = Some(texture_released);
        yakogl::backend::g_backend = Box::leak(Box::new(t));
    }
    let heap = yakogl::backend::heap_base(yakogl::backend::GLES_HEAP_DATA);
    let mut mem = OsalGpuMem::ZERO;
    // SAFETY: a live out-parameter.
    assert_eq!(unsafe { ops.gpu_alloc.expect("an allocator")(heap, BYTES, 0, &mut mem) }, 0);
    *WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(Mapping(mem));
}

/* ---- EGL: the window, a pbuffer to leave it for, one context -------------------- */

struct Stage<G> {
    dpy: EGLDisplay,
    cfg: EGLConfig,
    ctx: EGLContext,
    elsewhere: EGLSurface,
    /// The rig; it goes after eglTerminate ([`Drop`]).
    _rig: G,
}

/// `ring`: the buffers the library double-buffers a window with, 3 or 4.
fn stage(ring: usize) -> Stage<impl Sized> {
    let rig = base();
    #[rustfmt::skip]
    let want = [
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_DEPTH_SIZE, 24, EGL_STENCIL_SIZE, 8,
        EGL_SAMPLES, 0, EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT, EGL_NONE,
    ];
    let size = [EGL_WIDTH, SIDE as EGLint, EGL_HEIGHT, SIDE as EGLint, EGL_NONE];
    let version = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
    // SAFETY: the rig holds the file's lock; every pointer is live for its call.
    unsafe {
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        note_over_the_rig(ring);
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
        let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config with D24S8");
        let elsewhere = eglCreatePbufferSurface(dpy, cfg, size.as_ptr());
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), version.as_ptr());
        assert!(!elsewhere.is_null() && !ctx.is_null(), "{:#x}", eglGetError());
        Stage { dpy, cfg, ctx, elsewhere, _rig: rig }
    }
}

impl<G> Drop for Stage<G> {
    fn drop(&mut self) {
        // SAFETY: a live display.
        unsafe { eglTerminate(self.dpy) };
    }
}

impl<G> Stage<G> {
    /// A window on the caller's memory, double-buffered by EGL, and current.
    fn window(&self) -> EGLSurface {
        let mut win = GlesNativeWindow {
            phys: PHYS,
            width: SIDE,
            height: SIDE,
            stride_bytes: SIDE * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        // SAFETY: a native window description, read during the call.
        let s = unsafe { eglCreateWindowSurface(self.dpy, self.cfg, &mut win, core::ptr::null()) };
        assert!(!s.is_null(), "a window: {:#x}", unsafe { eglGetError() });
        self.current(s);
        assert_eq!(drawn_into(), window_memory(), "the first frame goes into the caller's memory");
        s
    }

    fn current(&self, s: EGLSurface) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, s, s, self.ctx) }, 1);
    }

    fn swap(&self, s: EGLSurface) {
        // SAFETY: the current surface.
        assert_eq!(unsafe { eglSwapBuffers(self.dpy, s) }, 1, "{:#x}", unsafe { eglGetError() });
    }

    /// Destroy `s` and give what was noted during the call.
    fn destroy(&self, s: EGLSurface) -> Vec<Ev> {
        EVENTS.lock().unwrap().clear();
        // SAFETY: a live handle.
        assert_eq!(unsafe { eglDestroySurface(self.dpy, s) }, 1);
        EVENTS.lock().unwrap().clone()
    }
}

/// The GPU address of the caller's memory.
fn window_memory() -> u64 {
    WINDOW.lock().unwrap().as_ref().expect("its memory").0.gpu
}

/// The GPU address of the colour buffer the current surface is drawn into.
fn drawn_into() -> u64 {
    context::current().expect("a current context").default_surface.gpu
}

/// Clear colour, depth and stencil, and draw with the depth test or not.
fn frame(with_draw: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(0.25);
        glClearStencil(0x11);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        if with_draw {
            draw();
        }
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "the frame");
    }
}

/// One triangle over the whole window, tested against the depth and written
/// to it.
fn draw() {
    const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the sources live for the calls, `TRI` for ever.
    unsafe {
        let p = glCreateProgram();
        for (ty, text) in [(GL_VERTEX_SHADER, VS), (GL_FRAGMENT_SHADER, FS)] {
            let text = CString::new(text).unwrap();
            let s = glCreateShader(ty);
            glShaderSource(s, 1, &(text.as_ptr() as *const GLchar), core::ptr::null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glUseProgram(p);
        glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr().cast());
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw");
    }
}

/// The depth and stencil the back end keeps for the window buffer at `gpu`
/// (the first pixel's), None when it keeps neither. The Vivante keeps none by
/// id (the surface holds the storage) and has no entry to ask.
fn kept(gpu: u64) -> Option<(f32, u8)> {
    let id = context::ds_window_id(gpu);
    let n = (SIDE * SIDE) as usize;
    let (mut z, mut s) = (vec![-1.0f32; n], vec![0xeeu8; n]);
    let t = rig_table();
    // SAFETY: the back end's entries; `SIDE` rows of `SIDE` floats and bytes.
    let (rz, rs) = unsafe {
        (
            t.depth_resolve.map_or(1, |f| f(id, z.as_mut_ptr(), SIDE, SIDE, SIDE)),
            t.stencil_resolve.map_or(1, |f| f(id, s.as_mut_ptr(), SIDE, SIDE, SIDE)),
        )
    };
    ((rz, rs) != (1, 1)).then(|| (z[0], s[0]))
}

/* ---- the cases ------------------------------------------------------------------ */

/// Swap a window `swaps` times, drawing into each buffer, destroy it while it
/// is current or after it was left, and compare what the back end was told.
fn told_of_every_buffer(ring: usize, swaps: usize, left: bool) {
    let what = format!("ring of {ring}, {swaps} swaps, {}", if left { "left" } else { "current" });
    let t = stage(ring);
    let s = t.window();
    let mut drawn = vec![drawn_into()];
    frame(true);
    for _ in 0..swaps {
        t.swap(s);
        drawn.push(drawn_into());
        frame(true);
    }
    let last = *drawn.last().unwrap();
    assert_eq!(last == window_memory(), swaps.is_multiple_of(ring), "{what}: the buffer that is current");
    drawn.sort_unstable();
    drawn.dedup();
    if left {
        t.current(t.elsewhere);
    }
    let told = t.destroy(s);
    println!("{what}: caller's {:#x}, current {last:#x}, drawn into {drawn:x?}: told {told:x?}", window_memory());

    let mut released: Vec<u64> = told
        .iter()
        .filter_map(|e| if let Ev::Released(at, n) = *e { Some((at, n)) } else { None })
        .map(|(at, n)| {
            assert_eq!(n, BYTES as u64, "{what}: the whole buffer");
            at
        })
        .collect();
    let mut gone: Vec<u32> = told.iter().filter_map(|e| if let Ev::Gone(id) = *e { Some(id) } else { None }).collect();
    released.sort_unstable();
    gone.sort_unstable();
    /* the library makes its own buffers at the first swap */
    assert_eq!(released.len(), if swaps == 0 { 1 } else { ring }, "{what}: one report a buffer: {released:x?}");
    assert!(released.windows(2).all(|w| w[0] != w[1]), "{what}: a buffer is reported twice: {released:x?}");
    assert!(drawn.iter().all(|d| released.contains(d)), "{what}: {drawn:x?} were drawn into, told of {released:x?}");
    let mut ids: Vec<u32> = released.iter().map(|&at| context::ds_window_id(at)).collect();
    ids.sort_unstable();
    assert_eq!(gone, ids, "{what}: the same buffers by id");
    /* the library's buffers are freed, each after its report; the caller's is not */
    for &at in &released {
        let report = told.iter().position(|e| *e == Ev::Released(at, BYTES as u64));
        let frees: Vec<usize> = (0..told.len()).filter(|&i| told[i] == Ev::Freed(at)).collect();
        if at == window_memory() {
            assert!(frees.is_empty(), "{what}: the caller's memory is freed");
        } else {
            assert!(frees.len() == 1 && Some(frees[0]) > report, "{what}: {at:#x} freed at {frees:?}: {told:x?}");
        }
    }
}

#[test]
fn a_destroyed_window_reports_each_of_its_buffers_once() {
    for ring in [3, 4] {
        for swaps in 0..=ring {
            for left in [false, true] {
                told_of_every_buffer(ring, swaps, left);
            }
        }
    }
}

/// The next window on the caller's memory keeps no depth and stencil of the
/// last one, whichever buffer that one was destroyed with.
#[test]
fn a_second_window_on_the_same_memory_starts_fresh() {
    for with_draw in [false, true] {
        for swaps in 0..=3 {
            let what = format!("{swaps} swaps, with a draw: {with_draw}");
            let t = stage(3);
            let s = t.window();
            frame(with_draw);
            for _ in 0..swaps {
                t.swap(s);
                frame(with_draw);
            }
            t.destroy(s);
            let s = t.window();
            let found = kept(window_memory());
            println!("{what}: the second window at {:#x} finds {found:?}", window_memory());
            assert_eq!(found, None, "{what}: the second window finds the first one's depth and stencil");
            frame(with_draw);
            t.destroy(s);
        }
    }
}
