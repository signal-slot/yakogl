// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: a pending glClear reaches the images that were attached when it
//! was called and no other (issue #24, plan #583 item clear-keeps-its-targets).
//!
//! glClear is delayed until a draw or a flush. An image attached to an empty
//! point in between took the clear as well, or cut it to its own size, or lost
//! it with a framebuffer it made incomplete; and the clear of a deleted image
//! landed on the image attached there next, or raised
//! GL_INVALID_FRAMEBUFFER_OPERATION at a glFinish with nothing attached.
//!
//! Each case runs beside a control with glFlush straight after the clear,
//! which must give the same error and the same texels.
//!
//! Runs on the Vivante back end over a stand-in OSAL. At each submit it
//! carries out the stream's resolve-engine fills and its draws: a draw stores
//! green, and the depth 0.25, over the scissor window of every surface it
//! writes. Every clear here is of those values, or gray by a fill. A clear of
//! one whole target is a fill, which no other image's size cuts, so the size
//! cases use a scissored clear or several targets.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_clear_keeps_targets
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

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
use yakogl::vivante::layout::{depth_offset, Layout};
use yakogl::vivante::owned::z24_of;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL ------------------------------------------------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
    freed: bool,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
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
        p.allocs.insert(gpu, Alloc { mem, size, freed: false });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| match p.allocs.get_mut(&m.gpu) {
        Some(a) if !a.freed => a.freed = true,
        _ if !m.impl_.is_null() => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
        _ => {}
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

type Regs = BTreeMap<u32, u32>;

/// The bytes of the allocation that holds `addr`, and `addr`'s offset in it.
fn bytes_at(p: &mut Platform, addr: u32) -> Option<(&mut [u8], usize)> {
    let (base, a) = p.allocs.range_mut(..=u64::from(addr)).next_back()?;
    let off = (u64::from(addr) - base) as usize;
    // SAFETY: the allocation holds `size` bytes, borrowed from the platform.
    let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
    (off < bytes.len()).then_some((bytes, off))
}

/// A resolve-engine fill: the whole window of 32-bit pixels set to the fill
/// value. Every fill here is of a whole image, so the tiling does not change
/// which bytes are written.
fn fill(p: &mut Platform, regs: &Regs) {
    let r = |reg: u32| regs.get(&reg).copied().unwrap_or(0);
    if r(GC_RS_CLEAR_CONTROL) & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0 {
        p.faults.push("a resolve-engine copy, not a fill".into());
        return;
    }
    let n = (r(GC_RS_WINDOW_SIZE) & 0xffff) as usize * (r(GC_RS_WINDOW_SIZE) >> 16) as usize * 4;
    let (dest, value) = (r(rs_pipe_dest_addr(0)), r(rs_fill_value(0)));
    match bytes_at(p, dest).and_then(|(b, off)| b.get_mut(off..off + n)) {
        Some(window) => window.as_chunks_mut::<4>().0.fill(value.to_le_bytes()),
        None => p.faults.push(format!("a fill of {n} bytes at 0x{dest:x}, past its allocation")),
    }
}

/// A draw: [`GREEN`] over the scissor window of each colour target it writes
/// (4x4-tiled) and [`CLEAR_DEPTH`] over that of the depth surface.
fn draw(p: &mut Platform, regs: &Regs) {
    let r = |reg: u32| regs.get(&reg).copied().unwrap_or(0);
    let (x0, y0) = (r(GC_SE_SCISSOR_LEFT) >> 16, r(GC_SE_SCISSOR_TOP) >> 16);
    let x1 = r(GC_SE_SCISSOR_RIGHT).wrapping_sub(GC_SE_SCISSOR_MARGIN_RIGHT) >> 16;
    let y1 = r(GC_SE_SCISSOR_BOTTOM).wrapping_sub(GC_SE_SCISSOR_MARGIN_BOTTOM) >> 16;
    let mut store = |what: &str, addr: u32, word: [u8; 4], from: usize, at: &dyn Fn(u32, u32) -> usize| {
        let Some((bytes, off)) = bytes_at(p, addr) else {
            p.faults.push(format!("{what} at 0x{addr:x}, which is no allocation"));
            return;
        };
        for (x, y) in (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))) {
            match bytes.get_mut(off + at(x, y)..off + at(x, y) + 4) {
                Some(px) => px[from..].copy_from_slice(&word[from..]),
                None => {
                    p.faults.push(format!("{what}: pixel ({x}, {y}) is past its storage"));
                    return;
                }
            }
        }
    };
    for rt in 0..2 {
        let (addr, stride, mask) = if rt == 0 {
            let mask = r(GC_PE_COLOR_FORMAT) & pe_color_format_components(0xf);
            (r(pe_pipe_color_addr(0)), r(GC_PE_COLOR_STRIDE), mask)
        } else {
            let mask = r(pe_halti5_rt_colormask(rt)) & pe_halti5_rt_colormask_components(0xf);
            (r(pe_rt_addr_8_pipe(rt, 0)), rt_config_stride(r(pe_rt_config_8(rt))), mask)
        };
        if mask != 0 {
            store("colour", addr, GREEN, 0, &|x, y| {
                ((((y / 4) * (stride / 16) + x / 4) * 16 + (y % 4) * 4 + x % 4) * 4) as usize
            });
        }
    }
    let config = r(GC_PE_DEPTH_CONFIG);
    if config & GC_PE_DEPTH_WRITE_ENABLE != 0 && config & GC_PE_DEPTH_DISABLE_ZS == 0 {
        let layout = if config & GC_PE_DEPTH_SUPER_TILED != 0 { Layout::SuperTiled } else { Layout::Linear };
        let stride = r(GC_PE_DEPTH_STRIDE);
        let word = (z24_of(CLEAR_DEPTH) << 8).to_le_bytes();
        store("depth", r(pe_pipe_depth_addr(0)), word, 1, &|x, y| depth_offset(layout, x, y, 4, stride));
    }
}

