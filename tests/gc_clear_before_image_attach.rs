// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: glEGLImageTargetTexture2DOES and
//! glEGLImageTargetRenderbufferStorageOES send out a glClear still pending on
//! the old storage before they release it (issue #24, plan #583 item
//! clear-before-image-attach).
//!
//! Left pending, the clear went to the image's storage and changed its texels.
//!
//! Each clear case runs beside a control with glFlush straight after the
//! clear, which must give the same texels.
//!
//! Runs on the Vivante back end over the stand-in OSAL of
//! tests/gc_clear_before_rb_storage.rs: at each submit it carries out the
//! stream's resolve-engine fills and its draws (green over the scissor
//! window).
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_clear_before_image_attach
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::has_pending_clear;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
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
/// The depth of the stand-in's depth writes (no case here writes depth).
const CLEAR_DEPTH: f32 = 0.25;

const SIZE: GLsizei = 64;
const BOX: GLsizei = 50;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// A gray [`SIZE`] x [`SIZE`] RGBA8 texture.
fn texture() -> GLuint {
    let gray = GRAY.repeat((SIZE * SIZE) as usize);
    let mut t = 0;
    // SAFETY: `gray` holds SIZE x SIZE RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            SIZE,
            SIZE,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            gray.as_ptr().cast(),
        );
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    no_error("the texture");
    t
}

/// An EGLImage of texture `t`.
fn image_of(t: GLuint) -> EGLImage {
    // SAFETY: plain EGL calls with the live current context.
    let img = unsafe {
        eglCreateImageKHR(
            eglGetCurrentDisplay(),
            eglGetCurrentContext(),
            EGL_GL_TEXTURE_2D as EGLenum,
            t as usize as EGLClientBuffer,
            core::ptr::null(),
        )
    };
    assert!(!img.is_null(), "eglCreateImageKHR");
    img
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Texture,
    Renderbuffer,
}

/// A texture or renderbuffer name; `attach` gives it `img`'s storage.
fn attach(kind: Kind, name: GLuint, img: EGLImage) {
    // SAFETY: plain GL calls.
    unsafe {
        match kind {
            Kind::Texture => {
                glBindTexture(GL_TEXTURE_2D, name);
                glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img);
                glBindTexture(GL_TEXTURE_2D, 0);
            }
            Kind::Renderbuffer => {
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img);
            }
        }
    }
}

/// A new gray object of `kind` with storage of its own.
fn object(kind: Kind) -> GLuint {
    if kind == Kind::Texture {
        return texture();
    }
    let mut r = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut r);
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
    }
    let f = framebuffer(kind, r);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.5, 0.5, 0.5, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &f);
    }
    no_error("the renderbuffer");
    r
}

/// A new, complete framebuffer, bound, whose colour is `name`; everything
/// finished.
fn framebuffer(kind: Kind, name: GLuint) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        match kind {
            Kind::Texture => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0),
            Kind::Renderbuffer => {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, name)
            }
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glFinish();
    }
    no_error("the framebuffer");
    f
}

/// glClear to green, in the box of `scissor` x `scissor` pixels at the origin
/// if given; the control (`flush`) then flushes.
fn clear(scissor: Option<GLsizei>, flush: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 1.0, 0.0, 1.0);
        if let Some(n) = scissor {
            glEnable(GL_SCISSOR_TEST);
            glScissor(0, 0, n, n);
        }
        glClear(GL_COLOR_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
        if flush {
            glFlush();
        }
    }
    no_error("glClear");
}

/// The pixels of texture `t`.
fn pixels(t: GLuint) -> Vec<[u8; 4]> {
    framebuffer(Kind::Texture, t);
    let mut px = vec![[0u8; 4]; (SIZE * SIZE) as usize];
    // SAFETY: `px` holds SIZE x SIZE RGBA8 pixels.
    unsafe {
        glFinish();
        glReadPixels(0, 0, SIZE, SIZE, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    px
}

/// Green in the box of `green` x `green` at the origin, gray outside it.
fn green_box(green: GLsizei) -> Vec<[u8; 4]> {
    (0..SIZE * SIZE).map(|i| if i % SIZE < green && i / SIZE < green { GREEN } else { GRAY }).collect()
}

fn check(what: &str, got: &[[u8; 4]], want: &[[u8; 4]]) {
    /* assert!, not assert_eq!: an image is thousands of pixels */
    let wrong = got.iter().zip(want).filter(|(a, b)| a != b).count();
    assert!(wrong == 0, "{what}: {wrong} wrong pixels, (0, 0) {:?}", got[0]);
}

/// Whether the clear of the current context has not gone out yet.
fn pending() -> bool {
    has_pending_clear(context::current().expect("a context"))
}

/// Which storage the cleared object leaves.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Old {
    /// Its own, which nothing else holds.
    Own,
    /// Its own, which is an image's too: a sibling texture keeps it.
    Source,
    /// An earlier image's, whose source texture keeps it.
    Sibling,
}

/// Clear an object of `kind`, then give it the storage of an image of a gray
/// texture: the image stays gray, and a sibling of the old storage is cleared.
fn cleared_then_attached(kind: Kind) {
    /* a renderbuffer of its own storage is no image source here */
    let olds: &[Old] = match kind {
        Kind::Texture => &[Old::Own, Old::Source, Old::Sibling],
        Kind::Renderbuffer => &[Old::Own, Old::Sibling],
    };
    for &old in olds {
        for scissor in [None, Some(BOX)] {
            for left in [false, true] {
                for flush in [true, false] {
                    let what = format!("{kind:?}, old {old:?}, scissor {scissor:?}, left {left}, flush {flush}");
                    on_gc7000(|| {
                        let new = texture();
                        let img = image_of(new);
                        let name = object(kind);
                        let keeper = match old {
                            Old::Own => 0,
                            Old::Source => {
                                let keeper = object(Kind::Texture);
                                attach(Kind::Texture, keeper, image_of(name));
                                keeper
                            }
                            Old::Sibling => {
                                let keeper = texture();
                                attach(kind, name, image_of(keeper));
                                keeper
                            }
                        };
                        no_error("the old storage");
                        framebuffer(kind, name);
                        clear(scissor, flush);
                        if left {
                            // SAFETY: a plain GL call.
                            unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
                        }
                        attach(kind, name, img);
                        no_error("the attach");
                        // SAFETY: a plain GL call.
                        unsafe { glFinish() };
                        check(&format!("{what}: the image"), &pixels(new), &green_box(0));
                        if keeper != 0 {
                            let want = green_box(scissor.unwrap_or(SIZE));
                            check(&format!("{what}: the old storage"), &pixels(keeper), &want);
                        }
                    });
                }
            }
        }
    }
}

#[test]
fn a_texture_given_an_images_storage_leaves_its_clear_behind() {
    cleared_then_attached(Kind::Texture);
}

#[test]
fn a_renderbuffer_given_an_images_storage_leaves_its_clear_behind() {
    cleared_then_attached(Kind::Renderbuffer);
}

/// An attach of a bad image is refused, and the clear stays pending.
#[test]
fn a_refused_attach_leaves_the_clear_pending() {
    for kind in [Kind::Texture, Kind::Renderbuffer] {
        on_gc7000(|| {
            let name = object(kind);
            framebuffer(kind, name);
            clear(Some(BOX), false);
            attach(kind, name, core::ptr::null_mut());
            // SAFETY: a plain GL call.
            let e = unsafe { glGetError() };
            assert_eq!(e, GL_INVALID_VALUE, "{kind:?}");
            assert!(pending(), "{kind:?}: the clear went out for a refused attach");
        });
    }
}
