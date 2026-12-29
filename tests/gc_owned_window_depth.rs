// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): the depth
//! and stencil of an EGL window or pbuffer are one owned SUPER_TILED D24S8
//! resource, allocated with the surface (issue #24, plan #583 item
//! owned-window-depth; docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` the EGL surface asks the back
//! end for a D24S8 level of its size (`hooks::owned_layout`), as Mesa's
//! state tracker gives a window framebuffer a depth/stencil resource of its
//! own (st_manager.c:470-503), and holds it until it is destroyed. The
//! colour stays the window system's linear buffer. This file checks:
//!
//! - a window rendered in place, a window EGL double-buffers and a pbuffer,
//!   in both colour formats: every frame's clear and depth-tested draw name
//!   that one storage as the PE's depth surface, super-tiled at the layout's
//!   pitch, beside a linear colour; a swap neither moves nor writes it;
//! - the surface at another size (EGL has no resize: the application makes
//!   the surface again) has storage of that size, and the old one's is freed,
//!   as it is by eglDestroySurface and eglTerminate; with no memory for it
//!   the surface is EGL_BAD_ALLOC and nothing is kept;
//! - glBlitFramebuffer of depth and of stencil from the window into a
//!   depth-stencil texture and back: whole, scaled, flipped, in part, for a
//!   window stored top row first and bottom row first and for a pbuffer;
//! - none of it makes a `ds_cache` surface; with owned storage off the
//!   surface holds none and `ds_cache` keeps the plane, as before.
//!
//! The stand-in GPU executes nothing: the tests put the words in the storage
//! themselves. A linear window colour beside a SUPER_TILED depth surface is
//! a state no board has run yet: the X2 run's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_window_depth
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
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
use yakogl::vivante::ds_cache::{self, DsKey};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// The size an allocation of which fails (0: none).
    refuse: usize,
    /// The buffers presented to the display, by GPU address.
    presented: Vec<u64>,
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
        if size == p.refuse {
            return -12;
        }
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

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// The window's pages: host memory of their own, never freed by the library.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        let gpu = unsafe {
            (*out).phys = phys;
            (*out).gpu
        };
        with_platform(|p| p.allocs.remove(&gpu).map(core::mem::forget));
    }
    rc
}

unsafe extern "C" fn p_present(mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    // SAFETY: the library passes one of its buffers.
    let gpu = unsafe { (*mem).gpu };
    with_platform(|p| p.presented.push(gpu));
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

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

fn writes_since(kicks0: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect())
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// The display and a context (ES 3) of a case.
struct Rig {
    dpy: EGLDisplay,
    ctx: EGLContext,
}

/// Run `case` with the Vivante back end up on the stand-in OSAL `osal`,
/// owned storage on or off, an initialised EGL and a context.
fn on_gc7000(osal: &'static OsalOps, owned_on: bool, case: impl FnOnce(&Rig)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let (rig, was) = unsafe {
        osal_set_ops(osal);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any surface has storage */
        let was = owned::set_enabled(owned_on);
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, config(dpy, false), core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        (Rig { dpy, ctx }, was)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig)));
    // SAFETY: a live display (or one the case terminated already).
    unsafe {
        eglTerminate(rig.dpy);
        yakogl::vivante::backend::gc_shutdown();
        osal_set_ops(&OSAL);
    }
    owned::set_enabled(was);
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        p.presented.clear();
        p.refuse = 0;
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// The single-sampled config of RGB565 or RGBA8888 surfaces.
fn config(dpy: EGLDisplay, rgb565: bool) -> EGLConfig {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        all[..n as usize]
            .iter()
            .copied()
            .find(|&c| {
                let get = |a| {
                    let mut v = 0;
                    assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
                    v
                };
                get(EGL_SAMPLES) <= 1 && (get(EGL_RED_SIZE) == 5) == rgb565 && get(EGL_DEPTH_SIZE) == 24
            })
            .expect("a config")
    }
}

