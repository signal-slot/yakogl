// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): an owned 2D texture (its storage one
//! TILED resource the back end lays out) is an EGLImage source, shared as
//! it is, with no linear twin (issue #24, docs/notes/gc-tiled-storage.md
//! section 6 row 16; Mesa etnaviv's image of a resource is that resource
//! with its layout).
//!
//! On the GC7000:
//!
//! - `eglCreateImageKHR` of an owned RGBA8 2D texture gives an image; no
//!   allocation is made, and texels the CPU wrote are turned to the pixel
//!   engine's B,G,R,A order in place, which every sibling knows. A
//!   texture that `glEGLImageTargetTexture2DOES` attaches to the image takes
//!   no storage of its own either, and reads the source's texels through
//!   the owned layout (glReadPixels of it), CPU writes to either one are
//!   seen through the other, and the storage outlives the source and the
//!   image while the sibling uses it, freed once at the end.
//! - A render into the source and a draw sampling the sibling are one
//!   kick: the pixel engine writes the source's storage TILED, the sampler
//!   reads that same storage TILED behind a texture-cache flush, and no
//!   resolve-engine copy names it.
//! - A renderbuffer on the image shares the tiles too: it reads the CPU's
//!   texels in their colours, sees uploads through the textures, and is drawn
//!   in place. glTexImage2D on the source leaves the siblings the old texels.
//! - Each face of an owned cube is a source too: its image is that face's
//!   tiles, which a texture and a renderbuffer share; a draw into one face
//!   leaves the others as they were, and the cube's storage is freed once.
//!
//! A depth texture and a compressed one are refused as they always were.
//!
//! The host OSAL runs no GPU: what the pixel engine and the sampler do with
//! those words is the board's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_eglimage
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs), which also
 * records the kicks' streams ---------------------------------------------- */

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

/// `n` 32-bit words of the stand-in's memory at GPU address `gpu`.
fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n * 4 <= a.size, "0x{gpu:x}+{} runs off the allocation at 0x{base:x}", n * 4);
        // SAFETY: inside the allocation (checked just above).
        let b = unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n * 4) };
        b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
    })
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

/// The index of the first write of `reg` whose value passes `pred` in
/// `stream` from `from` on.
fn find(stream: &[(u32, u32)], from: usize, reg: u32, pred: impl Fn(u32) -> bool) -> Option<usize> {
    stream.iter().enumerate().skip(from).find(|(_, (r, v))| *r == reg && pred(*v)).map(|(i, _)| i)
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

/* ---- the sources ------------------------------------------------------- */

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

/// A SIZE x SIZE RGBA8 cube with level 0 of every face defined; its name.
fn make_cube() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each face's `img` holds SIZE x SIZE RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_CUBE_MAP, name);
        for f in 0..6u32 {
            let img = rgba_image(10 + f);
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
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
    }
    no_error("glTexImage2D cube");
    name
}

fn make_depth() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; no data.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            SIZE as GLint,
            SIZE as GLint,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
    }
    no_error("glTexImage2D depth");
    name
}

fn make_compressed() -> GLuint {
    let mut name: GLuint = 0;
    let blocks = vec![0u8; (SIZE / 4 * SIZE / 4 * 8) as usize];
    // SAFETY: plain GL calls; `blocks` holds the 4x4 ETC2 RGB blocks.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glCompressedTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_COMPRESSED_RGB8_ETC2,
            SIZE as GLint,
            SIZE as GLint,
            0,
            blocks.len() as GLsizei,
            blocks.as_ptr().cast(),
        );
    }
    no_error("glCompressedTexImage2D");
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

/// An owned texture's storage is the one allocation the tests find new.
fn new_alloc(before: &[u64]) -> u64 {
    let now = live();
    let new: Vec<u64> = now.into_iter().filter(|a| !before.contains(a)).collect();
    assert!(!new.is_empty(), "the texture has storage");
    *new.iter().max_by_key(|a| storage(**a).len()).unwrap()
}

/* ---- the cases ---------------------------------------------------------- */

/// Level 0 of an owned SIZE x SIZE RGBA8 2D texture: its place does not
/// depend on the levels after it (`owned::bind_layout`), so one level
/// gives it.
fn level0() -> Layout {
    owned::owned_layout(Kind::Tex2D, 4, SIZE, SIZE, 1, 1, owned::PAD_X).expect("a layout")
}

