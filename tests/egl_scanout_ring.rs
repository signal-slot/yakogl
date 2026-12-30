// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A double-buffered window drawn into buffers the board lends
//! (`osal_scanout_ops`, include/gles_osal.h; the design is change 2 of
//! docs/notes/window-show-without-copy.md).
//!
//! What it pins:
//!
//! * every frame, the first one too, goes into a lent buffer, never into one
//!   the display scans or is about to, from 0.5 to 100 swaps a period; the
//!   library allocates no colour buffer and does not map the native window;
//! * the lent row pitch reaches the draw, `present` and glReadPixels, also
//!   after eglMakeCurrent went away and came back;
//! * a board that refuses, or lends what EGL cannot use (given straight
//!   back), leaves the sequence of a platform without the pair;
//! * eglDestroySurface gives the buffers back once, after the GPU is done
//!   with them; none is presented afterwards; a window of another size then
//!   gets them again and starts in a buffer the display does not hold;
//! * a second window is refused and lives on with its own buffers;
//! * EGL_SINGLE_BUFFER windows never ask.
//!
//! The display is that of tests/egl_swap_latch.rs: a present replaces the
//! address waiting for the next frame end. The GPU is a fake: a kick runs for
//! `GPU_NS`, or until the library waits for it; time is fake too.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr --test egl_scanout_ring
//! ```
//!
//! gate: test host-test,gpu-powervr
//! gate: test host-test,gpu-vivante
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(feature = "host-test", any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d")))]

use core::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

use yakogl::backend::{self, GlesDraw, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER};
use yakogl::gl::consts::{GL_COLOR_BUFFER_BIT, GL_NO_ERROR, GL_RGBA, GL_UNSIGNED_BYTE};
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::types::*;
use yakogl::osal::{OsalGpuMem, OsalOps, OsalScanout, OsalScanoutOps, OSAL_QUERY_SCANOUT};

const PERIOD_NS: u64 = 17_000_000;
const GPU_NS: u64 = 300_000;
const W: u32 = 8;
const H: u32 = 4;
/// The screen's row: wider than the window's, as on a real board.
const STRIDE: u32 = 64;
const ROWS: usize = 16;
const ENOTSUP: i32 = -95;
const EBUSY: i32 = -16;

/* ---- the fake platform ------------------------------------------------------------ */

struct Kick {
    target: u64,
    pitch: u32,
    end_ns: u64,
}

/// What the library did, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ev {
    Acquire(u32, u32),
    Release,
    Present(u64, u32),
}

struct Fake {
    now_ns: u64,
    next_vsync_ns: u64,
    shadow: Option<u64>,
    scanned: Option<u64>,
    open: Option<(u64, u32)>,
    kicks: Vec<Kick>,
    ev: Vec<Ev>,
    violations: Vec<String>,
    allocs: u32,
    mapped: Vec<u64>,
    /// The board's four buffers; `None`: `query` does not know the pair.
    ring: Option<[u64; 4]>,
    lent: bool,
    /// What the next acquires answer besides the whole ring.
    refuse: i32,
    count: u32,
    stride: u32,
    fail_map: Option<u64>,
    /// The next answer of `display_busy` holds every buffer.
    all_busy: bool,
}

static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

fn fake<R>(f: impl FnOnce(&mut Fake) -> R) -> R {
    f(FAKE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().expect("the fake is installed"))
}

impl Fake {
    fn check(&mut self, at: &str) {
        for k in self.kicks.iter().filter(|k| k.end_ns > self.now_ns) {
            if [self.scanned, self.shadow].contains(&Some(k.target)) {
                self.violations.push(format!("{at}, {} us: the GPU draws into {:#x}", self.now_ns / 1000, k.target));
            }
        }
    }

    fn advance(&mut self, dt: u64) {
        let end = self.now_ns + dt;
        while self.next_vsync_ns <= end {
            self.now_ns = self.next_vsync_ns;
            self.scanned = self.shadow.take().or(self.scanned);
            self.check("frame end");
            self.next_vsync_ns += PERIOD_NS;
        }
        self.now_ns = end;
    }

    fn submit(&mut self) {
        if let Some((target, pitch)) = self.open.take() {
            self.kicks.push(Kick { target, pitch, end_ns: self.now_ns + GPU_NS });
            self.check("submit");
        }
    }

