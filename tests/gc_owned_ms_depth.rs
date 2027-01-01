// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): a 4x
//! depth or stencil renderbuffer, and the depth of a 4x window, are one
//! owned SUPER_TILED D24S8 resource that holds its samples (issue #24, plan
//! #583 item owned-ms-depth; docs/notes/gc-tiled-storage.md).
//!
//! Mesa's etnaviv gives a multisampled resource its samples inside its own
//! allocation: the level is laid out at twice the width and height for 4
//! samples (etnaviv_resource.c `setup_miptree`, `translate_samples_to_xyscale`).
//! So does the GL core here (gl/framebuffer.rs `ms_depth_scale`): the
//! storage is the owned depth layout of `2w` x `2h` texels on its alignment,
//! a pixel's four samples the 2 x 2 block of texels at (2x, 2y), and the
//! pixel engine tests, writes and clears it in place. This file checks:
//!
//! - with `msaa-fbo`, for the six depth and stencil formats: the storage of
//!   a 4x renderbuffer, a clear and a draw that name it as the PE's depth
//!   surface at the samples' pitch (super-tiled D24S8, LATE_DEPTH_MSAA),
//!   and that `ds_cache` makes no surface for it, at either scale;
//! - the contents stay in place over framebuffer switches and sharing;
//! - glBlitFramebuffer of depth, of stencil and of both from a 4x
//!   renderbuffer into a single-sampled one takes each pixel's first sample
//!   and leaves the samples as they were; a blit into a 4x renderbuffer is
//!   GL_INVALID_OPERATION and changes nothing;
//! - a draw with no colour target is drawn 4x into the samples in place
//!   (tests/gc_ms_depth_only.rs has its state words); one that cannot be
//!   drawn 4x (several colour targets) is refused: the samples are never
//!   drawn single-sampled;
//! - respecified and deleted storage is freed;
//! - with `test-knobs` (the 4x window is offered only with `gc_debug_msaa`
//!   on): a 4x window's depth is such a resource, allocated with the
//!   surface; a frame names it in place; a blit from it takes sample 0 in
//!   GL's row order; and a window whose size the resolve engine cannot
//!   resolve has its draws refused instead of drawn single-sampled.
//!
//! The stand-in GPU executes nothing: the tests put the words in the storage
//! themselves, and what the pixel engine writes there is the X2 run's to
//! show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_owned_ms_depth
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_owned_ms_depth
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    any(feature = "msaa-fbo", feature = "test-knobs"),
    not(feature = "report-es2")
))]
#![allow(dead_code)]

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
#[cfg(feature = "test-knobs")]
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexStorage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::ds_cache::{self, DsKey};
use yakogl::vivante::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA;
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

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

fn live(gpu: u64) -> bool {
    with_platform(|p| p.allocs.contains_key(&gpu))
}

/// The display and a context (ES 3) of a case.
struct Rig {
    dpy: EGLDisplay,
    ctx: EGLContext,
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

/* ---- the formats --------------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
struct Format {
    internal: GLenum,
    point: GLenum,
    depth: bool,
    stencil: bool,
}

const fn format(internal: GLenum, point: GLenum, depth: bool, stencil: bool) -> Format {
    Format { internal, point, depth, stencil }
}

const D24S8: Format = format(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true);
const FORMATS: [Format; 6] = [
    format(GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT, true, false),
    format(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, true, false),
    format(GL_DEPTH_COMPONENT32F, GL_DEPTH_ATTACHMENT, true, false),
    D24S8,
    format(GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true),
    format(GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, false, true),
];

impl Format {
    fn mask(self) -> GLbitfield {
        let d = if self.depth { GL_DEPTH_BUFFER_BIT } else { 0 };
        d | if self.stencil { GL_STENCIL_BUFFER_BIT } else { 0 }
    }
}

/// The bits of a D24S8 word the buffers of `mask` are.
fn bits_of(mask: GLbitfield) -> u32 {
    (if mask & GL_DEPTH_BUFFER_BIT != 0 { 0xffff_ff00 } else { 0 })
        | if mask & GL_STENCIL_BUFFER_BIT != 0 { 0xff } else { 0 }
}

/* ---- the objects --------------------------------------------------------- */

/// Wider than one super-tile at 4x, no multiple of one, and not a size the
/// resolve engine takes (a multiple of 16 x 4).
const W: u32 = 70;
const H: u32 = 37;

/// The owned depth layout of a `w` x `h` image stored at `scale` texels a
/// pixel each way: 1, or 2 for a 4x image.
fn layout(w: u32, h: u32, scale: u32) -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, w * scale, h * scale, 1, 1).expect("an owned depth layout")
}

