// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): a 4x
//! framebuffer object with only a depth and/or stencil image is drawn 4x
//! (issues #24 and #1204, plan #583 item ms-depth-only).
//!
//! ES 3.0 requires a framebuffer with no colour image, and one whose draw
//! buffers are all GL_NONE, at any sample count. Mesa's etnaviv draws it
//! multisampled beside its dummy colour target: the sample count is the
//! depth surface's where there is no colour buffer (etnaviv_state.c, "MSAA
//! setup", `MAX2(nr_samples_depth, nr_samples_color)`). The back end asked
//! the colour side whether a draw is 4x, found no 4x colour scratch, and
//! refused the draw: its owned depth image holds four samples a pixel and
//! is never drawn single-sampled.
//!
//! Now "this draw is 4x" and "this draw has a 4x colour scratch" are two
//! questions (`backend.rs` `ms_depth_only`). For a framebuffer with no
//! colour attachment, with its draw buffer left as it is and with every draw
//! buffer GL_NONE, in three depth and stencil formats, this file checks from
//! the streams submitted:
//!
//! - a clear and a draw are taken, and run under the multisample state:
//!   GL_MULTI_SAMPLE_CONFIG 4X, PE_LOGIC_OP UNK24 5 and the fragment
//!   stage's extra input, RA_EARLY_DEPTH LATE_DEPTH_MSAA;
//! - the depth surface is the renderbuffer's storage in place at the
//!   samples' pitch (the 2 x 2 layout), SUPER_TILED D24S8, with PE_LOGIC_OP
//!   SINGLE_BUFFER 2;
//! - the colour surface is the dummy one: no components, a stride of 0 and
//!   no SUPER_TILED;
//! - there is no colour resolve: the resolve engine is never kicked, and
//!   the sample store keeps no slot;
//! - a depth or stencil resolve blit into a single-sampled framebuffer gives
//!   each pixel's first sample of what was drawn;
//! - a single-sampled draw after such a draw starts a stream of its own (it
//!   does not write PS_MSAA_CONFIG); two such draws share one.
//!
//! A framebuffer that has a 4x colour renderbuffer attached and every draw
//! buffer GL_NONE is another draw for the back end: the GL core hands it the
//! attachment with a colour mask of 0 (gl/draw.rs `resolve_targets`), so it
//! is drawn 4x with that renderbuffer's own samples as the colour surface
//! (a 4x colour renderbuffer's storage holds its samples,
//! `vivante::ms_colour`; it has no scratch). The last case pins that: 4x,
//! the depth image in place, the colour surface the renderbuffer's storage,
//! no colour component written, no slot in the sample store.
//!
//! The stand-in GPU executes nothing: the tests put the words in the storage
//! themselves as the pixel engine would have, and what the part draws with
//! these words is the X2 run's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_depth_only
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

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
use yakogl::vivante::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::msaa_fbo;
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

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// The display of a case.
struct Rig {
    dpy: EGLDisplay,
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, an
/// initialised EGL, a context and a 64x64 single-sampled pbuffer current
/// (the framebuffer-object cases draw into objects of their own).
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
        let ctx = eglCreateContext(dpy, config(dpy, 1), core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        let list = [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE];
        let pb = eglCreatePbufferSurface(dpy, config(dpy, 1), list.as_ptr());
        assert!(!pb.is_null(), "a pbuffer: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, pb, pb, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());
        Rig { dpy }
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

/// The RGBA8888 config of `samples` samples (1: the single-sampled one).
fn config(dpy: EGLDisplay, samples: EGLint) -> EGLConfig {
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
                get(EGL_SAMPLES).max(1) == samples && get(EGL_RED_SIZE) == 8 && get(EGL_DEPTH_SIZE) == 24
            })
            .expect("a config")
    }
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
const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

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
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/* ---- the framebuffers ----------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
struct Format {
    internal: GLenum,
    point: GLenum,
    depth: bool,
    stencil: bool,
}

const FORMATS: [Format; 3] = [
    Format { internal: GL_DEPTH_COMPONENT24, point: GL_DEPTH_ATTACHMENT, depth: true, stencil: false },
    Format { internal: GL_DEPTH24_STENCIL8, point: GL_DEPTH_STENCIL_ATTACHMENT, depth: true, stencil: true },
    Format { internal: GL_STENCIL_INDEX8, point: GL_STENCIL_ATTACHMENT, depth: false, stencil: true },
];

impl Format {
    fn mask(self) -> GLbitfield {
        let d = if self.depth { GL_DEPTH_BUFFER_BIT } else { 0 };
        d | if self.stencil { GL_STENCIL_BUFFER_BIT } else { 0 }
    }

    /// The bits of a D24S8 word the format's planes are.
    fn bits(self) -> u32 {
        (if self.depth { 0xffff_ff00 } else { 0 }) | if self.stencil { 0xff } else { 0 }
    }
}

/// The framebuffers ES 3.0 requires that draw no colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// No colour attachment, and the draw buffer a new framebuffer has.
    DepthOnly,
    /// No colour attachment, and every draw buffer (and the read buffer)
    /// GL_NONE.
    DrawNone,
    /// A colour renderbuffer of the framebuffer's sample count is attached,
    /// and every draw buffer is GL_NONE.
    ColourNotDrawn,
}

/// The shapes that reach the back end with no colour surface.
const SHAPES: [Shape; 2] = [Shape::DepthOnly, Shape::DrawNone];
const ALL_SHAPES: [Shape; 3] = [Shape::DepthOnly, Shape::DrawNone, Shape::ColourNotDrawn];

/// Wider than one super-tile at 4x, no multiple of one, and not a size the
/// resolve engine takes (a multiple of 16 x 4).
const W: u32 = 70;
const H: u32 = 37;

/// The owned depth layout of a `W` x `H` image stored at `scale` texels a
/// pixel each way: 1, or 2 for a 4x image.
fn layout(scale: u32) -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, W * scale, H * scale, 1, 1).expect("an owned depth layout")
}

fn renderbuffer(name: GLuint) -> &'static context::GlRenderbuffer {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object")
}

fn bytes_of<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    assert!(!m.cpu.is_null() && m.size != 0, "the image has storage");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }
}

/// The D24S8 words of the level in `m`, `W * scale` x `H * scale` texels,
/// untiled row after row: at scale 2 the samples, pixel (x, y)'s at rows 2y
/// and 2y + 1, columns 2x and 2x + 1.
fn words(m: &OsalGpuMem, scale: u32) -> Vec<u32> {
    let (gw, gh) = (W * scale, H * scale);
    let mut out = vec![0u8; (gw * gh * 4) as usize];
    owned::read_rect(&layout(scale), bytes_of(m), 0, 0, 0, 0, gw, gh, &mut out, gw as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Put `px` in the level as the pixel engine would have.
fn put(m: &OsalGpuMem, scale: u32, px: &[u32]) {
    let (gw, gh) = (W * scale, H * scale);
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    owned::write_rect(&layout(scale), bytes_of(m), 0, 0, 0, 0, gw, gh, &src, gw as usize * 4);
}

/// Another word at every texel of `w` x `h`.
fn pattern(w: u32, h: u32, seed: u32) -> Vec<u32> {
    (0..w * h).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

fn new_rb(samples: GLsizei, internal: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, internal, W as GLsizei, H as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorageMultisample {samples} 0x{internal:x}");
    rb
}

/// A framebuffer of `shape`, complete and left bound.
struct Fbo {
    name: GLuint,
    /// The depth/stencil renderbuffer's storage.
    ds: OsalGpuMem,
    /// The colour renderbuffer's storage (`Shape::ColourNotDrawn`).
    colour: Option<OsalGpuMem>,
}

fn fbo(shape: Shape, samples: GLsizei, f: Format) -> Fbo {
    let ds = new_rb(samples, f.internal);
    let colour = (shape == Shape::ColourNotDrawn).then(|| new_rb(samples, GL_RGBA8));
    let mut name = 0;
    // SAFETY: plain GL calls.
    let status = unsafe {
        glGenFramebuffers(1, &mut name);
        glBindFramebuffer(GL_FRAMEBUFFER, name);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, ds);
        if let Some(c) = colour {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, c);
        }
        if shape != Shape::DepthOnly {
            glDrawBuffers(1, [GL_NONE].as_ptr());
            glReadBuffer(GL_NONE);
        }
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{shape:?} 0x{:x}: status 0x{status:x}", f.internal);
    assert_eq!(err(), GL_NO_ERROR, "{shape:?} 0x{:x}", f.internal);
    Fbo { name, ds: renderbuffer(ds).mem, colour: colour.map(|c| renderbuffer(c).mem) }
}

/// The streams `f` makes the back end submit, each one's writes; nothing of
/// it is refused and GL reports no error.
fn taken(what: &str, f: impl FnOnce()) -> Vec<Vec<(u32, u32)>> {
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    let kicks0 = kicks();
    f();
    // SAFETY: as above.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR, "{what}");
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "{what}: nothing is refused");
    with_platform(|p| p.kicks[kicks0..].iter().map(|k| writes(k)).collect())
}

/// The quad with the tests `f` has planes for, ready to draw.
fn set_up(f: Format, prog: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        if f.depth {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
        } else {
            glDisable(GL_DEPTH_TEST);
        }
        if f.stencil {
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 1, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        } else {
            glDisable(GL_STENCIL_TEST);
        }
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
    }
}

fn draw_arrays() {
    // SAFETY: the array `set_up` named.
    unsafe { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4) };
}

/// The PS_INPUT_COUNT a draw of the test's program writes into a target of
/// `samples`: a single-sampled RGBA8 renderbuffer with the same depth image
/// beside it, or a 4x one.
fn input_count_of(samples: GLsizei, f: Format, prog: GLuint) -> u32 {
    let (ds, colour) = (new_rb(samples, f.internal), new_rb(samples, GL_RGBA8));
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, ds);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    set_up(f, prog);
    let w = taken("the reference draw", draw_arrays).concat();
    last(&w, GC_PS_INPUT_COUNT).expect("PS_INPUT_COUNT") & 0xf
}

/// The words of one stream are those of a 4x draw with no colour surface
/// into `fb`'s depth image in place.
fn assert_4x_depth_only(w: &[(u32, u32)], fb: &Fbo, what: &str) {
    /* the multisample state */
    let ms = all(w, GC_GL_MULTI_SAMPLE_CONFIG);
    assert!(!ms.is_empty() && ms.iter().all(|&v| v & 3 == GC_MSAA_SAMPLES_4X), "{what}: MULTI_SAMPLE_CONFIG {ms:x?}");
    let logic = all(w, GC_PE_LOGIC_OP);
    assert!(!logic.is_empty(), "{what}: PE_LOGIC_OP");
    for v in logic {
        assert_eq!((v >> 8) & 3, 2, "{what}: SINGLE_BUFFER of PE_LOGIC_OP {v:08x}");
        assert_eq!((v >> 24) & 7, 5, "{what}: UNK24 of PE_LOGIC_OP {v:08x}");
    }
    let ra = all(w, GC_RA_EARLY_DEPTH);
    assert!(
        !ra.is_empty() && ra.iter().all(|&v| v & RA_EARLY_DEPTH_LATE_DEPTH_MSAA != 0),
        "{what}: LATE_DEPTH_MSAA in RA_EARLY_DEPTH {ra:x?}"
    );
    /* the depth surface: the samples in place */
    let pitch = layout(2).level[0].pitch;
    assert_eq!(pitch, (2 * W).div_ceil(64) * 64 * 4, "the samples' pitch");
    for pipe in 0..2 {
        let at = all(w, pe_pipe_depth_addr(pipe));
        assert!(
            !at.is_empty() && at.iter().all(|&v| u64::from(v) == fb.ds.gpu),
            "{what}: depth address {at:x?}, not 0x{:x}",
            fb.ds.gpu
        );
    }
    let strides = all(w, GC_PE_DEPTH_STRIDE);
    assert!(!strides.is_empty() && strides.iter().all(|&s| s == pitch), "{what}: PE_DEPTH_STRIDE {strides:x?}");
    for v in all(w, GC_PE_DEPTH_CONFIG) {
        assert_ne!(v & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: PE_DEPTH_CONFIG {v:08x} is super-tiled");
        assert_eq!(v & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: PE_DEPTH_CONFIG {v:08x} is D24S8");
    }
    /* the colour surface: the dummy one, never written */
    assert!(all(w, GC_PE_COLOR_STRIDE).iter().all(|&s| s == 0), "{what}: a colour stride of 0");
    for v in all(w, GC_PE_COLOR_FORMAT) {
        assert_eq!(v & pe_color_format_components(0xf), 0, "{what}: PE_COLOR_FORMAT {v:08x} writes no component");
        assert_eq!(
            v & (GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW),
            0,
            "{what}: PE_COLOR_FORMAT {v:08x} names no 4x scratch"
        );
    }
    for pipe in 0..2 {
        let at = all(w, pe_pipe_color_addr(pipe));
        assert!(!at.is_empty(), "{what}: a colour address");
        assert!(at.iter().all(|&v| v != 0 && u64::from(v) != fb.ds.gpu), "{what}: colour address {at:x?}");
    }
    /* no resolve */
    assert!(all(w, GC_RS_KICKER).is_empty(), "{what}: the resolve engine is never kicked");
}

/* ---- the cases ------------------------------------------------------------ */

/// A clear and a draw into each shape, in each format: taken, 4x, the depth
/// image in place, the dummy colour surface, no resolve and no sample slot.
#[test]
fn a_4x_framebuffer_with_no_colour_surface_is_drawn_4x() {
    for shape in SHAPES {
        for f in FORMATS {
            on_gc7000(|_| {
                let what = format!("{shape:?} 0x{:x}", f.internal);
                let prog = program();
                /* what the fragment stage takes beside a colour target */
                let (one, four) = (input_count_of(0, f, prog), input_count_of(4, f, prog));
                assert_eq!(four, one + 1, "{what}: a 4x draw has one more fragment input");

                let fb = fbo(shape, 4, f);
                assert!(fb.ds.size >= layout(2).bytes as usize, "{what}: the storage holds the samples");
                let px = pattern(2 * W, 2 * H, 1);
                put(&fb.ds, 2, &px);
                let slots = msaa_fbo::slots();

                let clear = taken(&format!("{what}, the clear"), || {
                    // SAFETY: plain GL calls.
                    unsafe {
                        glClearDepthf(0.5);
                        glClearStencil(3);
                        glClear(f.mask());
                    }
                });
                assert_eq!(clear.len(), 1, "{what}: the clear is one stream");
                assert_4x_depth_only(&clear[0], &fb, &format!("{what}, the clear"));

                set_up(f, prog);
                let drawn = taken(&what, draw_arrays);
                assert_eq!(drawn.len(), 1, "{what}: the draw is one stream");
                let w = &drawn[0];
                assert_4x_depth_only(w, &fb, &what);
                assert_eq!(last(w, GC_PS_INPUT_COUNT).unwrap() & 0xf, four, "{what}: the 4x fragment input");
                let config = last(w, GC_PE_DEPTH_CONFIG).unwrap();
                assert_eq!(
                    config & GC_PE_DEPTH_WRITE_ENABLE != 0,
                    f.depth,
                    "{what}: depth is written with a depth image"
                );

                assert_eq!(msaa_fbo::slots(), slots, "{what}: no samples of colour are kept");
                /* the stand-in executes nothing, and nothing else wrote the
                 * samples (no CPU clear, no single-sampled surface) */
                assert_eq!(words(&fb.ds, 2), px, "{what}: the samples");
            });
        }
    }
}

/// The resolve blit of the planes a format has, from each 4x shape (the one
/// with a colour renderbuffer that is no draw buffer too) into a
/// single-sampled framebuffer of the same shape: each pixel takes its first
/// sample of what was drawn, the other plane of the destination stays, and
/// the samples are only read.
#[test]
fn a_depth_resolve_blit_gives_the_drawn_depth() {
    for shape in ALL_SHAPES {
        for f in FORMATS {
            on_gc7000(|_| {
                let what = format!("{shape:?} 0x{:x}", f.internal);
                let (src, dst) = (fbo(shape, 4, f), fbo(shape, 0, f));
                /* a draw first: the blit reads an image the pixel engine drew
                 * into, whose words the test puts there in its place */
                // SAFETY: a plain GL call.
                unsafe { glBindFramebuffer(GL_FRAMEBUFFER, src.name) };
                set_up(f, program());
                taken(&what, draw_arrays);
                let (samples, before) = (pattern(2 * W, 2 * H, 3), pattern(W, H, 4));
                put(&src.ds, 2, &samples);
                put(&dst.ds, 1, &before);

                // SAFETY: plain GL calls.
                unsafe {
                    glBindFramebuffer(GL_READ_FRAMEBUFFER, src.name);
                    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.name);
                    glBlitFramebuffer(0, 0, W as GLint, H as GLint, 0, 0, W as GLint, H as GLint, f.mask(), GL_NEAREST);
                }
                assert_eq!(err(), GL_NO_ERROR, "{what}: the blit");
                let got = words(&dst.ds, 1);
                for y in 0..H {
                    for x in 0..W {
                        let first = samples[(2 * y * 2 * W + 2 * x) as usize];
                        let old = before[(y * W + x) as usize];
                        let want = (old & !f.bits()) | (first & f.bits());
                        let at = got[(y * W + x) as usize];
                        assert_eq!(at, want, "{what}: pixel ({x}, {y}) is {at:08x}, want {want:08x}");
                    }
                }
                assert_eq!(words(&src.ds, 2), samples, "{what}: the samples are only read");
            });
        }
    }
}

/// Two 4x draws with no colour surface share a stream; a single-sampled draw
/// after them starts one of its own, single-sampled, as a draw that leaves a
/// 4x colour target does: it does not write PS_MSAA_CONFIG, which the new
/// stream's start sets.
#[test]
fn a_single_sampled_draw_after_one_starts_a_stream_of_its_own() {
    for shape in SHAPES {
        on_gc7000(|_| {
            let f = FORMATS[1];
            let what = format!("{shape:?}");
            let (a, b, one) = (fbo(shape, 4, f), fbo(shape, 4, f), fbo(Shape::DepthOnly, 0, f));
            set_up(f, program());
            let streams = taken(&what, || {
                for fb in [&a, &b, &one] {
                    // SAFETY: a plain GL call.
                    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb.name) };
                    draw_arrays();
                }
            });
            assert_eq!(streams.len(), 2, "{what}: the 4x draws' stream, then the single-sampled draw's");
            let at = all(&streams[0], pe_pipe_depth_addr(0));
            assert!(
                at.contains(&(a.ds.gpu as u32)) && at.contains(&(b.ds.gpu as u32)),
                "{what}: both 4x draws: {at:x?}"
            );
            let ms = all(&streams[0], GC_GL_MULTI_SAMPLE_CONFIG);
            assert!(ms.iter().all(|&v| v & 3 == GC_MSAA_SAMPLES_4X), "{what}: 4x throughout: {ms:x?}");
            let w = &streams[1];
            assert_eq!(all(w, pe_pipe_depth_addr(0)), [one.ds.gpu as u32], "{what}: the single-sampled image");
            assert_eq!(last(w, GC_GL_MULTI_SAMPLE_CONFIG).unwrap() & 3, GC_MSAA_SAMPLES_NONE, "{what}: single-sampled");
            assert_eq!(last(w, GC_PE_DEPTH_STRIDE), Some(layout(1).level[0].pitch), "{what}: at one sample's pitch");
        });
    }
}

