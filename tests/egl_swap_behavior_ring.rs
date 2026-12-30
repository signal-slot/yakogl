// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! EGL_SWAP_BEHAVIOR is answered truthfully (issue #24): a surface that says
//! EGL_BUFFER_PRESERVED has the last frame's colours in it after
//! `eglSwapBuffers` (EGL 1.5 3.10.1), whatever the swap does behind it.
//!
//! A window EGL double-buffers draws its next frame into another buffer of a
//! ring of three, or of four where the display says which it may still scan.
//! Its old contents are not there by themselves. So such a window starts as
//! EGL_BUFFER_DESTROYED (EGL 1.5 3.5.6: the initial value is the
//! implementation's choice), and a swap carries the frame over only for an
//! application that set EGL_BUFFER_PRESERVED. A window rendered in place and
//! a pbuffer have one buffer and start as EGL_BUFFER_PRESERVED.
//!
//! What it checks, for frames that draw a pattern, a scissored box or
//! nothing at all:
//!
//! * a window in place and a pbuffer keep their contents, by default, after
//!   EGL_BUFFER_PRESERVED and after EGL_BUFFER_DESTROYED;
//! * a ring window says EGL_BUFFER_DESTROYED until told otherwise, and then
//!   pays nothing: no CPU copy, no wait for its own frame;
//! * a ring window set to EGL_BUFFER_PRESERVED keeps its contents round the
//!   whole ring, with and without a CPU view of the buffers, also when the
//!   attribute is set between two frames;
//! * it does so with the swap latch: every buffer shown holds the complete
//!   frame, and nobody writes a buffer while the display holds it;
//! * samples a back end keeps for a buffer's address (a 4x window's) do not
//!   come back in place of the carried frame.
//!
//! The GPU is a stand-in that runs a kick only when the library waits for
//! it, so a copy taken before the frame is complete is seen.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test egl_swap_behavior_ring
//! ```
#![cfg(all(feature = "host-test", any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;

use yakogl::backend::{self, GlesDraw, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER, GLES_SURF_XRGB8888};
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::glReadPixels;
use yakogl::gl::state::{glClear, glClearColor, glDisable, glEnable, glFlush, glGetError, glScissor};
use yakogl::gl::types::*;
use yakogl::osal::{OsalGpuMem, OsalOps};

/// One test at a time: the EGL state, the tables and the stand-in are
/// process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

const W: usize = 8;
const H: usize = 6;

/// A picture as glReadPixels returns it: bottom row first, RGBA.
type Picture = Vec<[u8; 4]>;

/* ---- the stand-in GPU and display ------------------------------------------ */

/// A clear as the core hands it over; its box is in GL's rows.
#[derive(Clone, Copy)]
struct Clear {
    target: u64,
    pitch: usize,
    bgra: bool,
    flip: bool,
    rgba: [u8; 4],
    area: [usize; 4],
}

impl Clear {
    fn whole(&self) -> bool {
        self.area == [0, 0, W, H]
    }
}

#[derive(Default)]
struct Fake {
    /// The kick being recorded, and those submitted and not yet run.
    open: Vec<Clear>,
    queued: Vec<Vec<Clear>>,
    submitted: u32,
    /// The target of every kick, in order.
    targets: Vec<u64>,
    /// Calls of `finish`; bytes the library moved with gpu_read / gpu_write.
    finishes: u32,
    cpu_bytes: usize,
    /// The back end keeps every target's samples by its address, and a kick
    /// that does not clear the target starts from them, not from the memory.
    keeps_samples: bool,
    samples: BTreeMap<u64, Vec<u8>>,
    /// The buffers the display holds (the last one shown; the last two on a
    /// display whose flip does not wait), with what they held when shown.
    held: Vec<(u64, Vec<u8>)>,
    flip_waits: bool,
    /// What each present showed.
    shown: Vec<Picture>,
    faults: Vec<String>,
    /// Which allocations have a CPU view.
    window_cpu: bool,
    library_cpu: bool,
}

static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

fn with_fake<R>(f: impl FnOnce(&mut Fake) -> R) -> R {
    f(FAKE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().expect("the fake is installed"))
}

