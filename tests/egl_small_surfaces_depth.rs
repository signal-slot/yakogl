// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! Two EGL surfaces whose colour buffers lie in one 4 KiB page keep a depth
//! and stencil of their own.
//!
//! A back end keeps a window surface's depth/stencil under an id the GL core
//! makes of the colour buffer's address (`context::ds_window_id`). The V3D's
//! allocators place a block under a page on 256 bytes and the Vivante's on 64,
//! so two small pbuffers can share a page. Here they do: [`packed_alloc`]
//! carves the surfaces out of one page on the V3D's 256-byte granule, and everything else
//! goes to the rig's own allocator. (The PowerVR's and the Mali's allocators
//! hand out whole pages; the same placement asks their back ends the same
//! question.)
//!
//! EGL, the GL core and the back end are the real ones, over a stand-in OSAL
//! that renders nothing. A whole clear is a value every back end remembers, and
//! its `depth_resolve` / `stencil_resolve` say what it holds for a surface. The
//! Vivante has no such entries, since the surface holds the storage itself:
//! there the depth surface each draw names is compared.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test egl_small_surfaces_depth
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

/* ---- the back ends' rigs: `base()` installs one, its OSAL and its table ----- */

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

/// The Vivante's table with each draw's depth surface noted before it draws.
#[cfg(feature = "gpu-vivante")]
static DEPTH_OF_DRAWS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
#[cfg(feature = "gpu-vivante")]
fn base() -> std::sync::MutexGuard<'static, ()> {
    use yakogl::backend::GlesDraw;
    use yakogl::vivante::backend::yakogl_backend_vivante;
    unsafe extern "C" fn draw(d: *const GlesDraw) -> i32 {
        // SAFETY: the GL core's live draw, passed on.
        unsafe {
            DEPTH_OF_DRAWS.lock().unwrap_or_else(|e| e.into_inner()).push((*d).depth_owned_gpu);
            yakogl_backend_vivante.draw.expect("a draw entry")(d)
        }
    }
    // SAFETY: a copy of a static table of plain data; leaked, so it outlives
    // every call through it.
    let mut t = unsafe { core::ptr::read(&yakogl_backend_vivante) };
    t.draw = Some(draw);
    host::install(Box::leak(Box::new(t)))
}

/* ---- the shared page -------------------------------------------------------- */

/// The surfaces' side: a colour buffer far under a page on every back end.
const SIDE: u32 = 8;
/// The V3D allocators' granule (src/osal/v3d_granules.h).
const GRANULE: usize = 256;

/// The depth a draw leaves in the V3D 4.2's stand-in.
#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
const DRAWN: f32 = 0.5;

/// The page the surfaces are carved from, while one is made.
struct Page {
    mem: OsalGpuMem,
    used: usize,
    open: bool,
}
// SAFETY: a descriptor of memory the rig never gives back; the tests take turns.
unsafe impl Send for Page {}

static PAGE: Mutex<Option<Page>> = Mutex::new(None);
/// The rig's own ops, under the packing ones.
static RIG_OPS: Mutex<Option<&'static OsalOps>> = Mutex::new(None);

fn rig_ops() -> &'static OsalOps {
    RIG_OPS.lock().unwrap_or_else(|e| e.into_inner()).expect("the rig's ops")
}

unsafe extern "C" fn packed_alloc(heap: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size < 4096 {
        if let Some(p) = PAGE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().filter(|p| p.open) {
            let at = p.used;
            assert!(at + size <= 4096, "the page holds the test's surfaces");
            p.used += size.next_multiple_of(GRANULE);
            let cpu = p.mem.cpu.wrapping_byte_add(at);
            // SAFETY: the caller passes a writable descriptor.
            unsafe {
                *out = OsalGpuMem { cpu, gpu: p.mem.gpu + at as u64, phys: p.mem.phys + at as u64, size, impl_: cpu }
            };
            return 0;
        }
    }
    // SAFETY: the caller's contract, passed on.
    unsafe { rig_ops().gpu_alloc.expect("an allocator")(heap, size, flags, out) }
}

unsafe extern "C" fn packed_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let gpu = unsafe { (*mem).gpu };
    let ours =
        PAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|p| gpu & !4095 == p.mem.gpu && gpu != 0);
    if ours {
        // SAFETY: as above; the page stays the test's.
        unsafe { *mem = OsalGpuMem::ZERO };
        return 0;
    }
    // SAFETY: the caller's contract, passed on.
    unsafe { rig_ops().gpu_free.expect("a free")(mem) }
}

