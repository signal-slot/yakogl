// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the 64-bit integer render targets (RGBA16I/UI,
//! RG32I/UI) in MRT framebuffers, at sizes that are not tile-aligned, with
//! `glClearBuffer{i,ui}v` and `glReadPixels` (item int-rt-mrt-test;
//! docs/es3/int-rt-gc.md, `src/vivante/wide_target.rs`). The single-target
//! 16x16 case is tests/es3_int_rt_gc.rs; this file is its neighbour and uses
//! the same stand-in OSAL and the same way of reading the submitted streams.
//!
//! What the back end does today, which these tests pin:
//!
//! - A colour renderbuffer is one owned TILED resource (`vivante::owned`),
//!   and the pixel engine renders into it in place: the address is the
//!   storage's, the stride the row padded to 16 pixels, SINGLE_BUFFER(2), and
//!   no byte is tiled into or out of a shadow (`vivante::wide_target`). At
//!   17x13 a 64-bit target's row is 256 bytes.
//! - A 64-bit integer target **beside another draw buffer**, a 32-bit one or
//!   a second 64-bit one, is drawn the same way, each target into its own
//!   storage. A draw buffer set to GL_NONE leaves one hardware target.
//! - RGBA32I/UI have no PE format: they are drawn as two G32R32F planes of
//!   their storage (tests/gc_derivate_float_surface.rs holds the plane
//!   words), alone or beside another draw buffer.
//!
//! The GPU is modelled: the stand-in OSAL's submit stores a known pixel
//! pattern into the surface the stream names (`PE_PIPE_COLOR_ADDR`,
//! `PE_COLOR_STRIDE`), laid out as the PE stores 4x4 tiles, and the test reads
//! it with glReadPixels. That checks the storage layout, the padding and the
//! read path at any size, not that the PE stores integers (the board's,
//! docs/es3/int-rt-gc.md "For the board"). For an MRT draw the model stores a
//! pattern of each target's own pixel size into every surface the stream
//! names (RT0's PE_PIPE_COLOR_ADDR and PE_COLOR_STRIDE, the 8-RT bank's
//! PE_RT_ADDR and RT_CONFIG stride for RT1 and up), skipping a target whose
//! channel mask is 0, and every attachment is read back on its own
//! (`glReadBuffer`). The clears of one attachment of such a framebuffer check
//! that the other keeps what was drawn into it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_int_rt_mrt_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store (scratch and keep extents) is one static for
/// the process: every test takes this one lock (as tests/es3_int_rt_gc.rs).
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

/* ---- the stand-in OSAL: host memory, every stream, a model of the PE ------ */

/// The 64-bit pixel the modelled PE stores at (x, y) of the target.
type Pattern = fn(u32, u32) -> u64;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// While set, every kick that names a colour surface gets `(w, h,
    /// pattern)` stored into it, in 4x4 tiles at the stream's stride.
    model: Option<(u32, u32, Pattern)>,
    /// While set, every kick stores `(bytes a pixel, pattern)` `k` into
    /// hardware target `k` (RT0 at PE_PIPE_COLOR_ADDR and PE_COLOR_STRIDE,
    /// RT1.. at the 8-RT bank's address and RT_CONFIG stride), in 4x4 tiles
    /// of its own pixel size, `w` x `h` pixels of it, the low bytes of each
    /// pattern value; a target whose channel mask the stream leaves 0 is not
    /// written (a clear of another draw buffer).
    mrt_model: Option<MrtModel>,
}

/// `(w, h, [(bytes a pixel, pattern)])` of [`Platform::mrt_model`].
type MrtModel = (u32, u32, Vec<(u32, Pattern)>);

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
    tiled_byte_bpp(x, y, tw, 8)
}

/// [`tiled_byte`] at `bpp` bytes a pixel.
fn tiled_byte_bpp(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * bpp as usize
}

