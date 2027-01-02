// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A CPU write of a texture finds a pending glClear of the same storage under
//! another name (issue #24, plan #583 item clear-found-by-storage). The clear
//! is recorded, not carried out, until a draw, a flush or a CPU access of an
//! image it covers. An EGLImage's storage has several names: the source and
//! sibling textures, and renderbuffers made from the image. A clear through
//! one of them, then glTexSubImage2D through another, must leave the upload:
//! the clear goes out first. A depth-stencil texture attached at the stencil
//! point alone is looked up too.
//!
//! Runs on the Vivante back end over a stand-in OSAL that carries out the
//! resolve engine's fills on host memory, so the clear and the upload land in
//! the order the library gave them.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_clear_found_by_storage
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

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
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the resolve engine's fills ------------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The destination of every resolve-engine fill carried out, in order.
    fills: Vec<u64>,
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

/// Every register write of `words`, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(&v) = words.get(i + 1 + k) {
                        out.push((base + 4 * k as u32, v));
                    }
                }
                i += 1 + count;
                /* a LOAD_STATE of an even count is padded to 64 bits */
                if count.is_multiple_of(2) {
                    i += 1;
                }
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

/// Carry out the resolve engine's fills of one stream on host memory. Every
/// fill here is of one colour or value over a whole image, so a tiled
/// destination's window is the same bytes as a linear one's: `w` x `h` pixels
/// of 32 bits from the destination on, under CLEAR_CONTROL's byte mask (four
/// bits a pixel, repeating every four pixels).
fn run_fills(p: &mut Platform, words: &[u32]) {
    let mut regs: BTreeMap<u32, u32> = BTreeMap::new();
    for (r, v) in writes(words) {
        regs.insert(r, v);
        if r != GC_RS_KICKER {
            continue;
        }
        let get = |r: u32| regs.get(&r).copied().unwrap_or(0);
        let clear = get(GC_RS_CLEAR_CONTROL);
        if clear & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0 {
            p.faults.push(format!("a resolve-engine copy (config 0x{:x}), not a fill", get(GC_RS_CONFIG)));
            continue;
        }
        let window = get(GC_RS_WINDOW_SIZE);
        let (w, h) = ((window & 0xffff) as usize, (window >> 16) as usize);
        let dest = get(rs_pipe_dest_addr(0)) as u64;
        let value = get(rs_fill_value(0)).to_le_bytes();
        let Some((&base, a)) = p.allocs.range_mut(..=dest).next_back() else {
            p.faults.push(format!("a fill of 0x{dest:x}, which is no allocation"));
            continue;
        };
        let off = (dest - base) as usize;
        if off + w * h * 4 > a.size {
            p.faults.push(format!("a fill of {} bytes at 0x{dest:x}, past its allocation", w * h * 4));
            continue;
        }
        // SAFETY: the allocation holds `size` bytes, checked above.
        let mem = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for (k, px) in mem[off..off + w * h * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for (i, b) in px.iter_mut().enumerate() {
                if clear & (1 << ((k % 4) * 4 + i)) != 0 {
                    *b = value[i];
                }
            }
        }
        p.fills.push(dest);
    }
}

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
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        run_fills(p, &words);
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

/// An application's native buffer: host memory of its own.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        unsafe { (*out).phys = phys };
    }
    rc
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

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the names ------------------------------------------------------------ */

/// A multiple of the resolve engine's window, and of a super-tile.
const SIZE: u32 = 64;

/// The colour of every clear, and the texels of every upload. Red equals blue
/// in both: the channel order of the storage is not this test's question.
const CLEAR: [u8; 4] = [0, 255, 0, 255];
const UPLOAD: [u8; 4] = [200, 10, 200, 255];

/// A new 2D texture name, bound, with nearest filtering.
fn new_texture() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    name
}

/// A texture of the library's own storage.
fn owned_texture(internal: GLenum, format: GLenum, ty: GLenum) -> GLuint {
    let name = new_texture();
    let zero = vec![0u8; (SIZE * SIZE * 4) as usize];
    let n = SIZE as GLsizei;
    // SAFETY: plain GL calls; `zero` holds SIZE x SIZE 32-bit texels.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, n, n, 0, format, ty, zero.as_ptr().cast()) };
    no_error("glTexImage2D");
    name
}

/// A new texture name on the image's storage.
fn sibling(img: EGLImage) -> GLuint {
    let name = new_texture();
    // SAFETY: a live image.
    unsafe { glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES) };
    no_error("glEGLImageTargetTexture2DOES");
    name
}

/// A new renderbuffer on the image's storage.
fn image_renderbuffer(img: EGLImage) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls with a live image.
    unsafe {
        glGenRenderbuffers(1, &mut name);
        glBindRenderbuffer(GL_RENDERBUFFER, name);
        glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img as GLeglImageOES);
    }
    no_error("glEGLImageTargetRenderbufferStorageOES");
    name
}

/// An image of owned 2D texture `t`.
fn texture_image(dpy: EGLDisplay, t: GLuint) -> EGLImage {
    // SAFETY: plain EGL calls with the live current context.
    let img = unsafe {
        let c = eglGetCurrentContext();
        let buffer = t as usize as EGLClientBuffer;
        eglCreateImageKHR(dpy, c, EGL_GL_TEXTURE_2D as EGLenum, buffer, core::ptr::null())
    };
    assert!(!img.is_null(), "an image of the texture");
    img
}