/* ---- the surfaces -------------------------------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// A window; `bottom_up`: its display scans the bottom row first.
    Window {
        bottom_up: bool,
    },
    Pbuffer,
}

const TOP_DOWN: What = What::Window { bottom_up: false };
const KINDS: [What; 3] = [TOP_DOWN, What::Window { bottom_up: true }, What::Pbuffer];

struct Surface {
    egl: EGLSurface,
    /// The storage of its depth and stencil, when it holds one.
    depth: Option<u64>,
    w: u32,
    h: u32,
}

/// Wider than one super-tile, and no multiple of it.
const W: u32 = 70;
const H: u32 = 37;

fn layout(w: u32, h: u32) -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, w, h, 1, 1).expect("an owned depth layout")
}

fn create(dpy: EGLDisplay, what: What, rgb565: bool, w: u32, h: u32) -> EGLSurface {
    let cfg = config(dpy, rgb565);
    match what {
        What::Window { bottom_up } => {
            let format = if rgb565 { GLES_NATIVE_FORMAT_RGB565 } else { GLES_NATIVE_FORMAT_RGBA8888 };
            let mut win = GlesNativeWindow {
                phys: 0x8000_0000,
                width: w,
                height: h,
                stride_bytes: w * if rgb565 { 2 } else { 4 },
                format: format | if bottom_up { GLES_NATIVE_WINDOW_BOTTOM_UP } else { 0 },
            };
            // SAFETY: a native window description, read during the call.
            unsafe { eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null()) }
        }
        What::Pbuffer => {
            let list = [EGL_WIDTH, w as EGLint, EGL_HEIGHT, h as EGLint, EGL_NONE];
            // SAFETY: an EGL_NONE-terminated list.
            unsafe { eglCreatePbufferSurface(dpy, cfg, list.as_ptr()) }
        }
    }
}

/// A new surface, current in the rig's context. Of the allocations its
/// creation made, the one of the owned layout's bytes that is not a
/// pbuffer's colour is its depth.
fn surface(rig: &Rig, what: What, rgb565: bool, w: u32, h: u32) -> Surface {
    let before = live();
    let egl = create(rig.dpy, what, rgb565, w, h);
    // SAFETY: plain EGL calls.
    unsafe {
        assert!(!egl.is_null(), "{what:?} {w}x{h}: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(rig.dpy, egl, egl, rig.ctx), 1, "{what:?}: 0x{:x}", eglGetError());
        glViewport(0, 0, w as GLsizei, h as GLsizei);
    }
    let colour = colour();
    let made: Vec<u64> = live()
        .into_iter()
        .filter(|a| !before.contains(a) && *a != colour && size_of_alloc(*a) == depth_bytes(w, h))
        .collect();
    assert!(made.len() <= 1, "{what:?}: one depth storage, not {made:x?}");
    Surface { egl, depth: made.first().copied(), w, h }
}

/// The bytes the stand-in rounds an allocation of the layout to.
fn depth_bytes(w: u32, h: u32) -> usize {
    (layout(w, h).bytes as usize).div_ceil(8) * 8
}

fn size_of_alloc(gpu: u64) -> usize {
    with_platform(|p| p.allocs[&gpu].len() * 8)
}

/// The colour buffer the current surface is drawn into.
fn colour() -> u64 {
    context::current().expect("a current context").default_surface.gpu
}

/// Does `ds_cache` hold a surface for the current window (the id of
/// gl/draw.rs)?
fn cached() -> bool {
    let id = 0x8000_0000 | (colour() >> 12) as u32;
    ds_cache::memory_of(DsKey { depth_id: id, depth_gen: 0, stencil_id: id, stencil_gen: 0, scale: 1 }).is_some()
}

impl Surface {
    fn storage(&self) -> u64 {
        self.depth.expect("the surface holds its depth")
    }

    fn bytes<R>(&self, f: impl FnOnce(&mut [u8]) -> R) -> R {
        let gpu = self.storage();
        with_platform(|p| {
            let a = p.allocs.get_mut(&gpu).expect("live storage");
            // SAFETY: the allocation's bytes, exclusively borrowed.
            f(unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) })
        })
    }

    /// The D24S8 words (depth in bits 31..8, stencil in 7..0), GL's rows.
    fn words(&self) -> Vec<u32> {
        let (w, h) = (self.w, self.h);
        let mut out = vec![0u8; (w * h * 4) as usize];
        self.bytes(|b| owned::read_rect(&layout(w, h), b, 0, 0, 0, 0, w, h, &mut out, w as usize * 4));
        gl_rows(&out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect::<Vec<_>>(), w)
    }

    /// Put `px` (GL's rows) there as the pixel engine would have.
    fn put(&self, px: &[u32]) {
        let (w, h) = (self.w, self.h);
        let src: Vec<u8> = gl_rows(px, w).iter().flat_map(|v| v.to_le_bytes()).collect();
        self.bytes(|b| owned::write_rect(&layout(w, h), b, 0, 0, 0, 0, w, h, &src, w as usize * 4));
    }
}

/// The current surface's memory rows as GL's rows, and back: the same rows
/// for one stored y-up, reversed for a window scanned out top row first.
fn gl_rows(px: &[u32], w: u32) -> Vec<u32> {
    if context::current().expect("a current context").default_y_up {
        px.to_vec()
    } else {
        px.chunks(w as usize).rev().flatten().copied().collect()
    }
}

/// A picture with another word at every pixel.
fn pattern(w: u32, h: u32, seed: u32) -> Vec<u32> {
    (0..w * h).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";

fn program(fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

/// A frame of the current surface: depth and stencil cleared, and a quad
/// with both tests on. Each step's stream names the storage of `s` as its
/// depth surface in place, super-tiled D24S8 at the layout's pitch, and the
/// draw's colour is the window's own linear buffer.
fn frame(s: &Surface, prog: GLuint, what: &str) {
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    let gpu = s.storage();
    let kicks0 = kicks();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glClearDepthf(0.75);
        glClearStencil(3);
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFinish();
    }
    let c = writes_since(kicks0);
    let mut at = all(&c, pe_pipe_depth_addr(0));
    for r in [GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1)] {
        at.extend(all(&c, r).into_iter().filter(|&v| v != 0));
    }
    assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == gpu), "{what}: the clear writes {at:x?}");
    let kicks0 = kicks();
    // SAFETY: as above.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}");
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "{what}: refused");
    let w = writes_since(kicks0);
    for pipe in 0..2 {
        let at = all(&w, pe_pipe_depth_addr(pipe));
        assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == gpu), "{what}: {at:x?}, not 0x{gpu:x}");
    }
    assert_eq!(last(&w, GC_PE_DEPTH_STRIDE), Some(layout(s.w, s.h).level[0].pitch), "{what}: PE_DEPTH_STRIDE");
    let config = last(&w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
    assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: super-tiled");
    assert_ne!(config & GC_PE_DEPTH_WRITE_ENABLE, 0, "{what}: depth is written");
    assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: D24S8");
    /* the window's rows may be drawn from its last one up: its first or its last row */
    let rows = with_colour_rows();
    let at = u64::from(last(&w, pe_pipe_color_addr(0)).expect("PE_PIPE_COLOR_ADDR"));
    assert!(rows.contains(&at), "{what}: the colour 0x{at:x} is the window's own, {rows:x?}");
    let format = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
    let tiled = GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
    assert_eq!(format & tiled, 0, "{what}: the colour stays linear");
    assert!(all(&w, GC_RS_KICKER).is_empty(), "{what}: no resolve-engine job");
    assert!(!cached(), "{what}: ds_cache holds no surface of it");
}