    /// Wait for the first `n` kicks.
    fn wait_for(&mut self, n: usize) {
        let end = self.kicks[..n].iter().map(|k| k.end_ns).max().unwrap_or(0);
        self.advance(end.saturating_sub(self.now_ns));
    }

    fn targets(&self) -> Vec<u64> {
        self.kicks.iter().map(|k| k.target).collect()
    }

    fn count(&self, what: fn(&Ev) -> bool) -> usize {
        self.ev.iter().filter(|e| what(e)).count()
    }
}

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

/// Zeroed memory, kept for the process.
fn host_memory(size: usize) -> u64 {
    Box::leak(vec![0u64; size.div_ceil(8) + 512].into_boxed_slice()).as_ptr().addr().next_multiple_of(4096) as u64
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    fake(|f| f.allocs += 1);
    let p = host_memory(size);
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p, phys: p, size, impl_: p as *mut c_void } };
    0
}

unsafe extern "C" fn m_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the library passes one of its descriptors.
    let phys = unsafe { (*mem).phys };
    /* an empty descriptor (address 0) is a free of nothing */
    let lent = phys != 0 && fake(|f| f.ring.is_some_and(|r| r.contains(&phys)));
    assert!(!lent, "the board's buffer {phys:#x} was freed");
    0
}

unsafe extern "C" fn m_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if fake(|f| {
        f.mapped.push(phys);
        f.fail_map == Some(phys)
    }) {
        return -12;
    }
    let p = phys as *mut c_void;
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p, gpu: phys, phys, size, impl_: p } };
    0
}

unsafe extern "C" fn m_gpu_write(m: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: host memory of the library's own bounds.
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, ((*m).phys as *mut u8).add(off), n) };
    0
}

unsafe extern "C" fn m_gpu_read(m: *mut OsalGpuMem, off: usize, dst: *mut c_void, n: usize) -> i32 {
    // SAFETY: as in `m_gpu_write`.
    unsafe { core::ptr::copy_nonoverlapping(((*m).phys as *const u8).add(off), dst as *mut u8, n) };
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn m_present(mem: *const OsalGpuMem, _w: u32, _h: u32, stride: u32, _format: u32) -> i32 {
    // SAFETY: the library passes one of its buffers.
    let phys = unsafe { (*mem).phys };
    fake(|f| {
        assert!(!f.kicks.iter().any(|k| k.target == phys && k.end_ns > f.now_ns), "{phys:#x} shown while it is drawn");
        f.ev.push(Ev::Present(phys, stride));
        f.shadow = Some(phys);
        f.check("present");
    });
    0
}

unsafe extern "C" fn m_display_busy(phys: *const u64, n: usize) -> u32 {
    // SAFETY: the library passes `n` addresses.
    let phys = unsafe { core::slice::from_raw_parts(phys, n) };
    let (all, held) = fake(|f| (core::mem::take(&mut f.all_busy), [f.scanned, f.shadow]));
    if all {
        return (1 << n) - 1;
    }
    (0..n).filter(|&k| held.contains(&Some(phys[k]))).fold(0, |m, k| m | 1 << k)
}

unsafe extern "C" fn m_acquire(width: u32, height: u32, format: u32, out: *mut OsalScanout) -> i32 {
    assert_eq!(format, GLES_NATIVE_FORMAT_XRGB8888);
    fake(|f| {
        f.ev.push(Ev::Acquire(width, height));
        if f.refuse != 0 || f.lent {
            return if f.refuse != 0 { f.refuse } else { EBUSY };
        }
        f.lent = true;
        let ring = OsalScanout { stride_bytes: f.stride, count: f.count, phys: f.ring.expect("a ring") };
        // SAFETY: `out` is a valid out-parameter of the library's call.
        unsafe { *out = ring };
        0
    })
}

unsafe extern "C" fn m_release() {
    fake(|f| {
        assert!(core::mem::take(&mut f.lent), "released, but not lent");
        let ring = f.ring.expect("a ring");
        assert!(
            f.open.is_none_or(|(t, _)| !ring.contains(&t))
                && !f.kicks.iter().any(|k| k.end_ns > f.now_ns && ring.contains(&k.target)),
            "released while the GPU draws into it"
        );
        f.ev.push(Ev::Release);
    });
}

unsafe extern "C" fn m_query(what: u32, out: *mut c_void, size: usize) -> i32 {
    if what != OSAL_QUERY_SCANOUT || fake(|f| f.ring.is_none()) {
        return ENOTSUP;
    }
    assert_eq!(size, core::mem::size_of::<OsalScanoutOps>());
    let pair = OsalScanoutOps { scanout_acquire: Some(m_acquire), scanout_release: Some(m_release) };
    // SAFETY: `out` holds the struct of the size checked.
    unsafe { *(out as *mut OsalScanoutOps) = pair };
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: Some(m_map_phys),
    gpu_write: Some(m_gpu_write),
    gpu_read: Some(m_gpu_read),
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    log: None,
    wait_vblank: None,
    present: Some(m_present),
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: Some(m_display_busy),
};

/* ---- the fake GPU ------------------------------------------------------------------ */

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
    let to = unsafe { ((*d).target_gpu, (*d).target_pitch) };
    fake(|f| {
        if f.open.is_some_and(|o| o != to) {
            f.submit();
        }
        f.open = Some(to);
    });
    0
}

