// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! eglDestroySurface of a native window waits for the last kick that writes
//! the window's memory (issue #24): that memory is the caller's, who may
//! free it as soon as the call returns (`include/EGL/eglplatform.h`).
//!
//! eglMakeCurrent submits the outgoing surface's frame and waits for nobody,
//! so a window that is not current can still be written. This file checks,
//! on the real EGL, GL core and GC7000UL back end over a stand-in OSAL whose
//! kicks complete only when something waits for them:
//!
//! - when eglDestroySurface returns, no kick into the window runs: left by
//!   the same context for another surface, left for another context, only
//!   cleared, left twice, and a window EGL double-buffers, with and without
//!   a swap;
//! - the wait is for the window's own last kick: a later kick keeps running,
//!   and the open frame of the surface current now stays unsubmitted;
//! - a pbuffer does not wait: the OSAL frees its memory when the kicks are
//!   done;
//! - a wait that fails is counted, and the surface is destroyed all the same.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test egl_destroy_window_waits
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::ops::Range;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: a kick runs until something waits for it --------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    /// The fence of the last kick submitted, and of the last one completed.
    fence: i64,
    done: i64,
    /// Every kick's fence and the addresses it writes colour to.
    kicks: Vec<(i64, Vec<u64>)>,
    /// The fences waited for.
    waits: Vec<i64>,
    /// Every wait fails.
    wait_fails: bool,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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

/// The memory itself is kept to the end of the process (an address a static
/// still names stays memory).
unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// The window's pages: host memory of their own.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor, filled when the call gives 0.
    unsafe {
        let rc = p_gpu_alloc(heap, size, flags, out);
        if rc == 0 {
            (*out).phys = phys;
        }
        rc
    }
}

unsafe extern "C" fn p_present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    0
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let targets = colour_targets(words);
        p.fence += 1;
        p.kicks.push((p.fence, targets));
        p.fence
    })
}

/// The GPU runs the kicks in order: a wait for one completes those before it.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits.push(fence);
        if p.wait_fails {
            return -5;
        }
        p.done = p.done.max(fence);
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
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

