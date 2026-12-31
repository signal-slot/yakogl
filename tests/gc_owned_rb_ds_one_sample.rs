// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): a depth or
//! stencil renderbuffer of glRenderbufferStorageMultisample that stores one
//! sample is one owned SUPER_TILED D24S8 resource, as one of
//! glRenderbufferStorage is (issue #24, plan #583 item
//! rb-depth-one-sample-owned; gl/framebuffer.rs `rb_owned_layout`).
//!
//! In a default build the back end keeps no samples, so every multisampled
//! renderbuffer stores one (`GL_RENDERBUFFER_SAMPLES` 1); with `msaa-fbo`
//! none does. For DEPTH_COMPONENT16, DEPTH_COMPONENT24, DEPTH_COMPONENT32F,
//! DEPTH24_STENCIL8, DEPTH32F_STENCIL8 and STENCIL_INDEX8 this file checks:
//!
//! - the storage is the single-sampled layout's, zeroed and on its
//!   alignment, and GL still reports one sample;
//! - a clear and a draw beside no, one and two colour targets, in turn on
//!   one renderbuffer, name that storage as the PE's depth surface,
//!   super-tiled, and none is refused;
//! - a resolve glBlitFramebuffer into a texture (a renderbuffer for S8 and
//!   D16, `resolve_target`) and, where the formats match, into the window
//!   moves the planes of the mask and keeps the other;
//! - deleted with its kick in flight or still being recorded, the storage
//!   stays memory until that kick is done;
//! - `ds_cache` never makes a surface.
//!
//! The stand-in GPU executes nothing: the tests put the words in the storage
//! themselves, and what the pixel engine writes there is the X2 run's to
//! show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_rb_ds_one_sample
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    not(feature = "msaa-fbo"),
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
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
use yakogl::vivante::ds_cache;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, every stream submitted, late kicks --- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    /// The last kick submitted and the last one done.
    fence: i64,
    done: i64,
    /// The back end is recording a frame (OSAL_QUERY_GC_FRAME_OPEN).
    open: bool,
    /// Freed blocks and the kick each waits for (src/osal/gc_frees.h).
    held: Vec<(u64, i64)>,
    kicks: Vec<Vec<u32>>,
    /// Every allocation starts with these bytes (pool memory is not cleared).
    fill: u64,
    faults: Vec<String>,
}

impl Platform {
    /// Give back every held block whose kick is done.
    fn drain(&mut self) {
        let done = self.done;
        for (gpu, _) in self.held.extract_if(.., |(_, k)| *k <= done) {
            /* leaked, not freed: an address a static still names stays memory */
            if let Some(m) = self.allocs.remove(&gpu) {
                core::mem::forget(m);
            }
        }
    }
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
        let mut mem = vec![p.fill; size.div_ceil(8)].into_boxed_slice();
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
    let m = unsafe { core::mem::replace(&mut *mem, OsalGpuMem::ZERO) };
    if m.impl_.is_null() {
        return 0;
    }
    with_platform(|p| {
        if !p.allocs.contains_key(&m.gpu) || p.held.iter().any(|(g, _)| *g == m.gpu) {
            p.faults.push(format!("gpu_free of 0x{:x}, which is not allocated", m.gpu));
        }
        p.held.push((m.gpu, p.fence + i64::from(p.open)));
        p.drain();
    });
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
        let words = words.to_vec();
        for at in all(&writes(&words), pe_pipe_depth_addr(0)) {
            if at != 0 && !p.allocs.contains_key(&u64::from(at)) {
                p.faults.push(format!("a kick tests depth at 0x{at:x}, given back already"));
            }
        }
        p.kicks.push(words);
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.done = p.done.max(fence.min(p.fence));
        p.drain();
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null() {
        // SAFETY: the back end passes a u32.
        let open = unsafe { *(out as *const u32) } != 0;
        with_platform(|p| p.open = open);
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and no
/// context; the ones it makes and does not destroy go with it.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: core::mem::take(&mut p.bump), fill: !0, ..Platform::default() });
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the contexts of this test only; the back end made above.
    unsafe {
        while let Some(c) = context::current() {
            context::gl_context_destroy(c);
        }
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "{faults:?}");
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

const FS2: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                   layout(location = 1) out vec4 p;\n\
                   void main() { o = vec4(0.25, 0.5, 0.75, 1.0); p = vec4(1.0, 0.5, 0.0, 1.0); }\n";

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

const FORMATS: [Format; 6] = [
    format(GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT, true, false),
    format(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, true, false),
    format(GL_DEPTH_COMPONENT32F, GL_DEPTH_ATTACHMENT, true, false),
    format(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true),
    format(GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT, true, true),
    format(GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT, false, true),
];

impl Format {
    fn mask(self) -> GLbitfield {
        let d = if self.depth { GL_DEPTH_BUFFER_BIT } else { 0 };
        d | if self.stencil { GL_STENCIL_BUFFER_BIT } else { 0 }
    }

    /// The masks a blit of this format can have.
    fn masks(self) -> impl Iterator<Item = GLbitfield> {
        let both = GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT;
        [GL_DEPTH_BUFFER_BIT, GL_STENCIL_BUFFER_BIT, both].into_iter().filter(move |m| m & !self.mask() == 0)
    }
}

/* ---- the objects --------------------------------------------------------- */

/// Wider than one super-tile, and no multiple of it; the window's size too.
const W: u32 = 70;
const H: u32 = 37;

fn layout() -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, W, H, 1, 1).expect("an owned depth layout")
}

