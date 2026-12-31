// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): the colour
//! lists the core cannot draw are GL_FRAMEBUFFER_UNSUPPORTED
//! (`framebuffer::gc_colour_list_ok`, issue #24):
//!
//! - a linear external image (the storage of an application's buffer) beside
//!   a target whose tiled layout the back end owns, whichever comes first,
//!   as a texture and as a renderbuffer. An image that shares an owned
//!   texture's tiles is no such image, and two linear ones go together;
//! - with `msaa-fbo`, a 4x list with a half-float target beside a depth or
//!   stencil image or a target of another surface. RGBA16F, RGB16F and RG16F
//!   are one surface; R16F is its own. Without the feature every such
//!   renderbuffer stores one sample, and the same lists are complete.
//!
//! For each refused list: a draw, glClear and glClearBufferfv give
//! GL_INVALID_FRAMEBUFFER_OPERATION and nothing reaches the back end; each
//! target alone is complete and drawn; the framebuffer is complete again, and
//! drawn, once glDrawBuffers drops the partner (or the depth image is
//! detached). A 4x list with the required RGB10_A2 and no half float stays
//! complete.
//!
//! The stand-in GPU executes nothing: this file is about what is submitted.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_fbo_unsupported
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_fbo_unsupported
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/* ---- the stand-in OSAL (as tests/gc_owned_rb_eglimage.rs) ---------------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: usize,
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

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        if !p.allocs.contains_key(&k.stream_gpu) {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        }
        p.kicks += 1;
        p.fence += 1;
        p.fence
    })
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

/* ---- GL plumbing --------------------------------------------------------- */

const W: u32 = 32;
const H: u32 = 16;

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// A program that writes the first `n` draw buffers.
fn program(n: usize) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let outs: String = (0..n).map(|i| format!("layout(location = {i}) out vec4 o{i};\n")).collect();
    let sets: String = (0..n).map(|i| format!("o{i} = vec4(1.0, 0.5, 0.25, 1.0); ")).collect();
    let fs = format!("#version 300 es\nprecision highp float;\n{outs}void main() {{ {sets}}}\n");
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// A colour or depth/stencil image to attach.
#[derive(Clone, Copy, Debug)]
enum Image {
    Rb(GLuint),
    Tex(GLuint),
}

/// The draw buffer list that names every one of `n` colour attachments.
fn every(n: usize) -> Vec<GLenum> {
    (0..n as GLenum).map(|i| GL_COLOR_ATTACHMENT0 + i).collect()
}

/// A new framebuffer, left bound: `colour` on the colour points in order,
/// each a draw buffer, and `ds` at its points.
fn fbo(colour: &[Image], ds: &[(GLenum, GLuint)]) {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (&image, at) in colour.iter().zip(every(colour.len())) {
            match image {
                Image::Rb(rb) => glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb),
                Image::Tex(t) => glFramebufferTexture2D(GL_FRAMEBUFFER, at, GL_TEXTURE_2D, t, 0),
            }
        }
        for &(at, rb) in ds {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb);
        }
    }
    draw_buffers(&every(colour.len()));
}

