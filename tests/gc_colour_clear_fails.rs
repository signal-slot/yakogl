// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): new colour
//! storage whose clear fails is not handed out, old pool bytes would show
//! (issue #24). The allocation is returned, once, and the call fails as it
//! does when the allocation is refused:
//!
//! - a pbuffer is EGL_BAD_ALLOC;
//! - gl_context_create makes a context with no default surface;
//! - glRenderbufferStorage(Multisample) is GL_OUT_OF_MEMORY and the
//!   renderbuffer has no storage: a framebuffer that uses it is
//!   GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT (depth the same).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_colour_clear_fails
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The size an allocation of which has no CPU view, so that it is zeroed
    /// through `gpu_write`, which refuses it (0: none).
    unwritable: usize,
    /// The next allocation is such a one, whatever its size.
    unwritable_next: bool,
    /// How often `gpu_write` refused.
    refused_writes: usize,
    /// Frees of memory that was not allocated (or was freed already).
    bad_frees: usize,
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
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let impl_ = mem.as_mut_ptr() as *mut c_void;
        let next = core::mem::take(&mut p.unwritable_next);
        let cpu = if next || size == p.unwritable { core::ptr::null_mut() } else { impl_ };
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
        /* an empty descriptor is a no-op (include/gles_osal.h, gpu_free) */
        if !(m.cpu.is_null() && m.gpu == 0 && m.size == 0 && m.impl_.is_null()) {
            with_platform(|p| match p.allocs.remove(&m.gpu) {
                Some(b) => core::mem::forget(b),
                None => p.bad_frees += 1,
            });
        }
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
        p.unwritable = 0;
        p.unwritable_next = false;
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert_eq!(with_platform(|p| core::mem::take(&mut p.bad_frees)), 0, "an allocation returned twice");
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

fn pbuffer(dpy: EGLDisplay) -> EGLSurface {
    let list = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
    // SAFETY: an EGL_NONE-terminated list.
    unsafe { eglCreatePbufferSurface(dpy, config(dpy), list.as_ptr()) }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// The bytes of the RGBA8888 colour of a `W` x `H` surface.
fn colour_bytes() -> usize {
    context::linear_surface_bytes(W, H, 4)
}

#[test]
fn a_refused_clear_of_a_pbuffer_s_colour_is_bad_alloc() {
    on_gc7000(|dpy, _| {
        let before = live();
        let writes = with_platform(|p| {
            p.unwritable = colour_bytes();
            p.refused_writes
        });
        let s = pbuffer(dpy);
        // SAFETY: a plain EGL call.
        assert_eq!((s.is_null(), unsafe { eglGetError() }), (true, EGL_BAD_ALLOC));
        assert!(with_platform(|p| p.refused_writes) > writes, "the clear was tried");
        assert_eq!(live(), before, "nothing kept");
        with_platform(|p| p.unwritable = 0);
        assert!(!pbuffer(dpy).is_null(), "the display goes on");
    });
}

#[test]
fn a_refused_clear_of_the_default_surface_leaves_the_context_without_one() {
    on_gc7000(|_, _| {
        let before = live();
        let writes = with_platform(|p| {
            p.unwritable = colour_bytes();
            p.refused_writes
        });
        // SAFETY: the C entries, as a caller uses them.
        unsafe {
            let c = context::gl_context_create(W, H);
            assert!(!c.is_null());
            assert!(!(*c).default_surface_valid && !(*c).default_surface_owned, "no default surface");
            assert!(with_platform(|p| p.refused_writes) > writes, "the clear was tried");
            assert_eq!(live(), before, "nothing kept");
            context::gl_context_destroy(c);
            assert_eq!(live(), before);

            with_platform(|p| p.unwritable = 0);
            let c = context::gl_context_create(W, H);
            assert!((*c).default_surface_valid);
            context::gl_context_destroy(c);
        }
    });
}

/// New renderbuffer storage, over none and over old storage, whose clear
/// fails is returned.
#[test]
fn a_refused_clear_of_a_renderbuffer_leaves_no_storage() {
    const CASES: [(GLenum, GLenum, GLsizei); 5] = [
        (GL_RGBA8, GL_COLOR_ATTACHMENT0, 0),
        (GL_RGB565, GL_COLOR_ATTACHMENT0, 0),
        (GL_RGBA16F, GL_COLOR_ATTACHMENT0, 0),
        (GL_RGBA8, GL_COLOR_ATTACHMENT0, 1),
        (GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, 0),
    ];
    on_gc7000(|dpy, ctx| {
        let s = pbuffer(dpy);
        // SAFETY: a live surface and context.
        unsafe { assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1) };
        for (format, attachment, samples) in CASES {
            for over_storage in [false, true] {
                let what = format!("0x{format:x}, {samples} samples, over storage {over_storage}");
                let storage = |w: u32, h: u32| {
                    // SAFETY: a plain GL call.
                    unsafe {
                        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w as GLsizei, h as GLsizei)
                    }
                };
                let (mut fb, mut rb) = (0, 0);
                // SAFETY: plain GL calls; one pixel of room.
                unsafe {
                    glGenFramebuffers(1, &mut fb);
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glGenRenderbuffers(1, &mut rb);
                    glBindRenderbuffer(GL_RENDERBUFFER, rb);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, rb);
                    let before = live();
                    if over_storage {
                        storage(16, 16);
                        assert_eq!(err(), GL_NO_ERROR, "{what}");
                    }
                    let writes = with_platform(|p| {
                        p.unwritable_next = true;
                        p.refused_writes
                    });
                    storage(W, H);
                    assert_eq!(err(), GL_OUT_OF_MEMORY, "{what}");
                    assert!(with_platform(|p| p.refused_writes) > writes, "{what}: the clear was tried");
                    assert_eq!(live(), before, "{what}: nothing kept");
                    assert_eq!(
                        glCheckFramebufferStatus(GL_FRAMEBUFFER),
                        GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
                        "{what}"
                    );
                    let mut pixel = [0u8; 4];
                    glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel.as_mut_ptr().cast());
                    assert_eq!(err(), GL_INVALID_FRAMEBUFFER_OPERATION, "{what}");

                    storage(W, H);
                    assert_eq!(err(), GL_NO_ERROR, "{what}");
                    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glDeleteFramebuffers(1, &fb);
                    glDeleteRenderbuffers(1, &rb);
                }
            }
        }
    });
}
