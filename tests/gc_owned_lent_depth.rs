// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): the depth
//! and stencil of a default surface the caller lends without EGL
//! (`gl_context_create_for_surface`, `gl_context_bind_surface`) are one owned
//! D24S8 storage of the context, as those of the surface `gl_context_create`
//! makes are (`tests/gc_owned_ctx_depth.rs`; issue #24, plan #583 item
//! lent-surface-depth; docs/notes/gc-tiled-storage.md).
//!
//! This file checks:
//!
//! - lending a surface, at creation or by a bind, allocates the storage: the
//!   owned layout's bytes on its alignment, zeroed; clears and depth-tested
//!   and stencil-tested draws name it in place; blits move its values and
//!   glReadPixels reads the lent colour;
//! - a 4-sample surface's storage holds the samples, and the context owns a
//!   second allocation beside it, the image of the colour's samples
//!   (`vivante::ms_colour`). A draw is in both, in every build and whatever
//!   `gc_debug_msaa` says (tests/gc_ms_surface.rs has the colour's side);
//! - a format with no sample layout (RGB565) asked for with 4 samples has
//!   one: GL_SAMPLES says so, the storage is the 1x one and draws are not
//!   refused; RGBA8888 and XRGB8888 keep 4;
//! - a surface of the same size and sample count bound next has the same
//!   storage with its contents, any other one new, zeroed storage;
//! - the storage is freed once, by a bind that replaces it and by the
//!   context's end, after the kick that names it; the lent colour never;
//! - with no memory for it the creation answers null and keeps nothing, and
//!   the bind answers `-ENOMEM` and leaves the surface before it as it was;
//! - an EGL surface has the storage EGL made and no second one, also after
//!   the C entry was used on EGL's context;
//! - no draw names another depth surface than that storage.
//!
//! The stand-in GPU executes nothing: the tests put the words where the pixel
//! engine keeps them (`owned::window_depth_offset`, measured on the
//! Armadillo-X2). Its kicks complete only when something waits for them.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_lent_depth
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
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
    /// The size an allocation of which fails (0: none).
    refuse: usize,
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
        if size == p.refuse {
            return -12;
        }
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

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

/// An EGL window's pages.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor, filled when the answer is 0.
    unsafe {
        let rc = p_gpu_alloc(heap, size, flags, out);
        if rc == 0 {
            (*out).phys = phys;
        }
        rc
    }
}

/// A display: EGL double-buffers its windows.
unsafe extern "C" fn p_present(_m: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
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
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: Some(p_map_phys),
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
    present: Some(p_present),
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

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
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

/* ---- the surface --------------------------------------------------------- */

/// A lent surface, bound to a context that holds its depth.
struct Surface {
    ctx: *mut GlContext,
    colour: u64,
    /// The storage of its depth and stencil.
    depth: u64,
    w: u32,
    h: u32,
}

/// Wider than one super-tile, and no multiple of it.
const W: u32 = 70;
const H: u32 = 37;
const FORMAT: u8 = yakogl::backend::GLES_SURF_RGBA8888;

fn layout(w: u32, h: u32) -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, w, h, 1, 1).expect("an owned depth layout")
}

/// A colour surface of the caller's.
fn lend(w: u32, h: u32) -> OsalGpuMem {
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: the stand-in's own entry.
    unsafe { assert_eq!(p_gpu_alloc(0x1000_0000, (w.next_multiple_of(2) * h * 4) as usize, 0, &mut m), 0) };
    m
}

/// A new context on lent surface `m`, current.
fn create(m: &OsalGpuMem, w: u32, h: u32, samples: u8) -> *mut GlContext {
    create_as(m, w, h, FORMAT, samples)
}

/// [`create`] of a surface of `format`.
fn create_as(m: &OsalGpuMem, w: u32, h: u32, format: u8, samples: u8) -> *mut GlContext {
    let mut m = *m;
    // SAFETY: a plain call; the descriptor is read during it.
    unsafe { context::gl_context_create_for_surface(&mut m, w, h, format, samples, context::GROUP_NONE) }
}

/// Bind lent surface `m` to the current context.
fn bind(m: &OsalGpuMem, w: u32, h: u32, samples: u8) -> i32 {
    bind_as(m, w, h, FORMAT, samples)
}

/// [`bind`] of a surface of `format`.
fn bind_as(m: &OsalGpuMem, w: u32, h: u32, format: u8, samples: u8) -> i32 {
    let mut m = *m;
    // SAFETY: as above.
    unsafe { context::gl_context_bind_surface(&mut m, w, h, format, samples) }
}