fn draw_buffers(list: &[GLenum]) {
    // SAFETY: plain GL call; the list outlives it.
    unsafe { glDrawBuffers(list.len() as GLsizei, list.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "glDrawBuffers");
}

fn status() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// (kicks submitted, draws the back end refused, draws the GL core saw
/// refused).
fn counters() -> (usize, u64, u64) {
    with_platform(|p| (p.kicks, gc_refused_draws() as u64, yakogl::backend::draws_refused() as u64))
}

fn quad(prog: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/// The bound framebuffer is complete; a clear and a draw are submitted and
/// not refused.
fn drawn(prog: GLuint, what: &str) {
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{what}: status");
    let before = counters();
    // SAFETY: a plain GL call.
    unsafe { glClear(GL_COLOR_BUFFER_BIT) };
    assert_eq!(err(), GL_NO_ERROR, "{what}: glClear");
    quad(prog);
    assert_eq!(err(), GL_NO_ERROR, "{what}: the draw");
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let after = counters();
    assert!(after.0 > before.0, "{what}: submitted");
    assert_eq!((after.1, after.2), (before.1, before.2), "{what}: nothing refused");
}

/// The bound framebuffer is unsupported; a draw and the clears are GL errors
/// that never reach the back end.
fn unsupported(prog: GLuint, what: &str) {
    assert_eq!(status(), GL_FRAMEBUFFER_UNSUPPORTED, "{what}: status");
    // SAFETY: a plain GL call: what came before is submitted.
    unsafe { glFinish() };
    let before = counters();
    quad(prog);
    assert_eq!(err(), GL_INVALID_FRAMEBUFFER_OPERATION, "{what}: the draw");
    // SAFETY: plain GL calls; the value holds four floats.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        assert_eq!(glGetError(), GL_INVALID_FRAMEBUFFER_OPERATION, "{what}: glClear");
        glClearBufferfv(GL_COLOR, 0, [0.0f32; 4].as_ptr());
        assert_eq!(glGetError(), GL_INVALID_FRAMEBUFFER_OPERATION, "{what}: glClearBufferfv");
        glFinish();
    }
    assert_eq!(counters(), before, "{what}: nothing reaches the back end");
}

/// `images` as the colour list of one framebuffer is unsupported, each of
/// them alone is drawn, and so is each when glDrawBuffers drops the others.
fn unsupported_together(images: &[Image], what: &str) {
    let prog = program(images.len());
    fbo(images, &[]);
    unsupported(prog, what);
    for i in 0..images.len() {
        let mut list = vec![GL_NONE; i];
        list.push(GL_COLOR_ATTACHMENT0 + i as GLenum);
        draw_buffers(&list);
        drawn(prog, &format!("{what}: draw buffer {i} alone"));
    }
    draw_buffers(&every(images.len()));
    unsupported(prog, &format!("{what}: again"));
    for (i, &image) in images.iter().enumerate() {
        fbo(&[image], &[]);
        drawn(prog, &format!("{what}: image {i} alone"));
    }
}

/* ---- the images ---------------------------------------------------------- */

/// A W x H renderbuffer of `samples` samples (0: glRenderbufferStorage).
fn rb(internal: GLenum, samples: GLsizei) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        if samples == 0 {
            glRenderbufferStorage(GL_RENDERBUFFER, internal, W as GLsizei, H as GLsizei);
        } else {
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, internal, W as GLsizei, H as GLsizei);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "0x{internal:x}: renderbuffer storage");
    rb
}

/// A W x H RGBA8 texture GL allocated.
fn tex() -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, W as GLsizei, H as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexStorage2D");
    t
}

/// An application's W x H buffer of 32-bit pixels in rows.
fn app_buffer() -> OsalGpuMem {
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: the stand-in's allocator, a writable descriptor.
    assert_eq!(unsafe { p_gpu_alloc(0x7000_0000, (W * H * 4) as usize, 0, &mut m) }, 0);
    m
}

/// A texture on a linear external image.
fn external_tex() -> GLuint {
    let mut t = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
    }
    let c = context::current().expect("a current context");
    let rc = texture_attach_external(c, &app_buffer(), W, H, yakogl::backend::GLES_SURF_RGBA8888);
    assert_eq!(rc, 0, "texture_attach_external");
    t
}

/// A renderbuffer on a linear external image.
fn external_rb() -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
    }
    let c = context::current().expect("a current context");
    assert_eq!(renderbuffer_attach_external(c, &app_buffer(), W, H), 0, "renderbuffer_attach_external");
    rb
}

/* ---- the cases ----------------------------------------------------------- */

#[test]
fn a_linear_external_image_beside_an_owned_target_is_unsupported() {
    for external in ["texture", "renderbuffer"] {
        for owned in ["texture", "renderbuffer"] {
            on_gc7000(|_| {
                let e = if external == "texture" { Image::Tex(external_tex()) } else { Image::Rb(external_rb()) };
                let o = if owned == "texture" { Image::Tex(tex()) } else { Image::Rb(rb(GL_RGBA8, 0)) };
                unsupported_together(&[e, o], &format!("an external {external}, an owned {owned}"));
                unsupported_together(&[o, e], &format!("an owned {owned}, an external {external}"));
            });
        }
    }
}

#[test]
fn linear_external_images_go_together() {
    on_gc7000(|_| {
        fbo(&[Image::Tex(external_tex()), Image::Rb(external_rb())], &[]);
        drawn(program(2), "two external images");
    });
}

/// An EGLImage of an owned texture is that texture's tiles: its source and
/// its sibling are drawn beside an owned target.
#[test]
fn an_image_of_an_owned_texture_beside_an_owned_target_is_complete() {
    on_gc7000(|dpy| {
        let source = {
            let mut t = 0;
            // SAFETY: plain GL calls; no texels are given.
            unsafe {
                glGenTextures(1, &mut t);
                glBindTexture(GL_TEXTURE_2D, t);
                let (w, h) = (W as GLsizei, H as GLsizei);
                let (f, ty) = (GL_RGBA, GL_UNSIGNED_BYTE);
                glTexImage2D(GL_TEXTURE_2D, 0, f as GLint, w, h, 0, f, ty, core::ptr::null());
            }
            t
        };
        let mut sibling = 0;
        // SAFETY: plain EGL and GL calls with the live current context.
        unsafe {
            let buffer = source as usize as EGLClientBuffer;
            let c = eglGetCurrentContext();
            let img = eglCreateImageKHR(dpy, c, EGL_GL_TEXTURE_2D as EGLenum, buffer, core::ptr::null());
            assert!(!img.is_null(), "eglCreateImageKHR");
            glGenTextures(1, &mut sibling);
            glBindTexture(GL_TEXTURE_2D, sibling);
            glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES);
        }
        assert_eq!(err(), GL_NO_ERROR, "glEGLImageTargetTexture2DOES");
        for (what, t) in [("the source", source), ("the sibling", sibling)] {
            fbo(&[Image::Tex(t), Image::Rb(rb(GL_RGBA8, 0))], &[]);
            drawn(program(2), what);
        }
    });
}

