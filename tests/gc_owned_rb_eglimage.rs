// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a single-sampled renderbuffer is one
//! owned TILED resource (`framebuffer::rb_owned_layout`), and an EGLImage of
//! a colour one shares it (`egl::image_of_renderbuffer`,
//! `GlRenderbuffer::external_tiled`; issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! For RGBA8, RGB8, RGBA4, RGB5_A1 and RGB565, whose surface is RGBA8888:
//!
//! - the image, a texture on it and a renderbuffer on it allocate nothing and
//!   leave the tiles as they were; all three names read the same texels in
//!   the same colours, and an upload through the texture is read through the
//!   renderbuffers;
//! - a draw into either renderbuffer, alone or beside a depth renderbuffer,
//!   names the one storage as its colour surface with the owned row, and a
//!   draw samples the texture from it, TILED;
//! - glRenderbufferStorage on the source gives it new storage; the siblings
//!   keep the old texels, and the last of them frees the storage, once.
//!
//! Every other owned renderbuffer (depth, depth/stencil, a colour format with
//! another surface or without green or blue) is refused: EGL_NO_IMAGE_KHR,
//! EGL_BAD_PARAMETER and the back end's line that names the reason, with
//! nothing left behind and the renderbuffer usable afterwards. So is a
//! multisampled one, for its samples.
//!
//! The stand-in GPU executes nothing: the tests put the texels in the
//! storage themselves, and what the pixel engine writes there is the X2
//! run's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_rb_eglimage
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_eglimage.rs), which also
 * records the log's lines ---------------------------------------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
    log: Vec<String>,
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
        p.allocs.insert(gpu, Alloc { mem, size });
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
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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

/// The log hook as `glog!` calls it: the format "%s" and one string.
unsafe extern "C" fn p_log(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the caller passes one NUL-terminated string.
    let line = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(line));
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
    // SAFETY: `log_str` passes exactly the two arguments `p_log` takes.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(p_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The bytes of the live allocation at GPU address `gpu`.
fn storage(gpu: u64) -> Vec<u8> {
    with_platform(|p| {
        let a = p.allocs.get(&gpu).unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        // SAFETY: the allocation holds `size` bytes.
        unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.size) }.to_vec()
    })
}

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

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

const SIZE: u32 = 16;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn texel(x: u32, y: u32, salt: u32) -> [u8; 4] {
    [(x * 7 + salt) as u8, (y * 5 + salt) as u8, (x + y + salt * 3) as u8, 0xff]
}

fn rgba_image(salt: u32) -> Vec<u8> {
    (0..SIZE).flat_map(|y| (0..SIZE).flat_map(move |x| texel(x, y, salt))).collect()
}

/// A SIZE x SIZE RGBA8 2D texture with level 0 defined; its name.
fn make_2d() -> GLuint {
    let img = rgba_image(1);
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; `img` holds SIZE x SIZE RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            SIZE as GLint,
            SIZE as GLint,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            img.as_ptr().cast(),
        );
    }
    no_error("glTexImage2D");
    name
}

/// eglCreateImageKHR of `name` for `target` in the current context: the
/// image (null when refused) and the EGL error.
fn create(dpy: EGLDisplay, target: u32, name: GLuint) -> (EGLImage, EGLint) {
    // SAFETY: plain EGL calls with the live current context.
    unsafe {
        let c = eglGetCurrentContext();
        let img = eglCreateImageKHR(dpy, c, target as EGLenum, name as usize as EGLClientBuffer, core::ptr::null());
        (img, eglGetError())
    }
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

fn program() -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS: &str =
        "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Draw a full-viewport quad into the bound framebuffer and submit it; the
/// writes of the streams it submitted. Nothing may be refused.
fn draw() -> Vec<(u32, u32)> {
    let p = program();
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    no_error("draw");
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "no draw was refused");
    with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect())
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/* ---- the renderbuffers --------------------------------------------------- */

/// Wider than one super-tile, and no multiple of it.
const W: u32 = 70;
const H: u32 = 37;

fn renderbuffer(name: GLuint) -> &'static context::GlRenderbuffer {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object")
}