/// Store `pat` into the `w` x `h` 4x4-tiled surface at `addr`, `stride`
/// bytes a row of tiles' pixels, `bpp` bytes a pixel.
fn store_tiled(p: &mut Platform, addr: u64, stride: u32, bpp: u32, (w, h): (u32, u32), pat: Pattern) {
    let tw = stride / bpp;
    if let Some((base, mem)) = p.allocs.range_mut(..=addr).next_back().map(|(g, m)| (*g, m)) {
        let off = (addr - base) as usize;
        // SAFETY: the allocation is `mem.len() * 8` bytes.
        let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
        for y in 0..h {
            for x in 0..w {
                let at = off + tiled_byte_bpp(x, y, tw, bpp);
                bytes[at..at + bpp as usize].copy_from_slice(&pat(x, y).to_le_bytes()[..bpp as usize]);
            }
        }
    }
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
        if let Some((w, h, pat)) = p.model {
            let ws = writes(&stream);
            let addr = ws.iter().rev().find(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| *v as u64);
            let stride = ws.iter().rev().find(|(r, _)| *r == rnndb("VIVS_PE_COLOR_STRIDE")).map(|(_, v)| *v);
            if let (Some(addr), Some(stride)) = (addr, stride) {
                let tw = stride / 8;
                if let Some((base, mem)) = p.allocs.range_mut(..=addr).next_back().map(|(g, m)| (*g, m)) {
                    let off = (addr - base) as usize;
                    // SAFETY: the surface holds padded(w, h) 8-byte pixels from `off` on.
                    let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
                    for y in 0..h {
                        for x in 0..w {
                            let at = off + tiled_byte(x, y, tw);
                            bytes[at..at + 8].copy_from_slice(&pat(x, y).to_le_bytes());
                        }
                    }
                }
            }
        }
        if let Some((w, h, pats)) = p.mrt_model.clone() {
            let ws = writes(&stream);
            let get = |reg: u32| ws.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v);
            for (k, &(bpp, pat)) in pats.iter().enumerate() {
                let rt = k as u32;
                let (addr, stride, mask) = if rt == 0 {
                    (
                        get(pe_pipe_color_addr(0)),
                        get(GC_PE_COLOR_STRIDE),
                        get(GC_PE_COLOR_FORMAT).map(|f| (f >> 8) & 0xf),
                    )
                } else {
                    (
                        get(pe_rt_addr_8_pipe(rt, 0)),
                        get(pe_rt_config_8(rt)).map(|c| c & 0xffff),
                        get(pe_halti5_rt_colormask(rt)).map(|m| (m >> 4) & 0xf),
                    )
                };
                if let (Some(addr), Some(stride), Some(mask)) = (addr, stride, mask) {
                    if mask != 0 {
                        store_tiled(p, u64::from(addr), stride, bpp, (w, h), pat);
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
    with_platform(|p| (p.model, p.mrt_model) = (None, None));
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

fn renderbuffer(internal: GLenum, w: u32, h: u32) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, internal, w as GLsizei, h as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "glRenderbufferStorage(0x{internal:x}, {w}x{h})");
    rb
}

/// A framebuffer with `rbs` at colour attachments 0.., and `bufs` (the
/// attachments, or GL_NONE) as its draw buffers.
fn framebuffer_with(rbs: &[GLuint], bufs: &[GLenum]) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, &rb) in rbs.iter().enumerate() {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
    fb
}

/// A framebuffer with `rbs` at colour attachments 0.., every one a draw buffer.
fn framebuffer(rbs: &[GLuint]) -> GLuint {
    let bufs: Vec<GLenum> = (0..rbs.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
    framebuffer_with(rbs, &bufs)
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Draw the quad over the `w` x `h` viewport with `fs`, finish, and return
/// the error and the writes of the streams submitted since (none if the draw
/// was refused).
fn draw(fs: &str, w: u32, h: u32) -> (GLenum, Vec<(u32, u32)>) {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    let e = unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(program(fs));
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

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// Bytes untiled out of shadows since init.
fn untiled() -> u64 {
    yakogl::vivante::wide_target::counts().1
}

/// Did the draw reach the pixel engine at all?
fn reached_pe(w: &[(u32, u32)]) -> bool {
    w.iter().any(|&(r, _)| r == GC_PE_COLOR_FORMAT || r == pe_rt_config_8(1) || r == pe_pipe_color_addr(0))
}

/* ---- the four 64-bit targets ----------------------------------------------- */

/// A 64-bit integer target: the GL format, its surface, the fragment output
/// type, the read-back format and type, the channel count and whether signed.
struct Wide {
    internal: GLenum,
    surf: u8,
    ty: &'static str,
    read_format: GLenum,
    read_type: GLenum,
    channels: usize,
    signed: bool,
}

const WIDE: [Wide; 4] = [
    Wide {
        internal: GL_RGBA16I,
        surf: GLES_SURF_RGBA16I,
        ty: "ivec4",
        read_format: GL_RGBA_INTEGER,
        read_type: GL_INT,
        channels: 4,
        signed: true,
    },
    Wide {
        internal: GL_RGBA16UI,
        surf: GLES_SURF_RGBA16UI,
        ty: "uvec4",
        read_format: GL_RGBA_INTEGER,
        read_type: GL_UNSIGNED_INT,
        channels: 4,
        signed: false,
    },
    Wide {
        internal: GL_RG32I,
        surf: GLES_SURF_RG32I,
        ty: "ivec4",
        read_format: GL_RGBA_INTEGER,
        read_type: GL_INT,
        channels: 2,
        signed: true,
    },
    Wide {
        internal: GL_RG32UI,
        surf: GLES_SURF_RG32UI,
        ty: "uvec4",
        read_format: GL_RGBA_INTEGER,
        read_type: GL_UNSIGNED_INT,
        channels: 2,
        signed: false,
    },
];

/// The pixel (x, y) of a 16-bit-channel target as the PE would store it:
/// four distinct values per pixel, the high bit of three of them set so the
/// signed formats read negatives.
fn pattern16(x: u32, y: u32) -> u64 {
    let r = 0x8000 | (x + 1);
    let g = y + 1;
    let b = 0xc000 ^ (x * 7 + y * 131);
    let a = 0x1000 + x * 64 + y;
    u64::from(r) | u64::from(g) << 16 | u64::from(b & 0xffff) << 32 | u64::from(a) << 48
}

/// As [`pattern16`] for a target of two 32-bit channels.
fn pattern32(x: u32, y: u32) -> u64 {
    let r = 0x8000_0000 | (x * 0x0101_0101);
    let g = 100_000 + y * 4099 + x;
    u64::from(r) | u64::from(g) << 32
}

impl Wide {
    fn pattern(&self) -> Pattern {
        if self.channels == 4 {
            pattern16
        } else {
            pattern32
        }
    }

    /// What glReadPixels returns for the pixel the model stored: the
    /// channels widened to 32 bits, sign-extended for the signed formats.
    fn expect(&self, x: u32, y: u32) -> Vec<u32> {
        let raw = self.pattern()(x, y);
        if self.channels == 4 {
            (0..4)
                .map(|c| {
                    let v = ((raw >> (16 * c)) & 0xffff) as u32;
                    if self.signed {
                        v as u16 as i16 as i32 as u32
                    } else {
                        v
                    }
                })
                .collect()
        } else {
            /* RGBA_INTEGER is the one format ES 3.0 lets an integer
             * attachment be read in: missing channels read 0, alpha 1 */
            vec![raw as u32, (raw >> 32) as u32, 0, 1]
        }
    }

    fn fs(&self) -> String {
        let one = if self.signed { "ivec4(-3, 7, -100000, 2)" } else { "uvec4(3u, 7u, 4000000000u, 2u)" };
        format!("#version 300 es\nlayout(location = 0) out highp {} o;\nvoid main() {{ o = {one}; }}\n", self.ty)
    }

    /// The whole `w` x `h` target read back: four words a pixel.
    fn read(&self, w: u32, h: u32) -> Vec<u32> {
        let mut buf = vec![0xdead_beefu32; (w * h) as usize * 4];
        // SAFETY: the buffer holds w * h pixels of four 32-bit words.
        unsafe {
            glReadPixels(
                0,
                0,
                w as GLsizei,
                h as GLsizei,
                self.read_format,
                self.read_type,
                buf.as_mut_ptr() as *mut _,
            );
        }
        assert_eq!(err(), GL_NO_ERROR, "{}: glReadPixels", gles_surf_name(self.surf));
        buf
    }

    fn assert_read_back(&self, w: u32, h: u32) {
        let name = gles_surf_name(self.surf);
        let got = self.read(w, h);
        for y in 0..h {
            for x in 0..w {
                let at = ((y * w + x) as usize) * 4;
                assert_eq!(&got[at..at + 4], &self.expect(x, y)[..], "{name} {w}x{h}: pixel ({x}, {y})");
            }
        }
    }
}

/* ---- every target of an MRT draw, read back ------------------------------- */

/// A colour attachment of an MRT draw as the modelled PE writes it and as
/// glReadPixels returns it: the GL format, the fragment output type, bytes a
/// pixel, the raw pixel the model stores at (x, y), the read-back format and
/// type, and the four words (or bytes, for GL_UNSIGNED_BYTE) a pixel reads.
struct Att {
    name: String,
    internal: GLenum,
    ty: &'static str,
    bpp: u32,
    pattern: Pattern,
    read_format: GLenum,
    read_type: GLenum,
    expect: Expect,
}

/// The words (or bytes) pixel (x, y) of an [`Att`] reads back.
type Expect = Box<dyn Fn(u32, u32) -> Vec<u32>>;

/// A 4-byte pixel the model stores in a 32-bit target: distinct per pixel,
/// with high bits set so a signed channel reads negative.
fn pattern_n32(x: u32, y: u32) -> u64 {
    u64::from(0x8100_0000u32 ^ x.wrapping_mul(0x0001_0203) ^ y.wrapping_mul(0x0307_0b00))
}

/// A second 4-byte pattern, for a draw after the first.
fn pattern_n32b(x: u32, y: u32) -> u64 {
    pattern_n32(x + 5, y + 9) ^ 0x00ff_00ff
}

/// A second 16-bit-channel pattern, for a draw after the first.
fn pattern16b(x: u32, y: u32) -> u64 {
    pattern16(x + 3, y + 2) ^ 0x0f0f_0f0f_0f0f_0f0f
}

impl Wide {
    /// This target as an MRT attachment, storing `pattern`.
    fn att(&self, pattern: Pattern) -> Att {
        let (channels, signed) = (self.channels, self.signed);
        Att {
            name: gles_surf_name(self.surf).to_string(),
            internal: self.internal,
            ty: self.ty,
            bpp: 8,
            pattern,
            read_format: self.read_format,
            read_type: self.read_type,
            expect: Box::new(move |x, y| {
                let raw = pattern(x, y);
                if channels == 4 {
                    (0..4)
                        .map(|c| {
                            let v = ((raw >> (16 * c)) & 0xffff) as u32;
                            if signed {
                                v as u16 as i16 as i32 as u32
                            } else {
                                v
                            }
                        })
                        .collect()
                } else {
                    vec![raw as u32, (raw >> 32) as u32, 0, 1]
                }
            }),
        }
    }
}

/// A 32-bit attachment beside the 64-bit ones, storing `pattern`: RGBA8
/// (the GC's A8R8G8B8, B in the low byte, read back as R, G, B, A),
/// RGBA8UI, RG16UI, R32I or RGB10_A2UI.
fn narrow(internal: GLenum, pattern: Pattern) -> Att {
    let w = move |x, y| pattern(x, y) as u32;
    let (name, ty, read_format, read_type, expect): (&str, _, _, _, Expect) = match internal {
        GL_RGBA8 => (
            "RGBA8",
            "vec4",
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            Box::new(move |x, y| {
                let b = w(x, y).to_le_bytes();
                vec![b[2].into(), b[1].into(), b[0].into(), b[3].into()]
            }),
        ),
        GL_RGBA8UI => (
            "RGBA8UI",
            "uvec4",
            GL_RGBA_INTEGER,
            GL_UNSIGNED_INT,
            Box::new(move |x, y| w(x, y).to_le_bytes().iter().map(|&b| u32::from(b)).collect()),
        ),
        GL_RG16UI => (
            "RG16UI",
            "uvec4",
            GL_RGBA_INTEGER,
            GL_UNSIGNED_INT,
            Box::new(move |x, y| vec![w(x, y) & 0xffff, w(x, y) >> 16, 0, 1]),
        ),
        GL_R32I => ("R32I", "ivec4", GL_RGBA_INTEGER, GL_INT, Box::new(move |x, y| vec![w(x, y), 0, 0, 1])),
        GL_RGB10_A2UI => (
            "RGB10_A2UI",
            "uvec4",
            GL_RGBA_INTEGER,
            GL_UNSIGNED_INT,
            Box::new(move |x, y| {
                let v = w(x, y);
                vec![v & 0x3ff, (v >> 10) & 0x3ff, (v >> 20) & 0x3ff, v >> 30]
            }),
        ),
        f => panic!("no narrow attachment 0x{f:x}"),
    };
    Att { name: name.to_string(), internal, ty, bpp: 4, pattern, read_format, read_type, expect }
}

/// Every target of the draw stores its own pattern in the model.
fn model_mrt(atts: &[&Att], w: u32, h: u32) {
    let pats: Vec<(u32, Pattern)> = atts.iter().map(|a| (a.bpp, a.pattern)).collect();
    with_platform(|p| p.mrt_model = Some((w, h, pats)));
}

/// Attachment `slot`, `w` x `h`, read back through glReadBuffer: what the
/// model stored for it, every pixel at its own place.
fn assert_att_reads_back(what: &str, slot: u32, a: &Att, w: u32, h: u32) {
    let n = (w * h) as usize * 4;
    let got: Vec<u32> = if a.read_type == GL_UNSIGNED_BYTE {
        let mut buf = vec![0xa5u8; n];
        // SAFETY: the buffer holds w * h pixels of four bytes.
        unsafe {
            glReadBuffer(GL_COLOR_ATTACHMENT0 + slot);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, a.read_format, a.read_type, buf.as_mut_ptr() as *mut _);
        }
        buf.into_iter().map(u32::from).collect()
    } else {
        let mut buf = vec![0xdead_beefu32; n];
        // SAFETY: the buffer holds w * h pixels of four 32-bit words.
        unsafe {
            glReadBuffer(GL_COLOR_ATTACHMENT0 + slot);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, a.read_format, a.read_type, buf.as_mut_ptr() as *mut _);
        }
        buf
    };
    assert_eq!(err(), GL_NO_ERROR, "{what}: glReadPixels of attachment {slot} ({})", a.name);
    for y in 0..h {
        for x in 0..w {
            let at = ((y * w + x) as usize) * 4;
            assert_eq!(
                &got[at..at + 4],
                &(a.expect)(x, y)[..],
                "{what}: attachment {slot} ({}) pixel ({x}, {y})",
                a.name
            );
        }
    }
}

/// Each attachment `k` of `atts` reads back what the model stored for it.
fn assert_each_reads_back(what: &str, atts: &[&Att], w: u32, h: u32) {
    for (k, a) in atts.iter().enumerate() {
        assert_att_reads_back(what, k as u32, a, w, h);
    }
}

/// The GPU address of renderbuffer `rb`'s storage.
fn storage(rb: GLuint) -> u64 {
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, Kind::Renderbuffer, rb).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem.gpu
}

/// The colour address the stream writes for hardware target `rt`.
fn target_addr(w: &[(u32, u32)], rt: u32) -> u64 {
    let reg = if rt == 0 { pe_pipe_color_addr(0) } else { pe_rt_addr_8_pipe(rt, 0) };
    u64::from(last(w, reg).expect("the target's address"))
}

/// The hardware targets of a `w` x `h` draw into `rbs`, the attachments in
/// order: each storage itself, then for every 128-bit one (`true`) its second
/// plane, past the first one's padded 8-byte texels (`hw_target_list`, Mesa's
/// `etna_fb_expand_128bit`: the B,A planes follow all ordinary targets).
fn assert_targets(what: &str, ws: &[(u32, u32)], rbs: &[(GLuint, bool)], w: u32, h: u32) {
    let plane = u64::from(w.next_multiple_of(16) * h.next_multiple_of(4) * 8);
    let first = rbs.iter().map(|&(rb, _)| storage(rb));
    let second = rbs.iter().filter(|&&(_, planes)| planes).map(|&(rb, _)| storage(rb) + plane);
    let want: Vec<u64> = first.chain(second).collect();
    let got: Vec<u64> = (0..want.len() as u32).map(|rt| target_addr(ws, rt)).collect();
    assert_eq!(got, want, "{what}: every target is its storage");
}

/// Tile-aligned or not, a one-target draw's surface words into renderbuffer
/// `rb`: its storage, the padded row, SINGLE_BUFFER(2), and no byte copied out
/// of a shadow.
fn assert_in_place(name: &str, w: &[(u32, u32)], rb: GLuint, (width, height): (u32, u32), copied_back: u64) {
    let stride = last(w, rnndb("VIVS_PE_COLOR_STRIDE")).expect("PE_COLOR_STRIDE");
    assert_eq!(stride, width.next_multiple_of(16) * 8, "{name} {width}x{height}: the padded row");
    let addr = last(w, pe_pipe_color_addr(0)).expect("PE_PIPE_COLOR_ADDR(0)");
    assert_eq!(last(w, pe_pipe_color_addr(1)), Some(addr), "{name}: both pipes, one surface");
    assert_eq!(u64::from(addr), storage(rb), "{name} {width}x{height}: the storage itself");
    assert_eq!(single_buffer(w), 2, "{name}: SINGLE_BUFFER(2)");
    let tiled = rnndb("VIVS_PE_COLOR_FORMAT_SUPER_TILED") | rnndb("VIVS_PE_COLOR_FORMAT_SUPER_TILED_NEW");
    assert_eq!(last(w, GC_PE_COLOR_FORMAT).unwrap() & tiled, 0, "{name}: no SUPER_TILED bit");
    assert_eq!(copied_back, 0, "{name}: no shadow");
}

/// Sizes that are not multiples of the 4x4 tile or of the 16-pixel padding,
/// beside ones that are.
const SIZES: [(u32, u32); 7] = [(17, 13), (1, 1), (5, 3), (16, 4), (33, 17), (31, 5), (20, 61)];

/// One draw into each 64-bit target at each size: the surface words for the
/// size, and the pixel pattern the (modelled) PE stored into the TILED storage
/// read back at the right places through glReadPixels.
#[test]
fn a_draw_into_a_64_bit_target_of_any_size_reads_back() {
    for t in &WIDE {
        for (w, h) in SIZES {
            on_gc7000(|| {
                let name = gles_surf_name(t.surf);
                let rb = renderbuffer(t.internal, w, h);
                framebuffer(&[rb]);
                with_platform(|p| p.model = Some((w, h, t.pattern())));
                let untiled0 = untiled();
                let (e, ws) = draw(&t.fs(), w, h);
                assert_eq!(e, GL_NO_ERROR, "{name} {w}x{h}: drawn");
                assert_in_place(name, &ws, rb, (w, h), untiled() - untiled0);
                t.assert_read_back(w, h);
            });
        }
    }
}

/// A second draw into the same target, where the model stores nothing: it is
/// drawn in place, nothing tiled into a shadow, so the target keeps what the
/// first draw wrote, at a size with padding.
#[test]
fn a_second_draw_keeps_what_the_first_wrote_at_a_size_with_padding() {
    for t in &WIDE {
        on_gc7000(|| {
            let (w, h) = (17, 13);
            let rb = renderbuffer(t.internal, w, h);
            framebuffer(&[rb]);
            with_platform(|p| p.model = Some((w, h, t.pattern())));
            assert_eq!(draw(&t.fs(), w, h).0, GL_NO_ERROR);
            t.assert_read_back(w, h);
            with_platform(|p| p.model = None);
            let tiled0 = yakogl::vivante::wide_target::counts().0;
            assert_eq!(draw(&t.fs(), w, h).0, GL_NO_ERROR);
            assert_eq!(
                yakogl::vivante::wide_target::counts().0,
                tiled0,
                "{}: nothing tiled into a shadow",
                gles_surf_name(t.surf)
            );
            t.assert_read_back(w, h);
        });
    }
}

/// glClearBufferiv / glClearBufferuiv on a 64-bit target at an unaligned
/// size: the clear runs as a draw into the storage (same words as a draw),
/// its constant is the raw values, and the pixels read back whole.
#[test]
fn a_clear_of_a_64_bit_target_at_an_unaligned_size_is_drawn_in_place() {
    for t in &WIDE {
        for (w, h) in [(17, 13), (5, 3), (16, 4)] {
            on_gc7000(|| {
                let name = gles_surf_name(t.surf);
                let rb = renderbuffer(t.internal, w, h);
                framebuffer(&[rb]);
                with_platform(|p| p.model = Some((w, h, t.pattern())));
                let kicks0 = with_platform(|p| p.kicks.len());
                let untiled0 = untiled();
                let bits: [u32; 4] = [0x8000_0001, 7, 0xffff_fff0, 0x1234_5678];
                // SAFETY: four values; plain GL calls.
                unsafe {
                    if t.signed {
                        glClearBufferiv(GL_COLOR, 0, bits.as_ptr() as *const GLint);
                    } else {
                        glClearBufferuiv(GL_COLOR, 0, bits.as_ptr());
                    }
                    assert_eq!(glGetError(), GL_NO_ERROR, "{name}: glClearBuffer");
                    glFinish();
                }
                let ws: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
                assert!(last(&ws, GC_PE_COLOR_FORMAT).is_some(), "{name} {w}x{h}: the clear reached the PE");
                assert_in_place(name, &ws, rb, (w, h), untiled() - untiled0);
                let ps: Vec<u32> = ws
                    .iter()
                    .filter(|(r, _)| (GC_SH_HALTI5_UNIFORMS_PS..GC_SH_HALTI5_UNIFORMS_PS + 0x2000).contains(r))
                    .map(|(_, v)| *v)
                    .collect();
                assert!(ps.windows(4).any(|q| q == bits), "{name}: the clear constant is the raw values: {ps:x?}");
                t.assert_read_back(w, h);
            });
        }
    }
}

/// glClearBuffer(GL_COLOR, `slot`) of one attachment of an RGBA8UI +
/// RGBA16UI framebuffer at 17x13, after a draw that wrote both. ES 3.0
/// 4.2.3: it clears that one buffer and no other. The clear is drawn with
/// both attachments in its draw record; the other attachment's channel mask is
/// 0, so the (modelled) PE leaves its storage as it was, and it reads back what
/// the draw wrote, while the cleared one reads back what the clear stored.
fn clear_one_attachment_beside_a_64_bit_one(slot: u32) {
    on_gc7000(|| {
        let (w, h) = (17, 13);
        let first = [narrow(GL_RGBA8UI, pattern_n32), wide(GL_RGBA16UI).att(pattern16)];
        let first: Vec<&Att> = first.iter().collect();
        let rbs = draw_mrt_and_read_back("the draw before the clear", &first, w, h);
        let cleared = [narrow(GL_RGBA8UI, pattern_n32b), wide(GL_RGBA16UI).att(pattern16b)];
        model_mrt(&[&cleared[0], &cleared[1]], w, h);
        let kicks0 = with_platform(|p| p.kicks.len());
        let untiled0 = untiled();
        let bits: [u32; 4] = [1, 2, 3, 255];
        // SAFETY: four values; plain GL calls.
        unsafe {
            glClearBufferuiv(GL_COLOR, slot as GLint, bits.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "clear of attachment {slot}");
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "the flushed clear");
        }
        let ws: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
        let what = format!("clear of attachment {slot}");
        assert_tiled_mrt(&what, GL_NO_ERROR, &ws, untiled0);
        assert_targets(&what, &ws, &[(rbs[0], false), (rbs[1], false)], w, h);
        let other = 1 - slot;
        assert_att_reads_back(&what, slot, &cleared[slot as usize], w, h);
        assert_att_reads_back(&format!("{what}, the other"), other, first[other as usize], w, h);
    });
}

