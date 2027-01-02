// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL: the storage of an EGL surface (its colour, its depth and
//! stencil, its samples, the buffers of a double-buffered window) and the
//! depth of a surface lent through the C entries are allocated, not refused,
//! when they fit only once freed memory is returned (issue #24).
//!
//! A GPU block freed while a kick may still use it is held until that kick
//! completes (src/osal/gc_frees.h). eglDestroySurface of the surface that is
//! current waits for the GPU, so nothing of it is held. A surface that an
//! eglMakeCurrent left is destroyed without a wait: what it held, like a
//! deleted texture's storage, comes back only after the frame recorded since
//! (or the kick still running) is done. The next surface must submit and wait
//! once before EGL_BAD_ALLOC.
//!
//! The stand-in OSAL is the one of `tests/gc_alloc_after_held_free.rs`, with
//! windows: a pool of a settable size that holds freed blocks for the frame
//! being recorded, else for the last kick submitted. A kick completes only
//! when it is waited for.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_surface_alloc_waits
//! ```
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::GLES_SURF_RGBA8888;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::GcKick;

/* ---- the stand-in OSAL ------------------------------------------------ */

#[derive(Default)]
struct Platform {
    /// Live blocks (held ones too) by GPU address.
    allocs: BTreeMap<u64, (Box<[u64]>, usize)>,
    next: u64,
    /// Bytes the pool gives out at once.
    limit: u64,
    live: u64,
    /// Freed blocks and the fence each waits for.
    held: Vec<(u64, i64)>,
    frame_open: bool,
    submitted: i64,
    completed: i64,
    waits: u64,
    /// The next wait says that the GPU was reset under the kick.
    lose_next: bool,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

impl Platform {
    fn release(&mut self, gpu: u64) {
        if let Some((mem, size)) = self.allocs.remove(&gpu) {
            self.live -= size as u64;
            /* leaked: addresses are not reused, so a stale one is seen */
            core::mem::forget(mem);
        }
    }

    fn drain(&mut self) {
        let completed = self.completed;
        let (done, held) = std::mem::take(&mut self.held).into_iter().partition(|&(_, f)| f <= completed);
        self.held = held;
        for (gpu, _) in Vec::<(u64, i64)>::into_iter(done) {
            self.release(gpu);
        }
    }
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        p.drain();
        if size == 0 || p.live + size as u64 > p.limit {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        p.next += (size as u64).div_ceil(4096) * 4096;
        let gpu = heap_base + p.next;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, (mem, size));
        p.live += size as u64;
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() {
            let fence = if p.frame_open { p.submitted + 1 } else { p.submitted };
            p.held.push((m.gpu, fence));
            p.drain();
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    with_platform(|p| {
        p.submitted += 1;
        p.submitted
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits += 1;
        p.completed = p.completed.max(fence);
        if core::mem::take(&mut p.lose_next) {
            return -125;
        }
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null() {
        // SAFETY: a u32 in-parameter of the size checked.
        let open = unsafe { *(out as *const u32) } != 0;
        with_platform(|p| p.frame_open = open);
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

/// A window's pages at an address of their own: no pool memory, and never
/// freed by the library.
unsafe extern "C" fn p_map_phys(heap_base: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        p.next += (size as u64).div_ceil(4096) * 4096;
        let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu: heap_base + p.next, phys, size, impl_: core::ptr::null_mut() } };
    });
    0
}

/// The pool range behind an address is repointed at the window's pages.
unsafe extern "C" fn p_mmu_map(_gpu: u64, _phys: u64, _size: usize, _flags: u32) -> i32 {
    0
}

unsafe extern "C" fn p_present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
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

/// The same platform with a display: EGL double-buffers its windows.
static OSAL_DISPLAY: OsalOps = OsalOps { present: Some(p_present), ..OSAL };

/// The same platform mapping a window behind a pool range.
static OSAL_MMU: OsalOps = OsalOps { map_phys: None, mmu_map: Some(p_mmu_map), ..OSAL };

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

fn link(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// What a case draws with.
struct Rig {
    dpy: EGLDisplay,
    cfg: EGLConfig,
    ctx: EGLContext,
    prog: GLuint,
    /// A small pbuffer, current when the case starts.
    small: EGLSurface,
}

/// Bring the back end up on the stand-in OSAL `osal` and run `case` with a
/// small pbuffer current, after one frame that has made what a program and a
/// frame keep for good.
fn on_gc7000(osal: &'static OsalOps, case: impl FnOnce(&Rig)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, (mem, _)) in core::mem::take(&mut p.allocs) {
            core::mem::forget(mem);
        }
        let next = p.next;
        *p = Platform { next, limit: 1 << 30, ..Platform::default() };
    });
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let rig = unsafe {
        osal_set_ops(osal);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let want = [EGL_RED_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_SAMPLES, 0, EGL_NONE];
        let (mut cfg, mut n): (EGLConfig, EGLint) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let small = pbuffer(dpy, cfg, 64);
        assert!(!small.is_null(), "0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, small, small, ctx), 1);
        let prog = link(
            "#version 300 es\nin highp vec4 a_position;\nvoid main() {\n  gl_Position = a_position;\n}\n",
            "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n  o = vec4(0.5);\n}\n",
        );
        Rig { dpy, cfg, ctx, prog, small }
    };
    rig.draw();
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig)));
    // SAFETY: a live display.
    unsafe { eglTerminate(rig.dpy) };
    yakogl::vivante::backend::gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn pbuffer(dpy: EGLDisplay, cfg: EGLConfig, size: EGLint) -> EGLSurface {
    let list = [EGL_WIDTH, size, EGL_HEIGHT, size, EGL_NONE];
    // SAFETY: an EGL_NONE-terminated list.
    unsafe { eglCreatePbufferSurface(dpy, cfg, list.as_ptr()) }
}

