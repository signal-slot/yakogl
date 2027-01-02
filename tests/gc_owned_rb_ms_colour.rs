// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): a colour
//! renderbuffer of glRenderbufferStorageMultisample is one owned TILED
//! resource wherever its storage holds one sample a pixel (issue #24, plan
//! #583 item rb-ms-colour-owned; gl/framebuffer.rs `rb_owned_layout`).
//!
//! In a default build the back end keeps no samples, so every multisampled
//! renderbuffer stores one (`GL_RENDERBUFFER_SAMPLES` 1). With `msaa-fbo` it
//! stores four, and one of 8 bytes a pixel, which the resolve engine cannot
//! average, is drawn single-sampled in storage of its own size; one of 32
//! bits or fewer is owned too, as the SUPER_TILED image of its samples
//! (`vivante::ms_colour`; gl/framebuffer.rs `rb_ms_colour_samples`), and is
//! drawn 4x in place: no linear rows and no scratch. For RGBA8, RGBA16F,
//! RG16F and R8 this file checks:
//!
//! - the storage and the sample count GL reports;
//! - a clear and a draw: into that storage in place, TILED at the layout's
//!   row pitch where it holds one sample a pixel, SUPER_TILED at the
//!   samples' pitch where it holds four (tests/es3_msaa_gc*.rs and
//!   tests/gc_ms_colour_in_place.rs have that storage's other cases);
//! - glBlitFramebuffer from it, whole and in part, into a texture, and into
//!   the window where GL allows it: the texels placed in the tiles arrive;
//! - what GL refuses (glReadPixels, glCopyTexImage2D, a blit into it) and
//!   glInvalidateFramebuffer leave the texels as they were;
//! - R8 beside RGBA8, and RGBA8 beside RGBA16F, as two draw buffers, each in
//!   place;
//! - a depth or stencil renderbuffer that stores one sample beside them
//!   (tests/gc_owned_rb_ds_one_sample.rs has its own cases): draws without
//!   colour, with one and with two colour targets share it, none refused;
//! - a draw without colour into that surface or into an owned depth or
//!   stencil renderbuffer: SINGLE_BUFFER(2) with SUPER_TILED depth.
//!
//! The stand-in GPU executes nothing: what the pixel engine writes at those
//! addresses is the X2 run's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_rb_ms_colour
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_owned_rb_ms_colour
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000<R>(case: impl FnOnce() -> R) -> R {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    match r {
        Ok(v) => v,
        Err(e) => std::panic::resume_unwind(e),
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

/* ---- the formats --------------------------------------------------------- */

/// The samples a renderbuffer is asked for and stores: GL_MAX_SAMPLES.
const SAMPLES: GLsizei = if cfg!(feature = "msaa-fbo") { 4 } else { 1 };

#[derive(Clone, Copy, Debug)]
struct Format {
    name: &'static str,
    internal: GLenum,
    /// Bytes a pixel of the surface the renderbuffer is stored in.
    bpp: u32,
    /// Channels the format has; the rest of its surface is never read.
    channels: usize,
}

const RGBA8: Format = Format { name: "RGBA8", internal: GL_RGBA8, bpp: 4, channels: 4 };
const R8: Format = Format { name: "R8", internal: GL_R8, bpp: 4, channels: 1 };
const RGBA16F: Format = Format { name: "RGBA16F", internal: GL_RGBA16F, bpp: 8, channels: 4 };
const RG16F: Format = Format { name: "RG16F", internal: GL_RG16F, bpp: 8, channels: 2 };
const FORMATS: [Format; 4] = [RGBA8, R8, RGBA16F, RG16F];

impl Format {
    fn half(self) -> bool {
        self.bpp == 8
    }

    /// Is the storage one owned TILED level of one sample a pixel? All of it
    /// in a default build; with four samples stored, the formats the resolve
    /// engine cannot average. The others then hold their samples.
    fn owned(self) -> bool {
        SAMPLES == 1 || self.half()
    }

    fn layout(self) -> owned::Layout {
        owned::owned_layout(Kind::Tex2D, self.bpp, W, H, 1, 1, owned::PAD_X).expect("an owned layout")
    }

    /// The channels of pixel (x, y) of the pattern: half floats of [0.5, 1)
    /// or bytes, as the surface holds them, red first.
    fn texel(self, x: u32, y: u32) -> [u16; 4] {
        core::array::from_fn(|c| {
            let c = c as u32;
            if self.half() {
                0x3800 | ((x * 31 + y * 17 + c * 101) & 0x3ff) as u16
            } else {
                u16::from((x * 7 + y * 13 + c * 29 + 5) as u8)
            }
        })
    }

    /// The pattern as the storage's W x H texels, row by row. The pixel
    /// engine's 8-bit surface is B,G,R,A.
    fn pattern(self) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..H {
            for x in 0..W {
                let t = self.texel(x, y);
                if self.half() {
                    t.iter().for_each(|h| out.extend_from_slice(&h.to_le_bytes()));
                } else {
                    out.extend([2, 1, 0, 3].map(|c: usize| t[c] as u8));
                }
            }
        }
        out
    }

    /// What glReadPixels gives for pixel (x, y) of the pattern: the channels
    /// the format has, 0 0 1 for the others.
    fn seen(self, x: u32, y: u32) -> [f32; 4] {
        let t = self.texel(x, y);
        core::array::from_fn(|c| match c {
            c if c >= self.channels => f32::from(u8::from(c == 3)),
            /* 0x3800 | m is 0.5 * (1 + m / 1024) */
            c if self.half() => 0.5 * (1.0 + f32::from(t[c] & 0x3ff) / 1024.0),
            c => f32::from(t[c]) / 255.0,
        })
    }
}

const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";
#[cfg(not(feature = "msaa-fbo"))]
const FS2: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                   layout(location = 1) out vec4 p;\n\
                   void main() { o = vec4(0.25, 0.5, 0.75, 1.0); p = vec4(1.0, 0.5, 0.0, 1.0); }\n";

/* ---- the objects --------------------------------------------------------- */

const W: u32 = 21;
const H: u32 = 9;

/// Renderbuffer `name`'s storage and its row pitch in pixels.
fn rb_storage(name: GLuint) -> (OsalGpuMem, u32) {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    let rb = ctx.renderbuffer_object(slot).expect("a renderbuffer object");
    (rb.mem, rb.pitch)
}

fn storage_bytes<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    assert!(!m.cpu.is_null() && m.size != 0, "the renderbuffer has storage");
    // SAFETY: the stand-in's allocation of `size` bytes, leaked at the end.
    unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }
}

