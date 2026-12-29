// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a draw of several colour targets with
//! a level of an owned texture among them renders every target TILED, each
//! in a place of its own, instead of being refused (issue #24, item
//! owned-mrt; docs/notes/gc-tiled-storage.md section 2 row 10).
//!
//! With `vivante::owned::set_enabled(true)` every uncompressed 2D texture,
//! cube, 2D array and 3D texture is one TILED resource (16x4 padding).
//! PE_LOGIC_OP SINGLE_BUFFER is one switch for every target of a draw and
//! the 8-RT bank's RT_CONFIG has no tiled bit, so the pixel engine cannot
//! write an owned level TILED beside a LINEAR partner. `backend::owned_mrt`
//! renders each owned level in place (its address in the layout, its
//! level's 16-padded row) and each linear target (a renderbuffer) in a
//! tiled shadow of its own, which the CPU tiles in and untiles back as for
//! a draw with a 64-bit target among several (`wide_target.rs`). This file
//! checks, for
//!
//! - two owned RGBA8 targets (two layers of one 2D array),
//! - four owned RGBA16F targets (four 2D textures 24 texels wide, whose
//!   rows pad to 32),
//! - an owned RGBA8 layer beside an RGBA8 renderbuffer, in both orders, and
//!   beside an RGBA16F renderbuffer,
//!
//! that the draw is recorded, not refused, with SINGLE_BUFFER(2) and no
//! SUPER_TILED bit, and that the PE state words name each owned target's
//! tiled address (PE_PIPE_COLOR_ADDR / PE_COLOR_STRIDE for target 0, the
//! 8-RT bank's PE_RT_PIPE_COLOR_ADDR / PE_RT_CONFIG stride for the others)
//! and each renderbuffer's page-aligned shadow at its padded stride. A
//! model of the PE in the stand-in OSAL then stores each named target's
//! pixels 4x4-tiled, and both attachments of the RGBA8 pair read back every
//! pixel in place: the owned layer untiled from its resource, the
//! renderbuffer from its shadow once the kick retired.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_mrt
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
use yakogl::vivante::backend::pe_color_format;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_render.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
    /// While set, every kick that draws tiled into 4-byte targets gets each
    /// named target's `w` x `h` pixels ([`pixel`]) stored 4x4-tiled into the
    /// surface it names, as the board's PE would: `(w, h, targets)`.
    model: Option<(u32, u32, u32)>,
    /// The shadows earlier draws of the test rendered into: a later draw
    /// may find them made.
    shadows: Vec<u64>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// What target `rt`'s fragment at `(x, y)` stores in the PE model: every