/// The addresses of the current colour buffer.
fn with_colour_rows() -> std::ops::Range<u64> {
    let m = context::current().expect("a current context").default_surface;
    m.gpu..m.gpu + m.size as u64
}

fn swap(rig: &Rig, s: &Surface) {
    // SAFETY: the current surface.
    unsafe { assert_eq!(eglSwapBuffers(rig.dpy, s.egl), 1, "eglSwapBuffers: 0x{:x}", eglGetError()) };
}

/* ---- the cases ----------------------------------------------------------- */

/// A window rendered in place and a pbuffer, frames across swaps: one
/// storage of the owned layout, which a swap leaves as it was.
#[test]
fn every_frame_tests_the_surface_s_own_storage() {
    for what in KINDS {
        for rgb565 in [false, true] {
            on_gc7000(&OSAL, true, |rig| {
                let s = surface(rig, what, rgb565, W, H);
                assert!(layout(W, H).is_super_tiled());
                assert_eq!(s.storage() % u64::from(layout(W, H).align), 0, "on the layout's alignment");
                assert!(s.words().iter().all(|&v| v == 0), "no earlier user's depth");
                let prog = program(FS);
                for k in 0..3 {
                    let px = pattern(W, H, k);
                    s.put(&px);
                    frame(&s, prog, &format!("{what:?}, rgb565 {rgb565}, frame {k}"));
                    swap(rig, &s);
                    assert_eq!(s.words(), px, "{what:?}: a swap does not touch the storage");
                }
            });
        }
    }
}

