// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): an owned texture level as the target
//! of a draw through the 4x scratch and of a draw that needs the y flip
//! (issue #24, docs/notes/gc-tiled-storage.md section 2 row 10; plan #583
//! item owned-rt-scratch).
//!
//! The GL core never hands either over for an owned level: a texture image
//! has no samples, and a framebuffer whose images differ in samples is
//! incomplete (ES 3.0 4.4.4.2), and `flip_y` is the default framebuffer's
//! alone (gl/framebuffer.rs `fb_flip_y`), never a texture's. So the draws
//! below are the GL core's own draw into an owned level with the one field
//! changed on its way into `gc_draw` (the table's `draw` hook), and the GL
//! path that does exist -- a 4x renderbuffer resolved by glBlitFramebuffer
//! into an owned level -- is checked through the API. That renderbuffer has
//! no scratch: its storage is the image of its samples, drawn in place, and
//! the blit is what averages them (the resolve engine, into a temporary the
//! GL core then tiles into the level).
//!
//! - Bottom-up (`flip_y`): drawn in place, TILED at the level's padded row,
//!   with the viewport and clip mirrored exactly as for a linear target of
//!   the same size (`backend::mirrors`). The flip study's negative-stride
//!   arm (a `test-knobs` knob) keeps its refusal: a negative stride on a
//!   TILED surface reverses the rows of tiles, not the pixel rows inside a
//!   tile (`owned_target_refusal`).
//! - The 4x scratch (`msaa-fbo`): drawn into the supertiled scratch, then
//!   resolved by the RS straight into the owned level: RS_CONFIG
//!   SOURCE_TILED | DEST_TILED | DOWNSAMPLE_X/Y, RS_DEST_STRIDE the level's
//!   padded row times four, the window the level rounded up to 16x4 in
//!   target pixels (which the owned layout's 16x4 padding holds), no padded
//!   temporary and no CPU copy (Mesa's resolve into a tiled resource,
//!   etnaviv_rs.c). The hook hands the level over as RGB565 for this: an
//!   owned 32-bit target of a 4x draw is an image of its own samples, drawn
//!   in place with no scratch (`backend::ms_in_place`,
//!   tests/gc_ms_inplace_draw.rs), which a texture level is not. RGB565 is
//!   the one format the resolve engine averages that has no layout of
//!   samples (`vivante::ms_colour::layout_of`).
//!
//! The host OSAL runs no GPU, so what the PE and RS write is the board's to
//! show (an X2 session).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_rt_scratch
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_tiled_storage_rt_scratch
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use yakogl::backend::{GlesDraw, YakoglBackend};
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
use yakogl::vivante::backend::{gc_draw, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs) -------------- */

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
    /// CPU waits for a fence (`wait`).
    waits: u32,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

/// While not 0, a new allocation holds [`fresh_byte`] at every offset
/// instead of zeros: this stand-in runs no GPU, so that is what a resolve's
/// temporary "holds" when the GL core reads it back.
static FRESH_PATTERN: AtomicU8 = AtomicU8::new(0);

/// The byte at offset `i` of an allocation made under [`FRESH_PATTERN`]:
/// another value in each of the four bytes of a pixel and in neighbouring
/// pixels and rows.
fn fresh_byte(i: usize) -> u8 {
    (i as u8).wrapping_mul(29) ^ ((i >> 6) as u8).wrapping_mul(7) ^ 0x33
}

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
        if FRESH_PATTERN.load(Ordering::SeqCst) != 0 {
            // SAFETY: the new allocation's own bytes.
            let b = unsafe { core::slice::from_raw_parts_mut(mem.as_mut_ptr() as *mut u8, size) };
            b.iter_mut().enumerate().for_each(|(i, v)| *v = fresh_byte(i));
        }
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
        p.kicks.push(words.to_vec());
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| p.waits += 1);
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

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
#[cfg(feature = "msaa-fbo")]
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