/// GL_MAX_SAMPLES: what the renderbuffers below ask for and store.
const SAMPLES: GLsizei = if cfg!(feature = "msaa-fbo") { 4 } else { 1 };

/// Lists with a half-float target and one of another surface.
const MIXED: [&[GLenum]; 6] = [
    &[GL_RGBA16F, GL_RGBA8],
    &[GL_RGBA8, GL_RG16F],
    &[GL_R8, GL_R16F],
    &[GL_R16F, GL_RGBA16F],
    &[GL_RGB10_A2, GL_RGBA16F],
    &[GL_RGB16F, GL_RGBA16F, GL_R16F],
];

#[test]
fn a_4x_half_float_target_beside_another_surface_is_unsupported() {
    for formats in MIXED {
        on_gc7000(|_| {
            let images: Vec<Image> = formats.iter().map(|&f| Image::Rb(rb(f, SAMPLES))).collect();
            let what = format!("{formats:x?}");
            if SAMPLES > 1 {
                unsupported_together(&images, &what);
            } else {
                fbo(&images, &[]);
                drawn(program(images.len()), &what);
            }
        });
    }
}

#[test]
fn a_4x_half_float_target_beside_depth_or_stencil_is_unsupported() {
    let both = &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT][..];
    for colour in [GL_RGBA16F, GL_RG16F, GL_R16F] {
        for (ds, points) in [
            (GL_DEPTH_COMPONENT16, &[GL_DEPTH_ATTACHMENT][..]),
            (GL_DEPTH24_STENCIL8, both),
            (GL_STENCIL_INDEX8, &[GL_STENCIL_ATTACHMENT][..]),
        ] {
            on_gc7000(|_| {
                let what = format!("0x{colour:x} beside 0x{ds:x}");
                let depth = rb(ds, SAMPLES);
                let at: Vec<(GLenum, GLuint)> = points.iter().map(|&p| (p, depth)).collect();
                fbo(&[Image::Rb(rb(colour, SAMPLES))], &at);
                let prog = program(1);
                if SAMPLES == 1 {
                    drawn(prog, &what);
                    return;
                }
                unsupported(prog, &what);
                draw_buffers(&[GL_NONE]);
                assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{what}: the colour is no draw buffer");
                draw_buffers(&[GL_COLOR_ATTACHMENT0]);
                assert_eq!(status(), GL_FRAMEBUFFER_UNSUPPORTED, "{what}: it is one again");
                for &p in points {
                    // SAFETY: a plain GL call.
                    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, p, GL_RENDERBUFFER, 0) };
                }
                drawn(prog, &format!("{what}: detached"));
            });
        }
    }
}

#[test]
fn half_float_targets_of_one_surface_go_together() {
    for formats in [&[GL_RGBA16F, GL_RG16F, GL_RGB16F][..], &[GL_R16F, GL_R16F]] {
        on_gc7000(|_| {
            let images: Vec<Image> = formats.iter().map(|&f| Image::Rb(rb(f, SAMPLES))).collect();
            fbo(&images, &[]);
            drawn(program(images.len()), &format!("{formats:x?}"));
        });
    }
}

/// The formats ES 3.0 requires stay complete at 4x: RGB10_A2 alone, beside
/// RGBA8 and beside depth.
#[test]
fn required_formats_stay_complete_at_4x() {
    on_gc7000(|_| {
        let (a, b, depth) = (rb(GL_RGB10_A2, SAMPLES), rb(GL_RGBA8, SAMPLES), rb(GL_DEPTH_COMPONENT24, SAMPLES));
        let ds = [(GL_DEPTH_ATTACHMENT, depth)];
        fbo(&[Image::Rb(a)], &[]);
        drawn(program(1), "RGB10_A2");
        for (colour, ds) in
            [(&[Image::Rb(a)][..], &ds[..]), (&[Image::Rb(a), Image::Rb(b)], &[]), (&[Image::Rb(b), Image::Rb(a)], &ds)]
        {
            fbo(colour, ds);
            assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{colour:?} {ds:?}");
        }
    });
}
