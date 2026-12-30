// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; measured on the Armadillo-X2, which stands in for the
//! Verdin): a depth or stencil blit into the window lands where the window's
//! draws test it (issue #24, plan #623 item ds-blit-dest).
//!
//! The depth and stencil of an EGL window or pbuffer are storage the surface
//! holds, sized as a depth renderbuffer's SUPER_TILED D24S8 level
//! (`tests/gc_owned_window_depth.rs`). The pixel engine does not lay it out
//! super-tiled, though: it has one switch for the colour and the depth
//! surface of a draw (`PE_LOGIC_OP` SINGLE_BUFFER; Mesa's etnaviv_state.c
//! says "There is only one switch for this, not a separate one per color
//! buffer / depth buffer"), a window's colour is linear, which is
//! SINGLE_BUFFER(1), and under it the depth surface is row-linear whatever
//! `PE_DEPTH_CONFIG` says.
//!
//! Measured on the Armadillo-X2 with dEQP-GLES3
//! fbo.invalidate.whole.unbind_blit_depth_stencil (a quad with the depth
//! test at ALWAYS in a 128x128 viewport of the 256x256 window, drawn with
//! SINGLE_BUFFER(1) and `PE_DEPTH_CONFIG` SUPER_TILED): the quad's depth was
//! in exactly the viewport's 16384 words of the storage read row-linear at
//! its pitch and in none outside; read super-tiled, in 7168 of them and in
//! 9216 outside. glBlitFramebuffer wrote the storage super-tiled, so the
//! draw after a blit tested other pixels' depth and stencil:
//! fbo.invalidate.{sub,whole}.unbind_blit_{color,depth,stencil} and their
//! `_msaa_` forms failed with "Image comparison failed".
//!
//! This file checks, for a window stored top row first, one stored bottom
//! row first and a pbuffer:
//!
//! - a depth, a stencil and a depth-and-stencil blit from a D24S8
//!   renderbuffer into the window put each pixel's word on its row of the
//!   window's storage, the other plane and the pixels outside kept, and a
//!   blit out of the window reads them from there;
//! - the window's draw names that storage row-linear (no SUPER_TILED in
//!   `PE_DEPTH_CONFIG`) beside SINGLE_BUFFER(1), while a draw into a
//!   framebuffer object keeps the pair measured super-tiled: SINGLE_BUFFER(2)
//!   with SUPER_TILED.
//!
//! The offsets are written out here (`row * pitch + 4 * x`), not taken from
//! the library. The stand-in GPU executes nothing.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ds_blit_dest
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
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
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

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// The display and a context (ES 3) of a case.
struct Rig {
    dpy: EGLDisplay,
    ctx: EGLContext,
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, an
/// initialised EGL and a context.
fn on_gc7000(case: impl FnOnce(&Rig)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let rig = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, config(dpy), core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        Rig { dpy, ctx }
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig)));
    // SAFETY: a live display.
    unsafe {
        eglTerminate(rig.dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// The single-sampled RGBA8888 config with a D24S8.
fn config(dpy: EGLDisplay) -> EGLConfig {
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
                get(EGL_SAMPLES) <= 1 && get(EGL_RED_SIZE) == 8 && get(EGL_DEPTH_SIZE) == 24
            })
            .expect("a config")
    }
}