fn renderbuffer(name: GLuint) -> &'static context::GlRenderbuffer {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object")
}

/// The storage's bytes.
fn bytes_of<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    assert!(!m.cpu.is_null() && m.size != 0, "the image has storage");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the level in
/// `m`, `w * scale` x `h * scale` texels, untiled row after row: at scale 2
/// the samples, pixel (x, y)'s at rows 2y and 2y + 1, columns 2x and 2x + 1.
fn words(m: &OsalGpuMem, w: u32, h: u32, scale: u32) -> Vec<u32> {
    let (gw, gh) = (w * scale, h * scale);
    let mut out = vec![0u8; (gw * gh * 4) as usize];
    owned::read_rect(&layout(w, h, scale), bytes_of(m), 0, 0, 0, 0, gw, gh, &mut out, gw as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Put `px` in the level as the pixel engine would have.
fn put(m: &OsalGpuMem, w: u32, h: u32, scale: u32, px: &[u32]) {
    let (gw, gh) = (w * scale, h * scale);
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    owned::write_rect(&layout(w, h, scale), bytes_of(m), 0, 0, 0, 0, gw, gh, &src, gw as usize * 4);
}

/// A picture with another word at every texel of `w` x `h`: in a level of
/// samples, another one in each sample of a pixel.
fn pattern(w: u32, h: u32, seed: u32) -> Vec<u32> {
    (0..w * h).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

/// Each pixel's first sample of the samples `px` of a `w` x `h` image.
fn sample_0(px: &[u32], w: u32, h: u32) -> Vec<u32> {
    (0..w * h).map(|i| px[((i / w) * 2 * (2 * w) + (i % w) * 2) as usize]).collect()
}

fn new_rb(samples: GLsizei, internal: GLenum, w: u32, h: u32) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, internal, w as GLsizei, h as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorageMultisample {samples} 0x{internal:x}");
    rb
}

/// A new framebuffer, left bound, with a new `w` x `h` RGBA8 colour
/// renderbuffer of `samples` and depth/stencil renderbuffer `rb`.
fn fbo(samples: GLsizei, f: Format, rb: GLuint, w: u32, h: u32) -> GLuint {
    let colour = new_rb(samples, GL_RGBA8, w, h);
    let mut fb = 0;
    // SAFETY: plain GL calls.
    let status = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, rb);
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "0x{:x}: status 0x{status:x}", f.internal);
    fb
}

/// Does `ds_cache` hold a surface, at either scale, for the depth and
/// stencil of id `id` and generation `gen` attached as `f`?
fn cached_id(f: Format, id: u32, gen: u32) -> bool {
    let depth = if f.depth { (id, gen) } else { (0, 0) };
    let stencil = if f.stencil { (id, gen) } else { (0, 0) };
    [1, 2].into_iter().any(|scale| {
        let key = DsKey { depth_id: depth.0, depth_gen: depth.1, stencil_id: stencil.0, stencil_gen: stencil.1, scale };
        ds_cache::memory_of(key).is_some()
    })
}

/// [`cached_id`] of renderbuffer `name`.
fn cached(f: Format, name: GLuint) -> bool {
    let rb = renderbuffer(name);
    cached_id(f, context::ds_object_id(rb.serial, false), rb.storage_gen)
}

/// Set the quad up with the tests `f` has planes for on, and draw it into
/// the bound framebuffer; the GL error and the writes of the streams it
/// submitted.
fn draw_quad(f: Format, prog: GLuint, w: u32, h: u32) -> (GLenum, Vec<(u32, u32)>) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glFinish();
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        if f.depth {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LEQUAL);
        }
        if f.stencil {
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 1, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        }
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
    }
    let kicks0 = kicks();
    // SAFETY: as above.
    let e = unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
        e
    };
    (e, writes_since(kicks0))
}

