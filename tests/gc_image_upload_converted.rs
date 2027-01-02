// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): texels that any sibling of an EGLImage
//! uploaded are in the pixel engine's channel order after the first render
//! into the image, whichever sibling renders (issue #24).
//!
//! A texture is made with no data and is the source of an image; a second
//! texture, B, is attached to the image. The source, A, has had nothing
//! written through it. B uploads R,G,B,A texels and one of the two renders
//! the left half. Both must then read the upload in its own colours in the
//! right half:
//!
//! - B uploads, A renders: in one share group, in two, and with B deleted
//!   before the render;
//! - controls: A uploads and renders, A uploads and B renders, B uploads and
//!   renders.
//!
//! A texture nothing was uploaded to gets no conversion pass: its storage
//! keeps its bytes when the image is made and a sibling is attached.
//!
//! The stand-in OSAL completes a kick only when something waits for it, and
//! only then does a render "write" its rectangle, B,G,R,A as the pixel
//! engine does. No colour has equal red and blue.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_image_upload_converted
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, YakoglBackend};
use yakogl::gl::consts::*;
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
use yakogl::vivante::backend::yakogl_backend_vivante;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};

/// The colours, R,G,B,A: uploaded, rendered.
const BASE: [u8; 4] = [200, 40, 10, 255];
const DRAWN: [u8; 4] = [20, 60, 220, 255];
const SIZE: u32 = 16;
/// A half of the image: its first column. Each is SIZE / 2 wide.
const LEFT: u32 = 0;
const RIGHT: u32 = SIZE / 2;

/* ---- the stand-in OSAL -------------------------------------------------- */

/// A draw writes `colour` into the half of the TILED image at `gpu` from
/// column `x`, when the kick `fence` completes.
struct Pending {
    fence: i64,
    gpu: u64,
    x: u32,
    colour: [u8; 4],
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    submitted: i64,
    completed: i64,
    pending: Vec<Pending>,
    /// The colour target of the last draw the GL core handed to the back end.
    drawn: u64,
    /// CPU cache operations on a storage pending work still uses.
    early: u32,
}

