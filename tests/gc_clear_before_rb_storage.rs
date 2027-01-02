// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: glRenderbufferStorage sends out a glClear still pending on a
//! framebuffer that holds the renderbuffer before it releases the old storage
//! (issue #24, plan #583 item clear-before-rb-storage).
//!
//! Left pending, the clear was lost with a framebuffer the new format made
//! incomplete (and raised GL_INVALID_FRAMEBUFFER_OPERATION), or was cut to
//! the new, smaller size.
//!
//! Each clear case runs beside a control with glFlush straight after the
//! clear, which must give the same error and the same texels.
//!
//! Runs on the Vivante back end over the stand-in OSAL of
//! tests/gc_clear_keeps_targets.rs: at each submit it carries out the
//! stream's resolve-engine fills and its draws (green, and the depth 0.25,
//! over the scissor window). A clear of one whole target is a fill, which no
//! other image's size cuts, so the size cases use a scissored clear.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_clear_before_rb_storage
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
/// The depth of every depth clear here.
const CLEAR_DEPTH: f32 = 0.25;

const BIG: GLsizei = 64;
const SMALL: GLsizei = 16;
const BOX: GLsizei = 50;

const COLOUR: GLbitfield = GL_COLOR_BUFFER_BIT;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// A gray [`BIG`] x [`BIG`] RGBA8 texture.
fn texture() -> GLuint {
    let gray = GRAY.repeat((BIG * BIG) as usize);
    let mut t = 0;
    // SAFETY: `gray` holds BIG x BIG RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, BIG, BIG);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, BIG, BIG, GL_RGBA, GL_UNSIGNED_BYTE, gray.as_ptr().cast());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    no_error("the texture");
    t
}

/// Give renderbuffer `r` new storage; it stays bound.
fn storage(r: GLuint, format: GLenum, n: GLsizei) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, format, n, n);
    }
    no_error("glRenderbufferStorage");
}

fn renderbuffer(format: GLenum) -> GLuint {
    let mut r = 0;
    // SAFETY: plain GL calls.
    unsafe { glGenRenderbuffers(1, &mut r) };
    storage(r, format, BIG);
    r
}

/// A new, complete framebuffer, bound, holding texture `colour` and, if not
/// zero, renderbuffer `rb` at `point`; everything finished.
fn framebuffer(colour: GLuint, point: GLenum, rb: GLuint) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        if rb != 0 {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glFinish();
    }
    no_error("the framebuffer");
    f
}

fn bind(f: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, f) };
    no_error("glBindFramebuffer");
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

/// The [`BIG`] x [`BIG`] pixels of texture `t`.
fn pixels(t: GLuint) -> Vec<[u8; 4]> {
    framebuffer(t, GL_NONE, 0);
    let mut px = vec![[0u8; 4]; (BIG * BIG) as usize];
    // SAFETY: `px` holds BIG x BIG RGBA8 pixels.
    unsafe { glReadPixels(0, 0, BIG, BIG, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    no_error("glReadPixels");
    px
}

/// Green in the box of `green` x `green` at the origin, gray outside it.
fn green_box(green: GLsizei) -> Vec<[u8; 4]> {
    (0..BIG * BIG).map(|i| if i % BIG < green && i / BIG < green { GREEN } else { GRAY }).collect()
}

/// `case` with a flush after the clear gives no error and `want`, and so it
/// does without.
fn beside_the_control(want: &[&[[u8; 4]]], case: impl Fn(bool) -> (GLenum, Vec<Vec<[u8; 4]>>)) {
    for (flush, what) in [(true, "the control"), (false, "the pending clear")] {
        let (e, got) = on_gc7000(|| case(flush));
        assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
        assert_eq!(got.len(), want.len());
        for (i, (got, want)) in got.iter().zip(want).enumerate() {
            /* assert!, not assert_eq!: an image is thousands of pixels */
            let wrong = got.iter().zip(*want).filter(|(a, b)| a != b).count();
            assert!(
                wrong == 0,
                "{what}: {wrong} wrong pixels in image {i}, (40, 40) {:?}",
                got[(40 * BIG + 40) as usize]
            );
        }
    }
}

/// A clear of a framebuffer whose renderbuffer then gets `format` and `n`,
/// with the framebuffer bound or left.
fn cleared_then_respecified(point: GLenum, first: GLenum, scissor: Option<GLsizei>, format: GLenum, n: GLsizei) {
    let want = green_box(scissor.unwrap_or(BIG));
    for left in [false, true] {
        beside_the_control(&[&want], |flush| {
            let t = texture();
            let rb = renderbuffer(first);
            framebuffer(t, point, rb);
            clear(COLOUR, scissor, flush);
            if left {
                bind(0);
            }
            storage(rb, format, n);
            (finish(), vec![pixels(t)])
        });
    }
}

#[test]
fn a_depth_renderbuffer_given_a_colour_format_does_not_lose_the_clear() {
    for scissor in [None, Some(BOX)] {
        cleared_then_respecified(GL_DEPTH_ATTACHMENT, GL_DEPTH_COMPONENT24, scissor, GL_RGBA8, BIG);
    }
}

#[test]
fn a_shrunk_depth_renderbuffer_does_not_cut_the_clear() {
    cleared_then_respecified(GL_DEPTH_ATTACHMENT, GL_DEPTH_COMPONENT24, Some(BOX), GL_DEPTH_COMPONENT24, SMALL);
}

#[test]
fn a_shrunk_stencil_renderbuffer_does_not_cut_the_clear() {
    cleared_then_respecified(GL_STENCIL_ATTACHMENT, GL_STENCIL_INDEX8, Some(BOX), GL_STENCIL_INDEX8, SMALL);
}

#[test]
fn a_shrunk_second_colour_renderbuffer_does_not_cut_the_clear() {
    const COLOR1: GLenum = GL_COLOR_ATTACHMENT0 + 1;
    let want = green_box(BOX);
    beside_the_control(&[&want], |flush| {
        let t = texture();
        let rb = renderbuffer(GL_RGBA8);
        framebuffer(t, COLOR1, rb);
        // SAFETY: the list has two entries.
        unsafe { glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, COLOR1].as_ptr()) };
        clear(COLOUR, Some(BOX), flush);
        storage(rb, GL_RGBA8, SMALL);
        (finish(), vec![pixels(t)])
    });
}

