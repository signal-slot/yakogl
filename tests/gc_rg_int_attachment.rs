// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//! GC7000UL (i.MX8MP, measured on the X2 board family): the R and RG integer
//! formats (R8I .. RG32UI) as **texture** colour attachments, family
//! gc-rg-int-attachment (tools/cts/x2-gles3-families/, issue #24).
//!
//! Since gc-narrow-flip the GC mask (`GC_SAMPLED_TEXFMTS`) holds the narrow
//! integer classes (R8I, R8UI, RG8I, RG8UI, R16I, R16UI, RG16I, RG16UI), so a
//! texture of those formats is stored packed in its own class, not widened
//! into RGBA8I/RGBA16I. The GL core's `integer_texture_surface`
//! (src/gl/framebuffer.rs) knew the 32-bit R/RG classes and the four-channel
//! ones but not these eight, so such a texture had no surface: the
//! framebuffer was GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT (dEQP
//! fbo.completeness.renderable.texture.color0.r8i ..) and every fbo.color /
//! fbo.render / fbo.invalidate case of the format failed before drawing.
//! The PE draws each of them (`GC_INTEGER_RT_FORMATS`, the renderbuffers of
//! the same formats: tests/es3_int_rt_gc.rs), and the class has the
//! surface's own texel size, so the texture is drawn in place.
//!
//! What this file pins, for each of the twelve R/RG integer formats as a
//! texture attachment (2D through glTexImage2D and glTexStorage2D, a 2D
//! array layer, a 3D slice, a cube face, a level past 0):
//!
//! - glCheckFramebufferStatus is GL_FRAMEBUFFER_COMPLETE, and the
//!   attachment's component type and sizes are the format's;
//! - a glClearBuffer{i,ui}v and a draw reach the PE with the format's
//!   PE_COLOR_FORMAT and output mode, at the texture level's address and
//!   pitch, and the colour reads back through glReadPixels(GL_RGBA_INTEGER)
//!   as the format's channels, then 0, 0, 1.
//!
//! The GPU is modelled as in tests/es3_int32_rt_gc.rs: the stand-in OSAL's
//! submit stores the colour into the surface the stream names. That checks
//! the GL core's completeness, the surface the attachment maps to, the
//! storage layout and the read path, not that the PE stores the integers:
//! that is the board's (docs/es3/int-rt-gc.md, "For the board").
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_rg_int_attachment
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{pe_color_format, GC_INTEGER_RT_FORMATS};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;
use yakogl::vivante::shader::ps_color_output_mode;

/// The online compiler's store is one static for the process: every test
/// takes this one lock (as tests/es3_int_rt_gc.rs).
static STORE: Mutex<()> = Mutex::new(());

