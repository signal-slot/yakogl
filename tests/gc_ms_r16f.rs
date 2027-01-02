// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A 4x GL_R16F renderbuffer on the GC7000UL (i.MX8MP) has owned storage, as
//! a 4x GL_RG16F one has (issue #24), through the GL API into the Vivante
//! back end on the host. The resolve engine averages no half float, so it is
//! one TILED level of one sample a pixel, drawn single-sampled; it has no
//! linear rows. The stand-in GPU executes nothing: the draw and the clear
//! are checked by the words submitted, the blits by the texels, which the
//! test puts into the tiles itself.
//!
//! - the storage is the owned layout's, and GL_RENDERBUFFER_SAMPLES is 4;
//! - glClear and a draw name it as the render target, TILED, at one sample,
//!   with no scratch and no slot in the sample store;
//! - glReadPixels and glCopyTexImage2D refuse the multisampled framebuffer;
//! - glBlitFramebuffer into a single-sampled R16F texture and renderbuffer
//!   gives its texels, in the rectangle only.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_r16f
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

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

/* ---- the stand-in OSAL: host memory, every stream kept -------------------- */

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

const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/* ---- the objects --------------------------------------------------------- */

const W: u32 = 21;
const H: u32 = 9;
/// Bytes of one R16F texel.
const BPP: u32 = 2;

fn layout() -> owned::Layout {
    owned::owned_layout(Kind::Tex2D, BPP, W, H, 1, 1, owned::PAD_X).expect("an owned layout")
}

/// The half float of pixel (x, y) of the pattern, in [0.5, 1), and its value.
fn texel(x: u32, y: u32) -> u16 {
    0x3800 | ((x * 31 + y * 17) & 0x3ff) as u16
}

fn value(x: u32, y: u32) -> f32 {
    /* 0x3800 | m is 0.5 * (1 + m / 1024) */
    0.5 * (1.0 + f32::from(texel(x, y) & 0x3ff) / 1024.0)
}

/// The pattern as the storage's W x H texels, row by row.
fn pattern() -> Vec<u8> {
    (0..H).flat_map(|y| (0..W).flat_map(move |x| texel(x, y).to_le_bytes())).collect()
}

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

/// A new W x H R16F renderbuffer of `samples` samples.
fn renderbuffer(samples: GLsizei) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_R16F, W as GLsizei, H as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR, "{samples} samples: glRenderbufferStorageMultisample");
        let mut n = -1;
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut n);
        assert_eq!(n, samples, "GL_RENDERBUFFER_SAMPLES");
    }
    rb
}

/// A new complete framebuffer of one colour renderbuffer, left bound.
fn rb_fbo(rb: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    fb
}

/// A framebuffer of a new single-sampled W x H R16F texture, left bound.
fn tex_fbo() -> GLuint {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_R16F, W as GLsizei, H as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    fb
}

/// The W x H pixels of the bound framebuffer.
fn read() -> Vec<[f32; 4]> {
    let mut out = vec![[0f32; 4]; (W * H) as usize];
    // SAFETY: `out` holds W x H RGBA float pixels.
    unsafe { glReadPixels(0, 0, W as GLsizei, H as GLsizei, GL_RGBA, GL_FLOAT, out.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels");
    out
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
fn a_4x_r16f_renderbuffer_is_one_tiled_level() {
    on_gc7000(|| {
        let rb = renderbuffer(4);
        rb_fbo(rb);
        let (m, pitch) = rb_storage(rb);
        let l = layout();
        assert_eq!(m.size, l.bytes as usize, "the owned layout's bytes, no linear rows");
        assert_eq!(m.gpu % u64::from(l.align), 0, "the layout's alignment");
        assert_eq!(pitch, l.level[0].pitch / BPP, "the layout's row");
        /* as a one-sample renderbuffer */
        let one = rb_storage(renderbuffer(0));
        assert_eq!((m.size, pitch), (one.0.size, one.1));
    });
}

#[test]
fn a_clear_and_a_draw_render_into_the_tiles_at_one_sample() {
    on_gc7000(|| {
        let rb = renderbuffer(4);
        rb_fbo(rb);
        let (m, _) = rb_storage(rb);

        let (kicks0, refused0) = (kicks(), refused());
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.25, 0.5, 0.75, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            assert_eq!(glGetError(), GL_NO_ERROR, "the clear");
            glFinish();
        }
        assert_eq!(refused(), refused0, "the clear is not refused");
        assert!(writes_since(kicks0).iter().any(|&(_, v)| v == m.gpu as u32), "the clear names the storage");

        let w = draw(program(FS), "the draw");
        assert_eq!(last(&w, pe_pipe_color_addr(0)), Some(m.gpu as u32), "RT0 is the renderbuffer");
        assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(layout().level[0].pitch), "the layout's row");
        let format = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
        assert_eq!(format & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "TILED, not super-tiled");
        let samples = last(&w, GC_GL_MULTI_SAMPLE_CONFIG).map(|v| v & 3);
        assert_ne!(samples, Some(GC_MSAA_SAMPLES_4X), "one sample");
        assert!(yakogl::vivante::msaa_fbo::kept(m.gpu).is_none(), "no scratch is kept for it");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "the sample store is empty");
    });
}

#[test]
fn a_blit_into_a_single_sampled_r16f_image_takes_its_tiles() {
    const WHOLE: [GLint; 4] = [0, 0, W as GLint, H as GLint];
    const PART: [GLint; 4] = [3, 1, 18, 7];
    on_gc7000(|| {
        let rb = renderbuffer(4);
        let fb = rb_fbo(rb);
        let l = layout();
        let row = (W * BPP) as usize;
        owned::write_rect(&l, storage_bytes(&rb_storage(rb).0), 0, 0, 0, 0, W, H, &pattern(), row);

        for r in [WHOLE, PART] {
            for (what, to) in [("texture", tex_fbo()), ("renderbuffer", rb_fbo(renderbuffer(0)))] {
                assert_eq!(blit(fb, to, r), GL_NO_ERROR, "{what}: {r:?}");
                let got = read();
                for y in 0..H {
                    for x in 0..W {
                        let (gx, gy) = (x as GLint, y as GLint);
                        let inside = (r[0]..r[2]).contains(&gx) && (r[1]..r[3]).contains(&gy);
                        let want = if inside { value(x, y) } else { 0.0 };
                        let p = got[(y * W + x) as usize];
                        assert!((p[0] - want).abs() < 1e-4, "{what}: ({x}, {y}) of {r:?} is {p:?}, not {want}");
                    }
                }
            }
        }

        /* what GL refuses of a multisampled framebuffer */
        let from = tex_fbo();
        assert_eq!(blit(from, fb, WHOLE), GL_INVALID_OPERATION, "a blit into it");
        let mut px = [0f32; 4];
        // SAFETY: plain GL calls; `px` holds one pixel.
        unsafe {
            glReadPixels(0, 0, 1, 1, GL_RGBA, GL_FLOAT, px.as_mut_ptr() as *mut c_void);
            assert_eq!(glGetError(), GL_INVALID_OPERATION, "glReadPixels");
            let mut tex = 0;
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, 4, 4, 0);
            assert_eq!(glGetError(), GL_INVALID_OPERATION, "glCopyTexImage2D");
        }
        let mut out = vec![0u8; (W * H * BPP) as usize];
        owned::read_rect(&l, storage_bytes(&rb_storage(rb).0), 0, 0, 0, 0, W, H, &mut out, row);
        assert!(out == pattern(), "the texels are as they were");
    });
}