unsafe extern "C" fn b_flush() -> i32 {
    fake(|f| f.submit());
    0
}

unsafe extern "C" fn b_finish() -> i32 {
    fake(|f| {
        f.submit();
        f.wait_for(f.kicks.len());
    });
    0
}

unsafe extern "C" fn b_finish_previous() -> i32 {
    fake(|f| f.wait_for(f.kicks.len().saturating_sub(1)));
    0
}

unsafe extern "C" fn b_kick_id() -> u32 {
    fake(|f| f.kicks.len() as u32 + 1)
}

unsafe extern "C" fn b_kick_pending(id: u32) -> bool {
    fake(|f| f.kicks.get(id as usize - 1).map_or(f.open.is_some(), |k| k.end_ns > f.now_ns))
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"egl_scanout_ring".as_ptr(),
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
    finish: Some(b_finish),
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

/* ---- the application ------------------------------------------------------------------ */

/// The EGL state, the tables and the fake are the process's: one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

struct App {
    dpy: EGLDisplay,
    cfg: EGLConfig,
    ctx: EGLContext,
    ring: [u64; 4],
    _serial: MutexGuard<'static, ()>,
}

impl App {
    /// A board with a ring of four (`lends`), or one without the pair.
    fn new(lends: bool) -> App {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let one = STRIDE as usize * ROWS;
        let base = host_memory(4 * 4096);
        assert!(one <= 4096);
        let ring = [0, 1, 2, 3].map(|k| base + k * 4096);
        *FAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Fake {
            now_ns: 0,
            next_vsync_ns: PERIOD_NS / 3,
            shadow: None,
            scanned: None,
            open: None,
            kicks: Vec::new(),
            ev: Vec::new(),
            violations: Vec::new(),
            allocs: 0,
            mapped: Vec::new(),
            ring: lends.then_some(ring),
            lent: false,
            refuse: 0,
            count: 4,
            stride: STRIDE,
            fail_map: None,
            all_busy: false,
        });
        #[rustfmt::skip]
        let want = [
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8,
            EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
        ];
        let v2 = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        // SAFETY: one test at a time (SERIAL); the tables are static; every
        // pointer passed is live for its call.
        unsafe {
            yakogl::osal::osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            let dpy = eglGetDisplay(core::ptr::null_mut());
            assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
            let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
            assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
            let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), v2.as_ptr());
            assert!(!ctx.is_null());
            App { dpy, cfg, ctx, ring, _serial: serial }
        }
    }

    /// A window surface on memory of its own, and that memory's address.
    fn window(&self, w: u32, h: u32, attribs: &[EGLint]) -> (EGLSurface, u64) {
        let phys = host_memory((w * h * 4) as usize);
        let mut win =
            GlesNativeWindow { phys, width: w, height: h, stride_bytes: w * 4, format: GLES_NATIVE_FORMAT_XRGB8888 };
        // SAFETY: as in `new`; `attribs` ends with EGL_NONE.
        let s = unsafe { eglCreateWindowSurface(self.dpy, self.cfg, &mut win, attribs.as_ptr()) };
        assert!(!s.is_null());
        (s, phys)
    }

    fn current(&self, s: EGLSurface) {
        let ctx = if s.is_null() { core::ptr::null_mut() } else { self.ctx };
        // SAFETY: as in `new`.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, s, s, ctx) }, 1);
    }

    /// Draw one frame, let `dt` of CPU time pass and swap.
    fn frame(&self, s: EGLSurface, dt: u64) {
        clear();
        fake(|f| f.advance(dt));
        // SAFETY: as in `new`.
        assert_eq!(unsafe { eglSwapBuffers(self.dpy, s) }, 1);
    }

    fn destroy(&self, s: EGLSurface) {
        // SAFETY: as in `new`.
        assert_eq!(unsafe { eglDestroySurface(self.dpy, s) }, 1);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: as in `new`. It destroys the surfaces and the context left.
        unsafe { eglTerminate(self.dpy) };
    }
}