/// The RGBA8 texels of level 0 as the owned storage at `gpu` holds them.
fn untiled(gpu: u64) -> Vec<u8> {
    let l = level0();
    let st = storage(gpu);
    let mut out = vec![0u8; (SIZE * SIZE * 4) as usize];
    owned::read_rect(&l, &st, 0, 0, 0, 0, SIZE, SIZE, &mut out, (SIZE * 4) as usize);
    out
}

/// RGBA8 texels with red and blue exchanged: the pixel engine's order.
fn swapped(mut px: Vec<u8>) -> Vec<u8> {
    px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
    px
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

/// Level 0 of 2D texture `t` read back with glReadPixels (RGBA8).
fn read_back(t: GLuint) -> Vec<u8> {
    let fbo = fbo_of(t);
    let mut out = vec![0u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: plain GL calls; `out` holds SIZE x SIZE RGBA texels.
    unsafe {
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glReadPixels(0, 0, SIZE as GLsizei, SIZE as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    no_error("glReadPixels");
    out
}

/// glTexSubImage2D of a 4x3 rectangle at (5, 6) of 2D texture `t`, every
/// texel `v`.
fn sub_upload(t: GLuint, v: [u8; 4]) {
    let px: Vec<u8> = (0..12).flat_map(|_| v).collect();
    // SAFETY: plain GL calls; `px` holds 4x3 RGBA texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 5, 6, 4, 3, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
    }
    no_error("glTexSubImage2D");
}

/// `img` (SIZE x SIZE RGBA8 rows) with the 4x3 rectangle at (5, 6) set to `v`.
fn with_rect(mut img: Vec<u8>, v: [u8; 4]) -> Vec<u8> {
    for y in 6..9u32 {
        for x in 5..9u32 {
            let o = ((y * SIZE + x) * 4) as usize;
            img[o..o + 4].copy_from_slice(&v);
        }
    }
    img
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

/// An owned RGBA8 2D texture gives an image that shares its tiles: no
/// allocation, the tiles unchanged; a sibling texture on it allocates
/// nothing and reads the source's texels; CPU writes through either name
/// are seen through the other; the storage stays while the sibling uses
/// it after the source and the image are gone, and is freed once.
#[test]
fn an_owned_2d_texture_is_an_image_source_shared_in_place() {
    on_gc7000(|dpy| {
        let before = live();
        let t = make_2d();
        let at = new_alloc(&before);
        assert_eq!(untiled(at), rgba_image(1), "the source's texels, tiled at the upload");
        let after_upload = live();

        let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
        assert!(!img.is_null(), "an EGLImage of an owned 2D texture: 0x{err:x}");
        assert_eq!(err, EGL_SUCCESS);
        assert_eq!(live(), after_upload, "the image allocated nothing (no linear twin)");
        assert_eq!(untiled(at), swapped(rgba_image(1)), "the same texels in place, in the pixel engine's order");

        let s = sibling(img);
        assert_eq!(live(), after_upload, "the sibling allocated nothing");
        assert_eq!(read_back(s), rgba_image(1), "the sibling reads the source's texels through the owned layout");
        assert_eq!(read_back(t), rgba_image(1), "the source still reads its own texels");

        /* a CPU write through the source is seen through the sibling, and
         * one through the sibling lands in the source's tiles */
        let a = [0x11, 0x22, 0x33, 0x44];
        sub_upload(t, a);
        assert_eq!(read_back(s), with_rect(rgba_image(1), a), "the source's write, seen through the sibling");
        let b = [0x99, 0x88, 0x77, 0x66];
        sub_upload(s, b);
        assert_eq!(untiled(at), swapped(with_rect(rgba_image(1), b)), "the sibling's write, in the source's tiles");
        assert_eq!(live(), after_upload, "no write allocated anything");

        /* the source and the image go; the sibling keeps the storage */
        // SAFETY: plain GL and EGL calls with live names.
        unsafe {
            glDeleteTextures(1, &t);
            assert_eq!(eglDestroyImageKHR(dpy, img), 1);
        }
        no_error("glDeleteTextures");
        assert!(live().contains(&at), "the storage outlives the source and the image");
        assert_eq!(read_back(s), with_rect(rgba_image(1), b), "the sibling still reads the shared tiles");
        // SAFETY: a plain GL call with a live name.
        unsafe { glDeleteTextures(1, &s) };
        no_error("glDeleteTextures sibling");
        assert!(!live().contains(&at), "the last user freed the storage");
    });
}

/// A render into the owned source, then a draw sampling the sibling: one
/// kick, the pixel engine writes the source's storage TILED, the sampler
/// reads the same storage TILED after a texture-cache flush, and nothing
/// copies it.
#[test]
fn a_render_into_the_source_is_sampled_through_the_image() {
    on_gc7000(|dpy| {
        let before = live();
        let t = make_2d();
        let at = new_alloc(&before);
        let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
        assert!(!img.is_null(), "an EGLImage of an owned 2D texture: 0x{err:x}");
        let s = sibling(img);
        let l = level0();

        let fill = program(
            "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n",
        );
        let sample = program(
            "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 o;\nvoid main() { o = texture(s, vec2(0.3, 0.6)); }\n",
        );
        let fbo = fbo_of(t);
        // SAFETY: plain GL call.
        unsafe { glFinish() };
        let (kicks0, allocs0) = (with_platform(|p| p.kicks.len()), live());
        let refused0 = yakogl::vivante::backend::gc_refused_draws();

        quad(fill);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, s);
            glUseProgram(sample);
            glUniform1i(glGetUniformLocation(sample, c"s".as_ptr()), 0);
        }
        quad(sample);
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "no draw was refused");
        // SAFETY: plain GL call.
        unsafe { glFinish() };
        no_error("glFinish");
        let stream = with_platform(|p| {
            assert_eq!(p.kicks.len(), kicks0 + 1, "the render and the sampling draw are one kick");
            p.kicks.last().cloned().unwrap()
        });
        let w = writes(&stream);

        /* the render: the source's storage, TILED, at the level's row */
        let r = find(&w, 0, pe_pipe_color_addr(0), |v| u64::from(v) == at)
            .unwrap_or_else(|| panic!("the render's colour address 0x{at:x}, the source's storage"));
        let last_before = |reg: u32| w[..r].iter().rev().find(|(x, _)| *x == reg).map(|(_, v)| *v);
        assert_eq!(last_before(GC_PE_COLOR_STRIDE), Some(l.level[0].pitch), "PE_COLOR_STRIDE: the owned row");
        let fmt = last_before(GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
        assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "TILED, not super-tiled");

        /* the sampling draw: the sibling's descriptor names the same
         * storage, read TILED, behind a texture-cache flush */
        let di = (r..w.len()).rev().find(|&i| w[i].0 == nte_descriptor_addr(0)).expect("a descriptor after the render");
        let d = words_at(u64::from(w[di].1), GC_TEXDESC_BYTES / 4);
        let word = |reg: u32| d[reg as usize / 4];
        assert_eq!(u64::from(word(texdesc_lod_addr(0))), at, "the sibling samples the source's storage");
        assert_eq!(
            word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
            texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
            "the sibling is read TILED"
        );
        assert_eq!(word(GC_TEXDESC_LINEAR_STRIDE), l.level[0].pitch, "the owned row");
        assert!(
            find(&w, r, GC_GL_FLUSH_CACHE, |v| v & GC_FLUSH_TEXTURE != 0).is_some_and(|i| i < di),
            "the texture cache is flushed between the render and the sampling draw's descriptor"
        );

        /* nothing copied: no RS copy names the storage, and no allocation
         * the frame made is a colour target or a level any sampler reads
         * (a twin would be one of them) */
        let size = storage(at).len() as u64;
        let in_storage = |v: u32| (at..at + size).contains(&u64::from(v));
        for reg in [GC_RS_SOURCE_ADDR, GC_RS_DEST_ADDR] {
            assert!(!w.iter().any(|(x, v)| *x == reg && in_storage(*v)), "an RS copy names the storage (0x{reg:x})");
        }
        let fresh: Vec<(u64, u64)> =
            live().into_iter().filter(|a| !allocs0.contains(a)).map(|a| (a, a + storage(a).len() as u64)).collect();
        let is_fresh = |v: u32| fresh.iter().any(|(lo, hi)| (*lo..*hi).contains(&u64::from(v)));
        for reg in [pe_pipe_color_addr(0), pe_pipe_color_addr(1)] {
            assert!(!w.iter().any(|(x, v)| *x == reg && is_fresh(*v)), "a colour target in a new allocation");
        }
        for k in 0..32 {
            for (_, desc) in w.iter().filter(|(x, v)| *x == nte_descriptor_addr(k) && *v != 0) {
                let d = words_at(u64::from(*desc), GC_TEXDESC_BYTES / 4);
                let lod0 = d[texdesc_lod_addr(0) as usize / 4];
                assert!(!is_fresh(lod0), "slot {k} samples a new allocation at 0x{lod0:x}, a copy");
            }
        }

        // SAFETY: plain GL and EGL calls with live names.
        unsafe {
            glDeleteFramebuffers(1, &fbo);
            assert_eq!(eglDestroyImageKHR(dpy, img), 1);
        }
    });
}

/// A new renderbuffer on the image's storage, and a framebuffer of it, left
/// bound.
fn renderbuffer_sibling(img: EGLImage) -> (GLuint, GLuint) {
    let (mut rb, mut fbo) = (0, 0);
    // SAFETY: plain GL calls with a live image.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img as GLeglImageOES);
        no_error("glEGLImageTargetRenderbufferStorageOES");
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("renderbuffer sibling");
    (rb, fbo)
}

/// glReadPixels of framebuffer `fbo` (RGBA8).
fn read_fbo(fbo: GLuint) -> Vec<u8> {
    let mut out = vec![0u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: plain GL calls; `out` holds SIZE x SIZE RGBA texels.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glReadPixels(0, 0, SIZE as GLsizei, SIZE as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    out
}

/// The image of an owned texture the CPU wrote, with one level or a chain,
/// is a renderbuffer's storage in place: right colours, uploads seen, draws
/// into the one storage; the old texels stay when the source is specified
/// again, and the renderbuffer, the last user, frees them.
#[test]
fn a_renderbuffer_shares_the_tiles_of_a_texture_the_cpu_wrote() {
    for chain in [false, true] {
        on_gc7000(|dpy| {
            let before = live();
            let t = make_2d();
            if chain {
                for level in 1..=4u32 {
                    let n = SIZE >> level;
                    let px: Vec<u8> = (0..n * n).flat_map(|_| [200u8, 100, 50, level as u8]).collect();
                    // SAFETY: `px` holds the level's n x n RGBA8 texels.
                    unsafe {
                        glTexImage2D(
                            GL_TEXTURE_2D,
                            level as GLint,
                            GL_RGBA as GLint,
                            n as GLint,
                            n as GLint,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            px.as_ptr().cast(),
                        );
                    }
                }
                no_error("the chain");
            }
            let at = new_alloc(&before);
            let allocs = live();
            let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
            assert!(!img.is_null(), "an EGLImage of an owned 2D texture: 0x{err:x}");
            let (rb, fbo) = renderbuffer_sibling(img);
            let s = sibling(img);
            assert_eq!(live(), allocs, "chain {chain}: nothing was allocated");

            assert_eq!(read_fbo(fbo), rgba_image(1), "chain {chain}: the renderbuffer reads the CPU's texels");
            assert_eq!(read_back(t), rgba_image(1), "chain {chain}: so does the source");
            assert_eq!(read_back(s), rgba_image(1), "chain {chain}: and the texture sibling");
            if chain {
                let mut fb1: GLuint = 0;
                let mut px = [0u8; 4];
                // SAFETY: plain GL calls; `px` holds one RGBA8 pixel.
                unsafe {
                    glGenFramebuffers(1, &mut fb1);
                    glBindFramebuffer(GL_FRAMEBUFFER, fb1);
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 1);
                    glReadPixels(3, 3, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
                    glDeleteFramebuffers(1, &fb1);
                }
                no_error("level 1");
                assert_eq!(px, [200, 100, 50, 1], "the source's level 1 keeps its colours");
            }

            /* uploads through either texture */
            let (a, b) = ([0x11, 0x22, 0x33, 0x44], [0x99, 0x88, 0x77, 0x66]);
            sub_upload(t, a);
            assert_eq!(read_fbo(fbo), with_rect(rgba_image(1), a), "the source's upload");
            sub_upload(s, b);
            let now = with_rect(rgba_image(1), b);
            assert_eq!(read_fbo(fbo), now, "the sibling's upload");

            /* a draw into the renderbuffer, then one that samples a texture
             * on the same storage: the texture cache is flushed between */
            let fill = program(
                "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n",
            );
            let sample = program(
                "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 o;\nvoid main() { o = texture(s, vec2(0.3, 0.6)); }\n",
            );
            let refused = yakogl::vivante::backend::gc_refused_draws();
            let kicks0 = with_platform(|p| p.kicks.len());
            // SAFETY: a plain GL call.
            unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo) };
            quad(fill);
            // SAFETY: plain GL calls.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glBindTexture(GL_TEXTURE_2D, s);
                glUseProgram(sample);
                glUniform1i(glGetUniformLocation(sample, c"s".as_ptr()), 0);
            }
            quad(sample);
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            no_error("draws");
            assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw was refused");
            let w: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
            let r = find(&w, 0, pe_pipe_color_addr(0), |v| u64::from(v) == at).expect("the draw's colour address");
            let row = w[..r].iter().rev().find(|(x, _)| *x == GC_PE_COLOR_STRIDE).map(|(_, v)| *v);
            assert_eq!(row, Some(level0().level[0].pitch), "the owned row");
            let di = (r..w.len()).rev().find(|&i| w[i].0 == nte_descriptor_addr(0)).expect("the sampling descriptor");
            let d = words_at(u64::from(w[di].1), GC_TEXDESC_BYTES / 4);
            assert_eq!(
                u64::from(d[texdesc_lod_addr(0) as usize / 4]),
                at,
                "the texture is sampled from the same tiles"
            );
            assert!(
                find(&w, r, GC_GL_FLUSH_CACHE, |v| v & GC_FLUSH_TEXTURE != 0).is_some_and(|i| i < di),
                "the texture cache is flushed between the two"
            );

            /* the source is specified again: new storage, old siblings */
            let other = rgba_image(7);
            let n = SIZE as GLsizei;
            // SAFETY: `other` holds SIZE x SIZE RGBA8 texels.
            unsafe {
                glBindTexture(GL_TEXTURE_2D, t);
                let px = other.as_ptr().cast();
                glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
            }
            no_error("glTexImage2D again");
            assert_eq!(read_back(t), other, "the source's new texels");
            assert_eq!(read_fbo(fbo), now, "the renderbuffer keeps the old ones");
            assert_eq!(read_back(s), now, "and so does the texture");

            // SAFETY: plain GL and EGL calls with live names.
            unsafe {
                assert_eq!(eglDestroyImageKHR(dpy, img), 1);
                glDeleteTextures(1, &t);
                glDeleteTextures(1, &s);
            }
            assert!(live().contains(&at), "the renderbuffer still uses the storage");
            assert_eq!(read_fbo(fbo), now, "the last user reads it");
            // SAFETY: plain GL calls with live names.
            unsafe {
                glDeleteFramebuffers(1, &fbo);
                glDeleteRenderbuffers(1, &rb);
            }
            no_error("delete");
            /* a second free is a fault `on_gc7000` reports */
            assert!(!live().contains(&at), "the last user freed the storage");
        });
    }
}

