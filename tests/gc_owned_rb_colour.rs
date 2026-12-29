// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): a
//! single-sampled colour renderbuffer is one owned TILED resource (issue
//! #24, plan #583 item owned-rb-colour; docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` glRenderbufferStorage asks the
//! back end for the layout of one 2D level of the renderbuffer's surface
//! texels (`hooks::owned_layout`), as Mesa's
//! `etna_renderbuffer_alloc_storage` makes one `etna_resource`: the storage
//! is the layout's bytes on its alignment, and no linear rows exist. For
//! RGBA8, RGB565, RGBA4, SRGB8_ALPHA8, RGB10_A2, RGBA16F, RG32I, RGBA32I
//! and RGBA32UI this file checks:
//!
//! - the storage: at least the owned layout's bytes, on its alignment;
//! - a clear and a draw: taken, nothing refused, the pixel engine's colour
//!   address the renderbuffer's storage, TILED (not super-tiled) at the
//!   layout's row pitch, and no 64-bit shadow tiled in or out
//!   (`vivante::wide_target::counts()` stays as it was);
//! - glReadPixels, glCopyTexImage2D, and glBlitFramebuffer from the
//!   renderbuffer into a texture and from the texture into a second
//!   renderbuffer: the same pixels, the same GL errors and the same texels
//!   of the second renderbuffer as with owned storage off, where the
//!   renderbuffers are linear. With owned on, the first renderbuffer's
//!   texels are placed TILED (`owned::write_rect`) and the second's are
//!   read back untiled (`owned::read_rect`); with it off both are linear
//!   rows at the renderbuffer's pitch.
//!
//! The stand-in GPU executes nothing: what the pixel engine writes at those
//! addresses is the X2 run's to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_rb_colour
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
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

/// How a format's pixels are read and written by the test.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    /// Normalised (or sRGB) bytes: glReadPixels RGBA / UNSIGNED_BYTE.
    Unorm,
    /// Half floats: RGBA / FLOAT.
    Half,
    /// Signed integers: RGBA_INTEGER / INT.
    Int,
    /// Unsigned integers: RGBA_INTEGER / UNSIGNED_INT.
    Uint,
}

#[derive(Clone, Copy, Debug)]
struct Format {
    name: &'static str,
    internal: GLenum,
    /// Bytes a pixel of the surface the renderbuffer is stored in.
    bpp: u32,
    class: Class,
    /// The internal format glCopyTexImage2D is asked for.
    copy: GLenum,
}

const FORMATS: [Format; 9] = [
    Format { name: "RGBA8", internal: GL_RGBA8, bpp: 4, class: Class::Unorm, copy: GL_RGBA },
    Format { name: "RGB565", internal: GL_RGB565, bpp: 4, class: Class::Unorm, copy: GL_RGB },
    Format { name: "RGBA4", internal: GL_RGBA4, bpp: 4, class: Class::Unorm, copy: GL_RGBA },
    Format { name: "SRGB8_ALPHA8", internal: GL_SRGB8_ALPHA8, bpp: 4, class: Class::Unorm, copy: GL_SRGB8_ALPHA8 },
    Format { name: "RGB10_A2", internal: GL_RGB10_A2, bpp: 4, class: Class::Unorm, copy: GL_RGB10_A2 },
    Format { name: "RGBA16F", internal: GL_RGBA16F, bpp: 8, class: Class::Half, copy: GL_RGBA16F },
    Format { name: "RG32I", internal: GL_RG32I, bpp: 8, class: Class::Int, copy: GL_RG32I },
    Format { name: "RGBA32I", internal: GL_RGBA32I, bpp: 16, class: Class::Int, copy: GL_RGBA32I },
    Format { name: "RGBA32UI", internal: GL_RGBA32UI, bpp: 16, class: Class::Uint, copy: GL_RGBA32UI },
];

impl Format {
    fn read_pair(self) -> (GLenum, GLenum, usize) {
        match self.class {
            Class::Unorm => (GL_RGBA, GL_UNSIGNED_BYTE, 4),
            Class::Half => (GL_RGBA, GL_FLOAT, 16),
            Class::Int => (GL_RGBA_INTEGER, GL_INT, 16),
            Class::Uint => (GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16),
        }
    }