/// pixel differs from its neighbours and from the other target's.
fn pixel(rt: u32, x: u32, y: u32) -> [u8; 4] {
    [x as u8, y as u8, (rt + 1) as u8 * 40, 255]
}

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide at
/// `bpp` bytes a pixel: written here from the hardware's layout, not taken
/// from the back end, so that a wrong address or copy there shows.
fn tiled_byte(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// Target `rt`'s address and stride in bytes as the writes name them: RT0
/// through PE_PIPE_COLOR_ADDR / PE_COLOR_STRIDE, the others through the 8-RT
/// bank.
fn surface(ws: &[(u32, u32)], rt: u32) -> Option<(u64, u32)> {
    if rt == 0 {
        Some((u64::from(last(ws, pe_pipe_color_addr(0))?), last(ws, GC_PE_COLOR_STRIDE)?))
    } else {
        Some((u64::from(last(ws, pe_rt_addr_8_pipe(rt, 0))?), rt_config_stride(last(ws, pe_rt_config_8(rt))?)))
    }
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let stream = words.to_vec();
        if let Some((w, h, n)) = p.model {
            let ws = writes(&stream);
            if single_buffer(&ws) == Some(2) {
                for rt in 0..n {
                    let Some((addr, stride)) = surface(&ws, rt) else { continue };
                    let Some((base, a)) = p.allocs.range_mut(..=addr).next_back().map(|(g, a)| (*g, a)) else {
                        continue;
                    };
                    let off = (addr - base) as usize;
                    // SAFETY: the allocation's own bytes.
                    let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
                    for y in 0..h {
                        for x in 0..w {
                            let at = off + tiled_byte(x, y, stride / 4, 4);
                            if at + 4 <= bytes.len() {
                                /* A8R8G8B8: B, G, R, A in memory */
                                let [r, g, b, a] = pixel(rt, x, y);
                                bytes[at..at + 4].copy_from_slice(&[b, g, r, a]);
                            }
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

/// PE_LOGIC_OP's SINGLE_BUFFER field of the writes.
fn single_buffer(ws: &[(u32, u32)]) -> Option<u32> {
    last(ws, GC_PE_LOGIC_OP)
        .map(|v| (v & pe_logic_op_single_buffer(3)) >> pe_logic_op_single_buffer(1).trailing_zeros())
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.model = None;
        p.shadows.clear();
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage, and for every test of this file */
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
    let faults = with_platform(|p| {
        p.model = None;
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

/// A program whose fragment shader writes `n` draw buffers, output `i` a
/// value of its own.
fn program(n: u32) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o[{n}];\n\
         void main() {{ for (int i = 0; i < {n}; i++) o[i] = vec4(0.25, 0.5, float(i + 1) / 8.0, 1.0); }}\n"
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// The storage the texture just made took: the one new allocation of the
/// layout's size (its base is the allocation's, page-aligned here).
fn storage_of(before: &[(u64, usize)], layout: &Layout) -> u64 {
    let bytes = layout.bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    new[0].0
}

/// An owned 2D array of `layers` `w` x `h` RGBA8 layers, one level, on
/// unit 0: its name, layout and storage address.
fn rgba8_array(w: u32, h: u32, layers: u32) -> (GLuint, Layout, u64) {
    let layout = owned::owned_layout(Kind::Array2D, 4, w, h, layers, 1, owned::PAD_X).expect("a layout");
    let before = allocations();
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D_ARRAY, name);
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA8, w as GLsizei, h as GLsizei, layers as GLsizei);
    }
    no_error("glTexStorage3D");
    (name, layout, storage_of(&before, &layout))
}

/// An owned `w` x `h` RGBA16F 2D texture, one level: its name, layout and
/// storage address.
fn rgba16f_2d(w: u32, h: u32) -> (GLuint, Layout, u64) {
    let layout = owned::owned_layout(Kind::Tex2D, 8, w, h, 1, 1, owned::PAD_X).expect("a layout");
    let before = allocations();
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA16F, w as GLsizei, h as GLsizei);
    }
    no_error("glTexStorage2D");
    (name, layout, storage_of(&before, &layout))
}

/// A `w` x `h` renderbuffer of `format` as colour attachment `k`.
fn renderbuffer(k: u32, format: GLenum, w: u32, h: u32) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k, GL_RENDERBUFFER, rb);
    }
    no_error("renderbuffer");
}

/// A new framebuffer, bound.
fn framebuffer() -> GLuint {
    let mut fbo = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    }
    fbo
}

/// Draw buffers 0..n on, the framebuffer complete.
fn draw_buffers(n: u32) {
    let bufs: Vec<GLenum> = (0..n).map(|k| GL_COLOR_ATTACHMENT0 + k).collect();
    // SAFETY: plain GL calls; the array outlives them.
    unsafe {
        glDrawBuffers(n as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "the framebuffer is complete");
    }
    no_error("glDrawBuffers");
}

/// Where each target is expected to render.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// In place in an owned layout: the address and the level's padded row.
    Owned(u64, u32),
    /// A renderbuffer's tiled shadow: its padded stride in bytes.
    Shadow(u32),
}