#[cfg(feature = "msaa-fbo")]
fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    let b = read_gpu(gpu, n * 4);
    let (words, _) = b.as_chunks::<4>();
    words.iter().map(|c| u32::from_le_bytes(*c)).collect()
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

/* ---- the draw hook ------------------------------------------------------ */

/// What the hook changes in a draw into an owned level before `gc_draw`.
const AS_GIVEN: u8 = 0;
/// `flip_y` set: the draw needs the y flip.
const FLIP_Y: u8 = 1;
/// `samples` 4 and the level taken as RGB565 (the module doc): the draw goes
/// through the 4x scratch (with `msaa-fbo`).
#[cfg(feature = "msaa-fbo")]
const SAMPLES_4: u8 = 2;
/// `flip_y` set on every draw, owned or not (the linear comparison).
const FLIP_Y_ALL: u8 = 3;

static MODE: AtomicU8 = AtomicU8::new(AS_GIVEN);

unsafe extern "C" fn hooked_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes one live draw.
    let mut d = unsafe { *draw };
    let owned = d.target_tiled & 1 != 0 && d.target_gpu != 0;
    match MODE.load(Ordering::SeqCst) {
        FLIP_Y if owned => d.flip_y = true,
        FLIP_Y_ALL => d.flip_y = true,
        #[cfg(feature = "msaa-fbo")]
        SAMPLES_4 if owned => {
            d.samples = 4;
            d.target_format = yakogl::backend::GLES_SURF_RGB565;
            d.targets[0].format = yakogl::backend::GLES_SURF_RGB565;
        }
        _ => {}
    }
    // SAFETY: a copy of the GL core's draw, live for the call.
    unsafe { gc_draw(&d) }
}

static HOOKED: YakoglBackend = YakoglBackend { draw: Some(hooked_draw), ..yakogl_backend_vivante };

/// Run `case` with the Vivante back end (behind the hook) up on the
/// stand-in OSAL, its owned storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    MODE.store(AS_GIVEN, Ordering::SeqCst);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &HOOKED;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    MODE.store(AS_GIVEN, Ordering::SeqCst);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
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

fn fill_program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// A quad over the lower-left part of a `w` x `h` viewport (not symmetric
/// in y, so a flip shows in the clip rectangle as well as the viewport).
static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 0.0, 0.5, 1.0, 1.0, 0.0, 0.5, 1.0];

fn quad(p: GLuint, w: u32, h: u32) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
}

fn find(stream: &[(u32, u32)], from: usize, reg: u32, pred: impl Fn(u32) -> bool) -> Option<usize> {
    stream.iter().enumerate().skip(from).find(|(_, (r, v))| *r == reg && pred(*v)).map(|(i, _)| i)
}

/// The last write of `reg` before index `at`.
fn last_before(s: &[(u32, u32)], at: usize, reg: u32) -> Option<u32> {
    s[..at].iter().rev().find(|(x, _)| *x == reg).map(|(_, v)| *v)
}

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/* ---- the owned level ---------------------------------------------------- */

/// An owned RGBA8 texture: a cube (level `level` of face `layer`) or a 2D
/// array (layer `layer` of level `level`), made with glTexStorage.
#[derive(Clone, Copy)]
struct Tex {
    target: GLenum,
    kind: Kind,
    w: u32,
    h: u32,
    layers: u32,
    levels: u8,
    level: u8,
    layer: u32,
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, 4, self.w, self.h, self.layers, self.levels, owned::PAD_X).expect("a layout")
    }
    fn size(&self) -> (u32, u32) {
        ((self.w >> self.level).max(1), (self.h >> self.level).max(1))
    }
}

/// Level 1 is 8x8: not the RS's 16x4 alignment, padded to 16x8 by the layout.
const CUBE: Tex =
    Tex { target: GL_TEXTURE_CUBE_MAP, kind: Kind::Cube, w: 16, h: 16, layers: 1, levels: 5, level: 1, layer: 3 };