/// Put the pattern into owned renderbuffer `name`, tiled.
fn fill(f: Format, name: GLuint) {
    let st = storage_bytes(&rb_storage(name).0);
    owned::write_rect(&f.layout(), st, 0, 0, 0, 0, W, H, &f.pattern(), (W * f.bpp) as usize);
}

/// Owned renderbuffer `name`'s texels, untiled.
fn texels(f: Format, name: GLuint) -> Vec<u8> {
    let st = storage_bytes(&rb_storage(name).0);
    let mut out = vec![0u8; (W * H * f.bpp) as usize];
    owned::read_rect(&f.layout(), st, 0, 0, 0, 0, W, H, &mut out, (W * f.bpp) as usize);
    out
}

/// A new W x H renderbuffer of [`SAMPLES`] samples.
fn ms_rb(internal: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, SAMPLES, internal, W as GLsizei, H as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR, "0x{internal:x}: glRenderbufferStorageMultisample");
        let mut n = 0;
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut n);
        assert_eq!(n, SAMPLES, "0x{internal:x}: GL_RENDERBUFFER_SAMPLES");
    }
    rb
}

/// A new framebuffer of renderbuffers (attachment point, name), complete and
/// left bound, every colour attachment a draw buffer.
fn fbo(rbs: &[(GLenum, GLuint)]) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls; the list outlives the call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for &(at, rb) in rbs {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb);
        }
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{rbs:x?}: status 0x{status:x}");
        let colour: Vec<GLenum> = rbs.iter().map(|r| r.0).filter(|&a| a < GL_DEPTH_ATTACHMENT).collect();
        if !colour.is_empty() {
            glDrawBuffers(colour.len() as GLsizei, colour.as_ptr());
        }
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    fb
}

