// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): two RGBA16F colour
//! targets, as renderbuffers and as texture levels, drawn in one draw and
//! read back each (item fix-gc-attachment-view, family `gc-16f-target`,
//! `tools/cts/x2-gles3-families/gc-16f-target.txt`, issue #24).
//!
//! A draw of several targets with a 64-bit one among them renders every
//! target into a 4x4-tiled shadow of its own and untiles each into its
//! storage when the kick retires (`src/vivante/wide_target.rs`). It takes
//! that path only with a CPU view of every attachment
//! (`backend::attachment_view`): attachment 0 through
//! `GlesDraw::target_cpu`, attachments 1.. through `GlesDraw::target_cpus`,
//! in production builds as in the back end's unit tests. Without the view
//! the draw stays LINEAR, where the board's PE misplaces 64-bit pixels.
//! tests/gc_16f_array_targets.rs pins the dEQP shape (three renderbuffers);
//! this file pins two targets, as renderbuffers and as texture attachments
//! that start past the start of their memory (attachment 0 a 2D texture's
//! level 1, attachment 1 a 2D array's layer 1), whose CPU views must start
//! at the same offset as their GPU addresses (`gl/framebuffer.rs`
//! `fb_target_cpu_n`).
//!
//! The rig runs with the back end's owned storage on
//! (`vivante::owned::set_enabled(true)`, issue #24): the RGBA16F texture
//! level and array layer are then levels of owned TILED layouts, and they
//! render in place at their own addresses with the 16-padded stride, not
//! into shadows (`backend::owned_mrt`); the renderbuffers keep their
//! shadows.
//!
//! The stand-in OSAL's PE model stores each named target's 64-bit pixels
//! 4x4-tiled when the draw tiles (PE_LOGIC_OP SINGLE_BUFFER 2) and with the
//! board's column permutation when it does not, so a draw that stayed
//! linear reads back with columns moved.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_16f_mrt_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this one lock.
static STORE: Mutex<()> = Mutex::new(());

/// The number of colour targets every draw of this file has.
const TARGETS: u32 = 2;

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

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// While set, every kick that names colour targets gets each target's
    /// `w` x `h` pixels ([`pixel`]) stored into the surface it names.
    model: Option<(u32, u32)>,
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

/// The half-float bits of a small non-negative integer `v` (exact).
fn half(v: u32) -> u16 {
    if v == 0 {
        return 0;
    }
    let e = 31 - v.leading_zeros();
    assert!(e < 11, "{v} is not an exact half");
    (((e + 15) << 10) | ((v << (10 - e)) & 0x3ff)) as u16
}

/// What target `rt`'s fragment at `(x, y)` writes: x, y, rt + 1, 1. Every
/// pixel differs from its neighbours, so a misplaced column shows.
fn value(rt: u32, x: u32, y: u32) -> [f32; 4] {
    [x as f32, y as f32, (rt + 1) as f32, 1.0]
}

