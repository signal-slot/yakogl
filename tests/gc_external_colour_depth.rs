// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL: a linear EGLImage colour target beside an owned depth or
//! stencil image is drawn through a tiled render resource and resolved
//! (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! PE_LOGIC_OP SINGLE_BUFFER is the pixel engine's one layout switch for
//! the colour and the depth surface of a draw. Under 1, the value of linear
//! colour rows, the engine writes the depth in rows too, whatever
//! PE_DEPTH_CONFIG says (measured on the Armadillo-X2,
//! `owned::window_depth_offset`), while a depth texture or renderbuffer is
//! described, sampled, blitted and read by the CPU super-tiled. Mesa's
//! etnaviv draws a linear colour buffer through a render-compatible tiled
//! resource and copies it back (etnaviv_resource.c
//! `etna_resource_get_render_compatible`, etnaviv_state.c
//! `etna_update_render_surface`). From the streams submitted:
//!
//! - an EGLImage of a native buffer as a texture and as a renderbuffer, each
//!   beside a depth texture and a depth renderbuffer: SINGLE_BUFFER 2,
//!   SUPER_TILED depth, and a colour address that is not the image's;
//! - the stream ends with the resolve engine's copy of that resource into
//!   the image's own address at its own pitch, and so does the part of a
//!   stream before a draw into another target;
//! - a draw that does not open with a whole clear comes after a copy of the
//!   image's rows into the resource; one that does has none;
//! - an image whose size the resolve engine cannot copy (a width that is
//!   not a multiple of 16, a height not of 4) is
//!   GL_FRAMEBUFFER_UNSUPPORTED, and a draw into it is refused;
//! - an EGLImage without depth or stencil keeps SINGLE_BUFFER 1 and its own
//!   address, with no copy.
//!
//! What the engines do with the words is a board's to show (gl_test's case
//! of depth beside an EGLImage).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_external_colour_depth
//! ```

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
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// The GPU address each physical address was mapped at (`p_map_phys`).
    mapped: BTreeMap<u64, u64>,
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
        with_platform(|p| {
            if let Some(m) = p.allocs.remove(&gpu) {
                core::mem::forget(m);
            }
            p.mapped.insert(phys, gpu);
        });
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

/* ---- what a stream holds -------------------------------------------------- */

/// A draw command or a resolve-engine kick of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    Draw {
        /// PE_LOGIC_OP's SINGLE_BUFFER field.
        single_buffer: u32,
        /// PE_DEPTH_CONFIG has SUPER_TILED.
        super_tiled: bool,
        /// PE_PIPE_COLOR_ADDR(0) and PE_COLOR_STRIDE.
        colour: u32,
        stride: u32,
    },
    /// A copy of the resolve engine (RS_CLEAR_CONTROL 0; a fill is left out).
    Copy { config: u32, src: u32, src_stride: u32, dst: u32, dst_stride: u32, window: u32 },
}