/// [`draw_quad`] of a draw that must be taken: no error, nothing refused.
fn draw(f: Format, prog: GLuint, w: u32, h: u32) -> Vec<(u32, u32)> {
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    let (e, writes) = draw_quad(f, prog, w, h);
    assert_eq!(e, GL_NO_ERROR, "0x{:x}: the draw", f.internal);
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "0x{:x}: refused", f.internal);
    writes
}

/// The stream's PE depth surface is the storage `m` in place: both pipes,
/// `pitch`, SUPER_TILED D24S8, and a 4x draw's late stage says so to the
/// rasteriser. (The colour of a 4x draw goes through its scratch and the
/// resolve engine; nothing copies depth.)
fn assert_in_place(w: &[(u32, u32)], m: &OsalGpuMem, pitch: u32, what: &str) {
    /* a zero address and stride are the reload of the colour samples, a
     * draw of the back end's own with no depth image (DEPTH_MODE_NONE) */
    for pipe in 0..2 {
        let at: Vec<u32> = all(w, pe_pipe_depth_addr(pipe)).into_iter().filter(|&v| v != 0).collect();
        assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == m.gpu), "{what}: {at:x?}, not 0x{:x}", m.gpu);
    }
    let strides: Vec<u32> = all(w, GC_PE_DEPTH_STRIDE).into_iter().filter(|&s| s != 0).collect();
    assert!(!strides.is_empty() && strides.iter().all(|&s| s == pitch), "{what}: PE_DEPTH_STRIDE {strides:x?}");
    let config = last(w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
    assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: super-tiled");
    assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: D24S8");
    let ra = last(w, GC_RA_EARLY_DEPTH).expect("RA_EARLY_DEPTH");
    assert_ne!(ra & RA_EARLY_DEPTH_LATE_DEPTH_MSAA, 0, "{what}: LATE_DEPTH_MSAA");
    /* the resolve engine is never given the depth storage */
    for r in [GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1), GC_RS_SOURCE_ADDR] {
        assert!(all(w, r).iter().all(|&v| u64::from(v) != m.gpu), "{what}: no resolve-engine job on the depth");
    }
}

fn blit(from: GLuint, to: GLuint, s: [GLint; 4], d: [GLint; 4], mask: GLbitfield) -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
        glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], mask, GL_NEAREST);
    }
    err()
}

fn assert_words(got: &[u32], want: &[u32], row: u32, what: &str) {
    assert_eq!(got.len(), want.len(), "{what}");
    if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
        panic!("{what}: texel ({}, {}) is {:08x}, want {:08x}", i as u32 % row, i as u32 / row, got[i], want[i]);
    }
}

const WHOLE: [GLint; 4] = [0, 0, W as GLint, H as GLint];

/* ---- 4x renderbuffers (msaa-fbo) ----------------------------------------- */

