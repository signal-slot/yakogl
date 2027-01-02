// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): the state
//! after a failed allocation of depth storage (issue #24).
//!
//! - glRenderbufferStorage of a depth or stencil format that gives
//!   GL_OUT_OF_MEMORY leaves no storage: a framebuffer that uses the
//!   renderbuffer is GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, and glClear is
//!   GL_INVALID_FRAMEBUFFER_OPERATION;
//! - new depth storage of a window or pbuffer whose clear fails is not used,
//!   old pool bytes would show: the surface is EGL_BAD_ALLOC; the core's own
//!   entries refuse as they do with no memory. Nothing stays allocated.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_storage_state_after_oom
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::GLES_SURF_RGBA8888;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::owned::{self, Kind};

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The size an allocation of which fails (0: none).
    refuse: usize,
    /// The size an allocation of which has no CPU view, so that it is zeroed
    /// through `gpu_write`, which refuses it (0: none).
    unwritable: usize,
    /// How often `gpu_write` refused.
    refused_writes: usize,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        if size == p.refuse {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let impl_ = mem.as_mut_ptr() as *mut c_void;
        let cpu = if size == p.unwritable { core::ptr::null_mut() } else { impl_ };
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_ } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// The window's pages: host memory of their own, never freed by the library.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        let gpu = unsafe {
            (*out).phys = phys;
            (*out).gpu
        };
        with_platform(|p| p.allocs.remove(&gpu).map(core::mem::forget));
    }
    rc
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

/// Only an allocation without a CPU view is written through here.
unsafe extern "C" fn p_gpu_write(_mem: *mut OsalGpuMem, _off: usize, _src: *const c_void, _n: usize) -> i32 {
    with_platform(|p| p.refused_writes += 1);
    -5
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: Some(p_map_phys),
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
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, an
/// initialised EGL and an ES 3 context (not yet current).
fn on_gc7000(case: impl FnOnce(EGLDisplay, EGLContext)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let (dpy, ctx) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, config(dpy), core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        (dpy, ctx)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy, ctx)));
    // SAFETY: a live display.
    unsafe {
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        p.refuse = 0;
        p.unwritable = 0;
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// The single-sampled RGBA8888 config with depth.
fn config(dpy: EGLDisplay) -> EGLConfig {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        all[..n as usize]
            .iter()
            .copied()
            .find(|&c| {
                let get = |a| {
                    let mut v = 0;
                    assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
                    v
                };
                get(EGL_SAMPLES) <= 1 && get(EGL_RED_SIZE) == 8 && get(EGL_DEPTH_SIZE) == 24
            })
            .expect("a config")
    }
}

const W: u32 = 70;
const H: u32 = 37;

/// The bytes of the depth storage of a `w` x `h` image.
fn depth_bytes(w: u32, h: u32) -> usize {
    owned::depth_layout(Kind::Tex2D, w, h, 1, 1).expect("an owned depth layout").bytes as usize
}

fn pbuffer(dpy: EGLDisplay) -> EGLSurface {
    let list = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
    // SAFETY: an EGL_NONE-terminated list.
    unsafe { eglCreatePbufferSurface(dpy, config(dpy), list.as_ptr()) }
}

fn window(dpy: EGLDisplay) -> EGLSurface {
    let mut win = GlesNativeWindow {
        phys: 0x8000_0000,
        width: W,
        height: H,
        stride_bytes: W * 4,
        format: GLES_NATIVE_FORMAT_RGBA8888,
    };
    // SAFETY: a native window description, read during the call.
    unsafe { eglCreateWindowSurface(dpy, config(dpy), &mut win, core::ptr::null()) }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// A depth or stencil renderbuffer that had storage and lost it to a refused
/// larger one makes its framebuffer incomplete, beside a complete colour
/// attachment and alone; new storage makes it complete again.
#[test]
fn a_depth_renderbuffer_without_storage_is_an_incomplete_attachment() {
    const CASES: [(GLenum, GLenum); 5] = [
        (GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT),
        (GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT),
        (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT),
        (GL_DEPTH24_STENCIL8, GL_STENCIL_ATTACHMENT),
        (GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT),
    ];
    on_gc7000(|dpy, ctx| {
        let s = pbuffer(dpy);
        // SAFETY: a live surface and context.
        unsafe { assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1) };
        for (format, attachment) in CASES {
            for with_colour in [true, false] {
                let what = format!("0x{format:x} at 0x{attachment:x}, colour {with_colour}");
                let mut fb = 0;
                let mut rb = [0; 2];
                // SAFETY: plain GL calls.
                unsafe {
                    glGenFramebuffers(1, &mut fb);
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glGenRenderbuffers(2, rb.as_mut_ptr());
                    if with_colour {
                        glBindRenderbuffer(GL_RENDERBUFFER, rb[1]);
                        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W as GLsizei, H as GLsizei);
                        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb[1]);
                    }
                    glBindRenderbuffer(GL_RENDERBUFFER, rb[0]);
                    glRenderbufferStorage(GL_RENDERBUFFER, format, W as GLsizei, H as GLsizei);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, rb[0]);
                    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
                    assert_eq!(err(), GL_NO_ERROR, "{what}");

                    with_platform(|p| p.refuse = depth_bytes(200, 130));
                    glRenderbufferStorage(GL_RENDERBUFFER, format, 200, 130);
                    with_platform(|p| p.refuse = 0);
                    assert_eq!(err(), GL_OUT_OF_MEMORY, "{what}");
                    assert_eq!(
                        glCheckFramebufferStatus(GL_FRAMEBUFFER),
                        GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
                        "{what}"
                    );
                    glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
                    assert_eq!(err(), GL_INVALID_FRAMEBUFFER_OPERATION, "{what}");

                    glRenderbufferStorage(GL_RENDERBUFFER, format, W as GLsizei, H as GLsizei);
                    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
                    assert_eq!(err(), GL_NO_ERROR, "{what}");
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glDeleteFramebuffers(1, &fb);
                    glDeleteRenderbuffers(2, rb.as_ptr());
                }
            }
        }
    });
}