fn pixel(rt: u32, x: u32, y: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    for (i, v) in [x, y, rt + 1, 1].into_iter().enumerate() {
        out[2 * i..2 * i + 2].copy_from_slice(&half(v).to_le_bytes());
    }
    out
}

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide at 8
/// bytes a pixel: written here from the hardware's layout, not taken from
/// `wide_target.rs`, so that a wrong copy there shows.
fn tiled_byte(x: u32, y: u32, tw: u32) -> usize {
    (((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) as usize * 8
}

/// Where the PE stores pixel `x` of a row of a LINEAR 64-bit surface: the
/// X2 reads column `j` of each run of 8 as pixel `[0,1,6,7,2,3,4,5][j]`, so
/// pixel `x` lands in the column of that list that names it.
fn linear_column(x: u32) -> u32 {
    const AT: [u32; 8] = [0, 1, 4, 5, 6, 7, 2, 3];
    x / 8 * 8 + AT[(x % 8) as usize]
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

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// PE_LOGIC_OP's SINGLE_BUFFER field of the stream.
fn single_buffer(ws: &[(u32, u32)]) -> Option<u32> {
    let mask = rnndb("VIVS_PE_LOGIC_OP_SINGLE_BUFFER__MASK");
    last(ws, GC_PE_LOGIC_OP).map(|v| (v & mask) >> mask.trailing_zeros())
}

/// Target `rt`'s address and stride in bytes as the stream names them: RT0
/// through PE_PIPE_COLOR_ADDR / PE_COLOR_STRIDE, the others through the 8-RT
/// bank.
fn surface(ws: &[(u32, u32)], rt: u32) -> Option<(u64, u32)> {
    if rt == 0 {
        Some((u64::from(last(ws, pe_pipe_color_addr(0))?), last(ws, rnndb("VIVS_PE_COLOR_STRIDE"))?))
    } else {
        Some((u64::from(last(ws, pe_rt_addr_8_pipe(rt, 0))?), last(ws, pe_rt_config_8(rt))? & 0xffff))
    }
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
        if let Some((w, h)) = p.model {
            let ws = writes(&stream);
            let tiled = single_buffer(&ws) != Some(1);
            for rt in 0..TARGETS {
                let Some((addr, stride)) = surface(&ws, rt) else { continue };
                let Some((base, mem)) = p.allocs.range_mut(..=addr).next_back().map(|(g, m)| (*g, m)) else {
                    continue;
                };
                let off = (addr - base) as usize;
                // SAFETY: the allocation's own bytes.
                let bytes = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, mem.len() * 8) };
                for y in 0..h {
                    for x in 0..w {
                        let at = off
                            + if tiled {
                                tiled_byte(x, y, stride / 8)
                            } else {
                                (y * stride + linear_column(x) * 8) as usize
                            };
                        if at + 8 <= bytes.len() && (tiled || linear_column(x) * 8 < stride) {
                            bytes[at..at + 8].copy_from_slice(&pixel(rt, x, y));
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
        /* before any texture has storage */
        owned::set_enabled(true);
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
    owned::set_enabled(false);
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_half_float_rt_gc.rs: an address a
         * static still names must stay memory */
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

/// One `out` array whose element `i` is draw buffer `i`.
const FS: &str = "#version 300 es\n\
layout(location = 0) out highp vec4 o[2];\n\
void main() {\n\
    highp vec2 p = floor(gl_FragCoord.xy);\n\
    for (int i = 0; i < 2; i++) o[i] = vec4(p, float(i + 1), 1.0);\n\
}\n";

fn program() -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// How the two attachments are made.
#[derive(Clone, Copy, Debug)]
enum Storage {
    /// Two `w` x `h` RGBA16F renderbuffers.
    Renderbuffers,
    /// Attachment 0 level 1 of an RGBA16F 2D texture whose level 0 is
    /// `2w` x `2h`, attachment 1 layer 1 of a `w` x `h` x 2 RGBA16F 2D
    /// array: both views start past the start of their memory.
    TextureLayers,
}

/// A complete framebuffer of two `w` x `h` RGBA16F attachments made as
/// `storage`, both draw buffers.
fn two_rgba16f(storage: Storage, w: u32, h: u32) {
    let mut fb = 0;
    // SAFETY: plain GL calls; the arrays outlive them.
    let status = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match storage {
            Storage::Renderbuffers => {
                let mut rbs = [0; TARGETS as usize];
                glGenRenderbuffers(TARGETS as GLsizei, rbs.as_mut_ptr());
                for (k, rb) in rbs.iter().enumerate() {
                    glBindRenderbuffer(GL_RENDERBUFFER, *rb);
                    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA16F, w as GLsizei, h as GLsizei);
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as GLenum, GL_RENDERBUFFER, *rb);
                }
            }
            Storage::TextureLayers => {
                let mut tex = [0; TARGETS as usize];
                glGenTextures(TARGETS as GLsizei, tex.as_mut_ptr());
                glBindTexture(GL_TEXTURE_2D, tex[0]);
                glTexStorage2D(GL_TEXTURE_2D, 2, GL_RGBA16F, 2 * w as GLsizei, 2 * h as GLsizei);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex[0], 1);
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex[1]);
                glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA16F, w as GLsizei, h as GLsizei, 2);
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + 1, tex[1], 0, 1);
            }
        }
        let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1];
        glDrawBuffers(TARGETS as GLsizei, bufs.as_ptr());
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    };
    assert_eq!(err(), GL_NO_ERROR, "{storage:?}: framebuffer");
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "{storage:?}: two RGBA16F attachments");
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One draw over the `w` x `h` viewport, finished; the error and the writes
/// of the streams submitted since.
fn draw(w: u32, h: u32) -> (GLenum, Vec<(u32, u32)>) {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    let e = unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(program());
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        e
    };
    (e, with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()))
}