/// Each format's 4x storage is the owned layout of its samples, and a clear
/// and a draw name it as the depth surface at that layout's pitch; `ds_cache`
/// makes no surface, of this renderbuffer or of any other.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_4x_depth_renderbuffer_is_the_depth_surface_in_place() {
    for f in FORMATS {
        on_gc7000(|_| {
            let what = format!("0x{:x}", f.internal);
            let rb = new_rb(4, f.internal, W, H);
            assert_eq!(renderbuffer(rb).samples, 4, "{what}: four samples are stored");
            let (l, l1) = (layout(W, H, 2), layout(W, H, 1));
            let m = renderbuffer(rb).mem;
            assert!(l.is_super_tiled() && m.size >= l.bytes as usize, "{what}: the bytes of 2w x 2h texels");
            assert!(l.bytes > l1.bytes, "{what}: more than a single-sampled image's");
            assert_eq!(m.gpu % u64::from(l.align), 0, "{what}: on the layout's alignment");
            assert_eq!(l.level[0].pitch, (2 * W).div_ceil(64) * 64 * 4, "{what}: the samples' pitch");
            fbo(4, f, rb, W, H);

            let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
            let kicks0 = kicks();
            // SAFETY: plain GL calls.
            unsafe {
                glClearDepthf(0.5);
                glClearStencil(3);
                glClear(f.mask());
                glFinish();
            }
            assert_eq!(err(), GL_NO_ERROR, "{what}: the clear");
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "{what}: the clear is taken");
            assert_in_place(&writes_since(kicks0), &m, l.level[0].pitch, &format!("{what}, the clear"));

            let w = draw(f, program(), W, H);
            assert_in_place(&w, &m, l.level[0].pitch, &what);
            let writes_depth = last(&w, GC_PE_DEPTH_CONFIG).unwrap() & GC_PE_DEPTH_WRITE_ENABLE != 0;
            assert_eq!(writes_depth, f.depth, "{what}: depth is written only where there is a depth attachment");
            assert!(!cached(f, rb), "{what}: ds_cache holds no surface of it");
            let mut line = String::new();
            ds_cache::report(&mut line).unwrap();
            assert!(line.starts_with("ds surfaces: none allocated"), "{what}: {line}");
        });
    }
}

/// Two 4x framebuffers with a depth renderbuffer each, and a third sharing
/// the first's: every draw names its own object's storage, and the samples
/// are where they were after every switch.
#[cfg(feature = "msaa-fbo")]
#[test]
fn samples_persist_over_framebuffer_switches_and_sharing() {
    for f in FORMATS {
        on_gc7000(|_| {
            let (a, b) = (new_rb(4, f.internal, W, H), new_rb(4, f.internal, W, H));
            let fbs = [(fbo(4, f, a, W, H), a), (fbo(4, f, b, W, H), b), (fbo(4, f, a, W, H), a)];
            let (ma, mb) = (renderbuffer(a).mem, renderbuffer(b).mem);
            assert_ne!(ma.gpu, mb.gpu);
            let (pa, pb) = (pattern(2 * W, 2 * H, 1), pattern(2 * W, 2 * H, 2));
            put(&ma, W, H, 2, &pa);
            put(&mb, W, H, 2, &pb);
            let prog = program();
            for turn in 0..2 {
                for (k, &(fb, rb)) in fbs.iter().enumerate() {
                    let what = format!("0x{:x}, turn {turn}, framebuffer {k}", f.internal);
                    // SAFETY: a plain GL call.
                    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
                    let w = draw(f, prog, W, H);
                    assert_in_place(&w, &renderbuffer(rb).mem, layout(W, H, 2).level[0].pitch, &what);
                    assert_words(&words(&ma, W, H, 2), &pa, 2 * W, &what);
                    assert_words(&words(&mb, W, H, 2), &pb, 2 * W, &what);
                }
            }
            assert!(!cached(f, a) && !cached(f, b), "0x{:x}: ds_cache holds no surface", f.internal);
        });
    }
}

/// The resolve blit, 4x to single-sampled, in every format: the buffers of
/// the mask take each pixel's first sample, the destination's other plane
/// stays, and the samples are only read.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_resolve_blit_takes_each_pixel_s_first_sample() {
    for f in FORMATS {
        on_gc7000(|_| {
            let (a, b) = (new_rb(4, f.internal, W, H), new_rb(0, f.internal, W, H));
            let (fa, fb) = (fbo(4, f, a, W, H), fbo(0, f, b, W, H));
            let (ma, mb) = (renderbuffer(a).mem, renderbuffer(b).mem);
            let (pa, pb) = (pattern(2 * W, 2 * H, 3), pattern(W, H, 4));
            put(&ma, W, H, 2, &pa);
            let first = sample_0(&pa, W, H);
            for mask in [f.mask(), GL_DEPTH_BUFFER_BIT, GL_STENCIL_BUFFER_BIT] {
                if mask & !f.mask() != 0 {
                    continue;
                }
                let what = format!("0x{:x}, mask 0x{mask:x}", f.internal);
                put(&mb, W, H, 1, &pb);
                assert_eq!(blit(fa, fb, WHOLE, WHOLE, mask), GL_NO_ERROR, "{what}");
                let bits = bits_of(mask);
                let want: Vec<u32> = (0..pb.len()).map(|i| (pb[i] & !bits) | (first[i] & bits)).collect();
                assert_words(&words(&mb, W, H, 1), &want, W, &what);
                assert_words(&words(&ma, W, H, 2), &pa, 2 * W, &what);
            }
            assert!(!cached(f, a) && !cached(f, b), "0x{:x}: ds_cache holds no surface", f.internal);
        });
    }
}

