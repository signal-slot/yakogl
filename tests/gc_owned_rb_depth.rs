// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): a
//! single-sampled depth or stencil renderbuffer is one owned SUPER_TILED
//! D24S8 resource (issue #24, plan #583 item owned-rb-depth;
//! docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` glRenderbufferStorage asks the
//! back end for a D24S8 level (`hooks::owned_layout`), as Mesa's
//! `etna_renderbuffer_alloc_storage` makes one `etna_resource` (S8 is a
//! D24S8 one too, etnaviv_state.c:430), and the pixel engine tests and
//! writes that storage. For DEPTH_COMPONENT16, DEPTH_COMPONENT24,
//! DEPTH_COMPONENT32F, DEPTH24_STENCIL8, DEPTH32F_STENCIL8 and
//! STENCIL_INDEX8 this file checks:
//!
//! - the storage is the owned layout's, on its alignment; a clear and a draw
//!   are taken and name that storage as the PE's depth surface, super-tiled
//!   at the layout's pitch;
//! - the contents stay in place over framebuffer switches, and one depth
//!   renderbuffer in two framebuffers is one surface;
//! - more depth renderbuffers than `ds_cache` has surfaces are all drawn;
//! - glBlitFramebuffer between renderbuffers (1:1, scaled, flipped, one
//!   plane of two) and to and from a depth-stencil texture moves the values
//!   of the storage and keeps the other plane;
//! - none of it makes a `ds_cache` surface for a renderbuffer
//!   (`ds_cache::memory_of`) or copies one in the stream; with owned storage
//!   off a renderbuffer has no storage and `ds_cache` holds its surface.
//!
//! The stand-in GPU executes nothing: the tests put the words in the storage
//! themselves, and what the pixel engine writes there is the X2 run's to
//! show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_rb_depth
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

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

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage on or off, and a fresh 64x64 context.
fn on_gc7000<R>(owned_on: bool, case: impl FnOnce() -> R) -> R {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any object has storage */
        owned::set_enabled(owned_on);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
        owned::set_enabled(false);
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

/* ---- the objects --------------------------------------------------------- */

/// Wider than one super-tile, and no multiple of it.
const W: u32 = 70;
const H: u32 = 37;

fn layout(w: u32, h: u32) -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, w, h, 1, 1).expect("an owned depth layout")
}

fn renderbuffer(name: GLuint) -> &'static context::GlRenderbuffer {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object")
}

fn texture_mem(name: GLuint) -> OsalGpuMem {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
    ctx.texture_object(slot).expect("a texture object").mem
}

/// The storage's bytes.
fn bytes_of<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    assert!(!m.cpu.is_null() && m.size != 0, "the image has storage");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the `w` x `h`
/// image in `m`, untiled.
fn words(m: &OsalGpuMem, w: u32, h: u32) -> Vec<u32> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    owned::read_rect(&layout(w, h), bytes_of(m), 0, 0, 0, 0, w, h, &mut out, w as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Put `px` in the image as the pixel engine would have.
fn put(m: &OsalGpuMem, w: u32, h: u32, px: &[u32]) {
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    owned::write_rect(&layout(w, h), bytes_of(m), 0, 0, 0, 0, w, h, &src, w as usize * 4);
}

/// A picture with another word at every pixel.
fn pattern(w: u32, h: u32, seed: u32) -> Vec<u32> {
    (0..w * h).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
}

fn new_rb(internal: GLenum, w: u32, h: u32) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, w as GLsizei, h as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage 0x{internal:x}");
    rb
}

/// A new framebuffer, left bound, with a new `w` x `h` RGBA8 colour
/// renderbuffer and depth/stencil renderbuffer `rb`.
fn fbo(f: Format, rb: GLuint, w: u32, h: u32) -> GLuint {
    let colour = new_rb(GL_RGBA8, w, h);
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

/// Does `ds_cache` hold a surface for renderbuffer `name` attached as `f`?
fn cached(f: Format, name: GLuint) -> bool {
    let rb = renderbuffer(name);
    let (id, gen) = (context::ds_object_id(rb.serial, false), rb.storage_gen);
    let depth = if f.depth { (id, gen) } else { (0, 0) };
    let stencil = if f.stencil { (id, gen) } else { (0, 0) };
    let key = DsKey { depth_id: depth.0, depth_gen: depth.1, stencil_id: stencil.0, stencil_gen: stencil.1, scale: 1 };
    ds_cache::memory_of(key).is_some()
}

/// Draw the quad into the bound framebuffer with the tests `f` has planes
/// for on; the writes of the streams it submitted. Nothing may be refused.
fn draw(f: Format, prog: GLuint, w: u32, h: u32) -> Vec<(u32, u32)> {
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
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
    unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "0x{:x}: the draw", f.internal);
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "0x{:x}: refused", f.internal);
    writes_since(kicks0)
}