/// The stream is carried out at once.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        let Some(a) = p.allocs.get(&k.stream_gpu).filter(|_| k.magic == GC_KICK_MAGIC) else {
            p.faults.push(format!("a kick of 0x{:x} with magic 0x{:x}", k.stream_gpu, k.magic));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        let mut regs = Regs::new();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            i += match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = (w >> 16 & 0x3ff) as usize;
                    for (n, &v) in words[i + 1..].iter().take(count).enumerate() {
                        let reg = (w & 0xffff) * 4 + 4 * n as u32;
                        regs.insert(reg, v);
                        if reg == GC_RS_KICKER {
                            fill(p, &regs);
                        }
                    }
                    /* an even count is padded to 64 bits */
                    1 + count + usize::from(count.is_multiple_of(2))
                }
                GC_OP_DRAW_INSTANCED => {
                    draw(p, &regs);
                    4
                }
                GC_OP_STALL => 2,
                _ => 1,
            };
        }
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

/// Run `case` on the Vivante back end with a current ES 3 context.
fn on_gc7000<R>(case: impl FnOnce() -> R) -> R {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: SERIAL is held; the tables are statics.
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
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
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
    let r = match r {
        Ok(r) => r,
        Err(e) => std::panic::resume_unwind(e),
    };
    assert!(faults.is_empty(), "the stand-in: {faults:?}");
    r
}

/* ---- GL ------------------------------------------------------------------------ */

/// RGBA and BGRA alike.
const GREEN: [u8; 4] = [0, 255, 0, 255];
const GRAY: [u8; 4] = [128, 128, 128, 255];
/// The depth every depth clear here is of, and the depth images hold before.
const CLEAR_DEPTH: f32 = 0.25;
const OLD_DEPTH: f32 = 0.75;

const BIG: GLsizei = 64;
const SMALL: GLsizei = 16;
const COLOR1: GLenum = GL_COLOR_ATTACHMENT0 + 1;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

#[derive(Clone, Copy)]
enum Image {
    Texture(GLuint),
    Renderbuffer(GLuint),
}
use Image::*;

/// A gray `n` x `n` RGBA8 texture.
fn texture(n: GLsizei) -> Image {
    let gray = GRAY.repeat((n * n) as usize);
    let mut t = 0;
    // SAFETY: `gray` holds n x n RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, n, n);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, n, n, GL_RGBA, GL_UNSIGNED_BYTE, gray.as_ptr().cast());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    no_error("the texture");
    Texture(t)
}