/// [`on_gc7000`] with a W x H context, and `ds_cache` empty after it: its
/// report says whether it ever made a surface.
fn case(f: impl FnOnce()) {
    on_gc7000(|| {
        // SAFETY: a plain call; the back end is up.
        assert!(!unsafe { context::gl_context_create(W, H) }.is_null(), "a context");
        f();
        assert_eq!(err(), GL_NO_ERROR);
        let mut line = String::new();
        ds_cache::report(&mut line).unwrap();
        assert!(line.starts_with("ds surfaces: none allocated"), "{line}");
    });
}

fn renderbuffer(name: GLuint) -> &'static context::GlRenderbuffer {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object")
}

/// A new W x H renderbuffer of glRenderbufferStorageMultisample with
/// `samples` (0 or 1), as GL then reports it.
fn new_rb(samples: GLsizei, internal: GLenum) -> GLuint {
    let (mut rb, mut n) = (0, -1);
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, internal, W as GLsizei, H as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR, "glRenderbufferStorageMultisample 0x{internal:x}");
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut n);
    }
    assert_eq!(n, samples, "0x{internal:x}: GL_RENDERBUFFER_SAMPLES");
    rb
}

/// A new framebuffer, left bound, of `colours` one-sample RGBA8
/// renderbuffers, each a draw buffer, and depth/stencil renderbuffer `rb`.
fn fbo(f: Format, rb: GLuint, colours: usize) -> GLuint {
    let mut fb = 0;
    let points = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1];
    // SAFETY: plain GL calls; `points` holds `colours` names.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for &at in &points[..colours] {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, new_rb(1, GL_RGBA8));
        }
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, rb);
        if colours != 0 {
            glDrawBuffers(colours as GLsizei, points.as_ptr());
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "0x{:x}", f.internal);
        let mut n = 0;
        glGetIntegerv(GL_SAMPLE_BUFFERS, &mut n);
        assert_eq!(n, 1, "0x{:x}: GL_SAMPLE_BUFFERS", f.internal);
    }
    fb
}