/// ES 3.0 4.3.3: a multisampled draw framebuffer, and a multisampled read
/// framebuffer with another rectangle, are GL_INVALID_OPERATION; neither
/// image changes.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_blit_into_a_4x_renderbuffer_or_of_another_rectangle_changes_nothing() {
    on_gc7000(|_| {
        let f = D24S8;
        let (a, b) = (new_rb(4, f.internal, W, H), new_rb(0, f.internal, W, H));
        let (fa, fb) = (fbo(4, f, a, W, H), fbo(0, f, b, W, H));
        let (ma, mb) = (renderbuffer(a).mem, renderbuffer(b).mem);
        let (pa, pb) = (pattern(2 * W, 2 * H, 5), pattern(W, H, 6));
        put(&ma, W, H, 2, &pa);
        put(&mb, W, H, 1, &pb);
        assert_eq!(blit(fb, fa, WHOLE, WHOLE, f.mask()), GL_INVALID_OPERATION, "into a 4x framebuffer");
        assert_eq!(blit(fa, fb, [0, 0, 16, 16], [4, 4, 20, 20], f.mask()), GL_INVALID_OPERATION, "shifted");
        assert_words(&words(&ma, W, H, 2), &pa, 2 * W, "the samples");
        assert_words(&words(&mb, W, H, 1), &pb, W, "the single-sampled image");
    });
}

/// The samples are never tested or written single-sampled (Mesa renders a
/// multisampled surface multisampled, always). A framebuffer with no colour
/// target has no colour side to decide: it is drawn 4x, its depth surface
/// the samples in place. One with two colour targets cannot be drawn 4x and
/// is refused.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_4x_depth_image_is_never_drawn_single_sampled() {
    for two_colours in [false, true] {
        on_gc7000(|_| {
            let f = D24S8;
            let what = if two_colours { "two colour targets" } else { "no colour target" };
            let rb = new_rb(4, f.internal, W, H);
            let m = renderbuffer(rb).mem;
            let px = pattern(2 * W, 2 * H, 7);
            put(&m, W, H, 2, &px);
            let mut fb = 0;
            // SAFETY: plain GL calls.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, rb);
                if two_colours {
                    for k in 0..2 {
                        let c = new_rb(4, GL_RGBA8, W, H);
                        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k, GL_RENDERBUFFER, c);
                    }
                    glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1].as_ptr());
                } else {
                    glDrawBuffers(1, [GL_NONE].as_ptr());
                    glReadBuffer(GL_NONE);
                }
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
            }
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            if two_colours {
                let refused = gc_refused_draws();
                let (e, w) = draw_quad(f, program(), W, H);
                assert_eq!(e, GL_INVALID_OPERATION, "{what}: the draw is refused");
                assert!(gc_refused_draws() > refused, "{what}: the back end refused it");
                assert!(all(&w, pe_pipe_depth_addr(0)).is_empty(), "{what}: no depth surface was named");
            } else {
                let w = draw(f, program(), W, H);
                assert_in_place(&w, &m, layout(W, H, 2).level[0].pitch, what);
                let config = last(&w, GC_GL_MULTI_SAMPLE_CONFIG).expect("GL_MULTI_SAMPLE_CONFIG");
                assert_eq!(config & 3, GC_MSAA_SAMPLES_4X, "{what}: the draw is 4x");
            }
            assert!(!cached(f, rb), "{what}: ds_cache holds no surface of it");
            assert_words(&words(&m, W, H, 2), &px, 2 * W, what);
        });
    }
}