/// Level 0 of face `f` of cube `t` read back with glReadPixels (RGBA8).
fn read_face(t: GLuint, f: u32) -> Vec<u8> {
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f;
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, t, 0);
    }
    let out = read_fbo(fbo);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    no_error("face read");
    out
}

/// Each face of an owned cube is an image source that shares that face's
/// tiles: no allocation; a texture and a renderbuffer on the image read the
/// face; an upload through the cube is seen through them; a draw into one
/// face's renderbuffer is read through the cube and the texture and leaves
/// the other five as they were; the cube's storage stays while any sibling
/// uses it and is freed once.
#[test]
fn an_owned_cube_face_is_shared_in_place() {
    on_gc7000(|dpy| {
        let before = live();
        let t = make_cube();
        let at = new_alloc(&before);
        let allocs = live();
        let l = owned::owned_layout(Kind::Cube, 4, SIZE, SIZE, 6, 1, owned::PAD_X).expect("a layout");
        let stride = u64::from(l.level[0].layer_stride);
        let face_at = |f: u32| at + u64::from(f) * stride;

        let images: Vec<EGLImage> = (0..6u32)
            .map(|f| {
                let (img, err) = create(dpy, EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X as u32 + f, t);
                assert!(!img.is_null(), "an EGLImage of owned cube face {f}: 0x{err:x}");
                img
            })
            .collect();
        assert_eq!(live(), allocs, "the images allocated nothing");
        let textures: Vec<GLuint> = images.iter().map(|&img| sibling(img)).collect();
        let rbs: Vec<(GLuint, GLuint)> = images.iter().map(|&img| renderbuffer_sibling(img)).collect();
        assert_eq!(live(), allocs, "the siblings allocated nothing");

        let mut now: Vec<Vec<u8>> = (0..6u32).map(|f| rgba_image(10 + f)).collect();
        for f in 0..6usize {
            assert_eq!(read_face(t, f as u32), now[f], "face {f} through the cube");
            assert_eq!(read_back(textures[f]), now[f], "face {f} through the texture");
            assert_eq!(read_fbo(rbs[f].1), now[f], "face {f} through the renderbuffer");
        }

        /* an upload into each face of the cube reaches that face's siblings */
        for f in 0..6usize {
            let v = [f as u8, 0x22, 0x33, 0x44];
            let px: Vec<u8> = (0..12).flat_map(|_| v).collect();
            // SAFETY: plain GL calls; `px` holds 4x3 RGBA texels.
            unsafe {
                glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f as u32;
                glTexSubImage2D(face, 0, 5, 6, 4, 3, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
            }
            no_error("glTexSubImage2D of a face");
            now[f] = with_rect(core::mem::take(&mut now[f]), v);
            assert_eq!(read_back(textures[f]), now[f], "face {f}: the upload, through the texture");
            assert_eq!(read_fbo(rbs[f].1), now[f], "face {f}: the upload, through the renderbuffer");
        }

        /* a draw into one face: the pixel engine writes that face's tiles */
        let fill = program(
            "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n",
        );
        const DRAWN: usize = 3;
        let refused = yakogl::vivante::backend::gc_refused_draws();
        let kicks0 = with_platform(|p| p.kicks.len());
        // SAFETY: a plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, rbs[DRAWN].1) };
        quad(fill);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        no_error("draw into a face");
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw was refused");
        let w: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
        let targets: Vec<u64> =
            w.iter().filter(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| u64::from(*v)).collect();
        assert!(!targets.is_empty(), "the draw has a colour target");
        assert!(targets.iter().all(|&a| a == face_at(DRAWN as u32)), "the drawn face only: {targets:x?}");
        /* the stand-in OSAL runs no GPU: the draw's texels are the board's
         * to show; every other face is as it was, through all three names */
        for f in (0..6usize).filter(|&f| f != DRAWN) {
            assert_eq!(read_face(t, f as u32), now[f], "face {f} through the cube");
            assert_eq!(read_back(textures[f]), now[f], "face {f} through the texture");
            assert_eq!(read_fbo(rbs[f].1), now[f], "face {f} through the renderbuffer");
        }

        /* the cube and the images go, then the siblings one by one */
        // SAFETY: plain GL and EGL calls with live names.
        unsafe {
            glDeleteTextures(1, &t);
            for &img in &images {
                assert_eq!(eglDestroyImageKHR(dpy, img), 1);
            }
        }
        no_error("delete the cube and the images");
        for f in 0..6usize {
            assert!(live().contains(&at), "face {f}'s siblings still use the storage");
            assert_eq!(read_back(textures[f]), now[f], "face {f} after the cube is gone");
            // SAFETY: plain GL calls with live names.
            unsafe {
                glDeleteTextures(1, &textures[f]);
                glDeleteFramebuffers(1, &rbs[f].1);
                glDeleteRenderbuffers(1, &rbs[f].0);
            }
            no_error("delete a face's siblings");
        }
        /* a second free is a fault `on_gc7000` reports */
        assert!(!live().contains(&at), "the last user freed the storage");
    });
}

/// A depth texture and a compressed one are refused with the error they
/// always gave.
#[test]
fn a_depth_or_compressed_source_is_refused_as_before() {
    on_gc7000(|dpy| {
        for t in [make_depth(), make_compressed()] {
            let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
            assert!(img.is_null(), "an EGLImage of a depth or compressed texture");
            assert_eq!(err, EGL_BAD_PARAMETER);
        }
    });
}
