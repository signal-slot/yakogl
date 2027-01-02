// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A glClear parked on a framebuffer that was left (`draw::flush_parked_clear`)
//! goes out when `eglCreateImageKHR` makes an image of one of its
//! renderbuffers (issue #24). From then on the storage has other names: an
//! upload through a sibling texture needs no framebuffer rebind, and a clear
//! still parked then would be emitted at a later rebind, over the upload.
//!
//! - the upload through the sibling is what the renderbuffer reads back;
//! - a refused eglCreateImage leaves the clear parked and submits nothing.
//!
//! The back end is a stand-in whose renderbuffers are linear rows and whose
//! GPU carries out the clears of the draws it was handed at the next kick, on
//! host memory. The EGL and the GL core are the real ones.
//!
//! HOST-ONLY: not a board result.
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_image_parked_clear
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{self, GlesDraw, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER};
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ---------------------------------- */

/// A clear of a draw the back end holds: the target (tight RGBA8 rows) and
/// the texel it writes.
struct Clear {
    gpu: u64,
    w: u32,
    h: u32,
    texel: [u8; 4],
}

#[derive(Default)]
struct Fake {
    recorded: Vec<Clear>,
    /// Draws handed to the back end.
    draws: u32,
    kicks: u32,
}

static FAKE: Mutex<Fake> = Mutex::new(Fake { recorded: Vec::new(), draws: 0, kicks: 0 });

fn fake<R>(f: impl FnOnce(&mut Fake) -> R) -> R {
    f(&mut FAKE.lock().unwrap_or_else(|e| e.into_inner()))
}

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

/// Zeroed memory, kept for the process: no address comes twice.
fn host_memory(size: usize) -> u64 {
    Box::leak(vec![0u64; size.div_ceil(8) + 512].into_boxed_slice()).as_ptr().addr().next_multiple_of(4096) as u64
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = host_memory(size);
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p, phys: p, size, impl_: p as *mut c_void } };
    0
}

unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

unsafe extern "C" fn b_init() -> i32 {
    0
}

unsafe extern "C" fn b_heap_base(heap: u32) -> u64 {
    match heap {
        GLES_HEAP_SHADER => 0x1000_0000,
        GLES_HEAP_PROGRAM => 0x2000_0000,
        _ => 0x4000_0000,
    }
}

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a valid draw.
    let d = unsafe { &*d };
    fake(|f| {
        f.draws += 1;
        if d.do_clear {
            assert_eq!(d.target_pitch, 0, "tight rows");
            let texel = d.clear_rgba.map(|v| (v * 255.0) as u8);
            f.recorded.push(Clear { gpu: d.target_gpu, w: d.target_w, h: d.target_h, texel });
        }
    });
    0
}

/// A kick: the GPU carries out the clears recorded so far.
unsafe extern "C" fn b_flush() -> i32 {
    fake(|f| {
        f.kicks += 1;
        for c in f.recorded.drain(..) {
            // SAFETY: the renderbuffer's host memory, never freed.
            let texels =
                unsafe { core::slice::from_raw_parts_mut(c.gpu as usize as *mut [u8; 4], (c.w * c.h) as usize) };
            texels.fill(c.texel);
        }
    });
    0
}

unsafe extern "C" fn b_finish_previous() -> i32 {
    0
}

unsafe extern "C" fn b_kick_id() -> u32 {
    fake(|f| f.kicks + 1)
}

unsafe extern "C" fn b_kick_pending(id: u32) -> bool {
    fake(|f| id > f.kicks)
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"egl_image_parked_clear".as_ptr(),
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_flush),
    finish: Some(b_flush),
    finish_previous: Some(b_finish_previous),
    kick_id: Some(b_kick_id),
    kick_pending: Some(b_kick_pending),
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/* ---- the application ------------------------------------------------------ */

/// The EGL state, the tables and the fake are the process's: one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

const W: GLsizei = 16;
const H: GLsizei = 8;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

struct App {
    dpy: EGLDisplay,
    _serial: MutexGuard<'static, ()>,
}