/// The one allocation made since `before`, and that it is the storage of the
/// owned layout of `w` x `h` texels: its bytes, on its alignment, zeroed.
fn made_since(before: &[u64], w: u32, h: u32) -> u64 {
    let made: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
    assert_eq!(made.len(), 1, "one allocation: {made:x?}");
    assert_eq!(size_of_alloc(made[0]), depth_bytes(w, h), "of the owned layout's bytes");
    assert_eq!(made[0] % u64::from(layout(w, h).align), 0, "on the layout's alignment");
    assert!(with_platform(|p| p.allocs[&made[0]].iter().all(|&v| v == 0)), "no earlier user's depth");
    made[0]
}

/// The two allocations made since `before` for a 4-sample `w` x `h` surface:
/// its depth, the owned layout of `2w` x `2h` texels, and after it the image
/// of its colour samples (`ms_colour::layout_of`), each with its layout's
/// bytes on its alignment, zeroed. The two have one size where both are
/// padded to the same super-tiles, so they are told apart by their order;
/// the draws of the cases name each in its place.
fn made_4x_since(before: &[u64], w: u32, h: u32) -> (u64, u64) {
    let made: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
    assert_eq!(made.len(), 2, "the depth and the samples: {made:x?}");
    let ms = yakogl::vivante::ms_colour::layout_of(w, h, FORMAT).expect("a layout of samples");
    assert_eq!(size_of_alloc(made[0]), depth_bytes(2 * w, 2 * h), "the depth: the owned layout's bytes");
    assert_eq!(made[0] % u64::from(layout(2 * w, 2 * h).align), 0, "the depth: on the layout's alignment");
    assert_eq!(size_of_alloc(made[1]), (ms.bytes as usize).div_ceil(8) * 8, "the samples: their layout's bytes");
    assert_eq!(made[1] % u64::from(ms.align), 0, "the samples: on their alignment");
    for m in &made {
        assert!(with_platform(|p| p.allocs[m].iter().all(|&v| v == 0)), "no earlier user's words");
    }
    (made[0], made[1])
}

/// How a surface is lent.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Creation,
    /// In place of the one `gl_context_create` made.
    Bind,
}

fn surface(by: By, w: u32, h: u32) -> Surface {
    let m = lend(w, h);
    let (ctx, depth) = match by {
        By::Creation => {
            let before = live();
            (create(&m, w, h, 1), made_since(&before, w, h))
        }
        By::Bind => {
            // SAFETY: a plain call.
            let ctx = unsafe { context::gl_context_create(16, 16) };
            let before = live();
            assert_eq!(bind(&m, w, h, 1), 0);
            (ctx, made_since(&before, w, h))
        }
    };
    assert!(!ctx.is_null(), "a context");
    // SAFETY: a plain GL call.
    unsafe { glViewport(0, 0, w as GLsizei, h as GLsizei) };
    Surface { ctx, colour: m.gpu, depth, w, h }
}

/// The bytes the stand-in rounds an allocation of the layout to.
fn depth_bytes(w: u32, h: u32) -> usize {
    (layout(w, h).bytes as usize).div_ceil(8) * 8
}

fn size_of_alloc(gpu: u64) -> usize {
    with_platform(|p| p.allocs[&gpu].len() * 8)
}

impl Surface {
    fn bytes<R>(&self, f: impl FnOnce(&mut [u8]) -> R) -> R {
        let gpu = self.depth;
        with_platform(|p| {
            let a = p.allocs.get_mut(&gpu).expect("live storage");
            // SAFETY: the allocation's bytes, exclusively borrowed.
            f(unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) })
        })
    }

    /// The D24S8 words (depth in bits 31..8, stencil in 7..0), GL's rows:
    /// the storage's rows, where the pixel engine keeps a window's depth.
    fn words(&self) -> Vec<u32> {
        let (w, h, l) = (self.w, self.h, layout(self.w, self.h));
        let at = |i: u32| owned::window_depth_offset(&l, i % w, i / w);
        let out: Vec<u32> = self.bytes(|b| {
            (0..w * h).map(|i| u32::from_le_bytes(b[at(i)..at(i) + 4].try_into().expect("a word"))).collect()
        });
        gl_rows(&out, w)
    }

    /// Put `px` (GL's rows) there as the pixel engine would have.
    fn put(&self, px: &[u32]) {
        let (w, l) = (self.w, layout(self.w, self.h));
        let src = gl_rows(px, w);
        self.bytes(|b| {
            for (i, v) in (0..).zip(&src) {
                let at = owned::window_depth_offset(&l, i % w, i / w);
                b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        });
    }
}