/// An `n` x `n` depth texture of [`OLD_DEPTH`].
fn depth_texture(n: GLsizei) -> Image {
    let old = vec![z24_of(OLD_DEPTH) << 8; (n * n) as usize];
    let mut t = 0;
    // SAFETY: `old` holds n x n 32-bit depths.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT24, n, n);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, n, n, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, old.as_ptr().cast());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    no_error("the depth texture");
    Texture(t)
}

/// A gray [`BIG`] x [`BIG`] RGBA8 renderbuffer.
fn renderbuffer() -> Image {
    let mut r = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut r);
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, BIG, BIG);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        framebuffer(&[(GL_COLOR_ATTACHMENT0, Renderbuffer(r))]);
        glClearColor(128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert!(pixels(Renderbuffer(r), BIG).iter().all(|&p| p == GRAY), "a gray renderbuffer");
    Renderbuffer(r)
}

fn delete(image: Image) {
    // SAFETY: one live name.
    unsafe {
        match image {
            Texture(t) => glDeleteTextures(1, &t),
            Renderbuffer(r) => glDeleteRenderbuffers(1, &r),
        }
    }
    no_error("the delete");
}

fn attach(point: GLenum, image: Image) {
    // SAFETY: plain GL calls.
    unsafe {
        match image {
            Texture(t) => glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0),
            Renderbuffer(r) => glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, r),
        }
    }
    no_error("the attachment");
}

/// A new framebuffer with `images`, bound, whose draw buffers are colour
/// attachments 0 and 1.
fn framebuffer(images: &[(GLenum, Image)]) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls; the list has two entries.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        for &(point, image) in images {
            attach(point, image);
        }
        glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, COLOR1].as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("the framebuffer");
    f
}

/// glClear of `mask` to green and [`CLEAR_DEPTH`], in the box of `scissor` x
/// `scissor` pixels at the origin if given; the control (`flush`) then
/// flushes.
fn clear(mask: GLbitfield, scissor: Option<GLsizei>, flush: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClearDepthf(CLEAR_DEPTH);
        if let Some(n) = scissor {
            glEnable(GL_SCISSOR_TEST);
            glScissor(0, 0, n, n);
        }
        glClear(mask);
        glDisable(GL_SCISSOR_TEST);
        if flush {
            glFlush();
        }
    }
    no_error("glClear");
}

/// glFinish, and the error it leaves.
fn finish() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glGetError()
    }
}

/// The `n` x `n` pixels of colour image `image`.
fn pixels(image: Image, n: GLsizei) -> Vec<[u8; 4]> {
    framebuffer(&[(GL_COLOR_ATTACHMENT0, image)]);
    let mut px = vec![[0u8; 4]; (n * n) as usize];
    // SAFETY: `px` holds n x n RGBA8 pixels.
    unsafe { glReadPixels(0, 0, n, n, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    no_error("glReadPixels");
    px
}

/// `n` x `n` pixels, green in the box of `green` x `green` at the origin and
/// gray outside it.
fn green_box(n: GLsizei, green: GLsizei) -> Vec<[u8; 4]> {
    (0..n * n).map(|i| if i % n < green && i / n < green { GREEN } else { GRAY }).collect()
}

/// The storage `make` allocated for its image (the largest allocation).
fn storage_of(make: impl FnOnce() -> Image) -> (Image, u64) {
    let before: Vec<u64> = with_platform(|p| p.allocs.keys().copied().collect());
    let image = make();
    let store = with_platform(|p| {
        let new = p.allocs.iter().filter(|(g, a)| !a.freed && !before.contains(g));
        new.max_by_key(|(_, a)| a.size).map(|(&g, _)| g).expect("storage")
    });
    (image, store)
}

/// The one depth the first [`SMALL`] x [`SMALL`] words of the D24S8 storage at
/// `store` hold, to a sixteenth (an upload rounds by a step of 24 bits).
fn depth_in(store: u64) -> f32 {
    with_platform(|p| {
        // SAFETY: a depth image here has at least that many words.
        let words = unsafe {
            core::slice::from_raw_parts(p.allocs[&store].mem.as_ptr() as *const u32, (SMALL * SMALL) as usize)
        };
        assert!(words.iter().all(|w| w >> 8 == words[0] >> 8), "one depth");
        ((words[0] >> 8) as f32 / 0xff_ffff as f32 * 16.0).round() / 16.0
    })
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

static QUAD: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];

/// A quad into both draw buffers, scissored to 8 x 8 pixels at the origin.
fn draw_box() {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o[2];\n\
              void main() { o[0] = vec4(0.0, 1.0, 0.0, 1.0); o[1] = vec4(0.0, 1.0, 0.0, 1.0); }\n";
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glViewport(0, 0, BIG, BIG);
        glEnable(GL_SCISSOR_TEST);
        glScissor(0, 0, 8, 8);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, QUAD.as_ptr().cast());
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glDisable(GL_SCISSOR_TEST);
    }
    no_error("the draw");
}