/// The addresses the stream gives the pixel engine as colour target and the
/// resolve engine as destination.
fn colour_targets(words: &[u32]) -> Vec<u64> {
    let regs =
        [pe_pipe_color_addr(0), pe_pipe_color_addr(1), GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1)];
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(&v) = words.get(i + 1 + k).filter(|_| regs.contains(&(base + 4 * k as u32))) {
                    out.push(u64::from(v));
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

/// The fences of the kicks that write `mem` and have not completed.
fn running_into(mem: &Range<u64>) -> Vec<i64> {
    with_platform(|p| {
        let into = |(f, at): &&(i64, Vec<u64>)| *f > p.done && at.iter().any(|a| mem.contains(a));
        p.kicks.iter().filter(into).map(|(f, _)| *f).collect()
    })
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

fn waits() -> Vec<i64> {
    with_platform(|p| p.waits.clone())
}

/* ---- the rig ------------------------------------------------------------- */

/// The display, two contexts (ES 3) and a pbuffer to move to.
struct Rig {
    dpy: EGLDisplay,
    ctx: EGLContext,
    other_ctx: EGLContext,
    elsewhere: EGLSurface,
}

const W: u32 = 70;
const H: u32 = 37;

/// Run `case` with the Vivante back end up on the stand-in OSAL `osal`.
fn on_gc7000(osal: &'static OsalOps, case: impl FnOnce(&Rig)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let rig = unsafe {
        osal_set_ops(osal);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let context = || eglCreateContext(dpy, config(dpy), core::ptr::null_mut(), list.as_ptr());
        let (ctx, other_ctx) = (context(), context());
        assert!(!ctx.is_null() && !other_ctx.is_null(), "the contexts: 0x{:x}", eglGetError());
        Rig { dpy, ctx, other_ctx, elsewhere: pbuffer(dpy) }
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig)));
    with_platform(|p| p.wait_fails = false);
    // SAFETY: a live display.
    unsafe {
        eglTerminate(rig.dpy);
        yakogl::vivante::backend::gc_shutdown();
        osal_set_ops(&OSAL);
    }
    with_platform(|p| {
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        p.done = p.fence;
        p.kicks.clear();
        p.waits.clear();
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// The single-sampled RGBA8888 config.
fn config(dpy: EGLDisplay) -> EGLConfig {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        let get = |c, a| {
            let mut v = 0;
            assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
            v
        };
        let plain = |&c: &EGLConfig| get(c, EGL_SAMPLES) <= 1 && get(c, EGL_RED_SIZE) == 8;
        all[..n as usize].iter().copied().find(plain).expect("a config")
    }
}

fn pbuffer(dpy: EGLDisplay) -> EGLSurface {
    let list = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
    // SAFETY: an EGL_NONE-terminated list.
    let s = unsafe { eglCreatePbufferSurface(dpy, config(dpy), list.as_ptr()) };
    assert!(!s.is_null(), "a pbuffer");
    s
}

fn window(dpy: EGLDisplay) -> EGLSurface {
    let mut win = GlesNativeWindow {
        phys: 0x8000_0000,
        width: W,
        height: H,
        stride_bytes: W * 4,
        format: GLES_NATIVE_FORMAT_RGBA8888,
    };
    // SAFETY: a native window description, read during the call.
    let s = unsafe { eglCreateWindowSurface(dpy, config(dpy), &mut win, core::ptr::null()) };
    assert!(!s.is_null(), "a window");
    s
}

fn current(rig: &Rig, s: EGLSurface, ctx: EGLContext) {
    // SAFETY: live handles.
    unsafe { assert_eq!(eglMakeCurrent(rig.dpy, s, s, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError()) };
}

/// The colour buffer the current surface is drawn into: for a window before
/// its first swap, the caller's own memory.
fn colour() -> Range<u64> {
    let m = context::current().expect("a current context").default_surface;
    m.gpu..m.gpu + m.size as u64
}

fn destroy(rig: &Rig, s: EGLSurface) {
    // SAFETY: a live surface.
    unsafe { assert_eq!(eglDestroySurface(rig.dpy, s), 1, "eglDestroySurface: 0x{:x}", eglGetError()) };
}

fn swap(rig: &Rig, s: EGLSurface) {
    // SAFETY: the current surface.
    unsafe { assert_eq!(eglSwapBuffers(rig.dpy, s), 1, "eglSwapBuffers: 0x{:x}", eglGetError()) };
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        s
    }
}

static QUAD: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];

/// A quad over the current surface, with a program of the current context.
fn draw() {
    let refused = yakogl::backend::draws_refused();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        let vs = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
        let fs =
            "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert_eq!(yakogl::backend::draws_refused(), refused, "the draw was refused");
}

fn clear() {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.25, 0.5, 0.75, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
}

/// `s`, which is not current, is destroyed while a kick into `mem` runs;
/// none does when the call returns.
fn destroyed_after_its_kicks(rig: &Rig, s: EGLSurface, mem: &Range<u64>, what: &str) {
    assert!(!running_into(mem).is_empty(), "{what}: the case needs a running kick into the window");
    destroy(rig, s);
    let left = running_into(mem);
    assert!(left.is_empty(), "{what}: kicks {left:?} still write the window after eglDestroySurface");
}

/* ---- the cases ----------------------------------------------------------- */

#[test]
fn the_same_context_moved_to_another_surface() {
    on_gc7000(&OSAL, |rig| {
        let s = window(rig.dpy);
        current(rig, s, rig.ctx);
        let mem = colour();
        draw();
        current(rig, rig.elsewhere, rig.ctx);
        destroyed_after_its_kicks(rig, s, &mem, "same context");
    });
}

#[test]
fn another_context_came_in() {
    on_gc7000(&OSAL, |rig| {
        let s = window(rig.dpy);
        current(rig, s, rig.ctx);
        let mem = colour();
        draw();
        current(rig, rig.elsewhere, rig.other_ctx);
        destroyed_after_its_kicks(rig, s, &mem, "another context");
    });
}