/// glClearBuffer of the 64-bit attachment 1 beside a 32-bit attachment 0.
#[test]
fn a_clear_of_a_64_bit_attachment_beside_another_clears_it() {
    clear_one_attachment_beside_a_64_bit_one(1);
}

/// glClearBuffer of the 32-bit attachment 0 with a 64-bit attachment 1
/// beside it.
#[test]
fn a_clear_of_a_32_bit_attachment_beside_a_64_bit_one_clears_it() {
    clear_one_attachment_beside_a_64_bit_one(0);
}

/* ---- MRT ------------------------------------------------------------------- */

/// A fragment shader writing every output in `outs` (location, type).
fn mrt_fs(outs: &[(u32, &str)]) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\n");
    for (loc, ty) in outs {
        s += &format!("layout(location = {loc}) out highp {ty} o{loc};\n");
    }
    s += "void main() {\n";
    for (loc, ty) in outs {
        let v = match *ty {
            "vec4" => "vec4(0.5)".to_string(),
            t => format!("{t}(1)"),
        };
        s += &format!("  o{loc} = {v};\n");
    }
    s + "}\n"
}

/// SINGLE_BUFFER of the stream's PE_LOGIC_OP.
fn single_buffer(w: &[(u32, u32)]) -> u32 {
    let logic = last(w, GC_PE_LOGIC_OP).expect("PE_LOGIC_OP");
    let mask = rnndb("VIVS_PE_LOGIC_OP_SINGLE_BUFFER__MASK");
    (logic & mask) >> mask.trailing_zeros()
}