fn new_rb(internal: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, W as GLsizei, H as GLsizei);
    }
    no_error("glRenderbufferStorage");
    rb
}

/// A new framebuffer with `attachments` (point, renderbuffer), left bound.
fn fbo(attachments: &[(GLenum, GLuint)]) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for &(point, rb) in attachments {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("framebuffer");
    fb
}

/// The bytes of the renderbuffer's storage, to put texels in as the pixel
/// engine would have.
fn bytes_of<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    assert!(!m.cpu.is_null() && m.size != 0, "the renderbuffer has storage");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }
}

/// Put the W x H 32-bit texels `px` in `m`, tiled as `l` holds them.
fn put(l: &Layout, m: &OsalGpuMem, px: &[u32]) {
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    owned::write_rect(l, bytes_of(m), 0, 0, 0, 0, W, H, &src, W as usize * 4);
}

/// Another word at every texel.
fn pattern(seed: u32) -> Vec<u32> {
    (0..W * H).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

/* ---- the refusal --------------------------------------------------------- */

/// The EGLImage slots of the display (`EGL_MAX_IMAGES` in src/gl/egl.rs).
const IMAGE_SLOTS: usize = 8;

/// The line `image_of_renderbuffer` logs when it refuses an owned one.
const REFUSAL: &str =
    "yakogl: an EGLImage of a renderbuffer with a back-end-owned tiled layout of another format than RGBA8: refused";

/// `eglCreateImageKHR` of renderbuffer `rb` is refused, more times than
/// there are image slots, and nothing is left behind; then every slot still
/// takes an image (of a texture).
fn refused_and_no_state_left(dpy: EGLDisplay, rb: GLuint) {
    let m = renderbuffer(rb).mem;
    let gen = renderbuffer(rb).storage_gen;
    let (allocs, bytes) = (live(), storage(m.gpu));
    yakogl::osal::new_log_epoch();
    with_platform(|p| p.log.clear());

    for n in 0..=IMAGE_SLOTS {
        let (img, err) = create(dpy, EGL_GL_RENDERBUFFER as u32, rb);
        assert!(img.is_null(), "an EGLImage of an owned renderbuffer (try {n})");
        assert_eq!(err, EGL_BAD_PARAMETER, "try {n}");
    }
    no_error("the refused eglCreateImageKHR");
    let lines = with_platform(|p| p.log.iter().filter(|l| l.contains(REFUSAL)).count());
    assert_eq!(lines, 1, "the refusal is logged by name, once");
    assert_eq!(live(), allocs, "no allocation was made or freed");
    assert_eq!(storage(m.gpu), bytes, "the storage's bytes are as they were");
    let after = renderbuffer(rb);
    assert!(!after.external, "the renderbuffer is no image's sibling");
    assert_eq!((after.mem.gpu, after.mem.size, after.storage_gen), (m.gpu, m.size, gen), "the same storage");

    let t = make_2d();
    let images: Vec<EGLImage> = (0..IMAGE_SLOTS)
        .map(|n| {
            let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
            assert!(!img.is_null(), "image slot {n} is free: 0x{err:x}");
            img
        })
        .collect();
    for img in images {
        // SAFETY: a live image of this display.
        assert_eq!(unsafe { eglDestroyImageKHR(dpy, img) }, 1);
    }
    // SAFETY: a plain GL call with a live name.
    unsafe { glDeleteTextures(1, &t) };
    no_error("glDeleteTextures");
}

/// glDeleteRenderbuffers of `rb` frees its storage.
fn delete_frees(rb: GLuint) {
    let gpu = renderbuffer(rb).mem.gpu;
    assert!(live().contains(&gpu));
    // SAFETY: a plain GL call with a live name.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    no_error("glDeleteRenderbuffers");
    assert!(!live().contains(&gpu), "the deleted renderbuffer's storage is freed");
}

/* ---- the cases ----------------------------------------------------------- */

/// The colour formats whose renderbuffer is stored as RGBA8888 pixels.
const SHARED: [GLenum; 5] = [GL_RGBA8, GL_RGB8, GL_RGBA4, GL_RGB5_A1, GL_RGB565];

fn colour_layout() -> Layout {
    owned::owned_layout(Kind::Tex2D, 4, W, H, 1, 1, owned::PAD_X).expect("an owned layout")
}

/// The W x H 32-bit texels of `m` as the tiles hold them.
fn get(l: &Layout, m: &OsalGpuMem) -> Vec<u32> {
    let mut out = vec![0u8; (W * H * 4) as usize];
    owned::read_rect(l, bytes_of(m), 0, 0, 0, 0, W, H, &mut out, W as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Words the pixel engine stored (B,G,R,A in memory) as glReadPixels gives
/// them: R,G,B,A, with alpha 255 where the image has none.
fn as_rgba(px: &[u32], alpha: bool) -> Vec<u8> {
    px.iter()
        .flat_map(|v| {
            let [b, g, r, a] = v.to_le_bytes();
            [r, g, b, if alpha { a } else { 255 }]
        })
        .collect()
}

/// glReadPixels of the bound framebuffer.
fn read_pixels() -> Vec<u8> {
    let mut out = vec![0u8; (W * H * 4) as usize];
    // SAFETY: `out` holds W x H RGBA8 pixels.
    unsafe { glReadPixels(0, 0, W as GLsizei, H as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast()) };
    no_error("glReadPixels");
    out
}

/// A new texture on the image's storage, and a framebuffer of it.
fn texture_sibling(img: EGLImage) -> (GLuint, GLuint) {
    let (mut t, mut fb) = (0, 0);
    // SAFETY: plain GL calls with a live image.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES);
        no_error("glEGLImageTargetTexture2DOES");
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("texture sibling");
    (t, fb)
}

/// A new renderbuffer on the image's storage.
fn renderbuffer_sibling(img: EGLImage) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls with a live image.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img as GLeglImageOES);
    }
    no_error("glEGLImageTargetRenderbufferStorageOES");
    rb
}