/// eglInitialize wants an `init` entry; the V3D 7.1's rig has none.
unsafe extern "C" fn no_init(_arg: *mut c_void) -> i32 {
    0
}

/// Put the packing ops over the rig's, with a page of the rig's memory.
fn pack_surfaces() {
    let ops = osal::ops().expect("the rig's ops");
    if ops.gpu_alloc.map(|f| f as usize) != Some(packed_alloc as *const () as usize) {
        *RIG_OPS.lock().unwrap_or_else(|e| e.into_inner()) = Some(ops);
        // SAFETY: a table of plain function pointers; the copy is leaked.
        let mut t = unsafe { core::ptr::read(ops) };
        t.gpu_alloc = Some(packed_alloc);
        t.gpu_free = Some(packed_free);
        t.init = t.init.or(Some(no_init));
        // SAFETY: the leaked table outlives its use; the tests take turns.
        unsafe { osal_set_ops(Box::leak(Box::new(t))) };
    }
    let heap = yakogl::backend::heap_base(yakogl::backend::GLES_HEAP_DATA);
    let mut mem = OsalGpuMem::ZERO;
    // SAFETY: a live out-parameter.
    assert_eq!(unsafe { rig_ops().gpu_alloc.expect("an allocator")(heap, 4096, 0, &mut mem) }, 0);
    assert_eq!(mem.gpu % 4096, 0, "a whole page");
    *PAGE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Page { mem, used: 0, open: false });
}

/* ---- EGL: two pbuffers in the page, one context ------------------------------- */

struct Two<G> {
    dpy: EGLDisplay,
    ctx: EGLContext,
    a: EGLSurface,
    b: EGLSurface,
    /// The colour buffers' GPU addresses.
    at: [u64; 2],
    /// The rig; it goes after eglTerminate ([`Drop`]).
    _rig: G,
}

fn two() -> Two<impl Sized> {
    let rig = base();
    #[rustfmt::skip]
    let want = [
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_DEPTH_SIZE, 24, EGL_STENCIL_SIZE, 8,
        EGL_SAMPLES, 0, EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_NONE,
    ];
    let size = [EGL_WIDTH, SIDE as EGLint, EGL_HEIGHT, SIDE as EGLint, EGL_NONE];
    let version = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
    // SAFETY: the rig holds the file's lock; every pointer is live for its call.
    unsafe {
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        pack_surfaces();
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
        let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config with D24S8");
        let open = |on| PAGE.lock().unwrap().as_mut().unwrap().open = on;
        open(true);
        let (a, b) =
            (eglCreatePbufferSurface(dpy, cfg, size.as_ptr()), eglCreatePbufferSurface(dpy, cfg, size.as_ptr()));
        open(false);
        assert!(!a.is_null() && !b.is_null(), "{:#x}", eglGetError());
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), version.as_ptr());
        assert!(!ctx.is_null(), "{:#x}", eglGetError());
        let mut t = Two { dpy, ctx, a, b, at: [0; 2], _rig: rig };
        for (i, s) in [a, b].into_iter().enumerate() {
            t.current(s);
            t.at[i] = context::current().expect("a current context").default_surface.gpu;
        }
        assert_ne!(t.at[0], t.at[1], "two buffers");

        assert_eq!(t.at[0] >> 12, t.at[1] >> 12, "the two lie in one page");
        t.current(a);
        t
    }
}

impl<G> Drop for Two<G> {
    fn drop(&mut self) {
        // SAFETY: a live display.
        unsafe { eglTerminate(self.dpy) };
    }
}

impl<G> Two<G> {
    fn current(&self, s: EGLSurface) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, s, s, self.ctx) }, 1);
    }

    fn destroy(&self, s: EGLSurface) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglDestroySurface(self.dpy, s) }, 1);
    }
}

#[cfg(not(feature = "gpu-vivante"))]
fn clear(depth: f32, stencil: i32) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(depth);
        glClearStencil(stencil);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "the clear");
    }
}

/// One triangle over the whole surface, tested against the depth and written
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

/* ---- the ids ------------------------------------------------------------------- */

/// Every 64-byte block of a page (the finest any allocator places a surface at)
/// has an id of its own, a window's, apart from the next page's.
#[test]
fn the_blocks_of_a_page_have_ids_of_their_own() {
    for page in [0x1000u64, 0x0123_4000, 0xffff_e000, 0x80_0000_1000, 0x7fff_f000_0000] {
        let mut ids: Vec<u32> = (0..128).map(|i| context::ds_window_id(page + 64 * i)).collect();
        assert!(ids.iter().all(|&id| context::ds_id_is_window(id) && !context::ds_id_is_texture(id)));
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 128, "the two pages at {page:#x}");
    }
}