/// The bytes of the W x H target at `gpu` (packed rows: W is even).
fn bytes_at(gpu: u64) -> Vec<u8> {
    // SAFETY: every target of these tests is live host memory of W x H
    // 32-bit pixels, and one thread uses it.
    unsafe { core::slice::from_raw_parts(gpu as *const u8, W * H * 4) }.to_vec()
}

/// A window buffer (top row first, B,G,R,X) as glReadPixels returns it.
fn window_picture(bytes: &[u8]) -> Picture {
    (0..H)
        .rev()
        .flat_map(|y| (0..W).map(move |x| (y * W + x) * 4))
        .map(|o| [bytes[o + 2], bytes[o + 1], bytes[o], 255])
        .collect()
}

impl Fake {
    fn submit(&mut self) {
        if let Some(c) = self.open.first() {
            self.targets.push(c.target);
            self.queued.push(core::mem::take(&mut self.open));
            self.submitted += 1;
        }
    }

    /// Run the kicks submitted, but for the last `keep`.
    fn run(&mut self, keep: usize) {
        let n = self.queued.len().saturating_sub(keep);
        for kick in self.queued.drain(..n).collect::<Vec<_>>() {
            let target = kick[0].target;
            let mut px = match self.samples.get(&target) {
                Some(s) if !kick[0].whole() => s.clone(),
                _ => bytes_at(target),
            };
            for c in &kick {
                let [r, g, b, a] = c.rgba;
                let word = if c.bgra { [b, g, r, a] } else { c.rgba };
                let [x0, y0, x1, y1] = c.area;
                for y in y0..y1 {
                    let row = if c.flip { H - 1 - y } else { y };
                    for x in x0..x1 {
                        px[(row * c.pitch + x) * 4..][..4].copy_from_slice(&word);
                    }
                }
            }
            // SAFETY: as in `bytes_at`.
            unsafe { core::ptr::copy_nonoverlapping(px.as_ptr(), target as *mut u8, px.len()) };
            if self.keeps_samples {
                self.samples.insert(target, px);
            }
        }
    }

    /// Nobody wrote a buffer the display holds.
    fn check_held(&mut self) {
        for (gpu, was) in &self.held {
            if bytes_at(*gpu) != *was {
                self.faults.push(format!("buffer {gpu:#x} was written while the display held it"));
            }
        }
    }
}

/* ---- the platform: host memory ----------------------------------------------- */

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if out.is_null() || size == 0 {
        return -22;
    }
    let layout = std::alloc::Layout::from_size_align(size, 4096).expect("a layout");
    // SAFETY: a non-zero size; kept for the process (a few small buffers).
    let p = unsafe { std::alloc::alloc(layout) };
    assert!(!p.is_null(), "host allocation of {size} bytes");
    // SAFETY: the allocation just made. Not zero: a buffer nobody wrote is
    // told from one that was cleared.
    unsafe { core::ptr::write_bytes(p, 0xa5, size) };
    let cpu = if with_fake(|f| f.library_cpu) { p.cast() } else { core::ptr::null_mut() };
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu, gpu: p as u64, phys: p as u64, size, impl_: p.cast() } };
    0
}

unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}

unsafe extern "C" fn m_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let cpu = if with_fake(|f| f.window_cpu) { phys as *mut c_void } else { core::ptr::null_mut() };
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu, gpu: phys, phys, size, impl_: core::ptr::null_mut() } };
    0
}

unsafe extern "C" fn m_gpu_read(m: *mut OsalGpuMem, off: usize, dst: *mut c_void, n: usize) -> i32 {
    // SAFETY: the library's descriptor is live host memory; `dst` has n bytes.
    unsafe {
        assert!(off + n <= (*m).size, "gpu_read past the buffer");
        core::ptr::copy_nonoverlapping(((*m).gpu as *const u8).add(off), dst.cast(), n);
    }
    with_fake(|f| f.cpu_bytes += n);
    0
}