/// The current surface's memory rows as GL's rows, and back: the same rows
/// for one stored y-up, reversed for a window scanned out top row first.
fn gl_rows(px: &[u32], w: u32) -> Vec<u32> {
    if context::current().expect("a current context").default_y_up {
        px.to_vec()
    } else {
        px.chunks(w as usize).rev().flatten().copied().collect()
    }
}

/// A picture with another word at every pixel.
fn pattern(w: u32, h: u32, seed: u32) -> Vec<u32> {
    (0..w * h).map(|i| ((i * 1021 + seed * 77_777 + 5) & 0xff_ffff) << 8 | ((i * 7 + seed) & 0xff)).collect()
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

/// The depth surface a stream names: `s`'s storage, D24S8 at the layout's
/// pitch and row-linear, beside the lent linear colour.
fn names_the_storage(s: &Surface, w: &[(u32, u32)], what: &str) {
    for pipe in 0..2 {
        let at = all(w, pe_pipe_depth_addr(pipe));
        assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == s.depth), "{what}: {at:x?}, not 0x{:x}", s.depth);
    }
    assert_eq!(last(w, GC_PE_DEPTH_STRIDE), Some(layout(s.w, s.h).level[0].pitch), "{what}: PE_DEPTH_STRIDE");
    let config = last(w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
    assert_eq!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: row-linear, as the linear colour beside it");
    assert_ne!(config & GC_PE_DEPTH_WRITE_ENABLE, 0, "{what}: depth is written");
    assert_eq!(config & 0x30, GC_PE_DEPTH_FORMAT_D24S8, "{what}: D24S8");
    /* the rows may be drawn from the last one up */
    let at = u64::from(last(w, pe_pipe_color_addr(0)).expect("PE_PIPE_COLOR_ADDR"));
    let colour = s.colour..s.colour + size_of_alloc(s.colour) as u64;
    assert!(colour.contains(&at), "{what}: the colour 0x{at:x} is the lent one, {colour:x?}");
}

/// Record a quad of the current context with the depth test, the stencil
/// test or both on.
fn quad(prog: GLuint, depth: bool, stencil: bool) {
    assert_eq!(try_quad(prog, depth, stencil), GL_NO_ERROR, "the quad");
}

/// [`quad`], and the GL error of it.
fn try_quad(prog: GLuint, depth: bool, stencil: bool) -> GLenum {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        if depth {
            glEnable(GL_DEPTH_TEST);
        }
        glDepthFunc(GL_LEQUAL);
        if stencil {
            glEnable(GL_STENCIL_TEST);
        }
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    err()
}

/// A frame of `s`, the current context: a clear of depth and stencil, then a
/// depth-tested and a stencil-tested quad, each in `s`'s storage.
fn frame(s: &Surface, prog: GLuint, what: &str) {
    let refused = (gc_refused_draws(), yakogl::backend::draws_refused());
    let kicks0 = kicks();
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(0.75);
        glClearStencil(3);
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFinish();
    }
    let c = writes_since(kicks0);
    let mut at = all(&c, pe_pipe_depth_addr(0));
    for r in [GC_RS_DEST_ADDR, rs_pipe_dest_addr(0), rs_pipe_dest_addr(1)] {
        at.extend(all(&c, r).into_iter().filter(|&v| v != 0));
    }
    assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == s.depth), "{what}: the clear writes {at:x?}");
    let kicks0 = kicks();
    quad(prog, true, false);
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    names_the_storage(s, &writes_since(kicks0), &format!("{what}, the depth test"));
    let kicks0 = kicks();
    quad(prog, true, true);
    // SAFETY: as above.
    unsafe { glFinish() };
    names_the_storage(s, &writes_since(kicks0), &format!("{what}, both tests"));
    let kicks0 = kicks();
    quad(prog, false, true);
    // SAFETY: as above.
    unsafe { glFinish() };
    let at = all(&writes_since(kicks0), pe_pipe_depth_addr(0));
    assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == s.depth), "{what}, the stencil test: {at:x?}");
    assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused, "{what}: refused");
}