fn bind(fb: GLuint) {
    // SAFETY: a plain GL call with a live name.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/// Draw into framebuffer `fb`: its colour surface is the storage at `gpu`,
/// tiled as `l` says.
fn draws_into(fb: GLuint, gpu: u64, l: &Layout, what: &str) {
    bind(fb);
    let w = draw();
    assert_eq!(last(&w, pe_pipe_color_addr(0)), Some(gpu as u32), "{what}: RT0 is the shared storage");
    assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(l.level[0].pitch), "{what}: the owned row");
    let fmt = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
    assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: TILED, not super-tiled");
}

/// Source, texture sibling and renderbuffer sibling of an owned colour
/// renderbuffer's image are one storage for reads, uploads and draws.
#[test]
fn an_owned_colour_renderbuffer_shares_its_tiles_with_both_siblings() {
    for internal in SHARED {
        on_gc7000(|dpy| {
            let what = format!("0x{internal:x}");
            let alpha = !matches!(internal, GL_RGB8 | GL_RGB565);
            let l = colour_layout();
            let src = new_rb(internal);
            let m = renderbuffer(src).mem;
            let px = pattern(1);
            put(&l, &m, &px);
            let fb_src = fbo(&[(GL_COLOR_ATTACHMENT0, src)]);
            let (allocs, bytes) = (live(), storage(m.gpu));

            let (img, err) = create(dpy, EGL_GL_RENDERBUFFER as u32, src);
            assert!(!img.is_null(), "{what}: an EGLImage of an owned renderbuffer: 0x{err:x}");
            assert_eq!(err, EGL_SUCCESS);
            let (t, fb_t) = texture_sibling(img);
            let rb = renderbuffer_sibling(img);
            let fb_rb = fbo(&[(GL_COLOR_ATTACHMENT0, rb)]);
            assert_eq!(live(), allocs, "{what}: the image and its siblings allocated nothing");
            assert_eq!(storage(m.gpu), bytes, "{what}: the tiles are as they were");
            for r in [src, rb] {
                let r = renderbuffer(r);
                assert!(r.external && r.external_tiled, "{what}: shared tiles");
                assert_eq!(r.mem.gpu, m.gpu, "{what}: the one storage");
            }

            /* one set of texels under three names */
            let reads = |px: &[u32], when: &str| {
                for (fb, a, name) in [(fb_src, alpha, "source"), (fb_t, true, "texture"), (fb_rb, true, "renderbuffer")]
                {
                    bind(fb);
                    assert!(read_pixels() == as_rgba(px, a), "{what}: the {name} reads {when}");
                }
            };
            reads(&px, "what was rendered");

            /* an upload through the texture: R,G,B,A in, the pixel engine's
             * order in the tiles */
            let up = [0x11u8, 0x22, 0x33, 0x44];
            let rect: Vec<u8> = (0..7 * 3).flat_map(|_| up).collect();
            // SAFETY: plain GL calls; `rect` holds 7 x 3 RGBA8 texels.
            unsafe {
                glBindTexture(GL_TEXTURE_2D, t);
                glTexSubImage2D(GL_TEXTURE_2D, 0, 61, 30, 7, 3, GL_RGBA, GL_UNSIGNED_BYTE, rect.as_ptr().cast());
            }
            no_error("glTexSubImage2D");
            let mut want = px.clone();
            for y in 30..33 {
                for x in 61..68 {
                    want[(y * W + x) as usize] = u32::from_le_bytes([up[2], up[1], up[0], up[3]]);
                }
            }
            assert!(get(&l, &m) == want, "{what}: the upload is in the shared tiles");
            reads(&want, "the texture's upload");

            /* draws into every name, the sibling beside a depth image too */
            draws_into(fb_src, m.gpu, &l, "the source");
            draws_into(fb_t, m.gpu, &l, "the texture");
            draws_into(fb_rb, m.gpu, &l, "the sibling");
            let depth = new_rb(GL_DEPTH24_STENCIL8);
            let fb_ds = fbo(&[(GL_COLOR_ATTACHMENT0, rb), (GL_DEPTH_STENCIL_ATTACHMENT, depth)]);
            draws_into(fb_ds, m.gpu, &l, "the sibling with depth");

            /* and the texels the pixel engine leaves are read by each */
            let px = pattern(2);
            put(&l, &m, &px);
            reads(&px, "a later render");
        });
    }
}