/// A window EGL double-buffers draws each frame into another colour buffer
/// and all of them beside the one depth storage.
#[test]
fn a_double_buffered_window_has_one_depth_for_all_its_buffers() {
    on_gc7000(&OSAL_DISPLAY, true, |rig| {
        let s = surface(rig, TOP_DOWN, false, W, H);
        let prog = program(FS);
        let mut colours = Vec::new();
        for k in 0..6 {
            colours.push(colour());
            frame(&s, prog, &format!("frame {k}"));
            swap(rig, &s);
        }
        colours.sort_unstable();
        colours.dedup();
        assert_eq!(colours.len(), 3, "the ring of colour buffers");
        assert!(with_platform(|p| p.presented.len()) >= 5, "frames were shown");
        // SAFETY: a live surface.
        unsafe { assert_eq!(eglDestroySurface(rig.dpy, s.egl), 1) };
        assert!(!live().contains(&s.storage()), "freed with the surface");
    });
}

/// Two surfaces of one context keep a storage each, whichever is current,
/// and a framebuffer object in between draws beside neither.
#[test]
fn each_surface_keeps_its_own() {
    on_gc7000(&OSAL, true, |rig| {
        let a = surface(rig, TOP_DOWN, false, W, H);
        let b = surface(rig, What::Pbuffer, false, 16, 130);
        assert_ne!(a.storage(), b.storage());
        let prog = program(FS);
        for turn in 0..2 {
            for (k, s) in [&a, &b].into_iter().enumerate() {
                // SAFETY: live surfaces and context.
                unsafe {
                    assert_eq!(eglMakeCurrent(rig.dpy, s.egl, s.egl, rig.ctx), 1);
                    glViewport(0, 0, s.w as GLsizei, s.h as GLsizei);
                }
                frame(s, prog, &format!("turn {turn}, surface {k}"));
            }
        }
    });
}

/// The surface made again at another size, larger and then smaller, as an
/// application does when its window is resized: storage of the new size,
/// the old one's freed, and the context goes on with it.
#[test]
fn a_surface_at_another_size_has_storage_of_that_size() {
    for what in KINDS {
        on_gc7000(&OSAL, true, |rig| {
            let mut s = surface(rig, what, false, W, H);
            let prog = program(FS);
            frame(&s, prog, "the first size");
            for (w, h) in [(200, 130), (34, 9)] {
                let old = s.storage();
                // SAFETY: a live surface; destroying it releases the context.
                unsafe { assert_eq!(eglDestroySurface(rig.dpy, s.egl), 1) };
                assert!(!live().contains(&old), "{what:?}: the old storage is freed");
                s = surface(rig, what, false, w, h);
                assert_eq!(size_of_alloc(s.storage()), depth_bytes(w, h));
                frame(&s, prog, &format!("{what:?} at {w}x{h}"));
            }
        });
    }
}