/// A 4x colour renderbuffer attached and no draw buffer: the back end is
/// given the attachment with nothing to write, and draws 4x with the
/// renderbuffer's own samples as the colour surface, the depth image in
/// place beside it. No scratch is made for it and nothing is resolved.
#[test]
fn a_4x_colour_attachment_that_is_no_draw_buffer_is_drawn_in_its_own_samples() {
    for f in FORMATS {
        on_gc7000(|_| {
            let what = format!("0x{:x}", f.internal);
            let fb = fbo(Shape::ColourNotDrawn, 4, f);
            let colour = fb.colour.expect("a colour renderbuffer");
            set_up(f, program());
            let w = taken(&what, draw_arrays).concat();
            assert_eq!(last(&w, GC_GL_MULTI_SAMPLE_CONFIG).unwrap() & 3, GC_MSAA_SAMPLES_4X, "{what}: 4x");
            let at: Vec<u32> = all(&w, pe_pipe_depth_addr(0)).into_iter().filter(|&v| v != 0).collect();
            assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == fb.ds.gpu), "{what}: depth at {at:x?}");
            assert_eq!(last(&w, GC_PE_DEPTH_STRIDE), Some(layout(2).level[0].pitch), "{what}: the samples' pitch");
            let format = last(&w, GC_PE_COLOR_FORMAT).unwrap();
            assert_eq!(format & pe_color_format_components(0xf), 0, "{what}: the draw writes no colour component");
            assert_ne!(format & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: the colour surface is an image of samples");
            assert_eq!(
                all(&w, pe_pipe_color_addr(0)),
                [colour.gpu as u32],
                "{what}: the colour surface is the renderbuffer's own storage"
            );
            assert!(msaa_fbo::kept(colour.gpu).is_none(), "{what}: no scratch is kept for it");
            assert_eq!(msaa_fbo::slots(), 0, "{what}: the sample store is empty");
            let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
            assert!(all(&w, GC_RS_CONFIG).iter().all(|v| v & both != both), "{what}: nothing is resolved");
        });
    }
}