/// A framebuffer of a new single-sampled W x H texture of `f`, left bound.
fn tex_fbo(f: Format) -> GLuint {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, f.internal, W as GLsizei, H as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}: the texture", f.name);
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: the texture", f.name);
    }
    fb
}

/// The W x H pixels of the bound framebuffer as floats.
fn read(f: Format) -> Vec<[f32; 4]> {
    let n = (W * H) as usize;
    let (w, h) = (W as GLsizei, H as GLsizei);
    if f.half() {
        let mut out = vec![[0f32; 4]; n];
        // SAFETY: `out` holds W x H RGBA float pixels.
        unsafe { glReadPixels(0, 0, w, h, GL_RGBA, GL_FLOAT, out.as_mut_ptr() as *mut c_void) };
        assert_eq!(err(), GL_NO_ERROR, "{}: glReadPixels", f.name);
        return out;
    }
    let mut out = vec![[0u8; 4]; n];
    // SAFETY: `out` holds W x H RGBA byte pixels.
    unsafe { glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "{}: glReadPixels", f.name);
    out.iter().map(|p| p.map(|b| f32::from(b) / 255.0)).collect()
}

/// glBlitFramebuffer of the colour of rectangle `r` (x0, y0, x1, y1) onto
/// itself; `to` is left bound. The error.
fn blit(from: GLuint, to: GLuint, r: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
        let [x0, y0, x1, y1] = r;
        glBlitFramebuffer(x0, y0, x1, y1, x0, y0, x1, y1, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        let e = glGetError();
        glBindFramebuffer(GL_FRAMEBUFFER, to);
        e
    }
}

const WHOLE: [GLint; 4] = [0, 0, W as GLint, H as GLint];
const PART: [GLint; 4] = [3, 1, 18, 7];

fn refused() -> (u32, u32) {
    (gc_refused_draws() as u32, yakogl::backend::draws_refused() as u32)
}

/// Draw the quad over the bound framebuffer and give the words of its kick.
fn draw(prog: GLuint, what: &str) -> Vec<(u32, u32)> {
    let (kicks0, refused0) = (kicks(), refused());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the draw");
        glFinish();
    }
    assert_eq!(refused(), refused0, "{what}: nothing refused");
    let w = writes_since(kicks0);
    assert!(!w.is_empty(), "{what}: the draw is submitted");
    w
}

/* ---- the cases ----------------------------------------------------------- */