/// A new single-sampled framebuffer whose depth/stencil image has the format
/// of `f`; and the image's storage. A texture, but for S8, which has none in
/// ES 3.0, and D16: the GL core counts a D16 texture's depth as 24 bits
/// (`framebuffer::texture_bits`), so it refuses a blit from a D16
/// renderbuffer into one, whoever owns the storage.
fn resolve_target(f: Format) -> (GLuint, u64) {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    let gpu = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let gpu = if matches!(f.internal, GL_STENCIL_INDEX8 | GL_DEPTH_COMPONENT16) {
            let rb = new_rb(0, f.internal);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, rb);
            renderbuffer(rb).mem.gpu
        } else {
            let mut tex = 0;
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexStorage2D(GL_TEXTURE_2D, 1, f.internal, W as GLsizei, H as GLsizei);
            glFramebufferTexture2D(GL_FRAMEBUFFER, f.point, GL_TEXTURE_2D, tex, 0);
            let ctx = context::current().expect("a current context");
            let slot = names::slot_of(ctx, NameKind::Texture, tex).expect("a texture");
            ctx.texture_object(slot).expect("a texture object").mem.gpu
        };
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "0x{:x}", f.internal);
        gpu
    };
    (fb, gpu)
}

/// The bytes of the live allocation at `gpu`.
fn bytes<R>(gpu: u64, f: impl FnOnce(&mut [u8]) -> R) -> R {
    with_platform(|p| {
        let a = p.allocs.get_mut(&gpu).expect("live storage");
        // SAFETY: the allocation's bytes, exclusively borrowed.
        f(unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) })
    })
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the W x H
/// super-tiled image at `gpu`.
fn words(gpu: u64) -> Vec<u32> {
    let mut out = vec![0u8; (W * H * 4) as usize];
    bytes(gpu, |b| owned::read_rect(&layout(), b, 0, 0, 0, 0, W, H, &mut out, W as usize * 4));
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Put `px` in that image as the pixel engine would have.
fn put(gpu: u64, px: &[u32]) {
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    bytes(gpu, |b| owned::write_rect(&layout(), b, 0, 0, 0, 0, W, H, &src, W as usize * 4));
}

/// The byte of pixel `i` (GL's rows) in the window's depth storage: linear
/// rows, the last one first unless the surface is y-up.
fn window_at(i: u32) -> usize {
    let (x, y) = (i % W, i / W);
    let up = context::current().expect("a current context").default_y_up;
    owned::window_depth_offset(&layout(), x, if up { y } else { H - 1 - y })
}

/// A picture with another word at every pixel.
fn pattern(seed: u32) -> Vec<u32> {
    (0..W * H).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

/// `dst` with the planes of `mask` taken from `src`.
fn resolved(src: &[u32], dst: &[u32], mask: GLbitfield) -> Vec<u32> {
    let bits = if mask & GL_DEPTH_BUFFER_BIT != 0 { 0xffff_ff00 } else { 0 }
        | if mask & GL_STENCIL_BUFFER_BIT != 0 { 0xff } else { 0 };
    src.iter().zip(dst).map(|(s, d)| (s & bits) | (d & !bits)).collect()
}

fn assert_words(got: &[u32], want: &[u32], what: &str) {
    if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
        panic!("{what}: pixel ({}, {}) is {:08x}, want {:08x}", i as u32 % W, i as u32 / W, got[i], want[i]);
    }
}

/// glBlitFramebuffer of the whole image, `to` left bound; the error.
fn blit(from: GLuint, to: GLuint, mask: GLbitfield) -> GLenum {
    let (w, h) = (W as GLint, H as GLint);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
        glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, mask, GL_NEAREST);
    }
    err()
}

fn refused() -> (u64, u64) {
    (gc_refused_draws() as u64, yakogl::backend::draws_refused() as u64)
}

/// Record a quad over the bound framebuffer with the tests of `f`'s planes.
fn quad(f: Format, prog: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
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
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(err(), GL_NO_ERROR, "0x{:x}: the draw", f.internal);
}