unsafe extern "C" fn m_gpu_write(m: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: the library's descriptor is live host memory; `src` has n bytes.
    unsafe {
        assert!(off + n <= (*m).size, "gpu_write past the buffer");
        core::ptr::copy_nonoverlapping(src.cast(), ((*m).gpu as *mut u8).add(off), n);
    }
    with_fake(|f| f.cpu_bytes += n);
    0
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn m_present(mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    // SAFETY: the library passes one of its buffers.
    let gpu = unsafe { (*mem).gpu };
    with_fake(|f| {
        f.check_held();
        let now = bytes_at(gpu);
        f.shown.push(window_picture(&now));
        f.held.push((gpu, now));
        let keep = if f.flip_waits { 1 } else { 2 };
        let drop = f.held.len().saturating_sub(keep);
        f.held.drain(..drop);
    });
    0
}

unsafe extern "C" fn m_display_busy(phys: *const u64, n: usize) -> u32 {
    // SAFETY: the library passes `n` addresses.
    let phys = unsafe { core::slice::from_raw_parts(phys, n) };
    with_fake(|f| {
        let held = |p: &u64| f.held.iter().any(|(g, _)| g == p);
        phys.iter().enumerate().filter(|(_, p)| held(p)).fold(0, |m, (k, _)| m | 1 << k)
    })
}

/// No display: every window is rendered in place.
static OSAL_IN_PLACE: OsalOps = OsalOps {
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
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// A display whose present waits for its latch: a ring of three.
static OSAL_RING3: OsalOps = OsalOps { present: Some(m_present), ..OSAL_IN_PLACE };

/// A display whose flip does not wait: a ring of four.
static OSAL_RING4: OsalOps = OsalOps { display_busy: Some(m_display_busy), ..OSAL_RING3 };

/* ---- the back end ------------------------------------------------------------ */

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
    let d = unsafe { &*d };
    assert_eq!(d.index_count, 0, "these tests only clear");
    if !(d.do_clear && d.color_write) {
        return 0;
    }
    assert_eq!((d.target_w as usize, d.target_h as usize), (W, H));
    let area = if d.scissor {
        let [x, y, w, h] = d.scissor_rect.map(|v| v as usize);
        [x, y, (x + w).min(W), (y + h).min(H)]
    } else {
        [0, 0, W, H]
    };
    let clear = Clear {
        target: d.target_gpu,
        pitch: backend::draw_pitch(d) as usize,
        bgra: d.target_format == GLES_SURF_XRGB8888,
        flip: d.flip_y,
        rgba: d.clear_rgba.map(|v| (v * 255.0 + 0.5) as u8),
        area,
    };
    assert_eq!(clear.pitch, W);
    with_fake(|f| {
        if f.open.first().is_some_and(|c| c.target != clear.target) {
            f.submit();
        }
        f.open.push(clear);
    });
    0
}

unsafe extern "C" fn b_flush() -> i32 {
    with_fake(Fake::submit);
    0
}

unsafe extern "C" fn b_finish() -> i32 {
    with_fake(|f| {
        f.submit();
        f.finishes += 1;
        f.run(0);
    });
    0
}

unsafe extern "C" fn b_finish_previous() -> i32 {
    with_fake(|f| f.run(1));
    0
}

unsafe extern "C" fn b_kick_id() -> u32 {
    with_fake(|f| f.submitted + 1)
}

unsafe extern "C" fn b_kick_pending(id: u32) -> bool {
    with_fake(|f| id > f.submitted - f.queued.len() as u32 && (id <= f.submitted || !f.open.is_empty()))
}

unsafe extern "C" fn b_texture_released(base: u64, bytes: u64) {
    with_fake(|f| f.samples.retain(|gpu, _| !(base..base + bytes).contains(gpu)));
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"egl_swap_behavior_ring".as_ptr(),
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
    texture_released: Some(b_texture_released),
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

/* ---- a surface and its frames -------------------------------------------------- */

struct Setup {
    osal: &'static OsalOps,
    pbuffer: bool,
    /// The window's mapping and the library's buffers have a CPU view.
    cpu: (bool, bool),
    keeps_samples: bool,
}

impl Setup {
    fn window(osal: &'static OsalOps) -> Setup {
        Setup { osal, pbuffer: false, cpu: (false, false), keeps_samples: false }
    }
}

struct Rig {
    dpy: EGLDisplay,
    surface: EGLSurface,
    context: EGLContext,
    frame: usize,
    /// What the surface must hold if its contents are kept: every frame's
    /// drawing on top of the one before.
    want: Picture,
    /// `want` at each swap.
    frames: Vec<Picture>,
}

/// Run `body` on a current surface as `setup` says; the stand-in after it.
fn with_surface(setup: Setup, body: impl FnOnce(&mut Rig)) -> Fake {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    *FAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Fake {
        window_cpu: setup.cpu.0,
        library_cpu: setup.cpu.1,
        keeps_samples: setup.keeps_samples,
        flip_waits: setup.osal.display_busy.is_none(),
        ..Fake::default()
    });
    let mut pixels = vec![0u8; W * H * 4 + 4096];
    let phys = (pixels.as_mut_ptr() as u64 + 4095) & !4095;
    let mut win = GlesNativeWindow {
        phys,
        width: W as u32,
        height: H as u32,
        stride_bytes: W as u32 * 4,
        format: GLES_NATIVE_FORMAT_XRGB8888,
    };
    #[rustfmt::skip]
    let cfg_list = [
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8,
        EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT | EGL_SWAP_BEHAVIOR_PRESERVED_BIT,
        EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
    ];
    let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
    let pb_list = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
    // SAFETY: tests are serialised; the tables are statics; every pointer
    // passed is live for its call, the window until eglTerminate.
    unsafe {
        yakogl::osal::osal_set_ops(setup.osal);
        backend::g_backend = &BACKEND;
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
        let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config that can keep its contents");
        let surface = if setup.pbuffer {
            eglCreatePbufferSurface(dpy, cfg, pb_list.as_ptr())
        } else {
            eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null())
        };
        assert!(!surface.is_null(), "the surface: {:#x}", eglGetError());
        let context = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
        assert!(!context.is_null());
        assert_eq!(eglMakeCurrent(dpy, surface, surface, context), 1);
        with_fake(|f| f.cpu_bytes = 0);
        /* the surface goes whatever the body found: a slot left behind would
         * fail the tests after this one too */
        let mut rig = Rig { dpy, surface, context, frame: 0, want: vec![[0; 4]; W * H], frames: Vec::new() };
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&mut rig)));
        /* the teardown's waits are not the run's */
        let mut fake =
            FAKE.lock().unwrap_or_else(|e| e.into_inner()).replace(Fake::default()).expect("the fake is installed");
        eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
        eglDestroyContext(dpy, context);
        eglDestroySurface(dpy, surface);
        eglTerminate(dpy);
        if let Err(panic) = found {
            std::panic::resume_unwind(panic);
        }
        fake.check_held();
        drop(pixels);
        fake
    }
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