/// The value of `#define <name>` in driver/src/vivante/hw/state_3d.xml.h.
fn rnndb(name: &str) -> u32 {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/state_3d.xml.h");
    let text = std::fs::read_to_string(path).expect("the vendored rnndb header");
    let line = text
        .lines()
        .find(|l| l.split_whitespace().nth(1) == Some(name) && l.starts_with("#define"))
        .unwrap_or_else(|| panic!("{name} is in state_3d.xml.h"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

/* ---- the twelve formats ---------------------------------------------------- */

/// An R or RG integer format: the GL name, its surface, the texel class the
/// GC stores it in, channels, bits a channel and sign.
struct RgInt {
    internal: GLenum,
    surf: u8,
    class: u8,
    channels: usize,
    bits: u32,
    signed: bool,
}

const fn f(internal: GLenum, surf: u8, class: u8, channels: usize, bits: u32, signed: bool) -> RgInt {
    RgInt { internal, surf, class, channels, bits, signed }
}

const FORMATS: [RgInt; 12] = [
    f(GL_R8I, GLES_SURF_R8I, GLES_TEXFMT_R8I, 1, 8, true),
    f(GL_R8UI, GLES_SURF_R8UI, GLES_TEXFMT_R8UI, 1, 8, false),
    f(GL_R16I, GLES_SURF_R16I, GLES_TEXFMT_R16I, 1, 16, true),
    f(GL_R16UI, GLES_SURF_R16UI, GLES_TEXFMT_R16UI, 1, 16, false),
    f(GL_R32I, GLES_SURF_R32I, GLES_TEXFMT_R32I, 1, 32, true),
    f(GL_R32UI, GLES_SURF_R32UI, GLES_TEXFMT_R32UI, 1, 32, false),
    f(GL_RG8I, GLES_SURF_RG8I, GLES_TEXFMT_RG8I, 2, 8, true),
    f(GL_RG8UI, GLES_SURF_RG8UI, GLES_TEXFMT_RG8UI, 2, 8, false),
    f(GL_RG16I, GLES_SURF_RG16I, GLES_TEXFMT_RG16I, 2, 16, true),
    f(GL_RG16UI, GLES_SURF_RG16UI, GLES_TEXFMT_RG16UI, 2, 16, false),
    f(GL_RG32I, GLES_SURF_RG32I, GLES_TEXFMT_RG32I, 2, 32, true),
    f(GL_RG32UI, GLES_SURF_RG32UI, GLES_TEXFMT_RG32UI, 2, 32, false),
];

impl RgInt {
    fn name(&self) -> &'static str {
        gles_surf_name(self.surf)
    }

    fn bytes(&self) -> u32 {
        self.channels as u32 * self.bits / 8
    }

    fn format(&self) -> GLenum {
        if self.channels == 1 {
            GL_RED_INTEGER
        } else {
            GL_RG_INTEGER
        }
    }

    /// The pixel type of the format's own upload (ES 3.0 table 3.2).
    fn ty(&self) -> GLenum {
        match (self.bits, self.signed) {
            (8, true) => GL_BYTE,
            (8, false) => GL_UNSIGNED_BYTE,
            (16, true) => GL_SHORT,
            (16, false) => GL_UNSIGNED_SHORT,
            (_, true) => GL_INT,
            (_, false) => GL_UNSIGNED_INT,
        }
    }

    /// A colour at the edges of the format's range: the most negative and
    /// largest values for the signed ones, the largest and one past the
    /// sign bit for the unsigned ones (a float or sign-confused path gets
    /// either wrong). Only the first `channels` matter.
    fn colour(&self) -> [u32; 4] {
        let b = self.bits;
        let max_u: u32 = if b == 32 { u32::MAX } else { (1u32 << b) - 1 };
        if self.signed {
            let min = if b == 32 { i32::MIN } else { -(1i32 << (b - 1)) };
            let max = if b == 32 { i32::MAX } else { (1i32 << (b - 1)) - 1 };
            [min as u32, max as u32, (-5i32) as u32, 9]
        } else {
            [max_u, 1u32 << (b - 1), 5, 9]
        }
    }

    /// The pixel the modelled PE stores for `c`: the first `channels`
    /// values, each truncated to the channel's width, little-endian.
    fn pixel(&self, c: [u32; 4]) -> Vec<u8> {
        let n = (self.bits / 8) as usize;
        c[..self.channels].iter().flat_map(|v| v.to_le_bytes()[..n].to_vec()).collect()
    }

    /// What glReadPixels(GL_RGBA_INTEGER) returns for a pixel stored from `c`:
    /// the channels the format has (sign-extended for a signed one), then 0
    /// and alpha 1 (ES 3.0 4.3.1).
    fn read_as(&self, c: [u32; 4]) -> [u32; 4] {
        let mut v = [0, 0, 0, 1];
        for (i, x) in c[..self.channels].iter().enumerate() {
            let sh = 32 - self.bits;
            v[i] = if self.signed { (((*x << sh) as i32) >> sh) as u32 } else { (*x << sh) >> sh };
        }
        v
    }

    /// A fragment shader writing the constant colour.
    fn fs(&self, c: [u32; 4]) -> String {
        let one = if self.signed {
            let c = c.map(|v| v as i32);
            format!("ivec4({}, {}, {}, {})", c[0], c[1], c[2], c[3]).replace("-2147483648", "(-2147483647 - 1)")
        } else {
            format!("uvec4({}u, {}u, {}u, {}u)", c[0], c[1], c[2], c[3])
        };
        let ty = if self.signed { "ivec4" } else { "uvec4" };
        format!("#version 300 es\nlayout(location = 0) out highp {ty} o;\nvoid main() {{ o = {one}; }}\n")
    }
}

/* ---- the stand-in OSAL: host memory, every stream, a model of the PE ------ */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// While set, every kick that names a colour surface gets `(w, h, bytes
    /// a pixel, pixel)` stored into it: linear at the stream's stride for 4
    /// bytes a pixel, 4x4-tiled for 8 (the shadow).
    model: Option<(u32, u32, u32, Vec<u8>)>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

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
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide at 8
/// bytes a pixel: written here from the hardware's layout, not taken from
/// `wide_target.rs`, so that a wrong copy there shows.
fn tiled_byte(x: u32, y: u32, tw: u32) -> usize {
    (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * 8
}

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
        let stream = words.to_vec();
        if let Some((w, h, bpp, pixel)) = p.model.clone() {
            let ws = writes(&stream);
            let addr = ws.iter().rev().find(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| *v as u64);
            let stride = ws.iter().rev().find(|(r, _)| *r == rnndb("VIVS_PE_COLOR_STRIDE")).map(|(_, v)| *v);
            if let (Some(addr), Some(stride)) = (addr, stride) {
                if let Some((base, mem)) = p.allocs.range_mut(..=addr).next_back().map(|(g, m)| (*g, m)) {
                    let off = (addr - base) as usize;
                    // SAFETY: the surface holds the target's pixels from `off` on.
                    let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
                    for y in 0..h {
                        for x in 0..w {
                            let at = off
                                + if bpp == 8 { tiled_byte(x, y, stride / 8) } else { (y * stride + x * bpp) as usize };
                            bytes[at..at + bpp as usize].copy_from_slice(&pixel);
                        }
                    }
                }
            }
        }
        p.kicks.push(stream);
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.model = None);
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
        /* leaked, not freed, as tests/gc_npot_repeat.rs: an address a static
         * still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers ------------------------------------------------------------ */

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

fn program(fs: &str) -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Draw the quad over the `w` x `h` viewport with `fs` and GL_BLEND on,
/// finish, and return the error and the writes of the streams submitted since.
fn draw(fs: &str, w: u32, h: u32) -> (GLenum, Vec<(u32, u32)>) {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    let e = unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(program(fs));
        /* ignored for an integer buffer (ES 3.0 4.1.8) */
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        e
    };
    (e, with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()))
}