/// An MRT draw: drawn, it reached the PE with SINGLE_BUFFER(2), and no byte
/// came out of a shadow since `untiled0`.
fn assert_tiled_mrt(what: &str, e: GLenum, ws: &[(u32, u32)], untiled0: u64) {
    assert_eq!(e, GL_NO_ERROR, "{what}: drawn");
    assert!(reached_pe(ws), "{what}: the draw reached the pixel engine");
    assert_eq!(single_buffer(ws), 2, "{what}: SINGLE_BUFFER(2), every target tiled");
    assert_eq!(untiled(), untiled0, "{what}: no shadow");
}

/// Draw `atts` as attachments 0.. of one framebuffer at `w` x `h`, the
/// model storing each one's pattern into the surface the stream names: drawn
/// into the storages, and every attachment reads back its own pattern at its
/// own places. The renderbuffers.
fn draw_mrt_and_read_back(what: &str, atts: &[&Att], w: u32, h: u32) -> Vec<GLuint> {
    let rbs: Vec<GLuint> = atts.iter().map(|a| renderbuffer(a.internal, w, h)).collect();
    framebuffer(&rbs);
    let outs: Vec<(u32, &str)> = atts.iter().enumerate().map(|(k, a)| (k as u32, a.ty)).collect();
    model_mrt(atts, w, h);
    let untiled0 = untiled();
    let (e, ws) = draw(&mrt_fs(&outs), w, h);
    assert_tiled_mrt(what, e, &ws, untiled0);
    let targets: Vec<(GLuint, bool)> = rbs.iter().map(|&rb| (rb, false)).collect();
    assert_targets(what, &ws, &targets, w, h);
    assert_each_reads_back(what, atts, w, h);
    rbs
}