/// Attachment `rt` read back whole as GL_RGBA / GL_FLOAT.
fn read(rt: u32, w: u32, h: u32) -> Vec<f32> {
    let mut buf = vec![-1.0f32; (w * h) as usize * 4];
    // SAFETY: the buffer holds w * h pixels of four floats.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + rt);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_FLOAT, buf.as_mut_ptr() as *mut _);
    }
    assert_eq!(err(), GL_NO_ERROR, "attachment {rt}: glReadPixels");
    buf
}

/// Tile-aligned, and a size that pads both the 4x4 tile and the shadow's row.
const SIZES: [(u32, u32); 2] = [(16, 16), (17, 13)];

/* ---- the tests ------------------------------------------------------------- */

const STORAGES: [Storage; 2] = [Storage::Renderbuffers, Storage::TextureLayers];

/// The draw renders both targets tiled, each in a place of its own:
/// SINGLE_BUFFER(2), two distinct addresses at the padded 8-byte stride,
/// each A16B16G16R16F. A renderbuffer renders into a page-aligned shadow
/// the draw allocated; an owned texture level renders in place, inside the
/// texture's storage allocated before the draw.
#[test]
fn two_rgba16f_targets_render_into_tiled_shadows() {
    for storage in STORAGES {
        for (w, h) in SIZES {
            on_gc7000(|| {
                two_rgba16f(storage, w, h);
                let before: Vec<(u64, usize)> =
                    with_platform(|p| p.allocs.iter().map(|(g, m)| (*g, m.len() * 8)).collect());
                let (e, ws) = draw(w, h);
                assert_eq!(e, GL_NO_ERROR, "{storage:?} {w}x{h}: the draw");
                assert_eq!(single_buffer(&ws), Some(2), "{storage:?} {w}x{h}: SINGLE_BUFFER(2), every target tiled");
                let (pw, _) = yakogl::vivante::wide_target::padded(w, h);
                let mut seen = Vec::new();
                for rt in 0..TARGETS {
                    let (addr, stride) =
                        surface(&ws, rt).unwrap_or_else(|| panic!("{storage:?} {w}x{h}: RT{rt} is named"));
                    assert_eq!(stride, pw * 8, "{storage:?} {w}x{h}: RT{rt} at the shadow's padded stride");
                    let old = before.iter().any(|&(g, n)| addr >= g && addr < g + n as u64);
                    match storage {
                        Storage::Renderbuffers => {
                            assert_eq!(addr & 0xfff, 0, "{storage:?} {w}x{h}: RT{rt}'s shadow starts on a page");
                            assert!(!old, "{storage:?} {w}x{h}: RT{rt}'s shadow is made by the draw");
                        }
                        Storage::TextureLayers => {
                            assert!(old, "{storage:?} {w}x{h}: RT{rt} renders in its owned storage, no shadow")
                        }
                    }
                    assert!(!seen.contains(&addr), "{storage:?} {w}x{h}: RT{rt} has a shadow of its own");
                    seen.push(addr);
                }
                let fmt = rnndb("PE_FORMAT_A16B16G16R16F");
                let ext = rnndb("VIVS_PE_COLOR_FORMAT_FORMAT_EXT__MASK");
                let color = last(&ws, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
                assert_eq!((color & ext) >> ext.trailing_zeros(), fmt, "{storage:?} {w}x{h}: RT0 A16B16G16R16F");
                let cfg = last(&ws, pe_rt_config_8(1)).expect("RT_CONFIG");
                assert_eq!(
                    cfg & rt_config_format(0x3f),
                    rt_config_format(fmt),
                    "{storage:?} {w}x{h}: RT1 A16B16G16R16F"
                );
            });
        }
    }
}

/// Every pixel of both attachments reads back as the value stored for it:
/// each shadow went back into its own storage (at its level or layer),
/// no column moved.
#[test]
fn both_attachments_read_back_each_pixel_in_place() {
    for storage in STORAGES {
        for (w, h) in SIZES {
            on_gc7000(|| {
                two_rgba16f(storage, w, h);
                with_platform(|p| p.model = Some((w, h)));
                assert_eq!(draw(w, h).0, GL_NO_ERROR, "{storage:?} {w}x{h}: the draw");
                for rt in 0..TARGETS {
                    let got = read(rt, w, h);
                    for (i, px) in got.chunks(4).enumerate() {
                        let (x, y) = (i as u32 % w, i as u32 / w);
                        assert_eq!(px, value(rt, x, y), "{storage:?} {w}x{h}: attachment {rt}, pixel ({x}, {y})");
                    }
                }
            });
        }
    }
}