/// Level 0 is 32x16: the RS's alignment.
const ARRAY: Tex =
    Tex { target: GL_TEXTURE_2D_ARRAY, kind: Kind::Array2D, w: 32, h: 16, layers: 4, levels: 3, level: 0, layer: 2 };

/// Make `t`; its name, storage address and size.
fn make(t: &Tex) -> (GLuint, u64, usize) {
    let before = allocations();
    let mut name: GLuint = 0;
    let (w, h, d, n) = (t.w as GLsizei, t.h as GLsizei, t.layers as GLsizei, GLsizei::from(t.levels));
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        match t.kind {
            Kind::Cube => glTexStorage2D(t.target, n, GL_RGBA8, w, h),
            _ => glTexStorage3D(t.target, n, GL_RGBA8, w, h, d),
        }
        no_error("glTexStorage");
    }
    let bytes = t.layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    (name, new[0].0, new[0].1)
}

/// A complete framebuffer, bound as GL_FRAMEBUFFER, on `t`'s level and layer.
fn attach(t: &Tex, name: GLuint, target: GLenum) -> GLuint {
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(target, fbo);
        let level = GLint::from(t.level);
        match t.kind {
            Kind::Cube => glFramebufferTexture2D(
                target,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + t.layer,
                name,
                level,
            ),
            _ => glFramebufferTextureLayer(target, GL_COLOR_ATTACHMENT0, name, level, t.layer as GLint),
        }
        no_error("attach");
        assert_eq!(glCheckFramebufferStatus(target), GL_FRAMEBUFFER_COMPLETE, "the framebuffer is complete");
    }
    fbo
}

/// A complete framebuffer, bound, on a new RGBA8 renderbuffer of `samples`.
fn renderbuffer_fbo(w: u32, h: u32, samples: GLsizei, target: GLenum) -> GLuint {
    let (mut fbo, mut rb): (GLuint, GLuint) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
        no_error("renderbuffer storage");
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(target, fbo);
        glFramebufferRenderbuffer(target, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(target), GL_FRAMEBUFFER_COMPLETE, "the renderbuffer framebuffer");
    }
    fbo
}

/// One draw of the fill quad into the bound framebuffer (`w` x `h`) under
/// `mode`, flushed: the writes of the kick, and the draws refused by it.
fn draw_under(mode: u8, p: GLuint, w: u32, h: u32) -> (Vec<(u32, u32)>, u32) {
    let refused0 = yakogl::vivante::backend::gc_refused_draws();
    let kicks0 = with_platform(|p| p.kicks.len());
    MODE.store(mode, Ordering::SeqCst);
    quad(p, w, h);
    MODE.store(AS_GIVEN, Ordering::SeqCst);
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let s = with_platform(|p| {
        assert_eq!(p.kicks.len(), kicks0 + 1, "the draw is one kick");
        writes(p.kicks.last().unwrap())
    });
    (s, yakogl::vivante::backend::gc_refused_draws() - refused0)
}

/// The viewport and clip words of the kick `s` of one draw into `at`: the
/// last of each (the kick's state is that draw's).
fn view_words(s: &[(u32, u32)], at: u32) -> [Option<u32>; 4] {
    assert!(find(s, 0, pe_pipe_color_addr(0), |v| v == at).is_some(), "the draw's colour address 0x{at:x}");
    [GC_PA_VIEWPORT_SCALE_Y, GC_PA_VIEWPORT_OFFSET_Y, GC_SE_SCISSOR_TOP, GC_SE_SCISSOR_BOTTOM]
        .map(|reg| last_before(s, s.len(), reg))
}

/* ---- bottom-up ---------------------------------------------------------- */