/// An image of an application's SIZE x SIZE buffer of RGBA8888 rows.
fn pixmap_image(dpy: EGLDisplay) -> EGLImage {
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
    assert!(!img.is_null(), "an image of the buffer");
    img
}

#[derive(Clone, Copy)]
enum Name {
    Texture(GLuint),
    Renderbuffer(GLuint),
}

/// Record a whole clear of a framebuffer with `name` alone at `point`, which
/// stays bound: nothing is submitted.
fn pending_clear(name: Name, point: GLenum, mask: GLbitfield) {
    let filled = fills();
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        match name {
            Name::Texture(t) => glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0),
            Name::Renderbuffer(r) => glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, r),
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClearStencil(5);
        glClear(mask);
    }
    no_error("glClear");
    assert_eq!(fills(), filled, "the clear waits for a draw or a flush");
}

fn fills() -> usize {
    with_platform(|p| p.fills.len())
}

/// The fills since the first `from` that start inside texture `t`'s storage.
fn fills_into(t: GLuint, from: usize) -> usize {
    let c = context::current().expect("a context");
    let mem = c.objs().textures[t as usize].mem;
    with_platform(|p| p.fills[from..].iter().filter(|&&at| (mem.gpu..mem.gpu + mem.size as u64).contains(&at)).count())
}

/// glTexSubImage2D of the whole upper half of texture `t` with `data`.
fn upload_half(t: GLuint, format: GLenum, ty: GLenum, data: &[u8]) {
    let (w, h) = (SIZE as GLsizei, (SIZE / 2) as GLsizei);
    // SAFETY: plain GL calls; `data` holds SIZE x SIZE/2 32-bit texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, h, w, h, format, ty, data.as_ptr().cast());
    }
    no_error("glTexSubImage2D");
}

/// A clear pends through `clear`; glTexSubImage2D through texture `write`,
/// which has the same storage. The clear is emitted by the upload, before its
/// CPU write: the upper half reads the upload, the lower one the clear.
#[track_caller]
fn clear_then_upload(clear: Name, write: GLuint) {
    pending_clear(clear, GL_COLOR_ATTACHMENT0, GL_COLOR_BUFFER_BIT);
    let filled = fills();
    upload_half(write, GL_RGBA, GL_UNSIGNED_BYTE, &UPLOAD.repeat((SIZE * SIZE / 2) as usize));
    assert_eq!(fills_into(write, filled), 1, "the upload emits the pending clear of its storage");
    let mut fbo: GLuint = 0;
    let mut out = vec![0u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: plain GL calls; `out` holds SIZE x SIZE RGBA texels.
    unsafe {
        glFinish();
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, write, 0);
        glReadPixels(0, 0, SIZE as GLsizei, SIZE as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    let (low, high) = out.as_chunks::<4>().0.split_at((SIZE * SIZE / 2) as usize);
    assert!(high.iter().all(|&p| p == UPLOAD), "the upload: {:?}", high[0]);
    assert!(low.iter().all(|&p| p == CLEAR), "the clear under it: {:?}", low[0]);
}

/* ---- the cases ---------------------------------------------------------- */

/// The control: one name for both.
#[test]
fn a_clear_through_the_written_texture_goes_out_first() {
    on_gc7000(|_| {
        let a = owned_texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE);
        clear_then_upload(Name::Texture(a), a);
    });
}

#[test]
fn a_clear_through_the_source_is_found_through_the_sibling_texture() {
    on_gc7000(|dpy| {
        let a = owned_texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE);
        let b = sibling(texture_image(dpy, a));
        clear_then_upload(Name::Texture(a), b);
    });
}

#[test]
fn a_clear_through_the_sibling_texture_is_found_through_the_source() {
    on_gc7000(|dpy| {
        let a = owned_texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE);
        let b = sibling(texture_image(dpy, a));
        clear_then_upload(Name::Texture(b), a);
    });
}

#[test]
fn a_clear_of_a_native_buffer_is_found_through_another_texture() {
    on_gc7000(|dpy| {
        let img = pixmap_image(dpy);
        let (a, b) = (sibling(img), sibling(img));
        clear_then_upload(Name::Texture(a), b);
    });
}

#[test]
fn a_clear_through_an_image_renderbuffer_is_found_through_a_texture() {
    on_gc7000(|dpy| {
        let img = pixmap_image(dpy);
        let r = image_renderbuffer(img);
        let t = sibling(img);
        clear_then_upload(Name::Renderbuffer(r), t);
    });
}

/// An upload never stores the stencil byte, so nothing shows in the texels:
/// the emission before the write is what is checked.
#[test]
fn a_clear_of_a_stencil_only_attachment_goes_out_first() {
    on_gc7000(|_| {
        let t = owned_texture(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8);
        pending_clear(Name::Texture(t), GL_STENCIL_ATTACHMENT, GL_STENCIL_BUFFER_BIT);
        let filled = fills();
        upload_half(t, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, &vec![0u8; (SIZE * SIZE * 2) as usize]);
        assert_eq!(fills_into(t, filled), 1, "the upload emits the pending stencil clear");
    });
}