    fn fs(self) -> &'static str {
        match self.class {
            Class::Unorm | Class::Half => {
                "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                 void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n"
            }
            Class::Int => {
                "#version 300 es\nlayout(location = 0) out highp ivec4 o;\n\
                 void main() { o = ivec4(-3, 7, 0x12345678, -1); }\n"
            }
            Class::Uint => {
                "#version 300 es\nlayout(location = 0) out highp uvec4 o;\n\
                 void main() { o = uvec4(3u, 0xffffffffu, 0x12345678u, 1u); }\n"
            }
        }
    }

    /// The owned layout of a `w` x `h` renderbuffer of this format.
    fn layout(self, w: u32, h: u32) -> owned::Layout {
        owned::owned_layout(Kind::Tex2D, self.bpp, w, h, 1, 1, owned::PAD_X).expect("an owned layout")
    }

    /// The texels the first renderbuffer is filled with: arbitrary bytes,
    /// and for half floats finite values of [0.5, 1).
    fn pattern(self, w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h * self.bpp) as usize);
        for y in 0..h {
            for x in 0..w {
                for k in 0..self.bpp {
                    let v = (x * 7 + y * 13 + k * 29 + 5) as u8;
                    out.push(v);
                }
                if self.class == Class::Half {
                    let at = out.len() - self.bpp as usize;
                    for c in 0..4 {
                        let h16 = 0x3800u16 | ((x * 31 + y * 17 + c * 101) as u16 & 0x3ff);
                        out[at + 2 * c as usize..at + 2 * c as usize + 2].copy_from_slice(&h16.to_le_bytes());
                    }
                }
            }
        }
        out
    }
}

/* ---- the objects --------------------------------------------------------- */

const W: u32 = 21;
const H: u32 = 9;

fn rb_slot(name: GLuint) -> GLuint {
    let ctx = yakogl::gl::context::current().expect("a current context");
    names::slot_of(ctx, NameKind::Renderbuffer, name).expect("a renderbuffer")
}

/// The storage of renderbuffer `name`: its descriptor and row pitch in
/// pixels (`GlRenderbuffer::pitch`, the pair-padded width where 0).
fn rb_storage(name: GLuint) -> (OsalGpuMem, u32) {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let rb = ctx.renderbuffer_object(rb_slot(name)).expect("a renderbuffer object");
    let pitch = if rb.pitch != 0 { rb.pitch } else { (rb.width + 1) & !1 };
    (rb.mem, pitch)
}

fn storage_bytes<'a>(m: &OsalGpuMem) -> &'a mut [u8] {
    assert!(!m.cpu.is_null() && m.size != 0, "the renderbuffer has storage");
    // SAFETY: the stand-in's allocation of `size` bytes, leaked at the end.
    unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }
}

/// Put `px` (W x H texels) into renderbuffer `name`'s storage as the back
/// end would hold them: tiled in the owned layout, else linear rows.
fn fill(f: Format, name: GLuint, owned_on: bool, px: &[u8]) {
    let (m, pitch) = rb_storage(name);
    let st = storage_bytes(&m);
    let row = (W * f.bpp) as usize;
    if owned_on {
        owned::write_rect(&f.layout(W, H), st, 0, 0, 0, 0, W, H, px, row);
    } else {
        for y in 0..H as usize {
            let at = y * (pitch * f.bpp) as usize;
            st[at..at + row].copy_from_slice(&px[y * row..(y + 1) * row]);
        }
    }
}

/// Renderbuffer `name`'s W x H texels, untiled or as linear rows.
fn texels(f: Format, name: GLuint, owned_on: bool) -> Vec<u8> {
    let (m, pitch) = rb_storage(name);
    let st = storage_bytes(&m);
    let row = (W * f.bpp) as usize;
    let mut out = vec![0u8; row * H as usize];
    if owned_on {
        owned::read_rect(&f.layout(W, H), st, 0, 0, 0, 0, W, H, &mut out, row);
    } else {
        for y in 0..H as usize {
            let at = y * (pitch * f.bpp) as usize;
            out[y * row..(y + 1) * row].copy_from_slice(&st[at..at + row]);
        }
    }
    out
}

/// A new W x H renderbuffer of `f` on a new framebuffer, left bound.
fn rb_fbo(f: Format) -> (GLuint, GLuint) {
    let (mut rb, mut fb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, f.internal, W as GLsizei, H as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: glRenderbufferStorage", f.name);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{}: status 0x{status:x}", f.name);
    }
    (rb, fb)
}