/// A draw that needs the y flip into an owned level: drawn in place, TILED
/// at the level's padded row (a positive stride), with the viewport and
/// clip mirrored as for a linear renderbuffer of the same size; nothing
/// refused, no GL error.
fn bottom_up(t: &Tex) {
    let layout = t.layout();
    let (name, gpu, _) = make(t);
    let (w, h) = t.size();
    let lv = layout.level[usize::from(t.level)];
    let at = (gpu + layout.layer_offset(t.level, t.layer) as u64) as u32;
    let p = fill_program();

    attach(t, name, GL_FRAMEBUFFER);
    let (upright, refused) = draw_under(AS_GIVEN, p, w, h);
    assert_eq!(refused, 0, "the upright draw is not refused");
    let (flipped, refused) = draw_under(FLIP_Y, p, w, h);
    assert_eq!(refused, 0, "the draw that needs the flip is not refused");

    let r = find(&flipped, 0, pe_pipe_color_addr(0), |v| v == at)
        .unwrap_or_else(|| panic!("the flipped draw's colour address 0x{at:x}: the owned level, in place"));
    assert!(find(&flipped, 0, pe_pipe_color_addr(1), |v| v == at).is_some(), "both pipes");
    let stride = last_before(&flipped, r, GC_PE_COLOR_STRIDE).expect("PE_COLOR_STRIDE before the address");
    assert_eq!(stride, lv.pitch, "PE_COLOR_STRIDE: the level's 16-padded row, positive (not bottom-up)");
    let fmt = last_before(&flipped, r, GC_PE_COLOR_FORMAT).expect("PE_COLOR_FORMAT");
    assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "TILED, not super-tiled");

    let (vu, vf) = (view_words(&upright, at), view_words(&flipped, at));
    let scale = |v: Option<u32>| v.expect("PA_VIEWPORT_SCALE_Y") as i32;
    assert_eq!(scale(vf[0]), -scale(vu[0]), "the flip mirrors PA_VIEWPORT_SCALE_Y");

    /* the same draw into a linear renderbuffer of the level's size */
    let rb_fbo = renderbuffer_fbo(w, h, 0, GL_FRAMEBUFFER);
    let (linear, refused) = draw_under(FLIP_Y_ALL, p, w, h);
    assert_eq!(refused, 0, "the linear flipped draw is not refused");
    let lat = (0..linear.len())
        .rev()
        .find(|&i| linear[i].0 == pe_pipe_color_addr(0))
        .map(|i| linear[i].1)
        .expect("the linear draw's colour address");
    assert_ne!(lat, at, "the renderbuffer is another surface");
    assert_eq!(view_words(&linear, lat), vf, "the owned level's flip is the linear target's: viewport and clip");
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &rb_fbo);
    }
}

#[test]
fn a_draw_needing_the_flip_into_an_owned_cube_face_level_is_mirrored_in_place() {
    on_gc7000(|| bottom_up(&CUBE));
}

#[test]
fn a_draw_needing_the_flip_into_an_owned_array_layer_is_mirrored_in_place() {
    on_gc7000(|| bottom_up(&ARRAY));
}

/// Without `msaa-fbo` the GL core stores no 4x renderbuffer (GL_MAX_SAMPLES
/// is 1), so the resolve blit into an owned level is the one-sample copy;
/// it is not refused and raises no error.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn without_msaa_fbo_a_renderbuffer_blit_into_an_owned_level_is_a_plain_copy() {
    on_gc7000(|| {
        let t = CUBE;
        let (name, _, _) = make(&t);
        let (w, h) = t.size();
        let p = fill_program();
        let read = renderbuffer_fbo(w, h, 1, GL_READ_FRAMEBUFFER);
        // SAFETY: plain GL calls.
        unsafe { glBindFramebuffer(GL_DRAW_FRAMEBUFFER, read) };
        let (_, refused) = draw_under(AS_GIVEN, p, w, h);
        assert_eq!(refused, 0);
        attach(&t, name, GL_DRAW_FRAMEBUFFER);
        // SAFETY: plain GL calls.
        unsafe {
            glBlitFramebuffer(
                0,
                0,
                w as GLint,
                h as GLint,
                0,
                0,
                w as GLint,
                h as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
            glFinish();
        }
        no_error("glBlitFramebuffer into the owned level");
    });
}