#[test]
fn a_one_sample_storage_is_owned_and_rendered_in_place() {
    for f in FORMATS {
        on_gc7000(|| {
            let what = f.name;
            let rb = ms_rb(f.internal);
            fbo(&[(GL_COLOR_ATTACHMENT0, rb)]);
            let (m, pitch) = rb_storage(rb);
            let l = f.layout();
            /* four samples of 32 bits: the image of the samples */
            let ms = (!f.owned()).then(|| {
                let surface = yakogl::backend::GLES_SURF_RGBA8888;
                yakogl::vivante::ms_colour::layout_of(W, H, surface).expect("a layout of samples")
            });
            if let Some(ms) = ms {
                assert!(m.size >= ms.bytes as usize, "{what}: {} bytes of {} of samples", m.size, ms.bytes);
                assert_eq!(m.gpu % u64::from(ms.align), 0, "{what}: the sample layout's alignment");
                assert_eq!(pitch, ms.pitch / f.bpp, "{what}: a row of samples");
            } else {
                assert!(m.size >= l.bytes as usize, "{what}: {} bytes of {}", m.size, l.bytes);
                assert_eq!(m.gpu % u64::from(l.align), 0, "{what}: the layout's alignment");
                assert_eq!(pitch, l.level[0].pitch / f.bpp, "{what}: the layout's row");
            }

            let (kicks0, refused0) = (kicks(), refused());
            // SAFETY: plain GL calls.
            unsafe {
                glClearColor(0.25, 0.5, 0.75, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
                assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the clear");
                glFinish();
            }
            assert!(kicks() > kicks0, "{what}: the clear is submitted");
            assert_eq!(refused(), refused0, "{what}: the clear is not refused");
            let rt0 = all(&writes_since(kicks0), pe_pipe_color_addr(0));
            assert!(rt0.iter().all(|&v| v == m.gpu as u32), "{what}: the clear's RT0 {rt0:x?}");

            let w = draw(program(FS), what);
            let rt0 = last(&w, pe_pipe_color_addr(0));
            let tiling = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT") & GC_PE_COLOR_FORMAT_SUPER_TILED;
            assert_eq!(rt0, Some(m.gpu as u32), "{what}: RT0 is the renderbuffer");
            if let Some(ms) = ms {
                assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(ms.pitch), "{what}: a row of samples");
                assert_ne!(tiling, 0, "{what}: the samples are super-tiled");
                assert_eq!(last(&w, GC_GL_MULTI_SAMPLE_CONFIG).map(|v| v & 3), Some(GC_MSAA_SAMPLES_4X), "{what}: 4x");
            } else {
                assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(l.level[0].pitch), "{what}: the layout's row");
                assert_eq!(tiling, 0, "{what}: TILED, not super-tiled");
            }
            assert!(yakogl::vivante::msaa_fbo::kept(m.gpu).is_none(), "{what}: no scratch is kept for it");
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "{what}: the sample store is empty");
        });
    }
}

#[test]
fn an_owned_multisampled_renderbuffer_resolves_from_its_tiles() {
    for f in FORMATS.into_iter().filter(|f| f.owned()) {
        on_gc7000(|| {
            let what = f.name;
            let rb = ms_rb(f.internal);
            let fb = fbo(&[(GL_COLOR_ATTACHMENT0, rb)]);
            fill(f, rb);
            let close = |got: [f32; 4], want: [f32; 4]| got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-4);

            for r in [WHOLE, PART] {
                let to = tex_fbo(f);
                assert_eq!(blit(fb, to, r), GL_NO_ERROR, "{what}: the resolve of {r:?}");
                let got = read(f);
                for y in 0..H {
                    for x in 0..W {
                        let (gx, gy) = (x as GLint, y as GLint);
                        let inside = (r[0]..r[2]).contains(&gx) && (r[1]..r[3]).contains(&gy);
                        let p = got[(y * W + x) as usize];
                        if inside {
                            assert!(close(p, f.seen(x, y)), "{what}: ({x}, {y}) of {r:?} is {p:?}");
                        } else {
                            assert_eq!(p[0], 0.0, "{what}: ({x}, {y}) is outside {r:?}");
                        }
                    }
                }
            }

            /* the window is RGBA8: a resolve needs the same format */
            let e = blit(fb, 0, WHOLE);
            if f.internal == GL_RGBA8 {
                assert_eq!(e, GL_NO_ERROR, "{what}: the resolve into the window");
                let got = read(f);
                for y in 0..H {
                    for x in 0..W {
                        let (p, want) = (got[(y * W + x) as usize], f.seen(x, y));
                        /* the window's alpha is its config's */
                        assert!(close([p[0], p[1], p[2], 0.0], [want[0], want[1], want[2], 0.0]), "({x}, {y}): {p:?}");
                    }
                }
            } else {
                assert_eq!(e, GL_INVALID_OPERATION, "{what}: a resolve into another format");
            }

            /* what GL refuses of a multisampled framebuffer, and an
             * invalidate, which keeps the contents here */
            let from = tex_fbo(f);
            assert_eq!(blit(from, fb, WHOLE), GL_INVALID_OPERATION, "{what}: a blit into it");
            let mut px = [0f32; 4];
            // SAFETY: plain GL calls; `px` holds one pixel, one enum is read.
            unsafe {
                glReadPixels(0, 0, 1, 1, GL_RGBA, GL_FLOAT, px.as_mut_ptr() as *mut c_void);
                assert_eq!(glGetError(), GL_INVALID_OPERATION, "{what}: glReadPixels");
                let mut tex = 0;
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, 4, 4, 0);
                assert_eq!(glGetError(), GL_INVALID_OPERATION, "{what}: glCopyTexImage2D");
                glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, [GL_COLOR_ATTACHMENT0].as_ptr());
                assert_eq!(glGetError(), GL_NO_ERROR, "{what}: glInvalidateFramebuffer");
                glFinish();
            }
            assert!(texels(f, rb) == f.pattern(), "{what}: the texels are as they were");
        });
    }
}