/// A framebuffer with level 0 of 2D texture `tex` attached, left bound.
fn tex_fbo(tex: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    }
    fb
}

/// glReadPixels of the whole W x H of the bound read framebuffer: the
/// error and the bytes.
fn read(f: Format) -> (GLenum, Vec<u8>) {
    let (format, type_, bpp) = f.read_pair();
    let mut out = vec![0u8; W as usize * H as usize * bpp];
    // SAFETY: `out` holds W x H pixels of the pair's size (pack alignment 4
    // divides every row of them).
    unsafe {
        glReadPixels(0, 0, W as GLsizei, H as GLsizei, format, type_, out.as_mut_ptr() as *mut c_void);
    }
    (err(), out)
}

/// What a run gives that must not depend on owned storage.
#[derive(Debug, PartialEq)]
struct Seen {
    read: (GLenum, Vec<u8>),
    copy_err: GLenum,
    copied: Option<(GLenum, Vec<u8>)>,
    blit_in: (GLenum, Vec<u8>),
    blit_out: (GLenum, Vec<u8>),
    second: Vec<u8>,
}

/// Fill a renderbuffer, read it back, copy it into a texture, blit it into
/// a texture and that texture into a second renderbuffer.
fn transfers(f: Format, owned_on: bool) -> Seen {
    let (rb, fb) = rb_fbo(f);
    fill(f, rb, owned_on, &f.pattern(W, H));
    let read_back = read(f);

    /* glCopyTexImage2D from the renderbuffer */
    let mut copy_tex = 0;
    // SAFETY: plain GL calls.
    let copy_err = unsafe {
        glGenTextures(1, &mut copy_tex);
        glBindTexture(GL_TEXTURE_2D, copy_tex);
        glCopyTexImage2D(GL_TEXTURE_2D, 0, f.copy, 0, 0, W as GLsizei, H as GLsizei, 0);
        glGetError()
    };
    let copied = (copy_err == GL_NO_ERROR).then(|| {
        tex_fbo(copy_tex);
        read(f)
    });

    /* glBlitFramebuffer: the renderbuffer into a texture of its format */
    let mut tex = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, f.internal, W as GLsizei, H as GLsizei);
        assert_eq!(glGetError(), GL_NO_ERROR, "{}: the blit texture", f.name);
    }
    let tfb = tex_fbo(tex);
    let blit = |from: GLuint, to: GLuint| {
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
            let (w, h) = (W as GLint, H as GLint);
            glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            let e = glGetError();
            glBindFramebuffer(GL_FRAMEBUFFER, to);
            e
        }
    };
    let e = blit(fb, tfb);
    assert_eq!(e, GL_NO_ERROR, "{}: blit into the texture", f.name);
    let blit_in = read(f);

    /* ... and the texture into a second renderbuffer */
    let (rb2, fb2) = rb_fbo(f);
    let e = blit(tfb, fb2);
    assert_eq!(e, GL_NO_ERROR, "{}: blit into the second renderbuffer", f.name);
    let blit_out = read(f);
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    Seen { read: read_back, copy_err, copied, blit_in, blit_out, second: texels(f, rb2, owned_on) }
}

/* ---- the cases ----------------------------------------------------------- */