/// A framebuffer of renderbuffers alone, bound, everything finished: a full
/// clear of it may wait parked while another framebuffer is bound.
fn renderbuffers_only(images: &[(GLenum, GLuint)]) -> GLuint {
    let mut f = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        for &(point, rb) in images {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glFinish();
    }
    no_error("the framebuffer");
    f
}

/// Framebuffer `f`'s [`BIG`] x [`BIG`] colour in texture `t`.
fn copy_out(f: GLuint, t: GLuint) {
    bind(f);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, BIG, BIG);
    }
    no_error("glCopyTexSubImage2D");
}

/// The first framebuffer's full clear waits parked while the second's pends:
/// the second's goes out all the same, and so does the first's.
#[test]
fn a_clear_pending_beside_a_parked_one_goes_out() {
    let want = green_box(BIG);
    beside_the_control(&[&want, &want], |flush| {
        let (t0, t1) = (texture(), texture());
        let (colour0, colour1) = (renderbuffer(GL_RGBA8), renderbuffer(GL_RGBA8));
        let depth = renderbuffer(GL_DEPTH_COMPONENT24);
        let first = renderbuffers_only(&[(GL_COLOR_ATTACHMENT0, colour0)]);
        let second = renderbuffers_only(&[(GL_COLOR_ATTACHMENT0, colour1), (GL_DEPTH_ATTACHMENT, depth)]);
        bind(first);
        clear(COLOUR, None, flush);
        bind(second);
        clear(COLOUR, None, flush);
        bind(0);
        storage(depth, GL_RGBA8, BIG);
        /* the second one is incomplete now: drop the depth image to read it */
        bind(second);
        // SAFETY: a plain GL call.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, 0) };
        copy_out(second, t1);
        copy_out(first, t0);
        (finish(), vec![pixels(t0), pixels(t1)])
    });
}

/// Whether the clear of the current context has not gone out yet.
fn pending() -> bool {
    has_pending_clear(context::current().expect("a context"))
}

/// A renderbuffer the cleared framebuffer does not hold -- attached nowhere,
/// or to another framebuffer -- takes new storage and the clear stays pending:
/// no clear of its own goes out for it.
#[test]
fn an_unrelated_renderbuffer_causes_no_kick() {
    for left in [false, true] {
        let (e, px) = on_gc7000(|| {
            let (t, other) = (texture(), texture());
            let depth = renderbuffer(GL_DEPTH_COMPONENT24);
            let loose = renderbuffer(GL_RGBA8);
            let elsewhere = renderbuffer(GL_DEPTH_COMPONENT24);
            framebuffer(other, GL_DEPTH_ATTACHMENT, elsewhere);
            framebuffer(t, GL_DEPTH_ATTACHMENT, depth);
            clear(COLOUR, Some(BOX), false);
            if left {
                bind(0);
            }
            storage(loose, GL_RGBA8, SMALL);
            storage(elsewhere, GL_DEPTH_COMPONENT24, SMALL);
            assert!(pending(), "left {left}: the clear went out for an unrelated renderbuffer");
            /* the held one does send it out */
            storage(depth, GL_DEPTH_COMPONENT24, SMALL);
            assert!(!pending(), "left {left}: the clear stayed for the held renderbuffer");
            (finish(), pixels(t))
        });
        assert_eq!(e, GL_NO_ERROR, "left {left}");
        assert!(px == green_box(BOX), "left {left}: the clear");
    }
}
