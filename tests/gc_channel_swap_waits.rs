// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the red and blue swap the CPU makes
//! before the first render into an uploaded RGBA8 texture, or when an
//! EGLImage is made of it (`texture::take_pe_order`), waits for the work that
//! still uses the storage (issue #24):
//!
//! - the glGenerateMipmap chain the GPU is drawing, whose kick is in no
//!   stamp of the texture (else levels 1.. read back red and blue exchanged);
//! - a draw that sampled an EGLImage sibling of the texture, which the
//!   texture's own stamp does not hold (else that draw samples swapped texels).
//!   The image is a native buffer's: one of a texture has the pixel engine's
//!   order from the start;
//! - a draw that sampled the texture before an image was made of it.
//!
//! A render that makes no swap makes no wait.
//!
//! The stand-in OSAL completes a kick only when something waits for it. Only
//! then does a chain "draw" level 1, from the texels uploaded, and a sampling
//! draw "read" level 0. A CPU cache operation on a storage that a pending
//! kick still uses is the swap touching it too early.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_channel_swap_waits
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context::GlTexture;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The texel uploaded everywhere; red and blue differ.
const UPLOADED: [u8; 4] = [10, 20, 200, 255];
const SIZE: u32 = 16;

/* ---- the stand-in OSAL -------------------------------------------------- */

/// What the GPU does with the storage at `gpu` when the kick `fence`
/// completes.
enum Work {
    /// The mipmap chain writes [`UPLOADED`] over `len` bytes at `off`.
    Chain { off: usize, len: usize },
    /// A draw samples the texel at `off`.
    Sample { off: usize },
}

struct Pending {
    fence: i64,
    gpu: u64,
    work: Work,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    submitted: i64,
    completed: i64,
    waits: u32,
    pending: Vec<Pending>,
    /// The texels the sampling draws read.
    seen: Vec<[u8; 4]>,
    /// CPU cache operations on a storage pending work still uses.
    early: u32,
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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_map_phys(heap: u64, _phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    unsafe { p_gpu_alloc(heap, size, flags, out) }
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(cpu: *mut c_void, n: usize) {
    let at = cpu as usize;
    with_platform(|p| {
        let early = p.pending.iter().any(|w| {
            p.allocs.get(&w.gpu).is_some_and(|m| {
                let base = m.as_ptr() as usize;
                at < base + m.len() * 8 && base < at + n
            })
        });
        p.early += u32::from(early);
    });
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    if unsafe { (*(kick as *const GcKick)).magic } != GC_KICK_MAGIC {
        return -22;
    }
    with_platform(|p| {
        p.submitted += 1;
        p.submitted
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits += 1;
        p.completed = p.completed.max(fence);
        let done = p.completed;
        let (now, later): (Vec<Pending>, Vec<Pending>) =
            core::mem::take(&mut p.pending).into_iter().partition(|w| w.fence <= done);
        p.pending = later;
        for w in now {
            let mem = p.allocs.get_mut(&w.gpu).expect("the storage lives while the GPU uses it");
            let bytes = mem.len() * 8;
            // SAFETY: the allocation's own bytes.
            let b = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, bytes) };
            match w.work {
                Work::Chain { off, len } => {
                    for t in b[off..off + len].as_chunks_mut::<4>().0 {
                        *t = UPLOADED;
                    }
                }
                Work::Sample { off } => p.seen.push(b[off..off + 4].try_into().unwrap()),
            }
        }
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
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
    map_phys: Some(p_map_phys),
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
    with_platform(|p| {
        p.pending.clear();
        p.seen.clear();
        p.early = 0;
    });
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
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

fn program(fs: &str) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One full-viewport SIZE x SIZE quad with program `p`.
fn quad(p: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
}

/// A new texture name on the image's storage (glEGLImageTargetTexture2DOES).
fn sibling(img: EGLImage) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls with a live image.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES);
    }
    no_error("glEGLImageTargetTexture2DOES");
    name
}

/// A framebuffer with level 0 of 2D texture `t` as its colour attachment,
/// left bound.
fn fbo_of(t: GLuint) -> GLuint {
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "texture {t} attached");
    }
    no_error("framebuffer");
    fbo
}