/// One draw of `n` targets over `w` x `h`, finished; checks it was recorded
/// (no error, no refusal), tiled (SINGLE_BUFFER(2), no SUPER_TILED bit), and
/// that each target's words name its place. Returns the writes.
fn draw_and_check(what: &str, w: u32, h: u32, places: &[Place]) -> Vec<(u32, u32)> {
    let n = places.len() as u32;
    let p = program(n);
    let before = allocations();
    let kicks0 = with_platform(|p| p.kicks.len());
    let refused0 = yakogl::vivante::backend::gc_refused_draws();
    // SAFETY: plain GL calls; QUAD is a static.
    let e = unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        e
    };
    assert_eq!(e, GL_NO_ERROR, "{what}: the draw is not refused (0x{e:x})");
    assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "{what}: no draw was refused");
    let ws: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
    assert!(!ws.is_empty(), "{what}: the draw was kicked");
    assert_eq!(single_buffer(&ws), Some(2), "{what}: SINGLE_BUFFER(2), every target tiled");
    let fmt = last(&ws, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
    assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "{what}: TILED, not super-tiled");
    let mut seen = Vec::new();
    for (rt, place) in places.iter().enumerate() {
        let rt = rt as u32;
        let (addr, stride) = surface(&ws, rt).unwrap_or_else(|| panic!("{what}: RT{rt} is named"));
        match *place {
            Place::Owned(at, pitch) => {
                assert_eq!(addr, at, "{what}: RT{rt} renders in place in its owned layout");
                assert_eq!(stride, pitch, "{what}: RT{rt} at its level's 16-padded row");
            }
            Place::Shadow(pitch) => {
                assert_eq!(addr & 0xfff, 0, "{what}: RT{rt}'s shadow starts on a page");
                let made = with_platform(|p| p.shadows.contains(&addr));
                assert!(
                    made || !before.iter().any(|&(g, s)| addr >= g && addr < g + s as u64),
                    "{what}: RT{rt} renders into a shadow a draw made, not the renderbuffer's linear rows"
                );
                with_platform(|p| p.shadows.push(addr));
                assert_eq!(stride, pitch, "{what}: RT{rt} at the shadow's padded stride");
            }
        }
        if rt == 0 {
            assert_eq!(last(&ws, pe_pipe_color_addr(1)).map(u64::from), Some(addr), "{what}: both pipes name RT0");
        }
        assert!(!seen.contains(&addr), "{what}: RT{rt} has a place of its own");
        seen.push(addr);
    }
    ws
}

/* ---- the tests ------------------------------------------------------------- */

/// Two layers of one owned RGBA8 2D array, 20x12 (rows padded to 32).
#[test]
fn two_owned_rgba8_layers_render_in_place() {
    on_gc7000(|| {
        let (w, h) = (20, 12);
        let (tex, layout, gpu) = rgba8_array(w, h, 4);
        framebuffer();
        // SAFETY: plain GL calls.
        unsafe {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, 1);
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + 1, tex, 0, 3);
        }
        draw_buffers(2);
        let pitch = layout.level[0].pitch;
        assert_eq!(pitch, 32 * 4, "the level's 16-padded row");
        let wide0 = yakogl::vivante::wide_target::counts();
        draw_and_check(
            "two owned RGBA8 layers",
            w,
            h,
            &[
                Place::Owned(gpu + layout.layer_offset(0, 1) as u64, pitch),
                Place::Owned(gpu + layout.layer_offset(0, 3) as u64, pitch),
            ],
        );
        assert_eq!(yakogl::vivante::wide_target::counts(), wide0, "no shadow tiled in or out");
    });
}

/// Four owned RGBA16F 2D textures, 24x10 (rows padded to 32 texels).
#[test]
fn four_owned_rgba16f_targets_render_in_place() {
    on_gc7000(|| {
        let (w, h) = (24, 10);
        let texes: Vec<(GLuint, Layout, u64)> = (0..4).map(|_| rgba16f_2d(w, h)).collect();
        framebuffer();
        for (k, (tex, _, _)) in texes.iter().enumerate() {
            // SAFETY: a plain GL call.
            unsafe {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as GLenum, GL_TEXTURE_2D, *tex, 0)
            };
        }
        draw_buffers(4);
        let places: Vec<Place> = texes
            .iter()
            .map(|(_, layout, gpu)| {
                assert_eq!(layout.level[0].pitch, 32 * 8, "the level's 16-padded row");
                Place::Owned(gpu + u64::from(layout.level[0].off), layout.level[0].pitch)
            })
            .collect();
        let wide0 = yakogl::vivante::wide_target::counts();
        let ws = draw_and_check("four owned RGBA16F", w, h, &places);
        assert_eq!(yakogl::vivante::wide_target::counts(), wide0, "no shadow tiled in or out");
        let f16 = pe_color_format(yakogl::backend::GLES_SURF_RGBA16F).0;
        for rt in 1..4 {
            let cfg = last(&ws, pe_rt_config_8(rt)).expect("RT_CONFIG");
            assert_eq!(cfg & rt_config_format(0x3f), rt_config_format(f16), "RT{rt}: the RGBA16F PE format");
        }
    });
}