/// New storage of another sample count or size replaces the old, which is
/// freed; so is a deleted renderbuffer's.
#[cfg(feature = "msaa-fbo")]
#[test]
fn respecified_and_deleted_4x_storage_is_freed() {
    on_gc7000(|_| {
        let rb = new_rb(4, D24S8.internal, W, H);
        let old = renderbuffer(rb).mem;
        assert!(live(old.gpu) && old.size >= layout(W, H, 2).bytes as usize);
        // SAFETY: plain GL calls on a live name.
        unsafe { glRenderbufferStorage(GL_RENDERBUFFER, D24S8.internal, W as GLsizei, H as GLsizei) };
        let one = renderbuffer(rb).mem;
        assert!(!live(old.gpu) && live(one.gpu), "the samples' storage is freed");
        assert_eq!(renderbuffer(rb).samples, 0);
        assert!(one.size >= layout(W, H, 1).bytes as usize && one.size < layout(W, H, 2).bytes as usize);
        // SAFETY: as above.
        unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_STENCIL_INDEX8, 130, 65) };
        let m = renderbuffer(rb).mem;
        assert!(m.size >= layout(130, 65, 2).bytes as usize && !live(one.gpu) && live(m.gpu));
        // SAFETY: as above.
        unsafe { glDeleteRenderbuffers(1, &rb) };
        assert!(!live(m.gpu) && err() == GL_NO_ERROR);
    });
}

/* ---- the 4x window (test-knobs) ------------------------------------------ */

/// A 4x window: `gc_debug_msaa` on (the config is offered only then), a
/// `w` x `h` RGBA8888 window on the 4x config made current, and the
/// allocation its creation made for the depth. The knob is off again when
/// `case` returns.
#[cfg(feature = "test-knobs")]
fn on_4x_window(w: u32, h: u32, bottom_up: bool, case: impl FnOnce(&OsalGpuMem)) {
    use yakogl::vivante::backend::gc_debug_set_msaa;
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            gc_debug_set_msaa(0);
        }
    }
    on_gc7000(|rig| {
        let _off = Off;
        gc_debug_set_msaa(1);
        let before: Vec<u64> = with_platform(|p| p.allocs.keys().copied().collect());
        let mut win = GlesNativeWindow {
            phys: 0x8000_0000,
            width: w,
            height: h,
            stride_bytes: w * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888 | if bottom_up { GLES_NATIVE_WINDOW_BOTTOM_UP } else { 0 },
        };
        // SAFETY: a native window description, read during the call; plain
        // EGL and GL calls.
        unsafe {
            let s = eglCreateWindowSurface(rig.dpy, config(rig.dpy, 4), &mut win, core::ptr::null());
            assert!(!s.is_null(), "a 4x window {w}x{h}: 0x{:x}", eglGetError());
            assert_eq!(eglMakeCurrent(rig.dpy, s, s, rig.ctx), 1, "0x{:x}", eglGetError());
            glViewport(0, 0, w as GLsizei, h as GLsizei);
        }
        let c = context::current().expect("a current context");
        assert_eq!(c.default_samples, 4, "the window is 4x");
        /* of the allocations the surface made, the one of the samples'
         * layout that is not the colour */
        let want = (layout(w, h, 2).bytes as usize).div_ceil(8) * 8;
        let colour = c.default_surface.gpu;
        let made: Vec<OsalGpuMem> = with_platform(|p| {
            p.allocs
                .iter()
                .filter(|(gpu, a)| !before.contains(gpu) && **gpu != colour && a.len() * 8 == want)
                .map(|(gpu, a)| {
                    let cpu = a.as_ptr() as *mut c_void;
                    OsalGpuMem { cpu, gpu: *gpu, phys: *gpu, size: a.len() * 8, impl_: cpu }
                })
                .collect()
        });
        assert_eq!(made.len(), 1, "one depth storage of 2w x 2h texels: {:x?}", made.iter().map(|m| m.gpu));
        assert_eq!(made[0].gpu % u64::from(layout(w, h, 2).align), 0, "on the layout's alignment");
        case(&made[0]);
    });
}

/// Does `ds_cache` hold a surface for the current window (the id of
/// gl/draw.rs)?
#[cfg(feature = "test-knobs")]
fn window_cached() -> bool {
    let gpu = context::current().expect("a current context").default_surface.gpu;
    cached_id(D24S8, 0x8000_0000 | (gpu >> 12) as u32, 0)
}