/// The draws and copies of the streams submitted since `kicks0`, in order.
fn events_since(kicks0: usize) -> Vec<Ev> {
    let mut reg: BTreeMap<u32, u32> = BTreeMap::new();
    let mut out = Vec::new();
    with_platform(|p| {
        for words in &p.kicks[kicks0..] {
            let mut i = 0usize;
            while i < words.len() {
                let w = words[i];
                i += match w & 0xf800_0000 {
                    GC_OP_LOAD_STATE => {
                        let count = ((w >> 16) & 0x3ff) as usize;
                        for (k, v) in words[i + 1..].iter().take(count).enumerate() {
                            let r = (w & 0xffff) * 4 + 4 * k as u32;
                            reg.insert(r, *v);
                            if r == GC_RS_KICKER && reg.get(&GC_RS_CLEAR_CONTROL) == Some(&0) {
                                out.push(Ev::Copy {
                                    config: reg[&GC_RS_CONFIG],
                                    src: reg[&rs_pipe_source_addr(0)],
                                    src_stride: reg[&GC_RS_SOURCE_STRIDE],
                                    dst: reg[&rs_pipe_dest_addr(0)],
                                    dst_stride: reg[&GC_RS_DEST_STRIDE],
                                    window: reg[&GC_RS_WINDOW_SIZE],
                                });
                            }
                        }
                        1 + count
                    }
                    GC_OP_DRAW_INSTANCED => {
                        out.push(Ev::Draw {
                            single_buffer: (reg[&GC_PE_LOGIC_OP] >> 8) & 3,
                            super_tiled: reg[&GC_PE_DEPTH_CONFIG] & GC_PE_DEPTH_SUPER_TILED != 0,
                            colour: reg[&pe_pipe_color_addr(0)],
                            stride: reg[&GC_PE_COLOR_STRIDE],
                        });
                        4
                    }
                    GC_OP_STALL => 2,
                    _ => 1,
                };
                /* commands start on a 64-bit boundary */
                i = i.next_multiple_of(2);
            }
        }
    });
    out
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

/// The window's side, and the viewport of every draw.
const SIDE: u32 = 128;
/// The image: a size the resolve engine copies as it is.
const W: u32 = 64;
const H: u32 = 32;

/// Run `case` with the Vivante back end up on the stand-in OSAL, an ES 3
/// context and a linear RGBA8888 window current in it, and the program and
/// the depth test of every draw set.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let dpy = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        dpy
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window(dpy);
        let prog = program(FS);
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
            glEnable(GL_DEPTH_TEST);
            glUseProgram(prog);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        }
        case();
    }));
    // SAFETY: a live display.
    unsafe {
        eglTerminate(dpy);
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

/// A single-sampled window with a depth buffer, current in a new context.
fn window(dpy: EGLDisplay) {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value; EGL_NONE-terminated
    // lists; a native window description, read during the call.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        let get = |c, a| {
            let mut v = 0;
            assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
            v
        };
        let cfg = all[..n as usize]
            .iter()
            .copied()
            .find(|&c| get(c, EGL_SAMPLES) <= 1 && get(c, EGL_RED_SIZE) == 8 && get(c, EGL_DEPTH_SIZE) == 24)
            .expect("a config");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let mut win = GlesNativeWindow {
            phys: 0x8000_0000,
            width: SIDE,
            height: SIDE,
            stride_bytes: SIDE * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888,
        };
        let s = eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null());
        assert!(!s.is_null(), "a window: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1, "0x{:x}", eglGetError());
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

/* ---- the images ----------------------------------------------------------- */

/// An EGLImage of an application's `w` x `h` buffer of RGBA8888 rows at
/// physical address `phys`, and the GPU address of those rows.
fn native_image(phys: u64, w: u32, h: u32) -> (EGLImage, u32) {
    let pitch = w.next_multiple_of(2);
    let mut native =
        GlesNativeWindow { phys, width: w, height: h, stride_bytes: pitch * 4, format: GLES_NATIVE_FORMAT_RGBA8888 };
    // SAFETY: a live display; a native buffer's description, read during the call.
    let img = unsafe {
        let dpy = eglGetCurrentDisplay();
        eglCreateImageKHR(
            dpy,
            core::ptr::null_mut(),
            EGL_NATIVE_PIXMAP_KHR as EGLenum,
            (&raw mut native).cast(),
            core::ptr::null(),
        )
    };
    assert!(!img.is_null(), "eglCreateImageKHR: 0x{:x}", unsafe { eglGetError() });
    let rows = with_platform(|p| p.mapped[&phys]);
    (img, u32::try_from(rows).expect("a 32-bit address"))
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Texture,
    Renderbuffer,
}

const KINDS: [Kind; 2] = [Kind::Texture, Kind::Renderbuffer];

/// A framebuffer whose colour attachment is `img` as a texture or as a
/// renderbuffer, with a depth texture, a depth renderbuffer or no depth
/// (`depth` None) of `w` x `h`. It stays bound; its status is the answer.
fn framebuffer(img: EGLImage, colour: Kind, depth: Option<Kind>, w: u32, h: u32) -> (GLuint, GLenum) {
    let (mut fb, mut name) = (0, 0);
    let (w, h) = (w as GLsizei, h as GLsizei);
    // SAFETY: plain GL calls; a live image; no pixels.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match colour {
            Kind::Texture => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
            }
            Kind::Renderbuffer => {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, name);
            }
        }
        match depth {
            Some(Kind::Texture) => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT24, w, h);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, name, 0);
            }
            Some(Kind::Renderbuffer) => {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, w, h);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, name);
            }
            None => {}
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{colour:?} with depth {depth:?}");
        (fb, glCheckFramebufferStatus(GL_FRAMEBUFFER))
    }
}

/// A complete framebuffer of an image of `W` x `H` ([`framebuffer`]) and the
/// address of the image's rows.
fn complete(phys: u64, colour: Kind, depth: Option<Kind>) -> (GLuint, u32) {
    let (img, rows) = native_image(phys, W, H);
    let (fb, status) = framebuffer(img, colour, depth, W, H);
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{colour:?} with depth {depth:?}");
    (fb, rows)
}