/// Two draw buffers, each in place. In an `msaa-fbo` build the narrow
/// targets hold their samples: tests/es3_msaa_gc_mrt.rs and
/// tests/gc_ms_colour_in_place.rs draw several of those, and a list that
/// mixes them with a one-sample target is not drawn.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn two_multisampled_draw_buffers_are_rendered_in_place() {
    for (a, b) in [(R8, RGBA8), (RGBA8, RGBA16F)] {
        on_gc7000(|| {
            let what = format!("{} + {}", a.name, b.name);
            let (ra, rb) = (ms_rb(a.internal), ms_rb(b.internal));
            fbo(&[(GL_COLOR_ATTACHMENT0, ra), (GL_COLOR_ATTACHMENT0 + 1, rb)]);
            let refused0 = refused();
            // SAFETY: plain GL calls.
            unsafe {
                glClear(GL_COLOR_BUFFER_BIT);
                assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the clear");
            }
            assert_eq!(refused(), refused0, "{what}: the clear is not refused");
            let w = draw(program(FS2), &what);
            assert_eq!(last(&w, pe_pipe_color_addr(0)), Some(rb_storage(ra).0.gpu as u32), "{what}: RT0");
            assert_eq!(last(&w, pe_rt_addr_8_pipe(1, 0)), Some(rb_storage(rb).0.gpu as u32), "{what}: RT1");
        });
    }
}

/// A depth or stencil renderbuffer of one sample is one super-tiled image
/// beside no, one and two owned targets. Each draw is under
/// SINGLE_BUFFER(2): under 1 the pixel engine writes depth row-linear
/// whatever PE_DEPTH_CONFIG says (`owned::window_depth_offset`).
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn a_one_sample_depth_renderbuffer_serves_every_draw_beside_them() {
    for (ds, points) in [
        (GL_DEPTH_COMPONENT16, &[GL_DEPTH_ATTACHMENT][..]),
        (GL_DEPTH24_STENCIL8, &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT][..]),
        (GL_STENCIL_INDEX8, &[GL_STENCIL_ATTACHMENT][..]),
    ] {
        on_gc7000(|| {
            let depth = ms_rb(ds);
            let at: Vec<(GLenum, GLuint)> = points.iter().map(|&p| (p, depth)).collect();
            let with = |colour: &[GLuint]| {
                let c = colour.iter().enumerate().map(|(i, &rb)| (GL_COLOR_ATTACHMENT0 + i as GLenum, rb));
                fbo(&c.chain(at.iter().copied()).collect::<Vec<_>>())
            };
            let (a, b) = (ms_rb(GL_RGBA8), ms_rb(GL_RGBA8));
            let (one, two) = (program(FS), program(FS2));
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_DEPTH_TEST);
                glEnable(GL_STENCIL_TEST);
            }
            let mut seen = Vec::new();
            for (what, colour, prog) in [
                ("no colour", &[][..], one),
                ("one target", &[a][..], one),
                ("two targets", &[a, b][..], two),
                ("one target again", &[a][..], one),
            ] {
                let what = format!("0x{ds:x}, {what}");
                with(colour);
                let refused0 = refused();
                // SAFETY: plain GL calls.
                unsafe {
                    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
                    assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the clear");
                }
                assert_eq!(refused(), refused0, "{what}: the clear is not refused");
                seen.push(depth_mode(&draw(prog, &what)));
            }
            assert_eq!(seen, [SUPER_TILED_DEPTH; 4], "0x{ds:x}: the surface's layout");
        });
    }
}