fn blit(from: GLuint, to: GLuint, s: [GLint; 4], d: [GLint; 4], mask: GLbitfield) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, from);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, to);
        glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], mask, GL_NEAREST);
    }
    assert_eq!(err(), GL_NO_ERROR, "glBlitFramebuffer {s:?} -> {d:?}, mask 0x{mask:x}");
}

/// The depth went through f32 and back: a 24-bit value survives that.
fn assert_words(got: &[u32], want: &[u32], what: &str) {
    if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
        panic!("{what}: pixel ({}, {}) is {:08x}, want {:08x}", i as u32 % W, i as u32 / W, got[i], want[i]);
    }
}

const WHOLE: [GLint; 4] = [0, 0, W as GLint, H as GLint];

/* ---- the cases ----------------------------------------------------------- */

const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;

/// Wait for every kick: what was freed is given back.
fn settle() {
    // SAFETY: a plain GL call, and the stand-in's own entry.
    unsafe {
        glFinish();
        p_wait(i64::MAX, 0);
    }
}

/// Lent at creation or by a bind: the storage of the owned layout, and every
/// clear and tested draw in it.
#[test]
fn every_draw_tests_the_context_s_storage() {
    for by in [By::Creation, By::Bind] {
        for (w, h) in [(64, 64), (W, H), (8, 200)] {
            on_gc7000(|| {
                let s = surface(by, w, h);
                let prog = program(FS);
                for k in 0..3 {
                    frame(&s, prog, &format!("{by:?} {w}x{h}, frame {k}"));
                }
            });
        }
    }
}

/// A new D24S8 texture of the surface's size in a framebuffer: the
/// framebuffer and the storage.
fn depth_texture() -> (GLuint, u64) {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH24_STENCIL8, W as GLsizei, H as GLsizei);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, NameKind::Texture, tex).expect("a texture");
    (fb, c.texture_object(slot).expect("a texture object").mem.gpu)
}

/// `to` with the bits of `from` that `mask` names.
fn merged(from: &[u32], to: &[u32], mask: GLbitfield) -> Vec<u32> {
    let bits = if mask & DEPTH != 0 { 0xffff_ff00 } else { 0 } | if mask & STENCIL != 0 { 0xff } else { 0 };
    from.iter().zip(to).map(|(f, t)| (f & bits) | (t & !bits)).collect()
}

/// Depth and stencil out of the lent surface and into it, and its colour
/// read after them.
#[test]
fn blits_and_reads_move_the_values() {
    for by in [By::Creation, By::Bind] {
        on_gc7000(|| {
            let s = surface(by, W, H);
            frame(&s, program(FS), "before the blits");
            let colour = put_colour(&s);
            let (fb, gpu) = depth_texture();
            let (ps, pt) = (pattern(W, H, 3), pattern(W, H, 4));
            for mask in [DEPTH, STENCIL, DEPTH | STENCIL] {
                let what = format!("{by:?}, mask 0x{mask:x}");
                s.put(&ps);
                put_texture(gpu, &pt);
                blit(0, fb, WHOLE, WHOLE, mask);
                assert_words(&texture_words(gpu), &merged(&ps, &pt, mask), &format!("{what}: out"));
                assert_words(&s.words(), &ps, &format!("{what}: only read"));
                put_texture(gpu, &pt);
                blit(fb, 0, WHOLE, WHOLE, mask);
                assert_words(&s.words(), &merged(&pt, &ps, mask), &format!("{what}: in"));
                assert_words(&read_colour(), &colour, &format!("{what}: glReadPixels"));
            }
        });
    }
}

/// 4x drawing on (`test-knobs`; without it the back end has none) until the
/// guard goes.
#[cfg(feature = "test-knobs")]
fn msaa_on() -> impl Drop {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            yakogl::vivante::backend::gc_debug_set_msaa(0);
        }
    }
    yakogl::vivante::backend::gc_debug_set_msaa(1);
    Off
}

/// GL_SAMPLES and GL_SAMPLE_BUFFERS of the current context's surface.
fn samples() -> (GLint, GLint) {
    let (mut n, mut buffers) = (-1, -1);
    // SAFETY: plain queries into locals.
    unsafe {
        glGetIntegerv(GL_SAMPLES, &mut n);
        glGetIntegerv(GL_SAMPLE_BUFFERS, &mut buffers);
    }
    (n, buffers)
}