/// Draw the quad into framebuffer `fb`.
fn draw(fb: GLuint) {
    // SAFETY: plain GL calls; the array set in `on_gc7000`.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

/// Clear the whole of framebuffer `fb`, colour and depth, then draw the quad.
fn clear_and_draw(fb: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    draw(fb);
}

/// What `f` records, submitted as one stream.
fn recorded(f: impl FnOnce()) -> Vec<Ev> {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        let refused = gc_refused_draws();
        let kicks0 = kicks();
        f();
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(gc_refused_draws(), refused, "refused");
        assert_eq!(kicks(), kicks0 + 1, "one stream");
        events_since(kicks0)
    }
}

/// RS_CONFIG of a copy of 32-bit pixels as they are, and the words of a
/// `W` x `H` level: the rows' stride, the tiles' (given times four) and the
/// window.
const A8: u32 = GC_RS_FORMAT_A8R8G8B8 | GC_RS_FORMAT_A8R8G8B8 << 8;
const ROWS_STRIDE: u32 = W * 4;
const TILES_STRIDE: u32 = (W * 4) << 2;
const WINDOW: u32 = H << 16 | W;

/// The draws of `ev` through a render resource, checked: SINGLE_BUFFER 2,
/// SUPER_TILED depth, one colour address that is not `rows`, at a row of
/// `W` pixels. Returns the resource's address.
fn resource_of(ev: &[Ev], rows: u32, what: &str) -> u32 {
    let mut resource = None;
    for e in ev {
        let Ev::Draw { single_buffer, super_tiled, colour, stride } = *e else { continue };
        assert_eq!((single_buffer, super_tiled), (2, true), "{what}: SINGLE_BUFFER 2 and SUPER_TILED depth: {ev:x?}");
        assert_ne!(colour, rows, "{what}: drawn in the image's rows");
        assert_ne!(colour, 0, "{what}");
        assert_eq!(colour % 64, 0, "{what}: a tiled level starts on 64 bytes");
        assert_eq!(stride, ROWS_STRIDE, "{what}: PE_COLOR_STRIDE");
        assert_eq!(*resource.get_or_insert(colour), colour, "{what}: one resource");
    }
    resource.unwrap_or_else(|| panic!("{what}: no draw in {ev:x?}"))
}

/// The copy of resource `r` into the image's rows, and of the rows into it.
fn resolve(r: u32, rows: u32) -> Ev {
    let config = A8 | GC_RS_SOURCE_TILED;
    Ev::Copy { config, src: r, src_stride: TILES_STRIDE, dst: rows, dst_stride: ROWS_STRIDE, window: WINDOW }
}

fn copy_in(r: u32, rows: u32) -> Ev {
    let config = A8 | GC_RS_DEST_TILED;
    Ev::Copy { config, src: rows, src_stride: ROWS_STRIDE, dst: r, dst_stride: TILES_STRIDE, window: WINDOW }
}

fn is_draw(e: &Ev) -> bool {
    matches!(e, Ev::Draw { .. })
}

/* ---- the cases ------------------------------------------------------------ */

/// (a) and (b): every pairing is drawn in a tiled resource under
/// SINGLE_BUFFER 2 with SUPER_TILED depth, and the stream ends with the
/// resolve into the image's own rows at their own pitch.
#[test]
fn an_image_with_depth_is_drawn_in_a_tiled_resource_and_resolved() {
    on_gc7000(|| {
        let mut phys = 0x9000_0000;
        for colour in KINDS {
            for depth in KINDS {
                let what = format!("{colour:?} with a depth {depth:?}");
                phys += 0x10_0000;
                let (fb, rows) = complete(phys, colour, Some(depth));
                let ev = recorded(|| clear_and_draw(fb));
                let r = resource_of(&ev, rows, &what);
                assert_eq!(ev.last(), Some(&resolve(r, rows)), "{what}: the stream ends with the resolve: {ev:x?}");
                let copies = ev.iter().filter(|e| !is_draw(e)).count();
                assert_eq!(copies, 1, "{what}: a whole clear needs no copy in: {ev:x?}");
            }
        }
    });
}