/// A draw without colour into a depth or stencil image that is owned: a
/// renderbuffer with samples 0. The same pair of words, for the clear alone
/// too, and again behind a draw with a colour target in the same stream.
#[test]
fn a_draw_without_colour_writes_an_owned_depth_renderbuffer_super_tiled() {
    for (ds, at) in [(GL_DEPTH_COMPONENT16, GL_DEPTH_ATTACHMENT), (GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT)] {
        on_gc7000(|| {
            let what = format!("0x{ds:x}");
            let rb = |internal: GLenum| {
                let mut rb = 0;
                // SAFETY: plain GL calls.
                unsafe {
                    glGenRenderbuffers(1, &mut rb);
                    glBindRenderbuffer(GL_RENDERBUFFER, rb);
                    glRenderbufferStorage(GL_RENDERBUFFER, internal, W as GLsizei, H as GLsizei);
                    assert_eq!(glGetError(), GL_NO_ERROR, "0x{internal:x}: glRenderbufferStorage");
                }
                rb
            };
            let depth = rb(ds);
            let beside = fbo(&[(GL_COLOR_ATTACHMENT0, rb(GL_RGBA8)), (at, depth)]);
            let alone = fbo(&[(at, depth)]);
            let prog = program(FS);
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_DEPTH_TEST);
                glEnable(GL_STENCIL_TEST);
            }
            let kicks0 = kicks();
            // SAFETY: plain GL calls.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, alone);
                glEnable(GL_SCISSOR_TEST);
                glScissor(1, 1, 5, 5);
                glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
                glDisable(GL_SCISSOR_TEST);
                assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the clear");
                glFinish();
            }
            assert_eq!(depth_mode(&writes_since(kicks0)), SUPER_TILED_DEPTH, "{what}: the clear");
            assert_eq!(depth_mode(&draw(prog, &what)), SUPER_TILED_DEPTH, "{what}: the draw");

            // SAFETY: plain GL calls; the quad's attribute is `draw`'s.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, beside);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                glBindFramebuffer(GL_FRAMEBUFFER, alone);
            }
            assert_eq!(depth_mode(&draw(prog, &what)), SUPER_TILED_DEPTH, "{what}: behind a colour target");
        });
    }
}

/// (SINGLE_BUFFER of PE_LOGIC_OP, SUPER_TILED of PE_DEPTH_CONFIG) as the
/// stream leaves them.
fn depth_mode(w: &[(u32, u32)]) -> (Option<u32>, Option<u32>) {
    (last(w, GC_PE_LOGIC_OP).map(|v| (v >> 8) & 3), last(w, GC_PE_DEPTH_CONFIG).map(|v| v & GC_PE_DEPTH_SUPER_TILED))
}

/// The pair under which the pixel engine writes depth super-tiled.
const SUPER_TILED_DEPTH: (Option<u32>, Option<u32>) = (Some(2), Some(GC_PE_DEPTH_SUPER_TILED));