/// `case` with a flush after the clear gives `want`, and so it does without.
fn beside_the_control<R: PartialEq + core::fmt::Debug>(want: R, case: impl Fn(bool) -> R) {
    /* assert!, not assert_eq!: an image is thousands of pixels */
    for (flush, what) in [(true, "the control"), (false, "the pending clear")] {
        let got = on_gc7000(|| case(flush));
        assert!(got == want, "{what} gives other texels or another error: {}", summary(&got));
    }
}

/// The start and the end of a result.
fn summary(r: &impl core::fmt::Debug) -> String {
    let text = format!("{r:?}");
    if text.len() < 160 {
        return text;
    }
    format!("{} ... {}", &text[..80], &text[text.len() - 80..])
}

const COLOUR: GLbitfield = GL_COLOR_BUFFER_BIT;
const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;

/* ---- an image attached after the clear ---------------------------------------- */

#[test]
fn an_image_attached_to_an_empty_point_keeps_its_texels() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, BIG), green_box(BIG, 0)), |flush| {
        let (t0, t1) = (texture(BIG), texture(BIG));
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, None, flush);
        attach(COLOR1, t1);
        (finish(), pixels(t0, BIG), pixels(t1, BIG))
    });
}

#[test]
fn an_image_attached_to_an_empty_point_takes_only_the_draw_after_it() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, BIG), green_box(BIG, 8)), |flush| {
        let (t0, t1) = (texture(BIG), texture(BIG));
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, None, flush);
        attach(COLOR1, t1);
        draw_box();
        (finish(), pixels(t0, BIG), pixels(t1, BIG))
    });
}

#[test]
fn a_smaller_image_does_not_cut_the_clear() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, BIG), green_box(SMALL, 0)), |flush| {
        let (t0, t1) = (texture(BIG), texture(SMALL));
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, None, flush);
        attach(COLOR1, t1);
        (finish(), pixels(t0, BIG), pixels(t1, SMALL))
    });
}

#[test]
fn a_smaller_depth_image_does_not_cut_a_scissored_clear() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, 50)), |flush| {
        let (t0, depth) = (texture(BIG), depth_texture(SMALL));
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, Some(50), flush);
        attach(GL_DEPTH_ATTACHMENT, depth);
        (finish(), pixels(t0, BIG))
    });
}

fn a_depth_image_attached_after(mask: GLbitfield) {
    let green = if mask & COLOUR != 0 { BIG } else { 0 };
    beside_the_control((GL_NO_ERROR, green_box(BIG, green), OLD_DEPTH), |flush| {
        let t0 = texture(BIG);
        let (depth, store) = storage_of(|| depth_texture(BIG));
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(mask, None, flush);
        attach(GL_DEPTH_ATTACHMENT, depth);
        (finish(), pixels(t0, BIG), depth_in(store))
    });
}

#[test]
fn a_depth_image_attached_after_a_colour_and_depth_clear_keeps_its_depth() {
    a_depth_image_attached_after(COLOUR | DEPTH);
}