/* ---- the textures ------------------------------------------------------- */

/// A SIZE x SIZE RGBA8 2D texture, level 0 uploaded ([`UPLOADED`]) or, with
/// no data, left undefined.
fn make_2d(data: bool) -> GLuint {
    let img = UPLOADED.repeat((SIZE * SIZE) as usize);
    let p = if data { img.as_ptr().cast() } else { core::ptr::null() };
    let (side, mut name) = (SIZE as GLsizei, 0);
    // SAFETY: plain GL calls; `img` holds SIZE x SIZE RGBA texels.
    unsafe {
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
    }
    no_error("glTexImage2D");
    name
}

fn live(name: GLuint) -> &'static GlTexture {
    let c = yakogl::gl::context::current().expect("a current context");
    &c.objs_ref().textures[name as usize]
}

/// An EGLImage of texture `t`.
fn image_of(dpy: EGLDisplay, t: GLuint) -> EGLImage {
    // SAFETY: plain EGL calls with the live current context.
    let img = unsafe {
        let buffer = t as usize as EGLClientBuffer;
        eglCreateImageKHR(dpy, eglGetCurrentContext(), EGL_GL_TEXTURE_2D as EGLenum, buffer, core::ptr::null())
    };
    assert!(!img.is_null(), "an EGLImage of the texture");
    img
}

/// Two textures on the EGLImage of a SIZE x SIZE native buffer, which the
/// first has uploaded [`UPLOADED`] into.
fn shared(dpy: EGLDisplay) -> (GLuint, GLuint) {
    let mut native = GlesNativeWindow {
        phys: 0x8000_0000,
        width: SIZE,
        height: SIZE,
        stride_bytes: SIZE * 4,
        format: GLES_NATIVE_FORMAT_RGBA8888,
    };
    // SAFETY: a native buffer's description, read during the call.
    let img = unsafe {
        let buffer = (&raw mut native).cast();
        eglCreateImageKHR(dpy, core::ptr::null_mut(), EGL_NATIVE_PIXMAP_KHR as EGLenum, buffer, core::ptr::null())
    };
    assert!(!img.is_null(), "an EGLImage of the buffer");
    let (b, a) = (sibling(img), sibling(img));
    let px = UPLOADED.repeat((SIZE * SIZE) as usize);
    let side = SIZE as GLsizei;
    // SAFETY: `a` is bound; `px` holds SIZE x SIZE RGBA texels.
    unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, side, side, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast()) };
    no_error("glTexSubImage2D");
    (a, b)
}

const FILL: &str = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
const FETCH: &str = "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 o;\nvoid main() { o = texture(s, vec2(0.5)); }\n";

/// A draw into level 0 of `t`, left in the open kick.
fn render(t: GLuint) {
    let p = program(FILL);
    let fbo = fbo_of(t);
    quad(p);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
}

/// A draw to the surface that samples `t`, flushed or left in the open kick;
/// it reads the texels when its kick is waited for.
fn sample(t: GLuint, flush: bool) {
    let p = program(FETCH);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, t);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
    }
    let before = with_platform(|p| p.submitted);
    quad(p);
    if flush {
        // SAFETY: plain GL call.
        unsafe { glFlush() };
    }
    let t = live(t);
    let off = t.level_off[0] as usize;
    with_platform(|p| {
        assert_eq!(p.submitted, before + i64::from(flush), "the kicks the sampling draw submits");
        assert!(p.completed < before + 1, "the sampling draw is pending");
        p.pending.push(Pending { fence: before + 1, gpu: t.mem.gpu, work: Work::Sample { off } });
    });
}

/// glGenerateMipmap on the GPU: level 1 is written when the chain's kick is
/// waited for.
fn generate(t: GLuint) {
    let before = with_platform(|p| p.submitted);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    no_error("glGenerateMipmap");
    let t = live(t);
    assert!(t.chain_in_backend, "the GPU made the chain");
    let (off, end) = (t.level_off[1] as usize, t.level_off[2] as usize);
    assert!(end > off, "level 1 has its bytes");
    with_platform(|p| {
        assert!(p.submitted > before && p.completed < p.submitted, "the chain is pending");
        p.pending.push(Pending { fence: p.submitted, gpu: t.mem.gpu, work: Work::Chain { off, len: end - off } });
    });
}