/// The 64-bit integer target of [`WIDE`] with this GL format.
fn wide(internal: GLenum) -> &'static Wide {
    WIDE.iter().find(|t| t.internal == internal).expect("a 64-bit integer format")
}

/// A second pattern for a 64-bit target beside one of the same kind.
fn second_pattern(t: &Wide) -> Pattern {
    if t.channels == 4 {
        pattern16b
    } else {
        |x, y| pattern32(x + 7, y + 1) ^ 0x0055_aa00_00aa_5500
    }
}

/// A 64-bit integer target beside a 32-bit one, in either order, with the
/// 32-bit one RGBA8, RG16UI, R32I and RGB10_A2UI, at 17x13: the draw renders
/// each into its storage, and each reads back the words drawn into it.
#[test]
fn a_64_bit_target_beside_a_32_bit_one_draws_both_at_an_unaligned_size() {
    for t in &WIDE {
        for n_internal in [GL_RGBA8, GL_RG16UI, GL_R32I, GL_RGB10_A2UI] {
            for wide_first in [false, true] {
                on_gc7000(|| {
                    let (w, h) = (17, 13);
                    let what = format!("{} + {n_internal:#x} first={wide_first}", gles_surf_name(t.surf));
                    let a = t.att(t.pattern());
                    let b = narrow(n_internal, pattern_n32);
                    let atts = if wide_first { [&a, &b] } else { [&b, &a] };
                    draw_mrt_and_read_back(&what, &atts, w, h);
                });
            }
        }
    }
}