/// glClearBufferiv / glClearBufferuiv of draw buffer 0 with `c`, finished;
/// the error and the writes of the streams submitted since.
fn clear(t: &RgInt, c: [u32; 4]) -> (GLenum, Vec<(u32, u32)>) {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: four values; plain GL calls.
    let e = unsafe {
        if t.signed {
            glClearBufferiv(GL_COLOR, 0, c.as_ptr() as *const GLint);
        } else {
            glClearBufferuiv(GL_COLOR, 0, c.as_ptr());
        }
        let e = glGetError();
        glFinish();
        e
    };
    (e, with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()))
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// The whole `w` x `h` target read back as GL_RGBA_INTEGER, as INT or
/// UNSIGNED_INT.
fn read(t: &RgInt, w: u32, h: u32) -> Vec<u32> {
    let mut buf = vec![0xdead_beefu32; (w * h) as usize * 4];
    let ty = if t.signed { GL_INT } else { GL_UNSIGNED_INT };
    // SAFETY: the buffer holds w * h pixels of four 32-bit words.
    unsafe { glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA_INTEGER, ty, buf.as_mut_ptr() as *mut _) };
    assert_eq!(err(), GL_NO_ERROR, "{}: glReadPixels", t.name());
    buf
}

fn assert_read_back(t: &RgInt, what: &str, w: u32, h: u32, c: [u32; 4]) {
    let got = read(t, w, h);
    let want = t.read_as(c);
    for (i, px) in got.chunks(4).enumerate() {
        assert_eq!(px, want, "{} {what} {w}x{h}: pixel ({}, {})", t.name(), i as u32 % w, i as u32 / w);
    }
}

/// The PE words of a draw or a clear into `t`: its PE format (rnndb) in
/// FORMAT_EXT, its output mode, no unorm saturate, never blended.
fn assert_pe_words(t: &RgInt, what: &str, ws: &[(u32, u32)]) {
    let name = t.name();
    let color = last(ws, GC_PE_COLOR_FORMAT).unwrap_or_else(|| panic!("{name} {what}: nothing reached the PE"));
    let ext = rnndb("VIVS_PE_COLOR_FORMAT_FORMAT_EXT__MASK");
    assert_eq!((color & ext) >> ext.trailing_zeros(), pe_color_format(t.surf).0, "{name} {what}: FORMAT_EXT");
    let ctl_ext = last(ws, GC_PS_CONTROL_EXT).expect("PS_CONTROL_EXT");
    assert_eq!(ctl_ext & 0x7, ps_color_output_mode(t.surf), "{name} {what}: OUTPUT_MODE0");
    let ctl = last(ws, GC_PS_CONTROL).expect("PS_CONTROL");
    assert_eq!(ctl & GC_PS_CONTROL_SATURATE_RT0, 0, "{name} {what}: an integer is not saturated");
    assert_eq!(last(ws, GC_PE_ALPHA_CONFIG), Some(0), "{name} {what}: never blended");
}