/// The storage of a 4-sample surface holds 2 x 2 texels a pixel, beside the
/// image of its colour samples, and a draw is in both: in every build, with
/// the 4x knob off and (`test-knobs`) on.
#[test]
fn a_4_sample_surface_s_storage_holds_its_samples() {
    const S: u32 = 64;
    let formats = [FORMAT, yakogl::backend::GLES_SURF_XRGB8888];
    let cases = [By::Creation, By::Bind].into_iter().flat_map(|by| formats.map(|f| (by, f)));
    for ((by, format), knob) in cases.flat_map(|c| [false, true].map(|k| (c, k))) {
        if knob && !cfg!(feature = "test-knobs") {
            continue;
        }
        on_gc7000(|| {
            #[cfg(feature = "test-knobs")]
            let _off = knob.then(msaa_on);
            let m = lend(S, S);
            let (depth, colour) = match by {
                By::Creation => {
                    let before = live();
                    assert!(!create_as(&m, S, S, format, 4).is_null());
                    made_4x_since(&before, S, S)
                }
                By::Bind => {
                    surface(By::Creation, S, S);
                    settle();
                    let before = live();
                    assert_eq!(bind_as(&m, S, S, format, 4), 0);
                    made_4x_since(&before, S, S)
                }
            };
            let by = format!("{by:?}, knob {knob}");
            assert_eq!(samples(), (4, 1), "{by}, format {format}");
            let prog = program(FS);
            let refused = gc_refused_draws();
            let kicks0 = kicks();
            let e = try_quad(prog, true, true);
            // SAFETY: a plain GL call.
            unsafe { glFinish() };
            let w = writes_since(kicks0);
            /* 0: the reload of the colour samples, which has no depth */
            let at: Vec<u32> = all(&w, pe_pipe_depth_addr(0)).into_iter().filter(|&v| v != 0).collect();
            assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == depth), "{by}: {at:x?}");
            let strides = all(&w, GC_PE_DEPTH_STRIDE);
            let pitch = layout(2 * S, 2 * S).level[0].pitch;
            assert!(strides.contains(&pitch) && strides.iter().all(|&v| v == 0 || v == pitch), "{strides:x?}");
            assert_eq!((e, gc_refused_draws()), (GL_NO_ERROR, refused), "{by}: refused");
            /* the colour is drawn in the image of its samples, never in the
             * lent rows, which the resolve engine writes */
            let at = all(&w, pe_pipe_color_addr(0));
            assert!(!at.is_empty() && at.iter().all(|&v| u64::from(v) == colour), "{by}: the colour {at:x?}");
            assert!(all(&w, rs_pipe_dest_addr(0)).contains(&(m.gpu as u32)), "{by}: averaged into the lent rows");
        });
    }
}

/// RGB565 has no sample layout: a surface of it asked for with 4 samples has
/// one, decided when it is lent. The storage is the 1x one, and a quad is
/// drawn in it without an error, with 4x drawing on and off; the surface
/// bound again keeps it, in place of a 4x surface of its size too.
#[test]
fn a_4_sample_rgb565_surface_has_one_sample() {
    const S: u32 = 64;
    const RGB565: u8 = yakogl::backend::GLES_SURF_RGB565;
    for (by, knob) in [By::Creation, By::Bind].into_iter().flat_map(|by| [false, true].map(|k| (by, k))) {
        if knob && !cfg!(feature = "test-knobs") {
            continue;
        }
        on_gc7000(|| {
            let what = format!("{by:?}, knob {knob}");
            #[cfg(feature = "test-knobs")]
            let _off = knob.then(msaa_on);
            let m = lend(S, S);
            let depth = match by {
                By::Creation => {
                    let before = live();
                    assert!(!create_as(&m, S, S, RGB565, 4).is_null());
                    made_since(&before, S, S)
                }
                By::Bind => {
                    surface(By::Creation, S, S);
                    assert_eq!(bind(&m, S, S, 4), 0);
                    assert_eq!(samples(), (4, 1), "{what}: the surface before it");
                    settle();
                    let before = live();
                    assert_eq!(bind_as(&m, S, S, RGB565, 4), 0);
                    made_since(&before, S, S)
                }
            };
            assert_eq!(samples(), (0, 0), "{what}");
            // SAFETY: a plain GL call.
            unsafe { glViewport(0, 0, S as GLsizei, S as GLsizei) };
            let s = Surface { ctx: context::current().expect("a context"), colour: m.gpu, depth, w: S, h: S };
            let prog = program(FS);
            frame(&s, prog, &what);
            settle();
            let before = live();
            assert_eq!(bind_as(&m, S, S, RGB565, 4), 0);
            assert_eq!(live(), before, "{what}: the same storage");
            frame(&s, prog, &format!("{what}, bound again"));
        });
    }
}