/// The layout of a TILED SIZE x SIZE RGBA8 image.
fn tiles() -> Layout {
    owned::owned_layout(Kind::Tex2D, 4, SIZE, SIZE, 1, 1, owned::PAD_X).expect("a layout")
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
            let (x0, [r, g, bl, a]) = (w.x, w.colour);
            for (x, y) in (x0..x0 + SIZE / 2).flat_map(|x| (0..SIZE).map(move |y| (x, y))) {
                owned::write_rect(&tiles(), b, 0, 0, x, y, 1, 1, &[bl, g, r, a], 4);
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

/// The Vivante back end's draw, with a note of what the GL core told it.
unsafe extern "C" fn noted_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw.
    let target = unsafe { (*d).target_gpu };
    with_platform(|p| p.drawn = target);
    // SAFETY: the caller's contract, passed on.
    unsafe { yakogl_backend_vivante.draw.expect("a draw entry")(d) }
}

/// Two current-able contexts on one pbuffer.
struct Two {
    dpy: EGLDisplay,
    surface: EGLSurface,
    a: EGLContext,
    b: EGLContext,
}

impl Two {
    fn current(&self, c: EGLContext) {
        // SAFETY: a plain EGL call with live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, self.surface, self.surface, c) }, 1, "eglMakeCurrent");
    }
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and two ES 3
/// contexts, in one share group (`shared`) or in one each. A is current.
fn on_gc7000(shared: bool, case: impl FnOnce(&Two)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics, and the
    // copy of the back end's table (plain entry points) is leaked.
    unsafe {
        osal_set_ops(&OSAL);
        let mut table: YakoglBackend = core::ptr::read(&yakogl_backend_vivante);
        table.draw = Some(noted_draw);
        yakogl::backend::g_backend = Box::leak(Box::new(table));
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    with_platform(|p| {
        p.pending.clear();
        p.early = 0;
    });
    // SAFETY: plain EGL calls with live handles; the lists are EGL_NONE-terminated.
    let two = unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1, "eglChooseConfig");
        assert_eq!(n, 1, "a pbuffer config");
        let pb = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
        let surface = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
        assert!(!surface.is_null(), "a pbuffer");
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let a = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
        let b = eglCreateContext(dpy, cfg, if shared { a } else { core::ptr::null_mut() }, ctx_list.as_ptr());
        assert!(!a.is_null() && !b.is_null(), "two contexts");
        Two { dpy, surface, a, b }
    };
    two.current(two.a);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&two)));
    let early = with_platform(|p| p.early);
    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(two.dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(two.dpy, two.a);
        eglDestroyContext(two.dpy, two.b);
        eglDestroySurface(two.dpy, two.surface);
        eglTerminate(two.dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert_eq!(early, 0, "the CPU left the image alone while a kick used it");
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

/// A quad with program `p` over `w` columns from `x`.
fn quad(p: GLuint, x: u32, w: u32) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(x as GLint, 0, w as GLsizei, SIZE as GLsizei);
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

/* ---- what the contexts do ------------------------------------------------ */

/// glTexSubImage2D of `colour` into the half of `t` at column `x`.
fn upload(t: GLuint, x: u32, colour: [u8; 4]) {
    let px = colour.repeat((SIZE / 2 * SIZE) as usize);
    let (w, h) = (SIZE as GLsizei / 2, SIZE as GLsizei);
    // SAFETY: plain GL calls; `px` holds the half's RGBA texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glTexSubImage2D(GL_TEXTURE_2D, 0, x as GLint, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
    }
    no_error("glTexSubImage2D");
}

/// A draw of `colour` into the left half of `t`, left in the open kick.
fn render(t: GLuint, colour: [u8; 4]) {
    let p = program("#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n");
    let fbo = fbo_of(t);
    let submitted = with_platform(|p| p.submitted);
    quad(p, LEFT, SIZE / 2);
    with_platform(|p| {
        assert!(p.completed <= submitted, "the draw is pending");
        let (fence, gpu) = (p.submitted + 1, p.drawn);
        p.pending.push(Pending { fence, gpu, x: LEFT, colour });
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
}

/// A texel of each half of `t`, read with glReadPixels.
fn read(t: GLuint) -> [[u8; 4]; 2] {
    let fbo = fbo_of(t);
    let out = [LEFT, RIGHT].map(|x| {
        let mut px = [0u8; 4];
        // SAFETY: a plain GL call; `px` holds one RGBA8 pixel.
        unsafe { glReadPixels(x as GLint + 3, 5, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
        px
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    no_error("glReadPixels");
    out
}

/* ---- the cases ---------------------------------------------------------- */

/// A: a new SIZE x SIZE RGBA8 texture with no data. Gives its name and the
/// GPU address of its storage.
fn data_less() -> (GLuint, u64) {
    let before: Vec<u64> = with_platform(|p| p.allocs.keys().copied().collect());
    let (side, mut a) = (SIZE as GLsizei, 0);
    // SAFETY: plain GL calls; no data is read.
    unsafe {
        glGenTextures(1, &mut a);
        glBindTexture(GL_TEXTURE_2D, a);
        let (rgba, byte) = (GL_RGBA, GL_UNSIGNED_BYTE);
        glTexImage2D(GL_TEXTURE_2D, 0, rgba as GLint, side, side, 0, rgba, byte, core::ptr::null());
    }
    no_error("glTexImage2D");
    let new: Vec<u64> = with_platform(|p| p.allocs.keys().copied().filter(|g| !before.contains(g)).collect());
    assert_eq!(new.len(), 1, "one allocation: the texture's");
    (a, new[0])
}

/// An image of A's texture, made in A's context.
fn image_of(two: &Two, a: GLuint) -> EGLImage {
    // SAFETY: plain EGL calls with the live current context.
    let img = unsafe {
        let (kind, buffer) = (EGL_GL_TEXTURE_2D as EGLenum, a as usize as EGLClientBuffer);
        eglCreateImageKHR(two.dpy, two.a, kind, buffer, core::ptr::null())
    };
    assert!(!img.is_null(), "an EGLImage of the texture");
    img
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    A,
    B,
}

/// `uploader` uploads [`BASE`] everywhere, is deleted if `deleted`, and
/// `renderer` draws the left half; every texture that is left reads both.
fn upload_then_render(shared: bool, uploader: By, renderer: By, deleted: bool) {
    on_gc7000(shared, |two| {
        let (a, _) = data_less();
        let img = image_of(two, a);
        two.current(two.b);
        let b = sibling(img);
        let ctx = |who| if who == By::A { two.a } else { two.b };
        let tex = |who| if who == By::A { a } else { b };
        two.current(ctx(uploader));
        upload(tex(uploader), LEFT, BASE);
        upload(tex(uploader), RIGHT, BASE);
        if deleted {
            // SAFETY: a plain GL call with a live name.
            unsafe { glDeleteTextures(1, &tex(uploader)) };
            no_error("glDeleteTextures");
        }
        two.current(ctx(renderer));
        render(tex(renderer), DRAWN);
        for who in [By::A, By::B] {
            if !(deleted && who == uploader) {
                two.current(ctx(who));
                assert_eq!(read(tex(who)), [DRAWN, BASE], "{} reads", if who == By::A { "A" } else { "B" });
            }
        }
    });
}

#[test]
fn a_siblings_upload_is_converted_in_one_group() {
    upload_then_render(true, By::B, By::A, false);
}

#[test]
fn a_siblings_upload_is_converted_in_another_group() {
    upload_then_render(false, By::B, By::A, false);
}

#[test]
fn a_deleted_siblings_upload_is_converted() {
    for shared in [true, false] {
        upload_then_render(shared, By::B, By::A, true);
    }
}

/// Controls: the renderer uploaded itself, or the source uploaded.
#[test]
fn an_upload_by_the_renderer_or_the_source_is_converted() {
    for shared in [true, false] {
        upload_then_render(shared, By::A, By::A, false);
        upload_then_render(shared, By::A, By::B, false);
        upload_then_render(shared, By::B, By::B, false);
    }
}

/// Nothing was uploaded, so no pass over the texels is made: bytes put into
/// the storage behind the GL core's back stay where they are.
#[test]
fn a_texture_nothing_was_uploaded_to_is_not_converted() {
    on_gc7000(false, |two| {
        let (a, gpu) = data_less();
        let pattern = u64::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 8]);
        with_platform(|p| p.allocs.get_mut(&gpu).expect("the storage").fill(pattern));
        let img = image_of(two, a);
        two.current(two.b);
        sibling(img);
        assert!(with_platform(|p| p.allocs[&gpu].iter().all(|&w| w == pattern)), "the storage kept its bytes");
    });
}