/// Every depth surface of the stream `w` is the storage at `gpu`: both
/// pipes, the layout's pitch, SUPER_TILED D24S8 under SINGLE_BUFFER(2)
/// (under 1 the pixel engine writes depth row-linear whatever
/// PE_DEPTH_CONFIG says, `owned::window_depth_offset`).
fn assert_in_place(w: &[(u32, u32)], gpu: u64, what: &str) {
    for pipe in 0..2 {
        let at = all(w, pe_pipe_depth_addr(pipe));
        assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == gpu), "{what}: {at:x?}, not 0x{gpu:x}");
    }
    assert_eq!(last(w, GC_PE_DEPTH_STRIDE), Some(layout().level[0].pitch), "{what}: PE_DEPTH_STRIDE");
    let config = last(w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
    assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: super-tiled");
    assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: D24S8");
    assert_eq!(last(w, GC_PE_LOGIC_OP).map(|v| (v >> 8) & 3), Some(2), "{what}: SINGLE_BUFFER");
}

/* ---- the cases ----------------------------------------------------------- */

#[test]
fn the_storage_is_the_single_sampled_layout_s() {
    for f in FORMATS {
        case(|| {
            let what = format!("0x{:x}", f.internal);
            let rb = renderbuffer(new_rb(1, f.internal));
            let l = layout();
            assert!(l.is_super_tiled() && rb.mem.size >= l.bytes as usize, "{what}: the owned layout's bytes");
            assert_eq!(rb.mem.gpu % u64::from(l.align), 0, "{what}: on the layout's alignment");
            assert_eq!(rb.pitch, l.level[0].pitch / 4, "{what}: the layout's row");
            assert_eq!(rb.samples, 1, "{what}: the stored count");
            assert_words(&words(rb.mem.gpu), &vec![0; (W * H) as usize], &what);
        });
    }
}

/// One renderbuffer in framebuffers of no, one and two colour targets, one
/// after the other and back: each clear and each draw names its storage.
#[test]
fn a_clear_and_a_draw_beside_any_colour_targets_are_in_place() {
    for f in FORMATS {
        case(|| {
            let rb = new_rb(1, f.internal);
            let gpu = renderbuffer(rb).mem.gpu;
            let (one, two) = (program(FS), program(FS2));
            for colours in [0, 1, 2, 1, 0, 2] {
                let what = format!("0x{:x} beside {colours} colour targets", f.internal);
                fbo(f, rb, colours);
                let (kicks0, refused0) = (kicks(), refused());
                /* scissored: drawn by the pixel engine, not filled */
                // SAFETY: plain GL calls.
                unsafe {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(1, 1, 5, 5);
                    glClearDepthf(0.5);
                    glClearStencil(3);
                    glClear(f.mask());
                    glDisable(GL_SCISSOR_TEST);
                    glFinish();
                }
                assert_eq!(err(), GL_NO_ERROR, "{what}: the clear");
                assert_in_place(&writes_since(kicks0), gpu, &format!("{what}, the clear"));

                let kicks0 = kicks();
                quad(f, if colours == 2 { two } else { one });
                // SAFETY: a plain GL call.
                unsafe { glFinish() };
                let w = writes_since(kicks0);
                assert_in_place(&w, gpu, &format!("{what}, the draw"));
                let written = last(&w, GC_PE_DEPTH_CONFIG).unwrap() & GC_PE_DEPTH_WRITE_ENABLE != 0;
                assert_eq!(written, f.depth, "{what}: depth is written where there is a depth attachment");
                assert_eq!(refused(), refused0, "{what}: nothing refused");
            }
        });
    }
}

#[test]
fn a_resolve_blit_moves_the_planes_of_its_mask() {
    for f in FORMATS {
        case(|| {
            let rb = new_rb(1, f.internal);
            let gpu = renderbuffer(rb).mem.gpu;
            let from = fbo(f, rb, 1);
            let (to, image) = resolve_target(f);
            let (src, dst) = (pattern(1), pattern(2));
            put(gpu, &src);
            for mask in f.masks() {
                let what = format!("0x{:x}, mask 0x{mask:x}", f.internal);
                put(image, &dst);
                assert_eq!(blit(from, to, mask), GL_NO_ERROR, "{what}");
                assert_words(&words(image), &resolved(&src, &dst, mask), &what);
                assert_words(&words(gpu), &src, &format!("{what}: the source"));
                /* ES 3.0.6 4.3.3: a multisampled draw framebuffer */
                assert_eq!(blit(to, from, mask), GL_INVALID_OPERATION, "{what}: into it");
                assert_words(&words(gpu), &src, &format!("{what}: after the refused blit"));
            }
        });
    }
}