/// eglDestroySurface, of a current surface and of another, and eglTerminate
/// free the storage.
#[test]
fn destroying_a_surface_frees_its_storage() {
    for what in KINDS {
        on_gc7000(&OSAL, true, |rig| {
            let (a, b, c) =
                (surface(rig, what, false, W, H), surface(rig, what, false, W, H), surface(rig, what, false, W, H));
            for s in [&a, &c] {
                // SAFETY: live surfaces, the second one current.
                unsafe { assert_eq!(eglDestroySurface(rig.dpy, s.egl), 1) };
                assert!(!live().contains(&s.storage()), "{what:?}: freed");
            }
            assert!(live().contains(&b.storage()), "{what:?}: another surface's stays");
            // SAFETY: the live display.
            unsafe { assert_eq!(eglTerminate(rig.dpy), 1) };
            assert!(!live().contains(&b.storage()), "{what:?}: eglTerminate frees it");
        });
    }
}

/// With no memory for the depth there is no surface, and nothing stays
/// allocated for it.
#[test]
fn no_memory_for_the_depth_is_bad_alloc() {
    for what in KINDS {
        on_gc7000(&OSAL, true, |rig| {
            let before = live();
            with_platform(|p| p.refuse = layout(W, H).bytes as usize);
            let s = create(rig.dpy, what, true, W, H);
            // SAFETY: a plain EGL call.
            assert_eq!((s.is_null(), unsafe { eglGetError() }), (true, EGL_BAD_ALLOC), "{what:?}");
            assert_eq!(live(), before, "{what:?}: nothing kept");
            with_platform(|p| p.refuse = 0);
            surface(rig, what, true, W, H).storage();
        });
    }
}

fn blit(from: GLuint, to: GLuint, s: [GLint; 4], d: [GLint; 4], mask: GLbitfield) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
        glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], mask, GL_NEAREST);
    }
    assert_eq!(err(), GL_NO_ERROR, "glBlitFramebuffer {s:?} -> {d:?}, mask 0x{mask:x}");
}

/// What `dst` holds after a blit of rectangle `s` of `src` onto `d`, both
/// `W` x `H`: the nearest source pixel (ES 3.0.6 4.3.3) in the bits `mask`
/// names. Both rectangles lie inside their images.
fn model(src: &[u32], dst: &[u32], s: [GLint; 4], d: [GLint; 4], mask: GLbitfield) -> Vec<u32> {
    let bits = if mask & GL_DEPTH_BUFFER_BIT != 0 { 0xffff_ff00 } else { 0 }
        | if mask & GL_STENCIL_BUFFER_BIT != 0 { 0xff } else { 0 };
    let from = |o: u32, k: usize| {
        let (s0, s1, d0, d1) = (s[k] as f64, s[k + 2] as f64, d[k] as f64, d[k + 2] as f64);
        let at = o as f64 + 0.5;
        (at > d0.min(d1) && at < d0.max(d1)).then(|| (s0 + (at - d0) * (s1 - s0) / (d1 - d0)).floor() as u32)
    };
    let mut out = dst.to_vec();
    for y in 0..H {
        for x in 0..W {
            if let (Some(sx), Some(sy)) = (from(x, 0), from(y, 1)) {
                let o = &mut out[(y * W + x) as usize];
                *o = (*o & !bits) | (src[(sy * W + sx) as usize] & bits);
            }
        }
    }
    out
}

/// The depth went through f32 and back: a 24-bit value survives that.
fn assert_words(got: &[u32], want: &[u32], what: &str) {
    if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
        panic!("{what}: pixel ({}, {}) is {:08x}, want {:08x}", i as u32 % W, i as u32 / W, got[i], want[i]);
    }
}