/* ---- the 4x scratch (msaa-fbo) ------------------------------------------ */

/// A draw into an owned level through the 4x scratch: the PE draws the
/// supertiled scratch, and the frame's end resolves it with the RS into
/// the owned level, TILED, over the window rounded up to 16x4 (in the
/// level's padding), with no temporary and no CPU copy. The level is drawn
/// as RGB565 (`SAMPLES_4`), so its row is that of 2-byte pixels, inside the
/// level's own.
#[cfg(feature = "msaa-fbo")]
fn scratch_into(t: &Tex) {
    let layout = t.layout();
    let (name, gpu, size) = make(t);
    let (w, h) = t.size();
    let at = (gpu + layout.layer_offset(t.level, t.layer) as u64) as u32;
    /* the level as the draw names it: the same tiles, 2 bytes a pixel */
    let lv = owned::owned_layout(t.kind, 2, t.w, t.h, t.layers, t.levels, owned::PAD_X).expect("a layout").level
        [usize::from(t.level)];
    assert!(lv.pitch <= layout.level[usize::from(t.level)].pitch, "inside the level's own rows");
    assert!(lv.padded_width >= w.next_multiple_of(16) && lv.padded_height >= h.next_multiple_of(4));
    let p = fill_program();
    attach(t, name, GL_FRAMEBUFFER);
    let (s, refused) = draw_under(SAMPLES_4, p, w, h);
    assert_eq!(refused, 0, "the 4x draw into the owned level is not refused");

    /* the draw: into the scratch, supertiled, never the level */
    let r = find(&s, 0, GC_PE_COLOR_FORMAT, |v| v & GC_PE_COLOR_FORMAT_SUPER_TILED != 0).expect("a 4x draw");
    let color = s[r..].iter().find(|(x, _)| *x == pe_pipe_color_addr(0)).map(|(_, v)| *v).expect("its colour address");
    assert_ne!(color, at, "the PE draws the scratch, not the level");
    let in_storage = |v: u32| (gpu..gpu + size as u64).contains(&u64::from(v));
    assert!(!in_storage(color), "the scratch is not in the owned storage");
    assert_eq!(
        last_before(&s, s.len(), GC_GL_MULTI_SAMPLE_CONFIG).map(|v| v & 0x3),
        Some(GC_MSAA_SAMPLES_4X & 0x3),
        "4x"
    );

    /* the resolve: scratch -> owned level, TILED */
    let k = find(&s, r, rs_pipe_dest_addr(0), |v| v == at).expect("an RS resolve into the owned level");
    let config = last_before(&s, k, GC_RS_CONFIG).expect("RS_CONFIG");
    let want = GC_RS_SOURCE_TILED | GC_RS_DEST_TILED | GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
    assert_eq!(config & want, want, "RS_CONFIG: supertiled source, TILED destination, downsampled: 0x{config:x}");
    assert_eq!(last_before(&s, k, GC_RS_DEST_STRIDE), Some(lv.pitch << 2), "RS_DEST_STRIDE: the padded row x 4");
    assert_eq!(last_before(&s, k, rs_pipe_source_addr(0)), Some(color), "RS source: the scratch the PE drew");
    let window = s[k..].iter().find(|(x, _)| *x == GC_RS_WINDOW_SIZE).map(|(_, v)| *v).expect("RS_WINDOW_SIZE");
    let (ew, eh) = (w.next_multiple_of(16), h.next_multiple_of(4));
    assert_eq!(window, rs_window_width(ew * 2) | rs_window_height(eh * 2), "the window: {ew}x{eh} pixels in samples");
    assert_eq!(s.iter().filter(|(x, _)| *x == rs_pipe_dest_addr(0)).count(), 1, "one RS job: no padded temporary");
    assert!(
        s.iter().filter(|(x, _)| *x == rs_pipe_dest_addr(0)).all(|(_, v)| *v == at),
        "the resolve writes the level itself"
    );

    /* a single-sampled draw into the level leaves the kept samples stale
     * (msaa_fbo.rs `touched`); the next 4x job reloads them from the owned
     * level, read TILED as a one-level owned 2D texture at the level's
     * start, and resolves into the level again */
    let (_, refused) = draw_under(AS_GIVEN, p, w, h);
    assert_eq!(refused, 0, "the single-sampled draw");
    let (s2, refused) = draw_under(SAMPLES_4, p, w, h);
    assert_eq!(refused, 0, "the second 4x draw is not refused");
    let di = find(&s2, 0, nte_descriptor_addr(0), |_| true).expect("the reload samples a texture");
    let d = words_at(u64::from(s2[di].1), GC_TEXDESC_BYTES / 4);
    let word = |reg: u32| d[reg as usize / 4];
    assert_eq!(
        word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "the reload reads the owned level TILED"
    );
    assert_eq!(word(texdesc_lod_addr(0)), at, "the reload's level 0: the owned level");
    let k2 = find(&s2, di, rs_pipe_dest_addr(0), |v| v == at).expect("the second job resolves into the level too");
    assert_eq!(last_before(&s2, k2, GC_RS_DEST_STRIDE), Some(lv.pitch << 2));
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
}