/// How the texture under test is made and attached.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// glTexImage2D, level 0
    Image2d,
    /// glTexStorage2D, level 0
    Storage2d,
    /// glTexStorage2D with two levels, level 1 attached
    Level1,
    /// glTexImage3D(GL_TEXTURE_2D_ARRAY), three layers, layer 2
    ArrayLayer,
    /// glTexImage3D(GL_TEXTURE_3D), depth three, slice 1
    Slice3d,
    /// glTexImage2D on the six faces of a cube, +Z attached
    CubeFace,
}

const SHAPES: [Shape; 6] =
    [Shape::Image2d, Shape::Storage2d, Shape::Level1, Shape::ArrayLayer, Shape::Slice3d, Shape::CubeFace];

/// Make a `w` x `h` texture of `t` in `shape` (twice the size for
/// [`Shape::Level1`]), attach it at colour attachment 0 of a new
/// framebuffer with one draw buffer, and return the status. The texture's
/// filters are NEAREST (ES 3.0 3.8.13: an integer texture is complete only
/// so; completeness of the framebuffer does not ask it).
fn attach(t: &RgInt, shape: Shape, w: u32, h: u32) -> GLenum {
    let name = t.name();
    let (wi, hi) = (w as GLsizei, h as GLsizei);
    let (fmt, ty, ifmt) = (t.format(), t.ty(), t.internal as GLint);
    let null = core::ptr::null();
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        let mut tex = 0;
        glGenTextures(1, &mut tex);
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        match shape {
            Shape::Image2d | Shape::Storage2d | Shape::Level1 => {
                glBindTexture(GL_TEXTURE_2D, tex);
                match shape {
                    Shape::Image2d => glTexImage2D(GL_TEXTURE_2D, 0, ifmt, wi, hi, 0, fmt, ty, null),
                    Shape::Storage2d => glTexStorage2D(GL_TEXTURE_2D, 1, t.internal, wi, hi),
                    _ => glTexStorage2D(GL_TEXTURE_2D, 2, t.internal, 2 * wi, 2 * hi),
                }
                assert_eq!(glGetError(), GL_NO_ERROR, "{name} {shape:?}: the texture");
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                let level = if matches!(shape, Shape::Level1) { 1 } else { 0 };
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
            }
            Shape::ArrayLayer | Shape::Slice3d => {
                let target = if matches!(shape, Shape::ArrayLayer) { GL_TEXTURE_2D_ARRAY } else { GL_TEXTURE_3D };
                glBindTexture(target, tex);
                glTexImage3D(target, 0, ifmt, wi, hi, 3, 0, fmt, ty, null);
                assert_eq!(glGetError(), GL_NO_ERROR, "{name} {shape:?}: the texture");
                glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                let layer = if matches!(shape, Shape::ArrayLayer) { 2 } else { 1 };
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, layer);
            }
            Shape::CubeFace => {
                glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
                for face in 0..6 {
                    glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, 0, ifmt, wi, wi, 0, fmt, ty, null);
                }
                assert_eq!(glGetError(), GL_NO_ERROR, "{name} {shape:?}: the texture");
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_Z, tex, 0);
            }
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{name} {shape:?}: the attachment itself");
        let buf = GL_COLOR_ATTACHMENT0;
        glDrawBuffers(1, &buf);
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    }
}

/// The size a shape is drawn at: a cube face is square.
fn size(shape: Shape, w: u32, h: u32) -> (u32, u32) {
    if matches!(shape, Shape::CubeFace) {
        (w, w)
    } else {
        (w, h)
    }
}

/// A tile-aligned size and one that is odd both ways (the even-padded row
/// pitch of a 1- and 2-byte surface).
const SIZES: [(u32, u32); 2] = [(16, 16), (17, 13)];

/* ---- the tests ------------------------------------------------------------- */