impl App {
    /// A current ES 3 context on a pbuffer.
    fn new() -> App {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        fake(|f| *f = Fake::default());
        let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let pb = [EGL_WIDTH, W, EGL_HEIGHT, H, EGL_NONE];
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        // SAFETY: one test at a time (SERIAL); the tables are static; every
        // pointer passed is live for its call.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let dpy = eglGetDisplay(null_mut());
            assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
            let (mut cfg, mut n) = (null_mut(), 0);
            assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1);
            let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
            let c = eglCreateContext(dpy, cfg, null_mut(), ctx_list.as_ptr());
            assert_eq!(eglMakeCurrent(dpy, s, s, c), 1);
            App { dpy, _serial: serial }
        }
    }

    /// `eglCreateImageKHR` of renderbuffer `rb`: the image (null when
    /// refused) and the EGL error.
    fn image_of(&self, rb: GLuint) -> (EGLImage, EGLint) {
        // SAFETY: the current context's object; no attribute list.
        unsafe {
            let img = eglCreateImageKHR(
                self.dpy,
                eglGetCurrentContext(),
                EGL_GL_RENDERBUFFER as EGLenum,
                rb as usize as EGLClientBuffer,
                null(),
            );
            (img, eglGetError())
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: as in `new`. It destroys the surfaces and contexts left.
        unsafe { eglTerminate(self.dpy) };
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// A new framebuffer, left bound, whose colour is a new renderbuffer;
/// `samples` is what glRenderbufferStorageMultisample is asked for.
fn target(samples: Option<GLsizei>) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls; room for one name each.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        match samples {
            Some(n) => glRenderbufferStorageMultisample(GL_RENDERBUFFER, n, GL_RGBA8, W, H),
            None => glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W, H),
        }
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("a framebuffer");
    (fb, rb)
}

/// A red clear of `fb` left for `other`: parked, nothing handed to the back end.
fn park_red(fb: GLuint, other: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glBindFramebuffer(GL_FRAMEBUFFER, other);
    }
    no_error("the clear");
    assert_eq!(fake(|f| f.draws), 0, "the clear is parked");
}

/// Every texel of `fb`, as glReadPixels gives it.
fn read(fb: GLuint) -> Vec<u8> {
    let mut px = vec![0u8; (W * H * 4) as usize];
    // SAFETY: plain GL calls; room for W x H RGBA8 texels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    px
}

#[test]
fn an_upload_through_a_sibling_is_not_overwritten_by_the_parked_clear() {
    let app = App::new();
    let (other, _) = target(None);
    let (fb, rb) = target(None);
    park_red(fb, other);

    let (img, err) = app.image_of(rb);
    assert!(!img.is_null(), "0x{err:x}");

    /* no framebuffer is bound between the image and the upload */
    let green = GREEN.repeat((W * H) as usize);
    let mut t = 0;
    // SAFETY: plain GL calls; a live image; W x H RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, green.as_ptr().cast());
    }
    no_error("the upload through the sibling");

    assert_eq!(read(fb), green, "the upload is later than the clear");
}

/// The clear itself is not lost: with no upload, it is what is read.
#[test]
fn the_clear_reaches_the_renderbuffer_of_an_image() {
    let app = App::new();
    let (other, _) = target(None);
    let (fb, rb) = target(None);
    park_red(fb, other);
    assert!(!app.image_of(rb).0.is_null());
    assert_eq!(read(fb), RED.repeat((W * H) as usize));
}

#[test]
fn a_refused_image_submits_nothing() {
    let app = App::new();
    let (other, _) = target(None);
    let (fb, rb) = target(Some(1));
    park_red(fb, other);
    let kicks = fake(|f| f.kicks);
    for name in [rb, 0, 1000] {
        let (img, err) = app.image_of(name);
        assert!(img.is_null(), "renderbuffer {name}");
        assert_eq!(err, EGL_BAD_PARAMETER, "renderbuffer {name}");
        assert_eq!(fake(|f| (f.draws, f.kicks)), (0, kicks), "renderbuffer {name}");
    }
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    assert_eq!(fake(|f| f.draws), 1, "the clear was still parked");
}