/// The first texel of level `l` of `t`, read back.
fn first_texel(t: GLuint, l: GLint) -> [u8; 4] {
    let (mut fbo, mut out) = (0, [0u8; 4]);
    // SAFETY: plain GL calls; `out` holds one RGBA8 pixel.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, l);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    no_error("glReadPixels");
    out
}

/* ---- the cases ---------------------------------------------------------- */

#[test]
fn a_render_after_generate_mipmap_swaps_the_finished_chain() {
    on_gc7000(|_| {
        let t = make_2d(true);
        generate(t);
        render(t);
        assert!(live(t).pe_order, "the render took the pixel engine's order");
        assert_eq!(with_platform(|p| p.early), 0, "the CPU left the storage alone while the chain was pending");
        assert_eq!(first_texel(t, 1), UPLOADED, "level 1");
    });
}

/// A draw samples the sibling (`through_sibling`) or the texture itself,
/// then a render goes into the texture: the draw reads the uploaded texels.
fn sampled_then_rendered(through_sibling: bool, flush: bool) {
    on_gc7000(|dpy| {
        let (a, b) = shared(dpy);
        sample(if through_sibling { b } else { a }, flush);
        render(a);
        assert!(live(a).pe_order, "the render took the pixel engine's order");
        // SAFETY: plain GL call.
        unsafe { glFinish() };
        assert_eq!(with_platform(|p| p.early), 0, "the CPU left the storage alone while the draw was pending");
        assert_eq!(with_platform(|p| p.seen.clone()), [UPLOADED], "what the draw sampled");
    });
}

#[test]
fn a_render_waits_for_a_flushed_draw_that_sampled_a_sibling() {
    sampled_then_rendered(true, true);
}

#[test]
fn a_render_waits_for_an_unflushed_draw_that_sampled_a_sibling() {
    sampled_then_rendered(true, false);
}

#[test]
fn a_render_waits_for_a_draw_that_sampled_the_texture_itself() {
    sampled_then_rendered(false, true);
}

/// eglCreateImageKHR of an uploaded texture swaps its texels: not before a
/// draw that sampled them, flushed or not, has read them.
#[test]
fn an_image_of_a_sampled_texture_waits_for_the_draw() {
    for flush in [true, false] {
        on_gc7000(|dpy| {
            let t = make_2d(true);
            sample(t, flush);
            image_of(dpy, t);
            assert!(live(t).pe_order, "the image's storage is in the pixel engine's order");
            assert_eq!(with_platform(|p| p.early), 0, "the CPU left the storage alone while the draw was pending");
            assert_eq!(with_platform(|p| p.seen.clone()), [UPLOADED], "what the draw sampled");
            assert_eq!(first_texel(t, 0), UPLOADED, "the texture reads as before");
        });
    }
}

/// The texels are undefined: nothing is swapped, and the render does not
/// wait for the draw that sampled the sibling.
#[test]
fn a_render_into_an_undefined_shared_texture_does_not_wait() {
    on_gc7000(|dpy| {
        let a = make_2d(false);
        let b = sibling(image_of(dpy, a));
        sample(b, true);
        let waits = with_platform(|p| p.waits);
        render(a);
        assert!(live(a).pe_order, "the render took the pixel engine's order");
        assert_eq!(with_platform(|p| p.waits), waits, "no swap, no wait");
    });
}

/// The texels are in the pixel engine's order already: nothing is swapped,
/// and the render does not wait for the chain.
#[test]
fn a_second_render_does_not_wait_for_the_chain() {
    on_gc7000(|_| {
        let t = make_2d(true);
        render(t);
        generate(t);
        let waits = with_platform(|p| p.waits);
        render(t);
        assert_eq!(with_platform(|p| p.waits), waits, "no swap, no wait");
        assert!(live(t).chain_in_backend, "the chain was not asked back");
    });
}