/// The window's depth and stencil are D24S8: a resolve of 24-bit depth, with
/// stencil or without, arrives there; one of another depth format is GL's
/// error.
#[test]
fn a_resolve_blit_into_the_window_moves_the_planes_of_its_mask() {
    for f in FORMATS.into_iter().filter(|f| f.depth) {
        on_window(|window| {
            let rb = new_rb(1, f.internal);
            let gpu = renderbuffer(rb).mem.gpu;
            let from = fbo(f, rb, 1);
            let (src, dst) = (pattern(3), pattern(4));
            put(gpu, &src);
            for mask in f.masks() {
                let what = format!("0x{:x} into the window, mask 0x{mask:x}", f.internal);
                bytes(window, |b| {
                    for (i, v) in (0..).zip(&dst) {
                        b[window_at(i)..][..4].copy_from_slice(&v.to_le_bytes());
                    }
                });
                let e = blit(from, 0, mask);
                let got: Vec<u32> = bytes(window, |b| {
                    (0..W * H).map(|i| u32::from_le_bytes(b[window_at(i)..][..4].try_into().unwrap())).collect()
                });
                if matches!(f.internal, GL_DEPTH24_STENCIL8 | GL_DEPTH_COMPONENT24) {
                    assert_eq!(e, GL_NO_ERROR, "{what}");
                    assert_words(&got, &resolved(&src, &dst, mask), &what);
                } else {
                    assert_eq!(e, GL_INVALID_OPERATION, "{what}");
                    assert_words(&got, &dst, &what);
                }
            }
        });
    }
}

/// [`case`], told the storage of the window's depth and stencil: what the
/// context's creation allocated beside its colour.
fn on_window(f: impl FnOnce(u64)) {
    case(|| {
        let colour = context::current().expect("a current context").default_surface.gpu;
        let size = (layout().bytes as usize).div_ceil(8);
        let depth: Vec<u64> = with_platform(|p| {
            p.allocs.iter().filter(|(gpu, a)| **gpu != colour && a.len() == size).map(|(gpu, _)| *gpu).collect()
        });
        assert_eq!(depth.len(), 1, "the window's depth: {depth:x?}");
        f(depth[0]);
    });
}

/// Deleted while the kick that tests it is in flight, or while its frame is
/// still being recorded: the platform holds the storage for that kick (a
/// kick naming storage given back is a fault of the stand-in).
#[test]
fn deleted_storage_is_held_for_its_kick() {
    for f in FORMATS {
        for submitted in [true, false] {
            case(|| {
                let what = format!("0x{:x}, submitted {submitted}", f.internal);
                let rb = new_rb(1, f.internal);
                let gpu = renderbuffer(rb).mem.gpu;
                let fb = fbo(f, rb, 1);
                let kicks0 = kicks();
                quad(f, program(FS));
                // SAFETY: plain GL calls on live names.
                unsafe {
                    if submitted {
                        glFlush();
                        assert_eq!(kicks(), kicks0 + 1, "{what}: in flight");
                    }
                    glDeleteFramebuffers(1, &fb);
                    glDeleteRenderbuffers(1, &rb);
                }
                let state = || with_platform(|p| (p.allocs.contains_key(&gpu), p.held.iter().any(|h| h.0 == gpu)));
                assert_eq!(state(), (true, true), "{what}: freed, and held for the kick");
                // SAFETY: a plain GL call.
                unsafe { glFinish() };
                assert_in_place(&writes_since(kicks0), gpu, &what);
                // SAFETY: the stand-in's own entry.
                unsafe { p_wait(i64::MAX, 0) };
                assert_eq!(state(), (false, false), "{what}: given back");
            });
        }
    }
}