/// An owned RGBA8 layer beside an RGBA8 renderbuffer, in both orders: the
/// layer in place, the renderbuffer in a tiled shadow; then, with the PE
/// model on, both read back every pixel in place.
#[test]
fn an_owned_layer_beside_a_renderbuffer_renders_tiled_both() {
    for owned_first in [true, false] {
        on_gc7000(|| {
            let (w, h) = (20, 12);
            let what = if owned_first { "owned + renderbuffer" } else { "renderbuffer + owned" };
            let (tex, layout, gpu) = rgba8_array(w, h, 2);
            framebuffer();
            let (k_owned, k_rb) = if owned_first { (0, 1) } else { (1, 0) };
            // SAFETY: a plain GL call.
            unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k_owned, tex, 0, 1) };
            renderbuffer(k_rb, GL_RGBA8, w, h);
            draw_buffers(2);
            let own = Place::Owned(gpu + layout.layer_offset(0, 1) as u64, layout.level[0].pitch);
            let shadow = Place::Shadow(32 * 4);
            let places = if owned_first { [own, shadow] } else { [shadow, own] };
            let (tiled0, untiled0) = yakogl::vivante::wide_target::counts();
            draw_and_check(what, w, h, &places);
            let (tiled1, untiled1) = yakogl::vivante::wide_target::counts();
            assert!(tiled1 > tiled0, "{what}: the renderbuffer was tiled into its shadow");
            assert!(untiled1 > untiled0, "{what}: the shadow went back into the renderbuffer");

            /* the PE model stores each target's pixels; both read back */
            assert_eq!(
                pe_color_format(yakogl::backend::GLES_SURF_RGBA8888).0,
                GC_PE_FORMAT_A8R8G8B8,
                "the model stores RGBA8 targets as A8R8G8B8"
            );
            with_platform(|p| p.model = Some((w, h, 2)));
            draw_and_check(what, w, h, &places);
            with_platform(|p| p.model = None);
            for rt in 0..2u32 {
                let mut buf = vec![0u8; (w * h * 4) as usize];
                // SAFETY: the buffer holds w * h RGBA8 pixels.
                unsafe {
                    glReadBuffer(GL_COLOR_ATTACHMENT0 + rt);
                    glReadPixels(
                        0,
                        0,
                        w as GLsizei,
                        h as GLsizei,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        buf.as_mut_ptr() as *mut _,
                    );
                }
                no_error("glReadPixels");
                for (i, px) in buf.chunks(4).enumerate() {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    assert_eq!(px, pixel(rt, x, y), "{what}: attachment {rt}, pixel ({x}, {y})");
                }
            }
        });
    }
}

/// An owned RGBA8 layer beside an RGBA16F renderbuffer: each at its own
/// pixel size, the shadow at the 8-byte padded stride.
#[test]
fn an_owned_layer_beside_a_wider_renderbuffer() {
    on_gc7000(|| {
        let (w, h) = (17, 13);
        let (tex, layout, gpu) = rgba8_array(w, h, 3);
        framebuffer();
        // SAFETY: a plain GL call.
        unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, 2) };
        renderbuffer(1, GL_RGBA16F, w, h);
        draw_buffers(2);
        let ws = draw_and_check(
            "owned RGBA8 + RGBA16F renderbuffer",
            w,
            h,
            &[Place::Owned(gpu + layout.layer_offset(0, 2) as u64, layout.level[0].pitch), Place::Shadow(32 * 8)],
        );
        let f16 = pe_color_format(yakogl::backend::GLES_SURF_RGBA16F).0;
        let cfg = last(&ws, pe_rt_config_8(1)).expect("RT_CONFIG");
        assert_eq!(cfg & rt_config_format(0x3f), rt_config_format(f16), "RT1: the RGBA16F PE format");
    });
}