fn clear() {
    // SAFETY: a context is current.
    unsafe {
        yakogl::gl::state::glClearColor(0.0, 0.5, 1.0, 1.0);
        yakogl::gl::state::glClear(GL_COLOR_BUFFER_BIT);
    }
}

const BACK: [EGLint; 1] = [EGL_NONE];

fn no_violation(who: &str) {
    fake(|f| assert!(f.violations.is_empty(), "{who}: {:?}", &f.violations[..f.violations.len().min(4)]));
}

/* ---- the frame cycle --------------------------------------------------------------------- */

#[test]
fn no_frame_is_drawn_into_a_buffer_the_display_holds() {
    for ratio in [0.5, 1.0, 2.0, 3.0, 10.0, 100.0] {
        let app = App::new(true);
        let (s, window) = app.window(W, H, &BACK);
        app.current(s);
        for k in 0..2000u64 {
            /* the frame time, a fifth either way */
            let dt = PERIOD_NS as f64 / ratio * (0.8 + 0.4 * ((k * 7919 % 101) as f64 / 100.0));
            app.frame(s, dt as u64);
        }
        no_violation(&format!("{ratio} swaps a period"));
        fake(|f| {
            assert_eq!(f.kicks.len(), 2000);
            assert!(f.kicks.iter().all(|k| app.ring.contains(&k.target) && k.pitch == STRIDE / 4), "{ratio}");
            assert_eq!(f.kicks[0].target, app.ring[0]);
            /* each frame is shown once, in order, at the lent stride */
            let shown: Vec<Ev> = f.targets()[..1999].iter().map(|t| Ev::Present(*t, STRIDE)).collect();
            assert_eq!(f.ev[0], Ev::Acquire(W, H));
            assert!(f.ev[1..] == shown[..], "{ratio}: the shows follow the frames");
            assert!(!f.mapped.contains(&window), "the native window takes no mapping");
            assert_eq!(f.mapped, app.ring);
        });
    }
}

#[test]
fn the_library_allocates_no_colour_buffer() {
    let allocs = |lends| {
        let app = App::new(lends);
        let (s, _) = app.window(W, H, &BACK);
        app.current(s);
        (0..6).for_each(|_| app.frame(s, PERIOD_NS));
        fake(|f| f.allocs)
    };
    assert_eq!(allocs(false) - allocs(true), 3, "the three buffers besides the native window");
}

/* ---- the pitch, and eglMakeCurrent away and back ------------------------------------------ */

/// Fill the window's rectangle at `phys` with its coordinates and the rest of
/// each row with 0xee, and read the frame back.
fn read_back(phys: u64) {
    for y in 0..H {
        for x in 0..STRIDE / 4 {
            let px = if x < W { [x as u8, y as u8, 7, 255] } else { [0xee; 4] };
            // SAFETY: the test's own buffer, STRIDE * ROWS bytes.
            unsafe { *((phys + u64::from(y * STRIDE + x * 4)) as *mut [u8; 4]) = px };
        }
    }
    let mut got = [[0u8; 4]; (W * H) as usize];
    // SAFETY: a context is current; `got` holds the rectangle.
    unsafe {
        yakogl::gl::framebuffer::glReadPixels(
            0,
            0,
            W as i32,
            H as i32,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            got.as_mut_ptr() as *mut c_void,
        );
        assert_eq!(yakogl::gl::state::glGetError(), GL_NO_ERROR);
    }
    for (i, px) in got.iter().enumerate() {
        /* GL's row 0 is the window's last; the window is B,G,R,X */
        let (x, y) = (i as u32 % W, H - 1 - i as u32 / W);
        assert_eq!([px[2], px[1], px[0]], [x as u8, y as u8, 7], "pixel {x},{y}");
    }
}