/// glRenderbufferStorage on the source leaves the siblings the old texels;
/// the storage goes with its last user, once.
#[test]
fn the_siblings_keep_the_storage_the_source_leaves() {
    on_gc7000(|dpy| {
        let l = colour_layout();
        let src = new_rb(GL_RGBA8);
        let old = renderbuffer(src).mem;
        let px = pattern(5);
        put(&l, &old, &px);
        let (img, err) = create(dpy, EGL_GL_RENDERBUFFER as u32, src);
        assert!(!img.is_null(), "0x{err:x}");
        let (t, fb_t) = texture_sibling(img);
        let rb = renderbuffer_sibling(img);
        let fb_rb = fbo(&[(GL_COLOR_ATTACHMENT0, rb)]);

        // SAFETY: plain GL calls with live names.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, src);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W as GLsizei, H as GLsizei);
        }
        no_error("glRenderbufferStorage");
        let new = renderbuffer(src);
        assert!(new.mem.gpu != old.gpu && !new.external, "the source has storage of its own again");
        put(&l, &new.mem, &pattern(6));
        for fb in [fb_t, fb_rb] {
            bind(fb);
            assert!(read_pixels() == as_rgba(&px, true), "a sibling keeps the old texels");
        }

        // SAFETY: plain GL and EGL calls with live names.
        unsafe {
            assert_eq!(eglDestroyImageKHR(dpy, img), 1);
            glDeleteFramebuffers(1, &fb_t);
            glDeleteTextures(1, &t);
        }
        assert!(live().contains(&old.gpu), "the renderbuffer sibling still uses the storage");
        bind(fb_rb);
        assert!(read_pixels() == as_rgba(&px, true), "the last sibling reads the old texels");
        // SAFETY: plain GL calls with live names.
        unsafe {
            glDeleteFramebuffers(1, &fb_rb);
            glDeleteRenderbuffers(1, &rb);
        }
        no_error("delete");
        /* a second free is a fault `on_gc7000` reports */
        assert!(!live().contains(&old.gpu), "the last sibling freed the storage");
        delete_frees(src);
    });
}