impl Rig {
    fn query(&self, attribute: EGLint) -> EGLint {
        let mut v = 0;
        // SAFETY: a live surface; `v` is writable.
        assert_eq!(unsafe { eglQuerySurface(self.dpy, self.surface, attribute, &mut v) }, 1);
        v
    }

    fn behavior(&self) -> EGLint {
        self.query(EGL_SWAP_BEHAVIOR)
    }

    /// eglSurfaceAttrib takes the behaviour and the query answers with it.
    fn set(&self, behavior: EGLint) {
        // SAFETY: a live surface.
        assert_eq!(unsafe { eglSurfaceAttrib(self.dpy, self.surface, EGL_SWAP_BEHAVIOR, behavior) }, 1);
        assert_eq!(self.behavior(), behavior);
    }

    /// Clear the box `x, y, w, h` (GL's rows) to `rgba`.
    fn clear(&mut self, [x, y, w, h]: [usize; 4], rgba: [u8; 4]) {
        let [r, g, b, a] = rgba.map(|v| f32::from(v) / 255.0);
        // SAFETY: plain GL calls.
        unsafe {
            if (w, h) == (W, H) {
                glDisable(GL_SCISSOR_TEST);
            } else {
                glEnable(GL_SCISSOR_TEST);
                glScissor(x as i32, y as i32, w as i32, h as i32);
            }
            glClearColor(r, g, b, a);
            glClear(GL_COLOR_BUFFER_BIT);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        for row in y..y + h {
            self.want[row * W + x..][..w].fill(rgba);
        }
    }

    /// A pattern no flip maps onto itself.
    fn pattern(&mut self) {
        self.clear([0, 0, W, H], RED);
        self.clear([1, 0, 3, 2], GREEN);
    }

    /// The next frame: the pattern, then by turns nothing and a small box.
    fn draw_frame(&mut self) {
        let k = self.frame;
        match k {
            0 => self.pattern(),
            _ if k % 2 == 1 => {}
            _ => self.clear([k % W, (k / 2) % H, 1, 1], BLUE),
        }
    }

    fn swap(&mut self) {
        // SAFETY: the current surface.
        assert_eq!(unsafe { eglSwapBuffers(self.dpy, self.surface) }, 1, "swap {}", self.frame);
        self.frames.push(self.want.clone());
        self.frame += 1;
    }

    fn read(&self) -> Picture {
        let mut px = vec![[0u8; 4]; W * H];
        // SAFETY: `px` holds W x H RGBA pixels.
        unsafe {
            glReadPixels(0, 0, W as i32, H as i32, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        px
    }

    #[track_caller]
    fn check(&self, what: &str) {
        assert_eq!(self.read(), self.want, "{what}: the surface after {} swaps", self.frame);
    }
}

/// Every present showed the complete frame of the swap before it, and no
/// buffer changed while the display held it.
#[track_caller]
fn check_display(f: &Fake, frames: &[Picture], what: &str) {
    assert_eq!(f.faults, Vec::<String>::new(), "{what}");
    assert_eq!(f.shown.len(), frames.len() - 1, "{what}: a swap shows the frame before");
    for (k, (shown, want)) in f.shown.iter().zip(frames).enumerate() {
        assert_eq!(shown, want, "{what}: what the display showed of frame {k}");
    }
}

fn rings() -> [(&'static str, &'static OsalOps, usize); 2] {
    [("ring of three", &OSAL_RING3, 3), ("ring of four", &OSAL_RING4, 4)]
}

/// The window's mapping and the library's buffers with a CPU view or not.
const CPU_VIEWS: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];

/* ---- one buffer -------------------------------------------------------------------- */

#[test]
fn a_surface_with_one_buffer_keeps_its_contents_whatever_was_set() {
    for pbuffer in [false, true] {
        for set in [None, Some(EGL_BUFFER_PRESERVED), Some(EGL_BUFFER_DESTROYED)] {
            let what = format!("pbuffer {pbuffer}, set {set:x?}");
            let f = with_surface(Setup { pbuffer, ..Setup::window(&OSAL_IN_PLACE) }, |r| {
                assert_eq!(r.behavior(), EGL_BUFFER_PRESERVED, "{what}: the initial value");
                if let Some(b) = set {
                    r.set(b);
                }
                for _ in 0..6 {
                    r.draw_frame();
                    r.swap();
                    r.check(&what);
                }
            });
            assert!(f.targets.iter().all(|t| *t == f.targets[0]), "{what}: one buffer");
            assert!(f.shown.is_empty());
        }
    }
}

/* ---- a ring of buffers -------------------------------------------------------------- */

#[test]
fn a_ring_window_never_says_preserved_when_it_is_not() {
    /* the defect itself: whatever the initial answer is, it is true */
    for (what, osal, _) in rings() {
        with_surface(Setup::window(osal), |r| {
            assert_eq!(r.query(EGL_RENDER_BUFFER), EGL_BACK_BUFFER);
            let says = r.behavior();
            r.pattern();
            r.swap();
            let kept = r.read() == r.want;
            assert!(
                says == EGL_BUFFER_DESTROYED || kept,
                "{what}: eglQuerySurface says EGL_BUFFER_PRESERVED and the contents are gone"
            );
        });
    }
}

#[test]
fn a_ring_window_starts_as_destroyed_and_pays_nothing() {
    for (what, osal, n) in rings() {
        for set in [false, true] {
            let mut frames = Vec::new();
            let f = with_surface(Setup::window(osal), |r| {
                assert_eq!(r.behavior(), EGL_BUFFER_DESTROYED, "{what}: the initial value");
                if set {
                    r.set(EGL_BUFFER_DESTROYED);
                }
                /* whole frames, as an application that relies on nothing draws */
                for k in 0..9 {
                    r.clear([0, 0, W, H], if k % 2 == 0 { RED } else { GREEN });
                    r.swap();
                }
                frames = r.frames.clone();
                assert_eq!(r.behavior(), EGL_BUFFER_DESTROYED);
                with_fake(|f| {
                    assert_eq!(f.cpu_bytes, 0, "{what}: the CPU copied pixels");
                    assert_eq!(f.finishes, 0, "{what}: a swap waited for its own frame");
                });
            });
            check_display(&f, &frames, what);
            let mut used = f.targets.clone();
            used.sort_unstable();
            used.dedup();
            assert_eq!(used.len(), n, "{what}: the buffers drawn into");
        }
    }
}

#[test]
fn a_ring_window_set_to_preserved_keeps_its_contents_round_the_ring() {
    for (what, osal, _) in rings() {
        for cpu in CPU_VIEWS {
            /* a read-back waits for the GPU: without one every frame the
             * swap alone must see to the frame's end */
            for read_every_frame in [true, false] {
                let what = format!("{what}, CPU views {cpu:?}, read every frame {read_every_frame}");
                let mut frames = Vec::new();
                let f = with_surface(Setup { cpu, ..Setup::window(osal) }, |r| {
                    r.set(EGL_BUFFER_PRESERVED);
                    for _ in 0..11 {
                        r.draw_frame();
                        r.swap();
                        if read_every_frame {
                            r.check(&what);
                        }
                    }
                    r.check(&what);
                    assert_eq!(r.behavior(), EGL_BUFFER_PRESERVED);
                    assert_eq!(r.query(EGL_RENDER_BUFFER), EGL_BACK_BUFFER, "{what}: still double-buffered");
                    frames = r.frames.clone();
                });
                check_display(&f, &frames, &what);
            }
        }
    }
}

#[test]
fn the_behavior_at_the_swap_is_the_one_that_counts() {
    for (what, osal, _) in rings() {
        let mut frames = Vec::new();
        let f = with_surface(Setup::window(osal), |r| {
            /* frames without it first, so that every buffer holds an old one */
            for k in 0..5 {
                r.clear([0, 0, W, H], if k % 2 == 0 { BLUE } else { GREEN });
                r.swap();
            }
            r.pattern();
            r.set(EGL_BUFFER_PRESERVED);
            r.swap();
            r.check(what);
            r.clear([5, 3, 2, 2], BLUE);
            r.swap();
            r.check(what);
            /* and given up again: the swaps stop paying for it */
            r.set(EGL_BUFFER_DESTROYED);
            let before = with_fake(|f| f.cpu_bytes);
            for _ in 0..4 {
                r.clear([0, 0, W, H], RED);
                r.swap();
            }
            assert_eq!(with_fake(|f| f.cpu_bytes), before, "{what}: the CPU copied pixels");
            frames = r.frames.clone();
        });
        check_display(&f, &frames, what);
    }
}

#[test]
fn samples_kept_for_a_buffer_do_not_hide_the_carried_frame() {
    /* the Mali keeps a 4x window's samples by the buffer's address, the
     * PowerVR those of a frame a glFlush ended before the swap: when the
     * ring comes back to the buffer they are an older frame's */
    for (what, osal, _) in rings() {
        let mut frames = Vec::new();
        let f = with_surface(Setup { keeps_samples: true, ..Setup::window(osal) }, |r| {
            r.set(EGL_BUFFER_PRESERVED);
            r.pattern();
            r.swap();
            for k in 0..9 {
                r.clear([k % W, k % H, 1, 1], BLUE);
                // SAFETY: plain GL call.
                unsafe { glFlush() };
                r.swap();
                r.check(what);
            }
            frames = r.frames.clone();
        });
        check_display(&f, &frames, what);
    }
}

#[test]
fn another_make_current_does_not_lose_the_contents() {
    for (what, osal, _) in rings() {
        with_surface(Setup::window(osal), |r| {
            r.set(EGL_BUFFER_PRESERVED);
            r.pattern();
            r.swap();
            // SAFETY: live handles; null releases the context.
            unsafe {
                let none = core::ptr::null_mut();
                assert_eq!(eglMakeCurrent(r.dpy, none, none, none), 1);
                assert_eq!(eglMakeCurrent(r.dpy, r.surface, r.surface, r.context), 1);
            }
            r.check(what);
        });
    }
}