#[test]
fn make_current_away_and_back_keeps_the_buffer_and_its_pitch() {
    let app = App::new(true);
    let (s, _) = app.window(W, H, &BACK);
    // SAFETY: as in `App::new`.
    let pbuffer = unsafe {
        eglCreatePbufferSurface(app.dpy, app.cfg, [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE].as_ptr())
    };
    assert!(!pbuffer.is_null());
    app.current(s);
    (0..5).for_each(|_| app.frame(s, PERIOD_NS / 3));
    /* a clear is recorded when something flushes it: read its kick then */
    let last = || fake(|f| f.kicks.last().map(|k| (k.target, k.pitch)).expect("a kick"));
    for away in [core::ptr::null_mut(), pbuffer] {
        clear();
        app.current(away);
        let (buffer, pitch) = last();
        assert!(app.ring.contains(&buffer));
        assert_eq!(pitch, STRIDE / 4);
        if !away.is_null() {
            clear();
        }
        app.current(s);
        if !away.is_null() {
            assert!(!app.ring.contains(&last().0));
            assert_eq!(last().1, 0, "the pbuffer has its own pitch, the packed one");
        }
        clear();
        // SAFETY: a context is current.
        unsafe { yakogl::gl::state::glFinish() };
        assert_eq!(last(), (buffer, STRIDE / 4), "the same buffer, at its pitch");
        read_back(buffer);
        (0..5).for_each(|_| app.frame(s, PERIOD_NS / 3));
    }
    no_violation("away and back");
    fake(|f| assert_eq!((f.count(|e| matches!(e, Ev::Acquire(..))), f.count(|e| *e == Ev::Release)), (1, 0)));
}

/* ---- refused, or not usable ----------------------------------------------------------------- */

/// The frames of a window as (the buffers in order of first use, 0 the native
/// window's), and the shows' strides.
fn sequence(app: &App) -> (Vec<usize>, Vec<u32>) {
    let (s, window) = app.window(W, H, &BACK);
    app.current(s);
    (0..12).for_each(|_| app.frame(s, PERIOD_NS / 3));
    no_violation("today's path");
    fake(|f| {
        let mut seen = vec![window];
        let order = f.targets().into_iter().map(|t| {
            seen.iter().position(|b| *b == t).unwrap_or_else(|| {
                seen.push(t);
                seen.len() - 1
            })
        });
        let order = order.collect();
        assert!(!seen.iter().any(|b| app.ring.contains(b)), "a buffer that was not lent is drawn into");
        let strides = f.ev.iter().filter_map(|e| if let Ev::Present(_, s) = e { Some(*s) } else { None }).collect();
        (order, strides)
    })
}

#[test]
fn a_refused_or_unusable_ring_leaves_todays_path() {
    let today = sequence(&App::new(false));
    assert_eq!(today.0[0], 0, "the first frame goes into the native window");
    assert_eq!(today.1, [W * 4; 11]);
    type Change = fn(&mut Fake);
    let cases: [(&str, bool, Change); 10] = [
        ("-ENOTSUP", false, |f| f.refuse = ENOTSUP),
        ("-EBUSY", false, |f| f.refuse = EBUSY),
        ("-ENOMEM", false, |f| f.refuse = -12),
        ("three buffers", true, |f| f.count = 3),
        ("five buffers", true, |f| f.count = 5),
        ("a stride below the width", true, |f| f.stride = W * 4 - 8),
        ("an odd number of pixels a row", true, |f| f.stride = W * 4 + 4),
        ("a buffer at address 0", true, |f| f.ring.as_mut().expect("a ring")[3] = 0),
        ("no buffer free for the first frame", true, |f| f.all_busy = true),
        ("a buffer the GPU cannot map", true, |f| f.fail_map = f.ring.map(|r| r[2])),
    ];
    for (what, given_back, change) in cases {
        let app = App::new(true);
        fake(change);
        assert_eq!(sequence(&app), today, "{what}");
        fake(|f| {
            assert_eq!(f.ev[0], Ev::Acquire(W, H), "{what}");
            assert_eq!(f.count(|e| *e == Ev::Release), usize::from(given_back), "{what}");
            assert_eq!(f.ev[1] == Ev::Release, given_back, "{what}: at once");
        });
    }
}