#[cfg(feature = "msaa-fbo")]
#[test]
fn a_4x_draw_into_an_owned_cube_face_level_resolves_into_its_padded_tiles() {
    on_gc7000(|| scratch_into(&CUBE));
}

#[cfg(feature = "msaa-fbo")]
#[test]
fn a_4x_draw_into_an_owned_array_layer_resolves_into_its_tiles() {
    on_gc7000(|| scratch_into(&ARRAY));
}

/// The path GL has: a 4x renderbuffer resolved into an owned cube face
/// level by glBlitFramebuffer. The 4x draw goes into the renderbuffer's own
/// storage, which holds its samples, and resolves nothing. The blit has the
/// resolve engine average the samples into a temporary (neither the
/// renderbuffer nor the texture), and the GL core lands that in the level's
/// tiles: no GL error, no refused draw, nothing outside the level's
/// rectangle written. The stand-in runs no GPU, so the temporary holds the
/// pattern it was allocated with, and each texel must be that pattern's
/// pixel of the resolve's window (its red and blue in the texture's order).
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_4x_renderbuffer_blitted_into_an_owned_level_lands_in_its_tiles() {
    use yakogl::vivante::ms_colour;
    on_gc7000(|| {
        let t = CUBE;
        let layout = t.layout();
        let (name, gpu, size) = make(&t);
        let (w, h) = t.size();
        let lv = layout.level[usize::from(t.level)];
        let at = gpu + layout.layer_offset(t.level, t.layer) as u64;
        let sentinel = vec![0x5au8; (w * h * 4) as usize];
        // SAFETY: plain GL calls; `sentinel` holds w x h RGBA8 texels.
        unsafe {
            for f in 0..6 {
                glTexSubImage2D(
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                    GLint::from(t.level),
                    0,
                    0,
                    w as GLsizei,
                    h as GLsizei,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    sentinel.as_ptr() as *const c_void,
                );
            }
        }
        no_error("sentinel");
        let p = fill_program();
        let read = renderbuffer_fbo(w, h, 4, GL_READ_FRAMEBUFFER);
        // SAFETY: plain GL calls.
        unsafe { glBindFramebuffer(GL_DRAW_FRAMEBUFFER, read) };
        let (s, refused) = draw_under(AS_GIVEN, p, w, h);
        assert_eq!(refused, 0, "the 4x draw");
        /* in place: the PE's colour surface is the renderbuffer's samples,
         * and the draw's kick resolves nothing */
        let ms = ms_colour::layout_of(w, h, yakogl::backend::GLES_SURF_RGBA8888).expect("a layout of samples");
        let rb = last_before(&s, s.len(), pe_pipe_color_addr(0)).expect("the draw's colour surface");
        assert_eq!(last_before(&s, s.len(), GC_PE_COLOR_STRIDE), Some(ms.pitch), "a row of samples");
        let tiling = last_before(&s, s.len(), GC_PE_COLOR_FORMAT).unwrap() & GC_PE_COLOR_FORMAT_SUPER_TILED;
        assert_ne!(tiling, 0, "the renderbuffer's samples are super-tiled");
        assert!(!(gpu..gpu + size as u64).contains(&u64::from(rb)), "drawn into the renderbuffer, not the texture");
        assert!(s.iter().all(|(x, _)| *x != rs_pipe_dest_addr(0)), "the draw's kick resolves nothing");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch is kept for the renderbuffer");
        let before = read_gpu(gpu, size);

        attach(&t, name, GL_DRAW_FRAMEBUFFER);
        let refused0 = yakogl::vivante::backend::gc_refused_draws();
        let kicks0 = with_platform(|p| p.kicks.len());
        FRESH_PATTERN.store(1, Ordering::SeqCst);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
            glBlitFramebuffer(
                0,
                0,
                w as GLint,
                h as GLint,
                0,
                0,
                w as GLint,
                h as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
            glFinish();
        }
        FRESH_PATTERN.store(0, Ordering::SeqCst);
        no_error("glBlitFramebuffer of the 4x renderbuffer into the owned level");
        assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused0, "nothing refused");

        /* the blit's resolve: the samples averaged into a temporary */
        let b: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
        let k = b.iter().rposition(|(x, _)| *x == rs_pipe_dest_addr(0)).expect("the blit resolves the renderbuffer");
        assert_eq!(b.iter().filter(|(x, _)| *x == rs_pipe_dest_addr(0)).count(), 1, "one RS job");
        let config = last_before(&b, b.len(), GC_RS_CONFIG).expect("RS_CONFIG");
        let want = GC_RS_SOURCE_TILED | GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
        assert_eq!(config & (want | GC_RS_DEST_TILED), want, "supertiled source, linear temporary: 0x{config:x}");
        assert_eq!(last_before(&b, b.len(), rs_pipe_source_addr(0)), Some(rb), "the RS reads the renderbuffer");
        let tmp = u64::from(b[k].1);
        assert!(!(gpu..gpu + size as u64).contains(&tmp), "resolved into a temporary, not the texture");
        assert!(!(u64::from(rb)..u64::from(rb) + u64::from(ms.bytes)).contains(&tmp), "nor over the samples");
        with_platform(|p| assert!(!p.allocs.contains_key(&tmp), "the temporary is freed"));
        let win = ms_colour::window(&ms, ms_colour::Rect { x: 0, y: 0, w, h }).expect("the resolve's window");
        assert_eq!((win.x, win.y), (0, 0));
        let pitch = (win.w * 4) as usize;
        assert_eq!(last_before(&b, b.len(), GC_RS_DEST_STRIDE), Some(pitch as u32), "rows of the window's width");

        let after = read_gpu(gpu, size);
        let level_at = (at - gpu) as usize;
        let mut inside = vec![false; size];
        for y in 0..h as usize {
            for x in 0..w as usize {
                /* TILED: 4x4 tiles of 64 bytes, a row of tiles per 4 rows */
                let off = level_at + (y / 4) * lv.pitch as usize * 4 + (x / 4) * 64 + ((y % 4) * 4 + x % 4) * 4;
                let src = y * pitch + x * 4;
                /* the pixel engine's B,G,R,A of the renderbuffer becomes the
                 * R,G,B,A of a texture that was uploaded and never rendered */
                let resolved: [u8; 4] = [2, 1, 0, 3].map(|i| fresh_byte(src + i));
                assert_eq!(after[off..off + 4], resolved, "texel ({x},{y}) is the temporary's pixel");
                inside[off..off + 4].fill(true);
            }
        }
        let outside = (0..size).filter(|&i| !inside[i] && after[i] != before[i]).count();
        assert_eq!(outside, 0, "bytes outside the level's rectangle changed");
    });
}