/// Two 64-bit targets, the same format twice or two formats (16-bit and
/// 32-bit channels), and three targets with one 64-bit among them: each
/// target renders into its storage and reads back the words drawn into it.
#[test]
fn two_64_bit_targets_and_three_targets_draw_each_target() {
    let pairs: [(GLenum, &str, GLenum, &str); 6] = [
        (GL_RGBA16I, "ivec4", GL_RGBA16I, "ivec4"),
        (GL_RGBA16UI, "uvec4", GL_RGBA16UI, "uvec4"),
        (GL_RG32I, "ivec4", GL_RG32I, "ivec4"),
        (GL_RG32UI, "uvec4", GL_RG32UI, "uvec4"),
        (GL_RGBA16I, "ivec4", GL_RG32UI, "uvec4"),
        (GL_RG32I, "ivec4", GL_RGBA16UI, "uvec4"),
    ];
    for (ia, ta, ib, tb) in pairs {
        on_gc7000(|| {
            let (w, h) = (17, 13);
            let what = format!("{ia:#x} + {ib:#x}");
            let (wa, wb) = (wide(ia), wide(ib));
            assert_eq!((wa.ty, wb.ty), (ta, tb));
            let a = wa.att(wa.pattern());
            let b = wb.att(second_pattern(wb));
            draw_mrt_and_read_back(&what, &[&a, &b], w, h);
        });
    }
    for wide_at in 0..3usize {
        on_gc7000(|| {
            let (w, h) = (17, 13);
            let t = wide(GL_RGBA16UI);
            let pats: [Pattern; 2] = [pattern_n32, pattern_n32b];
            let mut narrow_pats = pats.iter();
            let atts: Vec<Att> = (0..3)
                .map(|i| if i == wide_at { t.att(t.pattern()) } else { narrow(GL_RGBA8, *narrow_pats.next().unwrap()) })
                .collect();
            let refs: Vec<&Att> = atts.iter().collect();
            let what = format!("three targets, 64-bit at {wide_at}");
            draw_mrt_and_read_back(&what, &refs, w, h);
        });
    }
}