const WHOLE: [GLint; 4] = [0, 0, W as GLint, H as GLint];

/// Depth, stencil and both, from the window into a depth-stencil texture of
/// its size and from the texture into the window: the pixels GL's rows say,
/// whichever way up the window is stored, the other plane kept.
#[test]
fn blits_between_the_window_and_a_depth_texture_move_the_values() {
    const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
    const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;
    let part = [8, 4, 40, 36];
    for what in KINDS {
        on_gc7000(&OSAL, true, |rig| {
            let s = surface(rig, what, false, W, H);
            let y_up = context::current().expect("a current context").default_y_up;
            assert_eq!(y_up, what != TOP_DOWN);
            let (mut tex, mut fb) = (0, 0);
            // SAFETY: plain GL calls.
            unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH24_STENCIL8, W as GLsizei, H as GLsizei);
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            }
            let gpu = {
                let c = context::current().expect("a current context");
                let slot = names::slot_of(c, NameKind::Texture, tex).expect("a texture");
                c.texture_object(slot).expect("a texture object").mem.gpu
            };
            let (pw, pt) = (pattern(W, H, 3), pattern(W, H, 4));
            for mask in [DEPTH, STENCIL, DEPTH | STENCIL] {
                for (from, to) in [(WHOLE, WHOLE), (part, [0, 0, 64, 16]), (part, [50, 36, 18, 4]), (part, part)] {
                    let what = format!("{what:?}, mask 0x{mask:x}, {from:?} -> {to:?}");
                    s.put(&pw);
                    put_texture(gpu, &pt);
                    blit(0, fb, from, to, mask);
                    assert_words(&texture_words(gpu), &model(&pw, &pt, from, to, mask), &format!("{what}: out"));
                    assert_words(&s.words(), &pw, &format!("{what}: the window is only read"));
                    put_texture(gpu, &pt);
                    blit(fb, 0, from, to, mask);
                    assert_words(&s.words(), &model(&pt, &pw, from, to, mask), &format!("{what}: in"));
                    assert_words(&texture_words(gpu), &pt, &format!("{what}: the texture is only read"));
                }
            }
            assert!(!cached(), "{what:?}: ds_cache holds no surface of the window");
        });
    }
}

/// The D24S8 words of the texture's level at `gpu`, GL's rows.
fn texture_words(gpu: u64) -> Vec<u32> {
    let mut out = vec![0u8; (W * H * 4) as usize];
    with_platform(|p| {
        let a = p.allocs.get(&gpu).expect("live storage");
        // SAFETY: the allocation's bytes.
        let b = unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u8, a.len() * 8) };
        owned::read_rect(&layout(W, H), b, 0, 0, 0, 0, W, H, &mut out, W as usize * 4);
    });
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

fn put_texture(gpu: u64, px: &[u32]) {
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    with_platform(|p| {
        let a = p.allocs.get_mut(&gpu).expect("live storage");
        // SAFETY: the allocation's bytes, exclusively borrowed.
        let b = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) };
        owned::write_rect(&layout(W, H), b, 0, 0, 0, 0, W, H, &src, W as usize * 4);
    });
}

/// With owned storage off the surface holds no depth: `ds_cache` keeps the
/// window's plane, as before.
#[test]
fn with_owned_storage_off_ds_cache_holds_the_plane() {
    for what in KINDS {
        on_gc7000(&OSAL, false, |rig| {
            let s = surface(rig, what, false, W, H);
            assert_eq!(s.depth, None, "{what:?}: no storage");
            // SAFETY: plain GL calls; QUAD is a static.
            unsafe {
                glEnable(GL_DEPTH_TEST);
                glUseProgram(program(FS));
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                glFinish();
                glDisable(GL_DEPTH_TEST);
            }
            assert_eq!(err(), GL_NO_ERROR);
            assert!(cached(), "{what:?}: ds_cache's surface");
        });
    }
}