/// The same surface again, and another one of its size (the next buffer of a
/// swap): the same storage with its contents, and no allocation.
#[test]
fn a_surface_of_the_same_size_keeps_the_storage_and_its_contents() {
    for by in [By::Creation, By::Bind] {
        on_gc7000(|| {
            let mut s = surface(by, W, H);
            let prog = program(FS);
            let other = lend(W, H);
            /* the back end's own allocations for a frame are made once */
            frame(&s, prog, "the first frame");
            settle();
            let before = live();
            let first = s.colour;
            for (k, gpu) in [first, other.gpu, other.gpu, first].into_iter().enumerate() {
                let px = pattern(W, H, k as u32);
                s.put(&px);
                assert_eq!(bind(&OsalGpuMem { gpu, ..other }, W, H, 1), 0);
                s.colour = gpu;
                assert_eq!(live(), before, "bind {k}: nothing allocated or freed");
                assert_words(&s.words(), &px, &format!("bind {k}: the contents"));
                frame(&s, prog, &format!("bind {k}"));
            }
        });
    }
}

/// A bind of another size or sample count, with a kick in flight and with a
/// frame still being recorded: new storage, and the old one is freed once and
/// held until the kick that names it is done (the stand-in's faults).
#[test]
fn another_size_or_sample_count_has_new_storage() {
    for submitted in [true, false] {
        on_gc7000(|| {
            let mut s = surface(By::Creation, W, H);
            let prog = program(FS);
            for (w, h, samples) in [(200, 130, 1), (34, 9, 1), (34, 9, 4), (34, 9, 1), (W, H, 1)] {
                let what = format!("submitted {submitted}, {w}x{h}, {samples} samples");
                let m = lend(w, h);
                let drawn = context::current().expect("a context").default_samples == 1;
                let kicks0 = kicks();
                if drawn {
                    quad(prog, true, true);
                }
                if submitted {
                    // SAFETY: a plain GL call.
                    unsafe { glFlush() };
                }
                let before = live();
                assert_eq!(bind(&m, w, h, samples), 0, "{what}");
                let depth = match samples > 1 {
                    true => made_4x_since(&before, w, h).0,
                    false => made_since(&before, w, h),
                };
                assert!(!drawn || live().contains(&s.depth), "{what}: held for the kick");
                settle();
                assert!(!drawn || all(&writes_since(kicks0), pe_pipe_depth_addr(0)).contains(&(s.depth as u32)));
                assert!(!live().contains(&s.depth), "{what}: the old storage is given back");
                assert!(live().contains(&s.colour), "{what}: the lent colour is the caller's");
                s = Surface { ctx: s.ctx, colour: m.gpu, depth, w, h };
                if samples == 1 {
                    // SAFETY: a plain GL call.
                    unsafe { glViewport(0, 0, w as GLsizei, h as GLsizei) };
                    frame(&s, prog, &what);
                }
            }
        });
    }
}

/// The context's end frees the storage once, after its kick, and never the
/// lent colour: nothing of the context's stays allocated.
#[test]
fn destroying_the_context_frees_the_storage_after_its_kick() {
    for by in [By::Creation, By::Bind] {
        for submitted in [true, false] {
            on_gc7000(|| {
                let s = surface(by, W, H);
                quad(program(FS), true, true);
                // SAFETY: plain calls on a live context.
                unsafe {
                    if submitted {
                        glFlush();
                    }
                    context::gl_context_destroy(s.ctx);
                }
                assert!(with_platform(|p| p.held.iter().any(|h| h.0 == s.depth)), "{by:?}: freed, held for the kick");
                assert!(live().contains(&s.depth), "{by:?}, submitted {submitted}: still memory");
                let again = surface(by, W, H);
                settle();
                assert!(!live().contains(&s.depth), "{by:?}, submitted {submitted}: given back");
                assert!(live().contains(&s.colour) && live().contains(&again.depth));
            });
        }
    }
}