/// After an MRT draw, a framebuffer with the 64-bit target alone draws and
/// reads back, and the MRT framebuffer is still complete.
#[test]
fn an_mrt_draw_leaves_a_one_target_draw_working() {
    for t in &WIDE {
        on_gc7000(|| {
            let (w, h) = (17, 13);
            let a = renderbuffer(t.internal, w, h);
            let b = renderbuffer(GL_RGBA8, w, h);
            let mrt = framebuffer(&[a, b]);
            let (wa, nb) = (t.att(second_pattern(t)), narrow(GL_RGBA8, pattern_n32));
            model_mrt(&[&wa, &nb], w, h);
            let (e, _) = draw(&mrt_fs(&[(0, t.ty), (1, "vec4")]), w, h);
            assert_eq!(e, GL_NO_ERROR, "{}: the MRT draw", gles_surf_name(t.surf));
            assert_each_reads_back(&format!("{}: the MRT draw", gles_surf_name(t.surf)), &[&wa, &nb], w, h);
            with_platform(|p| p.mrt_model = None);
            // SAFETY: plain GL calls.
            unsafe {
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                assert_eq!(glGetError(), GL_NO_ERROR);
            }
            let _ = mrt;
            framebuffer(&[a]);
            with_platform(|p| p.model = Some((w, h, t.pattern())));
            let (e, _) = draw(&t.fs(), w, h);
            assert_eq!(e, GL_NO_ERROR, "{}: alone, drawn", gles_surf_name(t.surf));
            t.assert_read_back(w, h);
        });
    }
}

/// An attachment that is not a draw buffer (GL_NONE) does not count: the
/// 64-bit target is the one hardware target, drawn into its storage, and
/// reads back. Draw buffers [att0, NONE] and [NONE, att1] both.
#[test]
fn a_64_bit_target_beside_an_undrawn_attachment_is_a_one_target_draw() {
    for t in &WIDE {
        for wide_at_1 in [false, true] {
            on_gc7000(|| {
                let (w, h) = (17, 13);
                let name = gles_surf_name(t.surf);
                let wide = renderbuffer(t.internal, w, h);
                let other = renderbuffer(GL_RGBA8, w, h);
                let (rbs, bufs, loc) = if wide_at_1 {
                    ([other, wide], [GL_NONE, GL_COLOR_ATTACHMENT0 + 1], 1)
                } else {
                    ([wide, other], [GL_COLOR_ATTACHMENT0, GL_NONE], 0)
                };
                framebuffer_with(&rbs, &bufs);
                with_platform(|p| p.model = Some((w, h, t.pattern())));
                let untiled0 = untiled();
                let fs = format!(
                    "#version 300 es\nlayout(location = {loc}) out highp {} o;\nvoid main() {{ o = {}(1); }}\n",
                    t.ty, t.ty
                );
                let (e, ws) = draw(&fs, w, h);
                assert_eq!(e, GL_NO_ERROR, "{name} wide_at_1={wide_at_1}");
                assert_in_place(name, &ws, wide, (w, h), untiled() - untiled0);
                /* read the 64-bit attachment */
                // SAFETY: a plain GL call.
                unsafe { glReadBuffer(GL_COLOR_ATTACHMENT0 + loc as u32) };
                t.assert_read_back(w, h);
            });
        }
    }
}

