// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! `eglCreateImageKHR` refuses a multisampled renderbuffer with
//! EGL_BAD_PARAMETER (`egl::image_of_renderbuffer`; EGL 1.5 section 3.9 asks
//! for a "complete, nonzero, non-multisampled" one; issue #24).
//!
//! - 4x: on the GC7000UL's table, each colour format whose 4x storage is
//!   linear rows.
//! - 1 sample: only a back end that keeps no samples stores that
//!   (`msaa::stored_samples`). On the GC7000UL such a renderbuffer owns tiled
//!   storage (tests/gc_owned_rb_eglimage.rs has that case), so this one runs
//!   on a stand-in table whose renderbuffers are linear rows.
//!
//! Each case also takes an image of a single-sampled renderbuffer of linear
//! rows on the stand-in table, so the refusal is of the samples alone.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test egl_image_multisampled
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{g_backend, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in OSAL (as tests/gc_owned_rb_eglimage.rs) --------------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// This file records no draw, so nothing is submitted.
unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| p.faults.push("a submit, with no draw recorded".into()));
    -22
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

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// current EGL context (ES 3) on a pbuffer.
fn on_gc7000(case: impl FnOnce(EGLDisplay)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    // SAFETY: plain EGL calls with live handles; the lists are EGL_NONE-terminated.
    let (dpy, s, c) = unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1, "eglChooseConfig");
        assert_eq!(n, 1, "a pbuffer config");
        let pb = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
        let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
        assert!(!s.is_null(), "a pbuffer");
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let c = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
        assert!(!c.is_null(), "a context");
        assert_eq!(eglMakeCurrent(dpy, s, s, c), 1, "eglMakeCurrent");
        (dpy, s, c)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy)));
    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(dpy, c);
        eglDestroySurface(dpy, s);
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- the cases ----------------------------------------------------------- */

const W: GLsizei = 16;
const H: GLsizei = 8;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// Run `case` with a stand-in table installed: the GC7000UL's under another
/// name, so that renderbuffers are linear rows (`vivante/hooks.rs`), and
/// with no samples, as a back end without multisampling.
fn on_stand_in(case: impl FnOnce()) {
    // SAFETY: the table is a static of function pointers and plain values; the
    // copy is leaked. `on_gc7000`'s guard serialises every user of `g_backend`.
    unsafe {
        let real = g_backend;
        let mut t: YakoglBackend = core::ptr::read(real);
        t.name = c"stand-in".as_ptr();
        t.max_samples = 0;
        g_backend = Box::leak(Box::new(t));
        case();
        g_backend = real;
    }
}

/// A new renderbuffer of `format`; `samples` is what
/// glRenderbufferStorageMultisample is asked for, `None` glRenderbufferStorage.
fn new_rb(format: GLenum, samples: Option<GLsizei>) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        match samples {
            Some(n) => glRenderbufferStorageMultisample(GL_RENDERBUFFER, n, format, W, H),
            None => glRenderbufferStorage(GL_RENDERBUFFER, format, W, H),
        }
    }
    no_error("renderbuffer storage");
    rb
}

fn renderbuffer(name: GLuint) -> &'static context::GlRenderbuffer {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object")
}

/// `eglCreateImageKHR` of renderbuffer `rb` in the current context: the image
/// (null when refused) and the EGL error.
fn create(dpy: EGLDisplay, rb: GLuint) -> (EGLImage, EGLint) {
    // SAFETY: plain EGL calls with the live current context.
    unsafe {
        let img = eglCreateImageKHR(
            dpy,
            eglGetCurrentContext(),
            EGL_GL_RENDERBUFFER as EGLenum,
            rb as usize as EGLClientBuffer,
            core::ptr::null(),
        );
        (img, eglGetError())
    }
}

/// The image of `rb`, which stores `samples` samples in linear rows, is
/// refused and the renderbuffer is left as it was.
fn refused(dpy: EGLDisplay, rb: GLuint, samples: u8, what: &str) {
    let r = renderbuffer(rb);
    assert_eq!(r.samples, samples, "{what}: the stored samples");
    assert!(!r.mem.cpu.is_null(), "{what}: it has storage");
    let (img, err) = create(dpy, rb);
    assert!(img.is_null(), "{what}: an EGLImage of a multisampled renderbuffer");
    assert_eq!(err, EGL_BAD_PARAMETER, "{what}");
    no_error(what);
    assert!(!renderbuffer(rb).external, "{what}: the renderbuffer is no image's sibling");
    // SAFETY: a plain GL call with a live name.
    unsafe { glDeleteRenderbuffers(1, &rb) };
}

/// The control: a single-sampled renderbuffer of linear rows is a source,
/// whichever call gave it its storage.
fn single_sampled_is_a_source(dpy: EGLDisplay) {
    for samples in [None, Some(0)] {
        let rb = new_rb(GL_RGBA8, samples);
        assert_eq!(renderbuffer(rb).samples, 0);
        let (img, err) = create(dpy, rb);
        assert!(!img.is_null(), "{samples:?}: 0x{err:x}");
        // SAFETY: a live image of this display and a live name.
        unsafe {
            assert_eq!(eglDestroyImageKHR(dpy, img), 1);
            glDeleteRenderbuffers(1, &rb);
        }
    }
}

#[test]
fn a_4x_renderbuffer_is_refused() {
    on_gc7000(|dpy| {
        for format in
            [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGB8, GL_RGB565, GL_RGBA4, GL_RGB5_A1, GL_RG8, GL_R8, GL_RG16F]
        {
            refused(dpy, new_rb(format, Some(4)), 4, &format!("4x 0x{format:x}"));
        }
        on_stand_in(|| single_sampled_is_a_source(dpy));
    });
}

#[test]
fn a_one_sample_renderbuffer_is_refused() {
    on_gc7000(|dpy| {
        on_stand_in(|| {
            refused(dpy, new_rb(GL_RGBA8, Some(1)), 1, "one sample");
            single_sampled_is_a_source(dpy);
        });
    });
}