/// Contexts made, rebound and destroyed again and again leave only what was
/// lent.
#[test]
fn nothing_leaks() {
    on_gc7000(|| {
        let (a, b) = (lend(W, H), lend(64, 64));
        let before = live();
        for _ in 0..2 * context::MAX_CONTEXTS {
            let c = create(&a, W, H, 1);
            assert!(!c.is_null());
            assert_eq!(bind(&b, 64, 64, 1), 0);
            assert_eq!(bind(&a, W, H, 4), 0);
            // SAFETY: a live context.
            unsafe { context::gl_context_destroy(c) };
            assert_eq!(live(), before);
        }
    });
}

/// No memory for the depth: no context, no pool slot taken, nothing kept, and
/// the current context stays current.
#[test]
fn no_memory_at_creation_is_null() {
    on_gc7000(|| {
        let s = surface(By::Creation, 64, 64);
        let m = lend(W, H);
        let before = live();
        with_platform(|p| p.refuse = layout(W, H).bytes as usize);
        for _ in 0..2 * context::MAX_CONTEXTS {
            assert!(create(&m, W, H, 1).is_null());
        }
        with_platform(|p| p.refuse = 0);
        assert_eq!(live(), before, "nothing kept");
        assert!(core::ptr::eq(context::current().expect("a context"), s.ctx), "still current");
        frame(&s, program(FS), "after the refusals");
        assert!(!create(&m, W, H, 1).is_null(), "a slot is free");
    });
}

/// No memory for the depth of the surface bound: an error, and the surface
/// before it, lent or the context's own, stays bound with its depth.
#[test]
fn no_memory_at_a_bind_leaves_the_surface_before_it() {
    for own in [false, true] {
        on_gc7000(|| {
            let s = if own {
                let before = live();
                // SAFETY: a plain call.
                let ctx = unsafe { context::gl_context_create(64, 64) };
                let colour = context::current().expect("a context").default_surface.gpu;
                let depth = live().into_iter().find(|a| !before.contains(a) && *a != colour).expect("its depth");
                Surface { ctx, colour, depth, w: 64, h: 64 }
            } else {
                surface(By::Creation, 64, 64)
            };
            let prog = program(FS);
            frame(&s, prog, "before");
            let px = pattern(64, 64, 1);
            s.put(&px);
            let m = lend(W, H);
            let state = || {
                let c = context::current().expect("a context");
                let d = (c.default_surface.gpu, c.default_surface_valid, c.default_surface_owned, c.default_pitch);
                (d, c.target_w, c.target_h, c.default_format, c.default_samples)
            };
            let (before, was) = (live(), state());
            with_platform(|p| p.refuse = layout(W, H).bytes as usize);
            assert_eq!(bind(&m, W, H, 1), -12, "-ENOMEM");
            with_platform(|p| p.refuse = 0);
            assert_eq!((live(), state()), (before, was), "own {own}: nothing changed");
            assert_eq!(s.words(), px, "own {own}: the contents");
            frame(&s, prog, "after the refusal");
            assert_eq!(bind(&m, W, H, 1), 0);
        });
    }
}

/// The allocations of the depth layout's size.
fn depths() -> Vec<u64> {
    live().into_iter().filter(|a| size_of_alloc(*a) == depth_bytes(W, H)).collect()
}