/* ---- the window and the renderbuffer ------------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// A window; `bottom_up`: its display scans the bottom row first.
    Window {
        bottom_up: bool,
    },
    Pbuffer,
}

const KINDS: [What; 3] = [What::Window { bottom_up: false }, What::Window { bottom_up: true }, What::Pbuffer];

/// Wider than one super-tile and no multiple of it: a super-tiled word and a
/// row-linear one are at different bytes for most pixels.
const W: u32 = 70;
const H: u32 = 37;
/// The row pitch of the window's depth storage: the width padded to 64
/// pixels, 4 bytes each.
const PITCH: usize = 128 * 4;

/// The level a D24S8 renderbuffer of the window's size is laid out as, and
/// the window's depth storage is sized by.
fn layout() -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, W, H, 1, 1).expect("an owned depth layout")
}

/// A new surface, current in the rig's context; the storage of its depth
/// and stencil (of the allocations its creation made, the one of the
/// layout's bytes that is not a pbuffer's colour).
fn surface(rig: &Rig, what: What) -> u64 {
    let before = live();
    let cfg = config(rig.dpy);
    let egl = match what {
        What::Window { bottom_up } => {
            let mut win = GlesNativeWindow {
                phys: 0x8000_0000,
                width: W,
                height: H,
                stride_bytes: W * 4,
                format: GLES_NATIVE_FORMAT_RGBA8888 | if bottom_up { GLES_NATIVE_WINDOW_BOTTOM_UP } else { 0 },
            };
            // SAFETY: a native window description, read during the call.
            unsafe { eglCreateWindowSurface(rig.dpy, cfg, &mut win, core::ptr::null()) }
        }
        What::Pbuffer => {
            let list = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
            // SAFETY: an EGL_NONE-terminated list.
            unsafe { eglCreatePbufferSurface(rig.dpy, cfg, list.as_ptr()) }
        }
    };
    // SAFETY: plain EGL and GL calls.
    unsafe {
        assert!(!egl.is_null(), "{what:?}: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(rig.dpy, egl, egl, rig.ctx), 1, "{what:?}: 0x{:x}", eglGetError());
        glViewport(0, 0, W as GLsizei, H as GLsizei);
    }
    let colour = context::current().expect("a current context").default_surface.gpu;
    let bytes = (layout().bytes as usize).div_ceil(8) * 8;
    let made: Vec<u64> = live()
        .into_iter()
        .filter(|a| !before.contains(a) && *a != colour && with_platform(|p| p.allocs[a].len() * 8) == bytes)
        .collect();
    assert_eq!(made.len(), 1, "{what:?}: one depth storage, not {made:x?}");
    assert_eq!(layout().level[0].pitch as usize, PITCH);
    made[0]
}

fn bytes_of<R>(gpu: u64, f: impl FnOnce(&mut [u8]) -> R) -> R {
    with_platform(|p| {
        let a = p.allocs.get_mut(&gpu).expect("live storage");
        // SAFETY: the allocation's bytes, exclusively borrowed.
        f(unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) })
    })
}

/// The memory row of the current window that holds GL's row `y`: the same
/// row for one stored y-up, counted from the last for a window scanned out
/// top row first.
fn row(y: u32) -> usize {
    if context::current().expect("a current context").default_y_up {
        y as usize
    } else {
        (H - 1 - y) as usize
    }
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the window's
/// depth storage at `gpu`, GL's rows, read where the pixel engine keeps
/// them: pixel (x, y) at `row * PITCH + 4 * x`.
fn window_words(gpu: u64) -> Vec<u32> {
    bytes_of(gpu, |b| {
        (0..W * H)
            .map(|i| {
                let at = row(i / W) * PITCH + 4 * (i % W) as usize;
                u32::from_le_bytes(b[at..at + 4].try_into().expect("a word"))
            })
            .collect()
    })
}

/// Put `px` (GL's rows) into the window's depth storage as the pixel engine
/// would have.
fn put_window(gpu: u64, px: &[u32]) {
    bytes_of(gpu, |b| {
        for (i, v) in (0..W * H).zip(px) {
            let at = row(i / W) * PITCH + 4 * (i % W) as usize;
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
    });
}

/// A framebuffer object with a D24S8 renderbuffer of the window's size, and
/// the renderbuffer's storage.
fn depth_stencil_fbo() -> (GLuint, u64) {
    let (mut rb, mut fb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W as GLsizei, H as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, NameKind::Renderbuffer, rb).expect("a renderbuffer name");
    let m = c.renderbuffer_object(slot).expect("a renderbuffer").mem;
    assert!(m.gpu != 0 && m.size >= layout().bytes as usize, "the renderbuffer has owned storage");
    (fb, m.gpu)
}

/// The words of the renderbuffer's storage at `gpu`, GL's rows: super-tiled,
/// as the pixel engine keeps a framebuffer object's depth.
fn renderbuffer_words(gpu: u64) -> Vec<u32> {
    let mut out = vec![0u8; (W * H * 4) as usize];
    bytes_of(gpu, |b| owned::read_rect(&layout(), b, 0, 0, 0, 0, W, H, &mut out, W as usize * 4));
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

fn put_renderbuffer(gpu: u64, px: &[u32]) {
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    bytes_of(gpu, |b| owned::write_rect(&layout(), b, 0, 0, 0, 0, W, H, &src, W as usize * 4));
}

/// A picture with another word at every pixel.
fn pattern(seed: u32) -> Vec<u32> {
    (0..W * H).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// A blit of the `size` pixels at `from` onto those at `to`, not scaled.
fn blit(read: GLuint, draw: GLuint, from: [GLint; 2], to: [GLint; 2], size: [GLint; 2], mask: GLbitfield) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
        glBlitFramebuffer(
            from[0],
            from[1],
            from[0] + size[0],
            from[1] + size[1],
            to[0],
            to[1],
            to[0] + size[0],
            to[1] + size[1],
            mask,
            GL_NEAREST,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "glBlitFramebuffer {from:?} -> {to:?}, {size:?}, mask 0x{mask:x}");
}

/// What `dst` holds after that blit from `src`: the source pixel in the
/// bits `mask` names, everything else as it was.
fn model(src: &[u32], dst: &[u32], from: [GLint; 2], to: [GLint; 2], size: [GLint; 2], mask: GLbitfield) -> Vec<u32> {
    let bits = if mask & GL_DEPTH_BUFFER_BIT != 0 { 0xffff_ff00 } else { 0 }
        | if mask & GL_STENCIL_BUFFER_BIT != 0 { 0xff } else { 0 };
    let mut out = dst.to_vec();
    for j in 0..size[1] {
        for i in 0..size[0] {
            let s = src[((from[1] + j) * W as GLint + from[0] + i) as usize];
            let o = &mut out[((to[1] + j) * W as GLint + to[0] + i) as usize];
            *o = (*o & !bits) | (s & bits);
        }
    }
    out
}

fn assert_words(got: &[u32], want: &[u32], what: &str) {
    if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
        panic!("{what}: pixel ({}, {}) is {:08x}, want {:08x}", i as u32 % W, i as u32 / W, got[i], want[i]);
    }
}

/* ---- the cases ----------------------------------------------------------- */