/// A 4x window of a size the resolve engine takes: its depth is the storage
/// of its samples, allocated with the surface, and a frame's clear and draw
/// name it in place.
#[cfg(feature = "test-knobs")]
#[test]
fn a_4x_window_s_depth_is_its_samples_in_place() {
    const WW: u32 = 80;
    const WH: u32 = 36;
    on_4x_window(WW, WH, false, |m| {
        let pitch = layout(WW, WH, 2).level[0].pitch;
        let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
        let kicks0 = kicks();
        // SAFETY: plain GL calls.
        unsafe {
            glClearDepthf(0.75);
            glClearStencil(3);
            glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            glFinish();
        }
        assert_eq!(err(), GL_NO_ERROR, "the clear");
        assert_in_place(&writes_since(kicks0), m, pitch, "the clear");
        let w = draw(D24S8, program(), WW, WH);
        assert_in_place(&w, m, pitch, "the draw");
        assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "nothing refused");
        assert!(!window_cached(), "ds_cache holds no surface of the window");
    });
}

/// A depth and stencil blit from a 4x window into a depth-stencil texture
/// takes each pixel's first sample, in GL's row order whichever row the
/// window stores first.
#[cfg(feature = "test-knobs")]
#[test]
fn a_blit_from_a_4x_window_takes_each_pixel_s_first_sample() {
    const WW: u32 = 80;
    const WH: u32 = 36;
    for bottom_up in [false, true] {
        on_4x_window(WW, WH, bottom_up, |m| {
            let what = format!("bottom_up {bottom_up}");
            let px = pattern(2 * WW, 2 * WH, 8);
            put(m, WW, WH, 2, &px);
            let (mut tex, mut ft) = (0, 0);
            // SAFETY: plain GL calls.
            unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH24_STENCIL8, WW as GLsizei, WH as GLsizei);
                glGenFramebuffers(1, &mut ft);
                glBindFramebuffer(GL_FRAMEBUFFER, ft);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
            }
            let whole = [0, 0, WW as GLint, WH as GLint];
            assert_eq!(blit(0, ft, whole, whole, D24S8.mask()), GL_NO_ERROR, "{what}");
            let ctx = context::current().expect("a current context");
            let slot = names::slot_of(ctx, NameKind::Texture, tex).expect("a texture");
            let got = words(&ctx.texture_object(slot).expect("a texture object").mem, WW, WH, 1);
            /* the window's memory rows are GL's when it is stored y-up,
             * reversed otherwise; a pixel's samples are rows 2y and 2y + 1 */
            let first = sample_0(&px, WW, WH);
            let want: Vec<u32> =
                if ctx.default_y_up { first } else { first.chunks(WW as usize).rev().flatten().copied().collect() };
            assert_words(&got, &want, WW, &what);
            assert_words(&words(m, WW, WH, 2), &px, 2 * WW, &what);
            assert!(!window_cached(), "{what}: ds_cache holds no surface of the window");
        });
    }
}

/// A 4x window of a size the resolve engine cannot resolve (not a multiple
/// of 16 x 4) used to be drawn single-sampled. Its depth holds samples, so
/// its draws are refused instead, and nothing is written.
#[cfg(feature = "test-knobs")]
#[test]
fn a_4x_window_that_is_not_a_resolve_size_is_refused_not_drawn_single_sampled() {
    on_4x_window(W, H, false, |m| {
        let px = pattern(2 * W, 2 * H, 9);
        put(m, W, H, 2, &px);
        let refused = gc_refused_draws();
        let (e, w) = draw_quad(D24S8, program(), W, H);
        assert_eq!(e, GL_INVALID_OPERATION, "the draw is refused");
        assert!(gc_refused_draws() > refused, "the back end refused it");
        assert!(all(&w, pe_pipe_depth_addr(0)).is_empty(), "no depth surface was named");
        assert!(!window_cached(), "ds_cache holds no surface of the window");
        assert_words(&words(m, W, H, 2), &px, 2 * W, "the samples");
    });
}