/// Each format's renderbuffer storage is the owned layout's, and a clear
/// and a draw render into it in place, TILED, with no shadow.
#[test]
fn an_owned_colour_renderbuffer_is_rendered_in_place() {
    for f in FORMATS {
        on_gc7000(true, || {
            let what = f.name;
            let shadows0 = yakogl::vivante::wide_target::counts();
            let (rb, _) = rb_fbo(f);
            let (m, pitch) = rb_storage(rb);
            let l = f.layout(W, H);
            assert!(m.size >= l.bytes as usize, "{what}: {} bytes, the owned layout's {}", m.size, l.bytes);
            assert_eq!(m.gpu % u64::from(l.align), 0, "{what}: the storage on the layout's alignment");
            assert_eq!(pitch, l.level[0].pitch / f.bpp, "{what}: the renderbuffer's pitch is the layout's row");
            let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());

            /* a clear */
            let kicks0 = kicks();
            // SAFETY: plain GL calls; four values each.
            unsafe {
                match f.class {
                    Class::Unorm | Class::Half => {
                        glClearColor(0.25, 0.5, 0.75, 1.0);
                        glClear(GL_COLOR_BUFFER_BIT);
                    }
                    Class::Int => glClearBufferiv(GL_COLOR, 0, [1, -2, 3, -4].as_ptr()),
                    Class::Uint => glClearBufferuiv(GL_COLOR, 0, [1, 2, 3, 4].as_ptr()),
                }
                assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the clear");
                glFinish();
            }
            let c = writes_since(kicks0);
            assert!(kicks() > kicks0, "{what}: the clear is submitted");
            let rt0 = all(&c, pe_pipe_color_addr(0));
            assert!(rt0.iter().all(|&v| v == m.gpu as u32), "{what}: the clear's RT0 {rt0:x?}, storage 0x{:x}", m.gpu);

            /* a draw */
            let prog = program(f.fs());
            let kicks0 = kicks();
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
            let w = writes_since(kicks0);
            assert!(!w.is_empty(), "{what}: the draw is recorded and submitted");
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: nothing refused");
            assert_eq!(last(&w, pe_pipe_color_addr(0)), Some(m.gpu as u32), "{what}: RT0 is the renderbuffer");
            assert_eq!(last(&w, pe_pipe_color_addr(1)), Some(m.gpu as u32), "{what}: both pixel pipes");
            assert_eq!(last(&w, GC_PE_COLOR_STRIDE), Some(l.level[0].pitch), "{what}: the layout's row pitch");
            let color = last(&w, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
            assert_eq!(color & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: TILED, not super-tiled");
            if f.bpp == 16 {
                /* the B,A plane after the R,G plane, as an owned texture's */
                let plane1 = m.gpu + u64::from(l.second_plane_offset(0).expect("two planes"));
                assert_eq!(last(&w, pe_rt_addr_8_pipe(1, 0)), Some(plane1 as u32), "{what}: RT1 is plane 1");
            }
            assert_eq!(yakogl::vivante::wide_target::counts(), shadows0, "{what}: no shadow tiled in or out");
            assert_eq!(shadows0, (0, 0), "{what}: no shadow before either");
        });
    }
}

/// glReadPixels, glCopyTexImage2D and glBlitFramebuffer give the same
/// pixels from and into an owned renderbuffer as from and into a linear
/// one, and the second renderbuffer's texels are the same.
#[test]
fn owned_colour_renderbuffers_read_copy_and_blit_as_linear_ones() {
    for f in FORMATS {
        let linear = on_gc7000(false, || transfers(f, false));
        let (tiled, shadows) = on_gc7000(true, || {
            let s0 = yakogl::vivante::wide_target::counts();
            let seen = transfers(f, true);
            (seen, (s0, yakogl::vivante::wide_target::counts()))
        });
        let what = f.name;
        assert_eq!(linear.read.0, GL_NO_ERROR, "{what}: glReadPixels");
        assert_eq!(tiled.read, linear.read, "{what}: glReadPixels");
        assert_eq!(tiled.copy_err, linear.copy_err, "{what}: glCopyTexImage2D's error");
        assert_eq!(tiled.copied, linear.copied, "{what}: the copied texels");
        assert_eq!(tiled.blit_in, linear.blit_in, "{what}: the blit into the texture");
        assert_eq!(tiled.blit_out, linear.blit_out, "{what}: the blit into the second renderbuffer");
        assert_eq!(tiled.second, linear.second, "{what}: the second renderbuffer's texels");
        assert_ne!(tiled.second, vec![0u8; tiled.second.len()], "{what}: the blit wrote the second renderbuffer");
        assert_eq!(shadows.1, shadows.0, "{what}: no shadow tiled in or out");
        assert_eq!(shadows.0, (0, 0), "{what}: no shadow before either");
    }
}

/// With owned storage off a colour renderbuffer keeps its linear rows: the
/// pitch is not the owned layout's.
#[test]
fn a_renderbuffer_stays_linear_with_owned_storage_off() {
    on_gc7000(false, || {
        let f = FORMATS[0];
        let (rb, _) = rb_fbo(f);
        let (m, pitch) = rb_storage(rb);
        assert!(m.size != 0, "storage");
        assert_ne!(pitch, f.layout(W, H).level[0].pitch / f.bpp, "linear rows, not the 16-padded tiled row");
        assert_eq!(err(), GL_NO_ERROR);
    });
}