/// The draw's PE depth surface is the storage `m` in place: both pipes, the
/// layout's pitch, SUPER_TILED D24S8, and no resolve-engine job.
fn assert_in_place(w: &[(u32, u32)], m: &OsalGpuMem, pitch: u32, what: &str) {
    for pipe in 0..2 {
        let at = all(w, pe_pipe_depth_addr(pipe));
        assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == m.gpu), "{what}: {at:x?}, not 0x{:x}", m.gpu);
    }
    assert_eq!(last(w, GC_PE_DEPTH_STRIDE), Some(pitch), "{what}: PE_DEPTH_STRIDE");
    let config = last(w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
    assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: super-tiled");
    assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: D24S8");
    assert!(all(w, GC_RS_KICKER).is_empty(), "{what}: no resolve-engine job");
}

const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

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

/* ---- the cases ----------------------------------------------------------- */

/// Each format's storage is the owned layout's, and a clear and a draw name
/// it as the depth surface; `ds_cache` holds none.
#[test]
fn an_owned_depth_renderbuffer_is_the_depth_surface_in_place() {
    for f in FORMATS {
        on_gc7000(true, || {
            let what = format!("0x{:x}", f.internal);
            let rb = new_rb(f.internal, W, H);
            let l = layout(W, H);
            let m = renderbuffer(rb).mem;
            assert!(l.is_super_tiled() && m.size >= l.bytes as usize, "{what}: the owned layout's bytes");
            assert_eq!(m.gpu % u64::from(l.align), 0, "{what}: on the layout's alignment");
            fbo(f, rb, W, H);

            let kicks0 = kicks();
            // SAFETY: plain GL calls.
            unsafe {
                glClearDepthf(0.5);
                glClearStencil(3);
                glClear(f.mask());
                glFinish();
            }
            assert_eq!(err(), GL_NO_ERROR, "{what}: the clear");
            let c = writes_since(kicks0);
            let mut at = all(&c, pe_pipe_depth_addr(0));
            for r in [GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1)] {
                at.extend(all(&c, r).into_iter().filter(|&v| v != 0));
            }
            assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == m.gpu), "{what}: the clear writes {at:x?}");

            let w = draw(f, program(FS), W, H);
            assert_in_place(&w, &m, l.level[0].pitch, &what);
            let writes_depth = last(&w, GC_PE_DEPTH_CONFIG).unwrap() & GC_PE_DEPTH_WRITE_ENABLE != 0;
            assert_eq!(writes_depth, f.depth, "{what}: depth is written only where there is a depth attachment");
            assert!(!cached(f, rb), "{what}: ds_cache holds no surface of it");
        });
    }
}

/// Two framebuffers with a depth renderbuffer each, and a third sharing the
/// first's: every draw names its own object's storage, and the contents are
/// where they were after every switch.
#[test]
fn contents_persist_over_framebuffer_switches_and_sharing() {
    for f in FORMATS {
        on_gc7000(true, || {
            let (a, b) = (new_rb(f.internal, W, H), new_rb(f.internal, W, H));
            let fbs = [(fbo(f, a, W, H), a), (fbo(f, b, W, H), b), (fbo(f, a, W, H), a)];
            let (ma, mb) = (renderbuffer(a).mem, renderbuffer(b).mem);
            assert_ne!(ma.gpu, mb.gpu);
            let (pa, pb) = (pattern(W, H, 1), pattern(W, H, 2));
            put(&ma, W, H, &pa);
            put(&mb, W, H, &pb);
            let prog = program(FS);
            for turn in 0..2 {
                for (k, &(fb, rb)) in fbs.iter().enumerate() {
                    let what = format!("0x{:x}, turn {turn}, framebuffer {k}", f.internal);
                    // SAFETY: a plain GL call.
                    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
                    let w = draw(f, prog, W, H);
                    assert_in_place(&w, &renderbuffer(rb).mem, layout(W, H).level[0].pitch, &what);
                    assert_words(&words(&ma, W, H), &pa, &what);
                    assert_words(&words(&mb, W, H), &pb, &what);
                }
            }
            assert!(!cached(f, a) && !cached(f, b), "0x{:x}: ds_cache holds no surface", f.internal);
        });
    }
}

/// More live depth renderbuffers than `ds_cache` has surfaces: each keeps
/// its contents in its own storage, so no draw is refused.
#[test]
fn more_depth_renderbuffers_than_ds_cache_has_surfaces_are_drawn() {
    on_gc7000(true, || {
        let first = new_rb(D24S8.internal, 16, 16);
        fbo(D24S8, first, 16, 16);
        let prog = program(FS);
        for k in 0..ds_cache::ENTRIES + 4 {
            let rb = new_rb(D24S8.internal, 16, 16);
            // SAFETY: a plain GL call.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, D24S8.point, GL_RENDERBUFFER, rb) };
            let w = draw(D24S8, prog, 16, 16);
            assert_in_place(&w, &renderbuffer(rb).mem, layout(16, 16).level[0].pitch, &format!("renderbuffer {k}"));
            assert!(!cached(D24S8, rb), "renderbuffer {k}");
        }
    });
}