#[test]
fn a_depth_image_attached_after_a_depth_clear_keeps_its_depth() {
    a_depth_image_attached_after(DEPTH);
}

#[test]
fn an_image_that_makes_the_framebuffer_incomplete_does_not_lose_the_clear() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, BIG)), |flush| {
        let t0 = texture(BIG);
        let mut empty = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut empty);
            glBindTexture(GL_TEXTURE_2D, empty);
        }
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, None, flush);
        attach(COLOR1, Texture(empty));
        // SAFETY: a plain GL call.
        assert_ne!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
        (finish(), pixels(t0, BIG))
    });
}

/* ---- an image deleted after the clear ------------------------------------------ */

/// Clear an image, delete it, attach another in its place.
fn deleted_and_replaced(make: fn() -> Image) {
    beside_the_control((GL_NO_ERROR, green_box(BIG, 0)), |flush| {
        let (t0, t1) = (make(), make());
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, None, flush);
        delete(t0);
        attach(GL_COLOR_ATTACHMENT0, t1);
        (finish(), pixels(t1, BIG))
    });
}

#[test]
fn the_clear_of_a_deleted_texture_does_not_reach_the_next_one() {
    deleted_and_replaced(|| texture(BIG));
}

#[test]
fn the_clear_of_a_deleted_renderbuffer_does_not_reach_the_next_one() {
    deleted_and_replaced(renderbuffer);
}

/// Clear an image and delete it; nothing is attached at the glFinish.
fn deleted_and_finished(make: fn() -> Image) {
    for mask in [COLOUR, COLOUR | DEPTH] {
        beside_the_control(GL_NO_ERROR, |flush| {
            let t0 = make();
            framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
            clear(mask, None, flush);
            delete(t0);
            finish()
        });
    }
}

#[test]
fn the_clear_of_a_deleted_texture_is_no_error() {
    deleted_and_finished(|| texture(BIG));
}

#[test]
fn the_clear_of_a_deleted_renderbuffer_is_no_error() {
    deleted_and_finished(renderbuffer);
}

/// The image beside the deleted one is cleared, as far as the clear reached
/// with both attached, and the one attached in its place is not.
#[test]
fn the_other_images_keep_the_clear() {
    for deleted in [BIG, SMALL] {
        beside_the_control((GL_NO_ERROR, green_box(BIG, deleted), green_box(BIG, 0)), |flush| {
            let (t0, t1, t2) = (texture(deleted), texture(BIG), texture(BIG));
            framebuffer(&[(GL_COLOR_ATTACHMENT0, t0), (COLOR1, t1)]);
            clear(COLOUR, None, flush);
            delete(t0);
            attach(GL_COLOR_ATTACHMENT0, t2);
            (finish(), pixels(t1, BIG), pixels(t2, BIG))
        });
    }
}

/// A depth clear alone: the depth image attached after the delete was made
/// before it and has contents.
#[test]
fn the_depth_clear_of_a_deleted_image_does_not_reach_the_next_one() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, 0), OLD_DEPTH), |flush| {
        let (t0, d0) = (texture(BIG), depth_texture(BIG));
        let (d1, store) = storage_of(|| depth_texture(BIG));
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0), (GL_DEPTH_ATTACHMENT, d0)]);
        clear(DEPTH, None, flush);
        delete(d0);
        attach(GL_DEPTH_ATTACHMENT, d1);
        (finish(), pixels(t0, BIG), depth_in(store))
    });
}

/// A deleted texture that another framebuffer holds lives on with the clear.
#[test]
fn a_deleted_image_held_elsewhere_gets_the_clear() {
    beside_the_control((GL_NO_ERROR, green_box(BIG, BIG)), |flush| {
        let t0 = texture(BIG);
        let holder = framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        framebuffer(&[(GL_COLOR_ATTACHMENT0, t0)]);
        clear(COLOUR, None, flush);
        delete(t0);
        let e = finish();
        let mut px = vec![[0u8; 4]; (BIG * BIG) as usize];
        // SAFETY: `px` holds BIG x BIG RGBA8 pixels.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, holder);
            glReadPixels(0, 0, BIG, BIG, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        }
        no_error("glReadPixels");
        (e, px)
    });
}