/* ---- the contents ---------------------------------------------------------------- */

/// What the back end keeps for the surface at `gpu`: its depth and stencil,
/// the same in every pixel; None when it keeps nothing. The V3D 7.1 has no
/// `stencil_resolve`: its stencil, which lies in the depth's buffer, is `of`'s.
#[cfg(not(feature = "gpu-vivante"))]
fn kept(gpu: u64, of: u8) -> Option<(f32, u8)> {
    let id = context::ds_window_id(gpu);
    let n = (SIDE * SIDE) as usize;
    let (mut z, mut s) = (vec![-1.0f32; n], vec![of; n]);
    // SAFETY: the rig's table; `SIDE` rows of `SIDE` floats and bytes.
    let (rz, rs) = unsafe {
        let t = &*yakogl::backend::g_backend;
        let rz = t.depth_resolve.expect("depth_resolve")(id, z.as_mut_ptr(), SIDE, SIDE, SIDE);
        (rz, t.stencil_resolve.map_or(rz, |f| f(id, s.as_mut_ptr(), SIDE, SIDE, SIDE)))
    };
    if (rz, rs) == (1, 1) {
        return None;
    }
    assert_eq!((rz, rs), (0, 0), "the planes of {id:#x} are read");
    assert!(z.iter().all(|v| (v - z[0]).abs() < 1e-6) && s.iter().all(|&v| v == s[0]), "{z:?} {s:?}");
    Some(((z[0] * 1024.0).round() / 1024.0, s[0]))
}

/// The surface at `gpu` keeps `depth` and `stencil`.
#[cfg(not(feature = "gpu-vivante"))]
#[track_caller]
fn holds(gpu: u64, depth: f32, stencil: u8, what: &str) {
    assert_eq!(kept(gpu, stencil), Some((depth, stencil)), "{what}");
}

#[cfg(not(feature = "gpu-vivante"))]
#[test]
fn a_clear_of_one_leaves_the_others_depth_and_stencil() {
    let t = two();
    clear(0.25, 0x11);
    t.current(t.b);
    clear(0.75, 0x22);
    t.current(t.a);
    holds(t.at[0], 0.25, 0x11, "the first surface's");
    holds(t.at[1], 0.75, 0x22, "the second surface's");
}

#[cfg(not(feature = "gpu-vivante"))]
#[test]
fn a_depth_tested_draw_into_one_leaves_the_others_depth_and_stencil() {
    let t = two();
    clear(0.25, 0x11);
    t.current(t.b);
    draw();
    t.current(t.a);
    holds(t.at[0], 0.25, 0x11, "the first surface's");
}

#[cfg(not(feature = "gpu-vivante"))]
#[test]
fn destroying_one_leaves_the_others_depth_and_stencil() {
    let t = two();
    clear(0.25, 0x11);
    t.current(t.b);
    clear(0.75, 0x22);
    t.current(t.a);
    t.destroy(t.b);
    assert_eq!(kept(t.at[1], 0), None, "the destroyed surface's went");
    holds(t.at[0], 0.25, 0x11, "the live surface's stayed");
    /* and it goes on */
    draw();
    clear(0.5, 0x33);
    holds(t.at[0], 0.5, 0x33, "its next clear");
    t.destroy(t.a);
    assert_eq!(kept(t.at[0], 0), None);
}

/// The Vivante keeps no plane by id: each surface holds its storage, and a draw
/// names the storage of the surface it goes to, also when the other one went.
#[cfg(feature = "gpu-vivante")]
#[test]
fn each_surface_draws_with_the_depth_storage_it_holds() {
    let t = two();
    let of = |s| {
        t.current(s);
        DEPTH_OF_DRAWS.lock().unwrap().clear();
        draw();
        let mut seen = DEPTH_OF_DRAWS.lock().unwrap().clone();
        seen.dedup();
        assert_eq!(seen.len(), 1, "one depth surface: {seen:x?}");
        seen[0]
    };
    let (a, b) = (of(t.a), of(t.b));
    assert!(a != 0 && b != 0 && a != b, "{a:#x} {b:#x}");
    assert_eq!(of(t.a), a, "the same after the switch and back");
    t.destroy(t.b);
    assert_eq!(of(t.a), a, "and after the other surface went");
}