/// The twelve are stored in their own class on the GC (`GC_SAMPLED_TEXFMTS`)
/// at the surface's texel size, and the PE draws each surface.
#[test]
fn each_class_is_stored_and_its_surface_is_drawn() {
    for t in &FORMATS {
        let name = t.name();
        assert_ne!(GC_SAMPLED_TEXFMTS & gles_texfmt_bit(t.class), 0, "{name}: stored in its own class");
        assert_eq!(gles_texfmt_bytes(t.class), t.bytes(), "{name}: the class's texel size");
        assert_eq!(gles_surf_bytes_per_pixel(t.surf), t.bytes(), "{name}: the surface's pixel size");
        assert_ne!(GC_INTEGER_RT_FORMATS & (1u32 << (t.surf - GLES_SURF_INT_FIRST)), 0, "{name}: drawn");
        assert!(rt_format_drawable(t.surf), "{name}");
        let layout = gles_surf_int_layout(t.surf).expect("an integer layout");
        assert_eq!((usize::from(layout.channels), layout.signed), (t.channels, t.signed), "{name}");
    }
}

/// Each format as a texture attachment, in every shape: complete (dEQP
/// fbo.completeness.renderable.texture.color0.*), and the attachment
/// reports the format's component type and sizes.
#[test]
fn a_texture_of_each_is_a_complete_attachment() {
    for t in &FORMATS {
        for shape in SHAPES {
            on_gc7000(|| {
                let name = t.name();
                assert_eq!(attach(t, shape, 16, 16), GL_FRAMEBUFFER_COMPLETE, "{name} {shape:?}: complete");
                let q = |pname: GLenum| -> GLint {
                    let mut v = -1;
                    // SAFETY: one GLint out.
                    unsafe {
                        glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, pname, &mut v)
                    };
                    v
                };
                let ct = if t.signed { GL_INT } else { GL_UNSIGNED_INT };
                assert_eq!(q(GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE), ct as GLint, "{name} {shape:?}");
                let want_g = if t.channels == 2 { t.bits as GLint } else { 0 };
                assert_eq!(q(GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE), t.bits as GLint, "{name} {shape:?}: red");
                assert_eq!(q(GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE), want_g, "{name} {shape:?}: green");
                assert_eq!(q(GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE), 0, "{name} {shape:?}: alpha");
                assert_eq!(err(), GL_NO_ERROR);
            });
        }
    }
}

/// glClearBuffer{i,ui}v into each format's texture, in every shape and at
/// both sizes: the format's PE words, and the colour read back as the
/// format's channels then 0, 0, 1 (dEQP fbo.color.*, fbo.invalidate.format.*).
#[test]
fn a_clear_into_each_texture_reads_back_its_channels() {
    for t in &FORMATS {
        for shape in SHAPES {
            for (w, h) in SIZES {
                on_gc7000(|| {
                    let (w, h) = size(shape, w, h);
                    let what = format!("{shape:?} clear");
                    assert_eq!(attach(t, shape, w, h), GL_FRAMEBUFFER_COMPLETE, "{} {what}", t.name());
                    let c = t.colour();
                    with_platform(|p| p.model = Some((w, h, t.bytes(), t.pixel(c))));
                    let (e, ws) = clear(t, c);
                    assert_eq!(e, GL_NO_ERROR, "{} {what}: glClearBuffer", t.name());
                    assert_pe_words(t, &what, &ws);
                    assert_read_back(t, &what, w, h, c);
                });
            }
        }
    }
}

/// A draw of a constant colour into each format's 2D texture: drawn (no
/// refusal), the format's PE words, and the colour read back (dEQP
/// fbo.render.resize.tex2d_*, fbo.render.recreate_color.tex2d_*).
#[test]
fn a_draw_into_each_texture_reads_back_its_channels() {
    for t in &FORMATS {
        for (w, h) in SIZES {
            on_gc7000(|| {
                let what = "draw";
                assert_eq!(attach(t, Shape::Storage2d, w, h), GL_FRAMEBUFFER_COMPLETE, "{}", t.name());
                let c = t.colour();
                with_platform(|p| p.model = Some((w, h, t.bytes(), t.pixel(c))));
                let (e, ws) = draw(&t.fs(c), w, h);
                assert_eq!(e, GL_NO_ERROR, "{} {w}x{h}: drawn", t.name());
                assert_pe_words(t, what, &ws);
                assert_read_back(t, what, w, h, c);
            });
        }
    }
}