#[test]
fn a_single_buffered_window_does_not_ask() {
    let app = App::new(true);
    let (s, window) = app.window(W, H, &[EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE]);
    app.current(s);
    (0..3).for_each(|_| app.frame(s, PERIOD_NS));
    fake(|f| {
        assert!(f.ev.is_empty(), "{:?}", f.ev);
        assert_eq!(f.targets(), [window; 3]);
    });
}

/* ---- giving it back -------------------------------------------------------------------------- */

#[test]
fn a_resize_gives_the_ring_back_and_gets_it_again() {
    let app = App::new(true);
    let mut firsts = Vec::new();
    /* a different number of frames each round, so that the display is left
     * holding different buffers */
    for round in 0..8usize {
        let k = 1 + round as u32 % 2;
        let (kicks, evs, held) = fake(|f| (f.kicks.len(), f.ev.len(), [f.scanned, f.shadow]));
        let (s, _) = app.window(W * k, H * k, &BACK);
        app.current(s);
        (0..round + 2).for_each(|_| app.frame(s, PERIOD_NS / 10));
        clear(); /* a frame is open and one runs when the surface goes */
        app.destroy(s);
        no_violation(&format!("round {round}"));
        fake(|f| {
            assert_eq!(f.ev[evs], Ev::Acquire(W * k, H * k));
            assert_eq!(f.ev.last(), Some(&Ev::Release));
            assert_eq!(f.count(|e| *e == Ev::Release), round + 1);
            assert!(f.kicks[kicks..].iter().all(|k| app.ring.contains(&k.target)));
            let first = f.kicks[kicks].target;
            assert!(!held.contains(&Some(first)), "round {round}: the first frame's buffer is free");
            firsts.push(first);
            assert!(
                [f.scanned, f.shadow].iter().any(|h| h.is_some_and(|b| app.ring.contains(&b))),
                "the last frame stays on the screen"
            );
        });
    }
    assert!(firsts.iter().any(|b| *b != app.ring[0]), "no round found the first buffer held");
    /* eglTerminate gives back what a surface left has */
    app.window(W, H, &BACK);
    // SAFETY: as in `App::new`.
    assert_eq!(unsafe { eglTerminate(app.dpy) }, 1);
    fake(|f| assert_eq!((f.lent, f.count(|e| *e == Ev::Release)), (false, 9)));
}

#[test]
fn a_surface_that_is_not_current_is_given_back_after_its_last_frame() {
    let app = App::new(true);
    let (s, _) = app.window(W, H, &BACK);
    let (other, _) = app.window(W, H, &[EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE]);
    app.current(s);
    clear();
    app.current(other);
    fake(|f| assert!(f.kicks.iter().any(|k| k.target == app.ring[0] && k.end_ns > f.now_ns), "its frame runs"));
    app.destroy(s); /* `m_release` refuses a ring the GPU still draws into */
    fake(|f| assert_eq!(f.ev, [Ev::Acquire(W, H), Ev::Release]));
}

#[test]
fn a_second_window_is_refused_and_outlives_the_first() {
    let app = App::new(true);
    let (first, _) = app.window(W, H, &BACK);
    let (second, window) = app.window(W, H, &BACK);
    fake(|f| assert_eq!(f.ev, [Ev::Acquire(W, H); 2]));
    for s in [first, second, first] {
        app.current(s);
        (0..4).for_each(|_| app.frame(s, PERIOD_NS));
    }
    app.destroy(first);
    let before = fake(|f| (f.kicks.len(), f.ev.len()));
    app.current(second);
    (0..6).for_each(|_| app.frame(second, PERIOD_NS));
    no_violation("two windows");
    fake(|f| {
        assert!(f.targets().contains(&window));
        assert!(!f.kicks[before.0..].iter().any(|k| app.ring.contains(&k.target)));
        let after = &f.ev[before.1..];
        assert_eq!(after.len(), 6);
        assert!(after.iter().all(|e| matches!(e, Ev::Present(p, stride) if !app.ring.contains(p) && *stride == W * 4)));
        assert_eq!(f.count(|e| *e == Ev::Release), 1);
    });
    app.destroy(second);
    fake(|f| assert_eq!(f.count(|e| *e == Ev::Release), 1, "the refused window has nothing to give back"));
}