/// A multisampled renderbuffer is no source, and neither is an owned colour
/// one whose texels are not an RGBA8 image's.
#[test]
fn a_multisampled_or_other_colour_renderbuffer_is_refused() {
    on_gc7000(|dpy| {
        let ms = new_rb(GL_RGBA8);
        // SAFETY: a plain GL call; `ms` is bound.
        unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, 1, GL_RGBA8, W as GLsizei, H as GLsizei) };
        no_error("glRenderbufferStorageMultisample");
        assert_ne!(renderbuffer(ms).samples, 0);
        let (img, err) = create(dpy, EGL_GL_RENDERBUFFER as u32, ms);
        assert!(img.is_null(), "an EGLImage of a multisampled renderbuffer");
        assert_eq!(err, EGL_BAD_PARAMETER);
        assert!(!renderbuffer(ms).external);

        for internal in [GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_R8, GL_RG8, GL_RGBA8UI] {
            let rb = new_rb(internal);
            refused_and_no_state_left(dpy, rb);
            delete_frees(rb);
        }
    });
}

/// An owned depth (and depth/stencil) renderbuffer: refused; then the depth
/// surface of a draw in place, read back by a blit into a depth texture, and
/// freed.
#[test]
fn an_owned_depth_renderbuffer_is_refused_and_stays_usable() {
    for (internal, point, mask, bits) in [
        (GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, GL_DEPTH_BUFFER_BIT, 0xffff_ff00u32),
        (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT, !0),
    ] {
        on_gc7000(|dpy| {
            let rb = new_rb(internal);
            let colour = new_rb(GL_RGBA8);
            let fb = fbo(&[(GL_COLOR_ATTACHMENT0, colour), (point, rb)]);
            let l = owned::depth_layout(Kind::Tex2D, W, H, 1, 1).expect("an owned depth layout");
            let m = renderbuffer(rb).mem;
            put(&l, &m, &pattern(3));

            refused_and_no_state_left(dpy, rb);

            // SAFETY: plain GL calls.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glEnable(GL_DEPTH_TEST);
            }
            let w = draw();
            // SAFETY: a plain GL call.
            unsafe { glDisable(GL_DEPTH_TEST) };
            for pipe in 0..2 {
                assert_eq!(last(&w, pe_pipe_depth_addr(pipe)), Some(m.gpu as u32), "0x{internal:x}: pipe {pipe}");
            }
            assert_eq!(last(&w, GC_PE_DEPTH_STRIDE), Some(l.level[0].pitch), "0x{internal:x}: the owned row");

            let px = pattern(4);
            put(&l, &m, &px);
            let (mut tex, mut to) = (0, 0);
            // SAFETY: plain GL calls.
            unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, 1, internal, W as GLsizei, H as GLsizei);
                glGenFramebuffers(1, &mut to);
                glBindFramebuffer(GL_FRAMEBUFFER, to);
                glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, tex, 0);
                glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
                let (x, y) = (W as GLint, H as GLint);
                glBlitFramebuffer(0, 0, x, y, 0, 0, x, y, mask, GL_NEAREST);
            }
            no_error("glBlitFramebuffer");
            let ctx = context::current().expect("a current context");
            let slot = names::slot_of(ctx, NameKind::Texture, tex).expect("a texture");
            let tm = ctx.texture_object(slot).expect("a texture object").mem;
            let mut out = vec![0u8; (W * H * 4) as usize];
            owned::read_rect(&l, bytes_of(&tm), 0, 0, 0, 0, W, H, &mut out, W as usize * 4);
            let got: Vec<u32> = out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b) & bits).collect();
            let want: Vec<u32> = px.iter().map(|v| v & bits).collect();
            assert!(got == want, "0x{internal:x}: the blit reads the renderbuffer's values");

            // SAFETY: a plain GL call with a live name.
            unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
            delete_frees(rb);
            // SAFETY: plain GL calls with live names.
            unsafe {
                glDeleteFramebuffers(1, &fb);
                glDeleteFramebuffers(1, &to);
                glDeleteTextures(1, &tex);
                glDeleteRenderbuffers(1, &colour);
            }
            no_error("cleanup");
        });
    }
}