/// Control: two 32-bit targets at 17x13, an RGBA8 and an RG16UI, are drawn
/// the same way (each into its TILED storage, the second in the 8-RT bank) and
/// read back.
#[test]
fn an_mrt_draw_of_32_bit_targets_at_an_unaligned_size_reads_back() {
    on_gc7000(|| {
        let a = narrow(GL_RGBA8, pattern_n32);
        let b = narrow(GL_RG16UI, pattern_n32b);
        draw_mrt_and_read_back("RGBA8 + RG16UI", &[&a, &b], 17, 13);
    });
}

/* ---- RGBA32I / RGBA32UI ----------------------------------------------------- */

/// RGBA32I and RGBA32UI have no PE format. Alone at an unaligned size they
/// are drawn, as the two planes of their storage. Beside a 32-bit, a 64-bit or
/// a second 128-bit target, in either order, every target renders into its
/// storage (SINGLE_BUFFER(2)).
#[test]
fn rgba32_integer_is_drawn_alone_and_beside_another_target() {
    for (r128, ty) in [(GL_RGBA32I, "ivec4"), (GL_RGBA32UI, "uvec4")] {
        assert!(rt_format_drawable(if ty == "ivec4" { GLES_SURF_RGBA32I } else { GLES_SURF_RGBA32UI }));
        /* the other attachments: none, an RGBA8, a 64-bit one, and the 128-bit one twice */
        let others: [Option<(GLenum, &str, bool)>; 4] =
            [None, Some((GL_RGBA8, "vec4", false)), Some((GL_RGBA16UI, "uvec4", false)), Some((r128, ty, true))];
        for other in others {
            for r128_first in [true, false] {
                if other.is_none() && !r128_first {
                    continue;
                }
                on_gc7000(|| {
                    let (w, h) = (17, 13);
                    let what = format!("{r128:#x} + {other:?} first={r128_first}");
                    let a = renderbuffer(r128, w, h);
                    /* (renderbuffer, is it 128-bit) in attachment order */
                    let (targets, outs) = match other {
                        None => (vec![(a, true)], vec![(0, ty)]),
                        Some((oi, ot, planes)) => {
                            let b = renderbuffer(oi, w, h);
                            if r128_first {
                                (vec![(a, true), (b, planes)], vec![(0, ty), (1, ot)])
                            } else {
                                (vec![(b, planes), (a, true)], vec![(0, ot), (1, ty)])
                            }
                        }
                    };
                    let rbs: Vec<GLuint> = targets.iter().map(|&(rb, _)| rb).collect();
                    framebuffer(&rbs);
                    let untiled0 = untiled();
                    let (e, ws) = draw(&mrt_fs(&outs), w, h);
                    if other.is_none() {
                        assert_eq!(e, GL_NO_ERROR, "{what}");
                        assert!(reached_pe(&ws), "{what}: drawn");
                        assert_eq!(untiled(), untiled0, "{what}: no shadow");
                    } else {
                        assert_tiled_mrt(&what, e, &ws, untiled0);
                    }
                    assert_targets(&what, &ws, &targets, w, h);
                });
            }
        }
    }
}

/// A 128-bit attachment that is not a draw buffer is not drawn into: the
/// other attachment is a one-target draw as it would be alone.
#[test]
fn an_undrawn_rgba32_attachment_does_not_stop_the_draw() {
    on_gc7000(|| {
        let (w, h) = (17, 13);
        let a = renderbuffer(GL_RGBA8, w, h);
        let b = renderbuffer(GL_RGBA32UI, w, h);
        framebuffer_with(&[a, b], &[GL_COLOR_ATTACHMENT0, GL_NONE]);
        let (e, ws) = draw(&mrt_fs(&[(0, "vec4")]), w, h);
        assert_eq!(e, GL_NO_ERROR);
        assert!(last(&ws, GC_PE_COLOR_FORMAT).is_some(), "drawn");
    });
}

/// glClearBuffer of an RGBA32I/UI attachment beside another: the clear is a
/// draw of the same targets and is drawn in the same way, two passes of the
/// clear quad (`GcDraw::clear_planes`).
#[test]
fn a_clear_of_an_rgba32_attachment_beside_another_is_drawn() {
    for (r128, signed) in [(GL_RGBA32I, true), (GL_RGBA32UI, false)] {
        on_gc7000(|| {
            let (w, h) = (17, 13);
            let a = renderbuffer(GL_RGBA8UI, w, h);
            let b = renderbuffer(r128, w, h);
            framebuffer(&[a, b]);
            let kicks0 = with_platform(|p| p.kicks.len());
            let bits: [u32; 4] = [1, 2, 3, 4];
            // SAFETY: four values; plain GL calls.
            let e = unsafe {
                if signed {
                    glClearBufferiv(GL_COLOR, 1, bits.as_ptr() as *const GLint);
                } else {
                    glClearBufferuiv(GL_COLOR, 1, bits.as_ptr());
                }
                let e = glGetError();
                glFinish();
                (e, glGetError())
            };
            let ws: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
            assert_eq!(e, (GL_NO_ERROR, GL_NO_ERROR), "{r128:#x}: the call, then glFinish");
            assert!(reached_pe(&ws), "{r128:#x}: the clear reached the pixel engine");
        });
    }
}