/// A window or pbuffer whose new depth storage cannot be zeroed is
/// EGL_BAD_ALLOC and keeps nothing.
#[test]
fn a_refused_clear_of_the_surface_s_depth_is_bad_alloc() {
    for (what, create) in [("window", window as fn(EGLDisplay) -> EGLSurface), ("pbuffer", pbuffer)] {
        on_gc7000(|dpy, _| {
            let before = live();
            let writes = with_platform(|p| {
                p.unwritable = depth_bytes(W, H);
                p.refused_writes
            });
            let s = create(dpy);
            // SAFETY: a plain EGL call.
            assert_eq!((s.is_null(), unsafe { eglGetError() }), (true, EGL_BAD_ALLOC), "{what}");
            assert!(with_platform(|p| p.refused_writes) > writes, "{what}: the clear was tried");
            assert_eq!(live(), before, "{what}: nothing kept");
            with_platform(|p| p.unwritable = 0);
            assert!(!create(dpy).is_null(), "{what}: the display goes on");
        });
    }
}

/// The GL core's own entries answer a refused clear as a refused allocation:
/// gl_context_create makes a context with no default surface,
/// gl_context_create_for_surface none, and gl_context_bind_surface is
/// -ENOMEM and leaves the surface bound before.
#[test]
fn a_refused_clear_on_the_core_s_own_path_is_a_refused_allocation() {
    on_gc7000(|_, _| {
        /* the caller's colour buffer, allocated before the refusal starts */
        let mut colour = OsalGpuMem::ZERO;
        let size = 64 * 1024;
        // SAFETY: a writable descriptor.
        assert_eq!(unsafe { p_gpu_alloc(0x1_0000_0000, size, 0, &mut colour) }, 0);
        let bind = |colour: &mut OsalGpuMem, w, h| {
            // SAFETY: a live buffer of at least w x h pixels.
            unsafe { context::gl_context_bind_surface(colour, w, h, GLES_SURF_RGBA8888, 1) }
        };

        let before = live();
        with_platform(|p| p.unwritable = depth_bytes(W, H));
        // SAFETY: the C entries, as a caller uses them.
        unsafe {
            let c = context::gl_context_create(W, H);
            assert!(!c.is_null());
            assert!(!(*c).default_surface_valid, "no default surface");
            assert_eq!(live(), before, "gl_context_create: nothing kept");
            context::gl_context_destroy(c);

            let c =
                context::gl_context_create_for_surface(&mut colour, W, H, GLES_SURF_RGBA8888, 1, context::GROUP_NONE);
            assert!(c.is_null(), "gl_context_create_for_surface");
            assert_eq!(live(), before, "gl_context_create_for_surface: nothing kept");

            with_platform(|p| p.unwritable = 0);
            let c =
                context::gl_context_create_for_surface(&mut colour, 16, 16, GLES_SURF_RGBA8888, 1, context::GROUP_NONE);
            assert!(!c.is_null());
            let bound = live();
            with_platform(|p| p.unwritable = depth_bytes(W, H));
            assert_eq!(bind(&mut colour, W, H), -12, "gl_context_bind_surface");
            assert_eq!(((*c).target_w, (*c).target_h), (16, 16), "the previous surface stays");
            assert_eq!(live(), bound, "gl_context_bind_surface: nothing kept, nothing freed");
            with_platform(|p| p.unwritable = 0);
            assert_eq!(bind(&mut colour, W, H), 0);
            context::gl_context_destroy(c);
        }
    });
}