/// (c): a draw that does not clear the whole resource starts from the
/// image's rows; the draws after it in the stream do not copy again.
#[test]
fn a_draw_without_a_clear_starts_with_a_copy_in() {
    on_gc7000(|| {
        for (i, colour) in KINDS.into_iter().enumerate() {
            let (fb, rows) = complete(0x9800_0000 + 0x10_0000 * i as u64, colour, Some(Kind::Renderbuffer));
            let ev = recorded(|| {
                draw(fb);
                draw(fb);
            });
            let r = resource_of(&ev, rows, "no clear");
            assert_eq!(ev.first(), Some(&copy_in(r, rows)), "{colour:?}: the rows first: {ev:x?}");
            assert_eq!(ev.last(), Some(&resolve(r, rows)), "{colour:?}: {ev:x?}");
            assert_eq!(ev.len(), 4, "{colour:?}: one copy in, two draws, one resolve: {ev:x?}");
            /* a scissored clear leaves pixels the draw keeps */
            let ev = recorded(|| {
                // SAFETY: plain GL calls.
                unsafe {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(0, 0, 8, 8);
                    glClear(GL_COLOR_BUFFER_BIT);
                    glDisable(GL_SCISSOR_TEST);
                }
                draw(fb);
            });
            assert_eq!(ev.first(), Some(&copy_in(r, rows)), "{colour:?}: a scissored clear: {ev:x?}");
            assert_eq!(ev.last(), Some(&resolve(r, rows)), "{colour:?}: a scissored clear: {ev:x?}");
        }
    });
}

/// (b) at a target change: the rows are current before a draw into another
/// target, which may sample them, and a draw that comes back copies them in
/// again.
#[test]
fn the_resource_is_resolved_before_a_draw_into_another_target() {
    on_gc7000(|| {
        let (fb, rows) = complete(0xa000_0000, Kind::Texture, Some(Kind::Texture));
        let ev = recorded(|| {
            clear_and_draw(fb);
            draw(0);
            draw(fb);
        });
        let window = |e: &Ev| matches!(e, Ev::Draw { single_buffer: 1, super_tiled: false, .. });
        let at = ev.iter().position(window).unwrap_or_else(|| panic!("no window draw in {ev:x?}"));
        let r = resource_of(&ev[..at], rows, "before the window");
        assert_eq!(ev[at - 1], resolve(r, rows), "resolved before the window's draw: {ev:x?}");
        assert_eq!(ev[at + 1], copy_in(r, rows), "copied in again after it: {ev:x?}");
        assert_eq!(resource_of(&ev[at + 1..], rows, "after the window"), r, "the image's one resource");
        assert_eq!(ev.last(), Some(&resolve(r, rows)), "{ev:x?}");
        assert_eq!(ev.len(), at + 4, "{ev:x?}");
    });
}

/// (d): the resolve engine copies windows of 16 x 4 pixels and the image's
/// rows have no padding, so an image of another size beside depth is
/// GL_FRAMEBUFFER_UNSUPPORTED and a draw into it is refused by that name.
#[test]
fn an_image_of_a_size_the_resolve_engine_cannot_copy_is_unsupported() {
    on_gc7000(|| {
        for (i, (w, h)) in [(60, 32), (64, 30), (50, 50)].into_iter().enumerate() {
            for colour in KINDS {
                let (img, _) = native_image(0xa800_0000 + 0x10_0000 * i as u64, w, h);
                let (fb, status) = framebuffer(img, colour, Some(Kind::Renderbuffer), w, h);
                assert_eq!(status, GL_FRAMEBUFFER_UNSUPPORTED, "{colour:?} {w}x{h} with depth");
                let kicks0 = kicks();
                draw(fb);
                // SAFETY: plain GL calls.
                unsafe {
                    assert_eq!(glGetError(), GL_INVALID_FRAMEBUFFER_OPERATION, "{colour:?} {w}x{h}");
                    glFinish();
                }
                assert!(!events_since(kicks0).iter().any(is_draw), "{colour:?} {w}x{h}: nothing drawn");
                /* without depth the same image is drawn in its rows */
                let (_, status) = framebuffer(img, colour, None, w, h);
                assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{colour:?} {w}x{h} without depth");
            }
        }
    });
}

/// (e): an EGLImage with no depth or stencil image keeps its rows as the
/// target, SINGLE_BUFFER 1, and no copy.
#[test]
fn an_image_without_depth_keeps_single_buffer_1_and_its_own_address() {
    on_gc7000(|| {
        for (i, colour) in KINDS.into_iter().enumerate() {
            let (fb, rows) = complete(0xb000_0000 + 0x10_0000 * i as u64, colour, None);
            let ev = recorded(|| {
                clear_and_draw(fb);
                draw(fb);
            });
            assert!(ev.iter().any(is_draw), "{colour:?}: {ev:x?}");
            for e in &ev {
                let Ev::Draw { single_buffer, super_tiled, colour: addr, .. } = *e else {
                    panic!("{colour:?}: a copy without depth: {ev:x?}")
                };
                assert_eq!((single_buffer, super_tiled, addr), (1, false, rows), "{colour:?}: {ev:x?}");
            }
        }
    });
}