/// Depth, stencil and both, from a D24S8 renderbuffer into the window and
/// back: whole, and the shape of dEQP's unbind_blit cases (a rectangle at
/// the source's origin onto one inside the window, across a super-tile's
/// edge). Each word is on its pixel's row of the window's storage.
#[test]
fn a_blit_into_the_window_puts_each_word_on_its_row() {
    const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
    const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;
    let whole = ([0, 0], [0, 0], [W as GLint, H as GLint]);
    let inside = ([0, 0], [59, 9], [9, 25]);
    let part = ([3, 2], [5, 11], [62, 20]);
    for what in KINDS {
        on_gc7000(|rig| {
            let window = surface(rig, what);
            let (fb, rb) = depth_stencil_fbo();
            let (pw, pr) = (pattern(3), pattern(4));
            for mask in [DEPTH, STENCIL, DEPTH | STENCIL] {
                for (from, to, size) in [whole, inside, part] {
                    let what = format!("{what:?}, mask 0x{mask:x}, {from:?} -> {to:?}, {size:?}");
                    put_window(window, &pw);
                    put_renderbuffer(rb, &pr);
                    blit(fb, 0, from, to, size, mask);
                    assert_words(&window_words(window), &model(&pr, &pw, from, to, size, mask), &format!("{what}: in"));
                    assert_words(&renderbuffer_words(rb), &pr, &format!("{what}: the renderbuffer is only read"));
                    put_window(window, &pw);
                    blit(0, fb, from, to, size, mask);
                    let want = model(&pw, &pr, from, to, size, mask);
                    assert_words(&renderbuffer_words(rb), &want, &format!("{what}: out"));
                    assert_words(&window_words(window), &pw, &format!("{what}: the window is only read"));
                }
            }
        });
    }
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
const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.0, 0.0, 1.0, 1.0); }\n";

fn program() -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// The registers of a quad drawn into the bound framebuffer with the depth
/// test and the stencil test on, as dEQP's unbind_blit cases draw after
/// their blit.
fn tested_quad(prog: GLuint, what: &str) -> Vec<(u32, u32)> {
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    let kicks0 = kicks();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, 1, 0xff);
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
    writes_since(kicks0)
}

/// `PE_LOGIC_OP`'s SINGLE_BUFFER field.
fn single_buffer(w: &[(u32, u32)]) -> u32 {
    (last(w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP") >> 8) & 3
}

/// The draw after a blit into the window tests the storage the blit wrote,
/// in the layout the blit wrote it: row-linear at the storage's pitch, said
/// so (no SUPER_TILED) beside SINGLE_BUFFER(1), the pair the board ran
/// row-linear. A framebuffer object's draw keeps SINGLE_BUFFER(2) with
/// SUPER_TILED, the pair it ran super-tiled.
#[test]
fn the_window_s_draw_tests_the_rows_the_blit_wrote() {
    for what in KINDS {
        on_gc7000(|rig| {
            let window = surface(rig, what);
            let (fb, rb) = depth_stencil_fbo();
            let prog = program();
            put_renderbuffer(rb, &pattern(5));
            blit(fb, 0, [0, 0], [0, 0], [W as GLint, H as GLint], GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            assert_words(&window_words(window), &pattern(5), &format!("{what:?}: the blit"));

            // SAFETY: a plain GL call.
            unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
            let w = tested_quad(prog, &format!("{what:?}: the window"));
            for pipe in 0..2 {
                assert_eq!(last(&w, pe_pipe_depth_addr(pipe)).map(u64::from), Some(window), "{what:?}: the storage");
            }
            assert_eq!(last(&w, GC_PE_DEPTH_STRIDE), Some(PITCH as u32), "{what:?}: PE_DEPTH_STRIDE");
            let config = last(&w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
            assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what:?}: D24S8");
            assert_eq!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what:?}: the window's depth is row-linear");
            assert_eq!(single_buffer(&w), 1, "{what:?}: the window's linear colour");
            let tiled = GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW;
            assert_eq!(last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT") & tiled, 0, "{what:?}: linear colour");

            /* a framebuffer object: an owned colour renderbuffer beside the
             * depth renderbuffer */
            let mut colour = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glGenRenderbuffers(1, &mut colour);
                glBindRenderbuffer(GL_RENDERBUFFER, colour);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W as GLsizei, H as GLsizei);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            }
            let w = tested_quad(prog, &format!("{what:?}: the framebuffer object"));
            assert_eq!(last(&w, pe_pipe_depth_addr(0)).map(u64::from), Some(rb), "{what:?}: the renderbuffer");
            let config = last(&w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
            assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what:?}: a framebuffer object's depth is super-tiled");
            assert_eq!(single_buffer(&w), 2, "{what:?}: beside a TILED colour");
        });
    }
}