/// Renderbuffer to renderbuffer in every format: whole, scaled, flipped, and
/// one plane of a two-plane format; the other plane and the pixels outside
/// stay, and the source is only read.
#[test]
fn blits_between_owned_renderbuffers_move_the_storage_s_values() {
    let part = [8, 4, 40, 36];
    for f in FORMATS {
        on_gc7000(true, || {
            let (a, b) = (new_rb(f.internal, W, H), new_rb(f.internal, W, H));
            let (fa, fb) = (fbo(f, a, W, H), fbo(f, b, W, H));
            let (ma, mb) = (renderbuffer(a).mem, renderbuffer(b).mem);
            let (pa, pb) = (pattern(W, H, 3), pattern(W, H, 4));
            put(&ma, W, H, &pa);
            for mask in [f.mask(), GL_DEPTH_BUFFER_BIT, GL_STENCIL_BUFFER_BIT] {
                if mask & !f.mask() != 0 {
                    continue;
                }
                for (s, d) in [(WHOLE, WHOLE), (part, [0, 0, 64, 16]), (part, [50, 36, 18, 4])] {
                    let what = format!("0x{:x}, mask 0x{mask:x}, {s:?} -> {d:?}", f.internal);
                    put(&mb, W, H, &pb);
                    blit(fa, fb, s, d, mask);
                    assert_words(&words(&mb, W, H), &model(&pa, &pb, s, d, mask), &what);
                    assert_words(&words(&ma, W, H), &pa, &what);
                }
            }
            assert!(!cached(f, a) && !cached(f, b), "0x{:x}: ds_cache holds no surface", f.internal);
        });
    }
}

/// A renderbuffer to a depth-stencil texture of its format and back into
/// another renderbuffer, each plane alone and both.
#[test]
fn blits_between_a_renderbuffer_and_a_depth_texture_move_both_planes() {
    for (internal, type_) in
        [(GL_DEPTH24_STENCIL8, GL_UNSIGNED_INT_24_8), (GL_DEPTH32F_STENCIL8, GL_FLOAT_32_UNSIGNED_INT_24_8_REV)]
    {
        let f = Format { internal, ..D24S8 };
        for mask in [f.mask(), GL_DEPTH_BUFFER_BIT, GL_STENCIL_BUFFER_BIT] {
            on_gc7000(true, || {
                let what = format!("0x{internal:x} type 0x{type_:x}, mask 0x{mask:x}");
                let (a, b) = (new_rb(internal, W, H), new_rb(internal, W, H));
                let (fa, fb) = (fbo(f, a, W, H), fbo(f, b, W, H));
                let (mut tex, mut ft) = (0, 0);
                // SAFETY: plain GL calls.
                unsafe {
                    glGenTextures(1, &mut tex);
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glTexStorage2D(GL_TEXTURE_2D, 1, internal, W as GLsizei, H as GLsizei);
                    glGenFramebuffers(1, &mut ft);
                    glBindFramebuffer(GL_FRAMEBUFFER, ft);
                    glFramebufferTexture2D(GL_FRAMEBUFFER, f.point, GL_TEXTURE_2D, tex, 0);
                    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}");
                }
                let (ma, mb) = (renderbuffer(a).mem, renderbuffer(b).mem);
                let (pa, pb) = (pattern(W, H, 5), pattern(W, H, 6));
                put(&ma, W, H, &pa);
                put(&mb, W, H, &pb);
                blit(fa, ft, WHOLE, WHOLE, mask);
                let in_tex = words(&texture_mem(tex), W, H);
                assert_words(&in_tex, &model(&pa, &vec![0; pa.len()], WHOLE, WHOLE, mask), &what);
                blit(ft, fb, WHOLE, WHOLE, mask);
                assert_words(&words(&mb, W, H), &model(&pa, &pb, WHOLE, WHOLE, mask), &what);
                assert!(!cached(f, a) && !cached(f, b), "{what}: ds_cache holds no surface");
            });
        }
    }
}

/// New storage of another size replaces the old, which is freed; so is a
/// deleted renderbuffer's.
#[test]
fn respecified_and_deleted_storage_is_freed() {
    on_gc7000(true, || {
        let live = |gpu: u64| with_platform(|p| p.allocs.contains_key(&gpu));
        let rb = new_rb(D24S8.internal, W, H);
        let old = renderbuffer(rb).mem.gpu;
        assert!(live(old));
        // SAFETY: plain GL calls on a live name.
        unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_STENCIL_INDEX8, 130, 65) };
        let m = renderbuffer(rb).mem;
        assert!(m.size >= layout(130, 65).bytes as usize && !live(old) && live(m.gpu));
        // SAFETY: as above.
        unsafe { glDeleteRenderbuffers(1, &rb) };
        assert!(!live(m.gpu) && err() == GL_NO_ERROR);
    });
}

/// With owned storage off a depth renderbuffer has no storage of its own:
/// `ds_cache` keeps its surface, as before.
#[test]
fn with_owned_storage_off_ds_cache_holds_the_surface() {
    for f in FORMATS {
        on_gc7000(false, || {
            let rb = new_rb(f.internal, W, H);
            fbo(f, rb, W, H);
            assert!(renderbuffer(rb).mem.cpu.is_null(), "0x{:x}: no storage", f.internal);
            draw(f, program(FS), W, H);
            assert!(cached(f, rb), "0x{:x}: ds_cache's surface", f.internal);
        });
    }
}