fn egl_error() -> EGLint {
    // SAFETY: a plain EGL call.
    unsafe { eglGetError() }
}

impl Rig {
    /// A `size` square pbuffer; null, and eglGetError, when it is refused.
    fn pbuffer(&self, size: EGLint) -> EGLSurface {
        pbuffer(self.dpy, self.cfg, size)
    }

    /// A `size` square window.
    fn window(&self, size: u32) -> EGLSurface {
        let mut win = GlesNativeWindow {
            phys: 0x8000_0000,
            width: size,
            height: size,
            stride_bytes: size * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        // SAFETY: a native window description, read during the call.
        unsafe { eglCreateWindowSurface(self.dpy, self.cfg, &mut win, core::ptr::null()) }
    }

    fn current(&self, s: EGLSurface) {
        // SAFETY: live handles.
        assert_eq!(unsafe { eglMakeCurrent(self.dpy, s, s, self.ctx) }, 1, "eglMakeCurrent: 0x{:x}", egl_error());
    }

    fn destroy(&self, s: EGLSurface) {
        // SAFETY: a live surface.
        assert_eq!(unsafe { eglDestroySurface(self.dpy, s) }, 1);
    }

    /// One quad into the current surface, left in the open frame.
    fn draw(&self) {
        // SAFETY: plain GL calls; POS is a static.
        unsafe {
            glViewport(0, 0, 64, 64);
            glUseProgram(self.prog);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        no_error("draw");
        assert!(with_platform(|p| p.frame_open), "the draw is not submitted yet");
    }

    /// Draw into `s`, leave it for the small pbuffer and destroy it, in the
    /// middle of a frame of the small one when `open_frame`, else with the
    /// kick into `s` still running. What `s` held is not back.
    fn use_and_destroy(&self, s: EGLSurface, open_frame: bool) {
        self.current(s);
        self.draw();
        self.current(self.small);
        if open_frame {
            self.draw();
        }
        let before = live();
        self.destroy(s);
        assert_eq!(live(), before, "the destroyed surface's blocks are held");
    }

    /// The window `s` is double-buffered (EGL 1.5 table 3.5).
    fn double_buffered(&self, s: EGLSurface) -> bool {
        let mut v = 0;
        // SAFETY: a live surface; one value.
        assert_eq!(unsafe { eglQuerySurface(self.dpy, s, EGL_RENDER_BUFFER, &mut v) }, 1);
        v == EGL_BACK_BUFFER
    }
}

/// Side of the surfaces the pool holds one of.
const BIG: EGLint = 512;
/// The bytes of such a surface's RGBA8888 rows.
const ROWS: u64 = (BIG * BIG * 4) as u64;

/// A `size` square RGBA8 texture.
fn texture(size: GLsizei) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: plain GL calls; no data.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let f = GL_RGBA8 as GLint;
        glTexImage2D(GL_TEXTURE_2D, 0, f, size, size, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    no_error("glTexImage2D");
    t
}

fn delete(t: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteTextures(1, &t) };
}

/// The pool has `bytes` free.
fn leave(bytes: u64) {
    with_platform(|p| p.limit = p.live + bytes);
}

fn live() -> u64 {
    with_platform(|p| p.live)
}

/// The back end's waits for everything submitted (`finish`; each waits once
/// for every kick still running) and the submits so far.
fn work() -> (u32, i64) {
    (yakogl::vivante::backend::gc_finishes(), with_platform(|p| p.submitted))
}

/// The OSAL's waits for a kick so far.
fn kick_waits() -> u64 {
    with_platform(|p| p.waits)
}

/* ---- the cases --------------------------------------------------------- */

/// A pbuffer is destroyed and one of its size created before the GPU is done
/// with the first. With half of the rows free the colour is refused first;
/// with the rows and half of the depth free, the depth.
#[test]
fn a_pbuffer_destroyed_and_created_before_the_gpu_is_done_is_allocated() {
    for open_frame in [true, false] {
        for depth_refused in [false, true] {
            on_gc7000(&OSAL, |rig| {
                let what = format!("open frame {open_frame}, depth refused {depth_refused}");
                let before = live();
                let a = rig.pbuffer(BIG);
                assert!(!a.is_null());
                let depth = live() - before - ROWS;
                assert!(depth >= ROWS, "the surface holds its depth: {depth} bytes");
                leave(if depth_refused { ROWS + depth / 2 } else { ROWS / 2 });
                rig.use_and_destroy(a, open_frame);
                let w = work();
                let b = rig.pbuffer(BIG);
                assert!(!b.is_null(), "{what}: 0x{:x}", egl_error());
                assert_eq!(egl_error(), EGL_SUCCESS, "{what}");
                assert_eq!(work(), (w.0 + 1, w.1 + i64::from(open_frame)), "{what}: one wait");
                assert_eq!(live(), before + ROWS + depth, "{what}: the first one's memory came back");
                rig.current(b);
                rig.draw();
            });
        }
    }
}

/// A window's rows are the caller's; its depth comes from the pool.
#[test]
fn the_depth_of_a_window_created_before_the_gpu_is_done_is_allocated() {
    for open_frame in [true, false] {
        on_gc7000(&OSAL, |rig| {
            let before = live();
            let t = texture(BIG);
            leave((live() - before) / 2);
            rig.draw();
            if !open_frame {
                // SAFETY: a plain GL call.
                unsafe { glFlush() };
            }
            delete(t);
            let w = work();
            let s = rig.window(BIG as u32);
            assert!(!s.is_null(), "open frame {open_frame}: 0x{:x}", egl_error());
            assert_eq!(work(), (w.0 + 1, w.1 + i64::from(open_frame)), "one wait");
            rig.current(s);
            rig.draw();
        });
    }
}

/// A window mapped behind a pool range needs that range beside its depth.
#[test]
fn the_pool_range_of_a_window_created_in_an_open_frame_is_allocated() {
    on_gc7000(&OSAL_MMU, |rig| {
        let before = live();
        let probe = rig.pbuffer(BIG);
        let depth = live() - before - ROWS;
        rig.destroy(probe);
        let t = texture(BIG);
        leave(depth + ROWS / 2);
        rig.draw();
        delete(t);
        let w = work();
        let s = rig.window(BIG as u32);
        assert!(!s.is_null(), "0x{:x}", egl_error());
        assert_eq!(work(), (w.0 + 1, w.1 + 1), "one wait");
    });
}

/// A double-buffered window takes its other buffers at its first swap. They
/// fit once what the first frame deleted is back: the window stays
/// double-buffered.
#[test]
fn the_buffers_of_a_window_at_its_first_swap_are_allocated() {
    on_gc7000(&OSAL_DISPLAY, |rig| {
        let s = rig.window(BIG as u32);
        assert!(!s.is_null(), "0x{:x}", egl_error());
        rig.current(s);
        let t = texture(BIG);
        leave(ROWS + ROWS / 2);
        rig.draw();
        delete(t);
        let w = work();
        // SAFETY: the current surface.
        assert_eq!(unsafe { eglSwapBuffers(rig.dpy, s) }, 1, "0x{:x}", egl_error());
        assert!(rig.double_buffered(s), "both buffers were allocated");
        assert_eq!(work(), (w.0 + 1, w.1 + 1), "the frame's submit and one wait");
    });
}

/// Without room for them the window is rendered in place, as before, and the
/// swap waits no more than it did: once, for its own frame.
#[test]
fn a_window_whose_buffers_never_fit_is_rendered_in_place() {
    on_gc7000(&OSAL_DISPLAY, |rig| {
        let s = rig.window(BIG as u32);
        rig.current(s);
        leave(ROWS / 2);
        rig.draw();
        let (w, submits) = (kick_waits(), work().1);
        // SAFETY: the current surface.
        assert_eq!(unsafe { eglSwapBuffers(rig.dpy, s) }, 1, "0x{:x}", egl_error());
        assert!(!rig.double_buffered(s));
        assert_eq!((kick_waits(), work().1), (w + 1, submits + 1));
    });
}

/// The wait for the buffers finds that the frame was lost to a GPU reset:
/// the swap says so, as it does when its own wait finds it.
#[test]
fn a_frame_lost_while_a_swap_waits_for_memory_is_context_lost() {
    on_gc7000(&OSAL_DISPLAY, |rig| {
        let s = rig.window(BIG as u32);
        rig.current(s);
        let t = texture(BIG);
        leave(ROWS + ROWS / 2);
        rig.draw();
        delete(t);
        with_platform(|p| p.lose_next = true);
        // SAFETY: the current surface.
        assert_eq!(unsafe { eglSwapBuffers(rig.dpy, s) }, 0);
        assert_eq!(egl_error(), EGL_CONTEXT_LOST);
    });
}

/// A context that owns its surface's depth (the C entries): a lent surface
/// of another size gets new depth, and a 4x one an image of samples.
#[test]
fn the_depth_and_samples_of_a_lent_surface_bound_in_an_open_frame_are_allocated() {
    for (samples, samples_refused) in [(1u8, false), (4, false), (4, true)] {
        on_gc7000(&OSAL, |rig| {
            let what = format!("{samples} samples, the samples refused {samples_refused}");
            let none = core::ptr::null_mut();
            let mut lent = [OsalGpuMem::ZERO; 2];
            let (w, h) = (BIG as u32, BIG as u32);
            // SAFETY: live handles; descriptors read during the calls; no
            // reference to a context is held across them.
            unsafe {
                assert_eq!(eglMakeCurrent(rig.dpy, none, none, none), 1);
                for m in &mut lent {
                    assert_eq!(p_gpu_alloc(0x1000_0000, ROWS as usize, 0, m), 0);
                }
                let c = context::gl_context_create_for_surface(
                    &mut lent[0],
                    64,
                    64,
                    GLES_SURF_RGBA8888,
                    1,
                    context::GROUP_NONE,
                );
                assert!(!c.is_null());
                /* what the bind will need: the depth, then the samples */
                let before = live();
                assert_eq!(context::gl_context_bind_surface(&mut lent[1], w, h, GLES_SURF_RGBA8888, samples), 0);
                let need = live() - before;
                assert_eq!(context::gl_context_bind_surface(&mut lent[0], 64, 64, GLES_SURF_RGBA8888, 1), 0);
                glFinish();

                let t = texture(4 * BIG);
                leave(if samples_refused { need / 4 * 3 } else { need / 4 });
                let prog = link(
                    "#version 300 es\nin highp vec4 a_position;\nvoid main() {\n  gl_Position = a_position;\n}\n",
                    "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n  o = vec4(0.5);\n}\n",
                );
                Rig { prog, ..*rig }.draw();
                delete(t);
                let at = work();
                let rc = context::gl_context_bind_surface(&mut lent[1], w, h, GLES_SURF_RGBA8888, samples);
                assert_eq!(rc, 0, "{what}");
                assert_eq!(work(), (at.0 + 1, at.1 + 1), "{what}: one wait");
                glFinish();
                context::gl_context_destroy(c);
            }
        });
    }
}

/// A surface that fits in no case: EGL_BAD_ALLOC after one wait at most, no
/// second wait with nothing held, and nothing kept.
#[test]
fn a_surface_that_never_fits_is_bad_alloc_after_one_wait_at_most() {
    on_gc7000(&OSAL, |rig| {
        let kept = live();
        let a = rig.pbuffer(BIG);
        leave(ROWS / 4);
        rig.use_and_destroy(a, true);
        let w = work();
        assert!(rig.pbuffer(4 * BIG).is_null());
        assert_eq!(egl_error(), EGL_BAD_ALLOC);
        assert!(work().0 <= w.0 + 1, "{} waits", work().0 - w.0);
        let w = work();
        assert!(rig.pbuffer(4 * BIG).is_null());
        assert_eq!(egl_error(), EGL_BAD_ALLOC);
        assert!(rig.window(4 * BIG as u32).is_null());
        assert_eq!(egl_error(), EGL_BAD_ALLOC);
        /* with the rows but not the depth, the rows go back */
        with_platform(|p| p.limit = p.live + 16 * ROWS + ROWS / 2);
        assert!(rig.pbuffer(4 * BIG).is_null());
        assert_eq!(egl_error(), EGL_BAD_ALLOC);
        assert_eq!(work(), w, "nothing held, so nothing submitted or waited for");
        assert_eq!(live(), kept, "nothing is kept");
        rig.draw();
    });
}

/// With no context current nothing is held (the eglMakeCurrent that released
/// it waited), so a refusal stands at once and a surface that fits is made.
#[test]
fn with_no_context_current_a_refusal_makes_no_wait() {
    on_gc7000(&OSAL, |rig| {
        let none = core::ptr::null_mut();
        let a = rig.pbuffer(BIG);
        rig.current(a);
        rig.draw();
        leave(ROWS / 4);
        // SAFETY: a live display.
        assert_eq!(unsafe { eglMakeCurrent(rig.dpy, none, none, none) }, 1);
        let w = (work(), kick_waits());
        assert!(rig.pbuffer(BIG).is_null());
        assert_eq!(egl_error(), EGL_BAD_ALLOC);
        rig.destroy(a);
        assert!(!rig.pbuffer(BIG).is_null(), "0x{:x}", egl_error());
        assert_eq!((work(), kick_waits()), w);
    });
}

#[test]
fn a_surface_that_fits_makes_no_wait() {
    on_gc7000(&OSAL, |rig| {
        let a = rig.pbuffer(BIG);
        rig.use_and_destroy(a, true);
        let w = (work(), kick_waits());
        assert!(!rig.pbuffer(BIG).is_null());
        assert!(!rig.window(BIG as u32).is_null());
        assert_eq!((work(), kick_waits()), w);
    });
}