/// The clear is still pending at the switch, which submits it.
#[test]
fn a_clear_only() {
    on_gc7000(&OSAL, |rig| {
        let s = window(rig.dpy);
        current(rig, s, rig.ctx);
        let mem = colour();
        clear();
        current(rig, rig.elsewhere, rig.ctx);
        destroyed_after_its_kicks(rig, s, &mem, "clear only");
    });
}

/// The kick that counts is the one of the last time the window was left.
#[test]
fn a_window_left_twice() {
    on_gc7000(&OSAL, |rig| {
        let s = window(rig.dpy);
        current(rig, s, rig.ctx);
        let mem = colour();
        draw();
        current(rig, rig.elsewhere, rig.ctx);
        current(rig, s, rig.other_ctx);
        draw();
        current(rig, rig.elsewhere, rig.ctx);
        destroyed_after_its_kicks(rig, s, &mem, "left twice");
    });
}

/// A window EGL double-buffers draws its first frame into the caller's
/// memory and the next ones into the library's. Left before any swap, after
/// one, and with a second frame begun.
#[test]
fn a_ring_window_with_and_without_a_swap() {
    for (swapped, second) in [(false, false), (true, false), (true, true)] {
        on_gc7000(&OSAL_DISPLAY, |rig| {
            let s = window(rig.dpy);
            current(rig, s, rig.ctx);
            let mem = colour();
            draw();
            if swapped {
                swap(rig, s);
                assert_ne!(colour(), mem, "a ring: the next frame has another buffer");
            }
            if second {
                draw();
            }
            current(rig, rig.elsewhere, rig.ctx);
            destroyed_after_its_kicks(rig, s, &mem, &format!("ring, swapped {swapped}, second frame {second}"));
        });
    }
}

/// A frame open on the surface that is current now is not submitted by the
/// destroy of another, and a kick submitted after the window's is not waited
/// for.
#[test]
fn the_current_surface_s_work_is_left_alone() {
    on_gc7000(&OSAL, |rig| {
        let s = window(rig.dpy);
        current(rig, s, rig.ctx);
        let mem = colour();
        draw();
        current(rig, rig.elsewhere, rig.ctx);
        let here = colour();
        draw();
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        let later = running_into(&here);
        assert!(!later.is_empty(), "the pbuffer's first kick runs");
        draw();
        let n = kicks();
        destroyed_after_its_kicks(rig, s, &mem, "an open frame elsewhere");
        assert_eq!(kicks(), n, "the open frame stays unsubmitted");
        assert_eq!(running_into(&here), later, "the later kick still runs");
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        assert_eq!(running_into(&here).len(), later.len() + 1, "the open frame was there, and goes at its flush");
    });
}

#[test]
fn a_pbuffer_does_not_wait() {
    on_gc7000(&OSAL, |rig| {
        let s = pbuffer(rig.dpy);
        current(rig, s, rig.ctx);
        let mem = colour();
        draw();
        current(rig, rig.elsewhere, rig.ctx);
        draw();
        let (running, n, waited) = (running_into(&mem), kicks(), waits());
        assert!(!running.is_empty(), "the case needs a running kick into the pbuffer");
        destroy(rig, s);
        assert_eq!(waits(), waited, "no wait");
        assert_eq!(running_into(&mem), running, "its kick still runs");
        assert_eq!(kicks(), n, "the open frame stays unsubmitted");
    });
}

/// The surface goes even when the GPU's work is lost; the loss is counted.
#[test]
fn a_failed_wait_is_counted_and_the_surface_goes() {
    on_gc7000(&OSAL, |rig| {
        let s = window(rig.dpy);
        current(rig, s, rig.ctx);
        draw();
        current(rig, rig.elsewhere, rig.ctx);
        let lost = yakogl::backend::gpu_work_lost();
        with_platform(|p| p.wait_fails = true);
        destroy(rig, s);
        with_platform(|p| p.wait_fails = false);
        assert_eq!(yakogl::backend::gpu_work_lost(), lost + 1, "counted once");
        // SAFETY: the handle is dead: an error, nothing else.
        unsafe { assert_eq!((eglDestroySurface(rig.dpy, s), eglGetError()), (0, EGL_BAD_SURFACE)) };
    });
}