/// EGL's windows and pbuffers have the one storage EGL made, made current,
/// swapped and made current again. The C entry on EGL's context makes one of
/// the context's, which goes when EGL binds its surface again; EGL's own
/// storage goes with the surface alone.
#[test]
fn an_egl_surface_has_depth_once() {
    for window in [true, false] {
        on_gc7000(|| {
            let mut cfgs: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
            let mut n = 0;
            // SAFETY: plain EGL calls with EGL_NONE-terminated lists, room
            // for eight configs, a native window read during the call.
            unsafe {
                let dpy = eglGetDisplay(core::ptr::null_mut());
                assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
                assert_eq!(eglGetConfigs(dpy, cfgs.as_mut_ptr(), 8, &mut n), 1);
                let get = |c, a| {
                    let mut v = 0;
                    assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
                    v
                };
                let fits = |&c: &EGLConfig| get(c, EGL_SAMPLES) <= 1 && get(c, EGL_RED_SIZE) == 8;
                let cfg = cfgs[..n as usize].iter().copied().find(fits).expect("a config");
                let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
                let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
                let size = [EGL_WIDTH, W as EGLint, EGL_HEIGHT, H as EGLint, EGL_NONE];
                let surf = || {
                    let mut win = GlesNativeWindow {
                        phys: 0x8000_0000,
                        width: W,
                        height: H,
                        stride_bytes: W * 4,
                        format: GLES_NATIVE_FORMAT_RGBA8888,
                    };
                    let before = depths();
                    let s = if window {
                        eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null())
                    } else {
                        eglCreatePbufferSurface(dpy, cfg, size.as_ptr())
                    };
                    assert!(!s.is_null(), "window {window}: 0x{:x}", eglGetError());
                    let made: Vec<u64> = depths().into_iter().filter(|a| !before.contains(a)).collect();
                    assert_eq!(made.len(), 1, "window {window}: one depth storage");
                    (s, made[0])
                };
                let (a, b) = (surf(), surf());
                let both = depths();
                assert_eq!(both.len(), 2);
                let current = |(s, depth): (EGLSurface, u64)| {
                    assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1, "0x{:x}", eglGetError());
                    let c = context::current().expect("a context");
                    Surface { ctx: c, colour: c.default_surface.gpu, depth, w: W, h: H }
                };
                let mut s = current(a);
                let prog = program(FS);
                for (k, e) in [a, b, a].into_iter().enumerate() {
                    for j in 0..4 {
                        let what = format!("window {window}, surface {k}, frame {j}");
                        s = current(e);
                        frame(&s, prog, &what);
                        assert_eq!(eglSwapBuffers(dpy, e.0), 1);
                        settle();
                        assert_eq!(depths(), both, "{what}: no second storage");
                    }
                }
                let m = lend(W, H);
                let (x, y) = (bind(&m, W, H, 1), depths());
                assert_eq!((x, y.len()), (0, 3), "the lent surface has one of the context's");
                let own = y.into_iter().find(|d| !both.contains(d)).expect("the context's");
                frame(&Surface { ctx: s.ctx, colour: m.gpu, depth: own, w: W, h: H }, prog, "the lent surface");
                frame(&current(b), prog, "EGL's again");
                settle();
                assert_eq!(depths(), both, "the context's goes, EGL's two stay");
                assert_eq!(eglDestroyContext(dpy, ctx), 1);
                assert_eq!(depths(), both, "the context frees neither");
                assert_eq!(eglDestroySurface(dpy, a.0), 1);
                assert_eq!(depths(), [b.1], "freed with the surface");
                assert_eq!(eglTerminate(dpy), 1);
                assert_eq!(depths(), [0u64; 0], "window {window}");
            }
        });
    }
}

/// Put a picture into the lent colour buffer, as the GPU would have;
/// GL's rows.
fn put_colour(s: &Surface) -> Vec<u32> {
    let px = pattern(W, H, 9);
    let src = gl_rows(&px, W);
    let pitch = context::current().expect("a current context").default_pitch_px();
    with_platform(|p| {
        let a = p.allocs.get_mut(&s.colour).expect("live storage");
        // SAFETY: the allocation's bytes, exclusively borrowed.
        let b = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u32, a.len() * 2) };
        for (i, v) in (0..).zip(&src) {
            /* stored as B8G8R8A8, the pixel engine's order */
            let [r, g, blue, alpha] = v.to_le_bytes();
            b[(i / W * pitch + i % W) as usize] = u32::from_le_bytes([blue, g, r, alpha]);
        }
    });
    px
}

/// The default framebuffer's colour by glReadPixels, whatever is bound.
fn read_colour() -> Vec<u32> {
    let mut out = vec![0u32; (W * H) as usize];
    // SAFETY: room for W x H RGBA8 pixels.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
        let (w, h) = (W as GLsizei, H as GLsizei);
        glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels");
    out
}

/// The D24S8 words of the texture's level at `gpu`, GL's rows.
fn texture_words(gpu: u64) -> Vec<u32> {
    let mut out = vec![0u8; (W * H * 4) as usize];
    with_platform(|p| {
        let a = p.allocs.get(&gpu).expect("live storage");
        // SAFETY: the allocation's bytes.
        let b = unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u8, a.len() * 8) };
        owned::read_rect(&layout(W, H), b, 0, 0, 0, 0, W, H, &mut out, W as usize * 4);
    });
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

fn put_texture(gpu: u64, px: &[u32]) {
    let src: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    with_platform(|p| {
        let a = p.allocs.get_mut(&gpu).expect("live storage");
        // SAFETY: the allocation's bytes, exclusively borrowed.
        let b = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) };
        owned::write_rect(&layout(W, H), b, 0, 0, 0, 0, W, H, &src, W as usize * 4);
    });
}
