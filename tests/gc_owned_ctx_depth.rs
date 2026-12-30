// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): the depth
//! and stencil of the default surface `gl_context_create` makes are one owned
//! D24S8 storage of the context, as an EGL window's are of its surface
//! (`tests/gc_owned_window_depth.rs`; issue #24, plan #583 item
//! ctx-surface-depth-owned; docs/notes/gc-tiled-storage.md).
//!
//! This file checks, for a context made without EGL:
//!
//! - creating it allocates the storage beside the colour: the owned layout's
//!   bytes on its alignment, zeroed; with no memory for it the context has no
//!   default surface, as with no memory for the colour, and keeps nothing;
//! - its clears and its depth-tested and stencil-tested draws name that
//!   storage as the PE's depth surface, row-linear beside the linear colour;
//! - glBlitFramebuffer of depth and of stencil between it and a depth-stencil
//!   texture moves the values, and glReadPixels reads the colour after them;
//! - two contexts keep a storage each, whichever is current;
//! - destroying the context, or binding a caller's surface in its place,
//!   frees the storage once, and the platform holds it until the kick that
//!   names it is done, submitted or still being recorded;
//! - a surface the caller lends gets no storage from the context;
//! - none of it makes a `ds_cache` surface.
//!
//! The stand-in GPU executes nothing: the tests put the words where the pixel
//! engine keeps them (`owned::window_depth_offset`, measured on the
//! Armadillo-X2). Its kicks complete only when something waits for them.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_ctx_depth
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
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

/// A context with a default surface of its own.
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

fn layout(w: u32, h: u32) -> owned::Layout {
    owned::depth_layout(Kind::Tex2D, w, h, 1, 1).expect("an owned depth layout")
}

/// A new context, current. Its creation makes two allocations: the colour
/// and, of the owned layout's bytes, the depth.
fn surface(w: u32, h: u32) -> Surface {
    let before = live();
    // SAFETY: a plain call; the back end is up.
    let ctx = unsafe { context::gl_context_create(w, h) };
    assert!(!ctx.is_null(), "a context");
    let colour = colour();
    let made: Vec<u64> = live().into_iter().filter(|a| !before.contains(a) && *a != colour).collect();
    assert_eq!(made.len(), 1, "one allocation beside the colour: {made:x?}");
    assert_eq!(size_of_alloc(made[0]), depth_bytes(w, h), "of the owned layout's bytes");
    Surface { ctx, colour, depth: made[0], w, h }
}

/// The bytes the stand-in rounds an allocation of the layout to.
fn depth_bytes(w: u32, h: u32) -> usize {
    (layout(w, h).bytes as usize).div_ceil(8) * 8
}

fn size_of_alloc(gpu: u64) -> usize {
    with_platform(|p| p.allocs[&gpu].len() * 8)
}

/// The colour buffer of the current context.
fn colour() -> u64 {
    context::current().expect("a current context").default_surface.gpu
}

/// Does `ds_cache` hold a surface for the window whose colour is at `colour`
/// (the id of gl/draw.rs)?
fn cached(colour: u64) -> bool {
    let id = 0x8000_0000 | (colour >> 12) as u32;
    ds_cache::memory_of(DsKey { depth_id: id, depth_gen: 0, stencil_id: id, stencil_gen: 0, scale: 1 }).is_some()
}

impl Surface {
    fn make_current(&self) {
        // SAFETY: a live context.
        unsafe { context::gl_context_set_current(self.ctx) };
    }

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
/// pitch and row-linear, beside `s`'s own linear colour.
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
    assert!(colour.contains(&at), "{what}: the colour 0x{at:x} is the context's own, {colour:x?}");
}

/// Record a quad of the current context with the depth test, the stencil
/// test or both on.
fn quad(prog: GLuint, depth: bool, stencil: bool) {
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
    assert_eq!(err(), GL_NO_ERROR, "the quad");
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
    assert!(!cached(s.colour), "{what}: ds_cache holds no surface of it");
}

/* ---- the cases ----------------------------------------------------------- */

/// Storage of the owned layout, on its alignment, with no earlier user's
/// words; frames of clears and tested draws are all in it.
#[test]
fn every_draw_tests_the_context_s_own_storage() {
    for (w, h) in [(64, 64), (W, H), (8, 200)] {
        on_gc7000(|| {
            let s = surface(w, h);
            assert_eq!(s.depth % u64::from(layout(w, h).align), 0, "on the layout's alignment");
            assert!(s.words().iter().all(|&v| v == 0), "no earlier user's depth");
            let prog = program(FS);
            for k in 0..3 {
                frame(&s, prog, &format!("{w}x{h}, frame {k}"));
            }
        });
    }
}

/// Two contexts keep a storage each, whichever is current, and one destroyed
/// leaves the other's.
#[test]
fn each_context_keeps_its_own() {
    on_gc7000(|| {
        let a = surface(W, H);
        let pa = program(FS);
        let b = surface(16, 130);
        let pb = program(FS);
        assert_ne!(a.depth, b.depth);
        for turn in 0..2 {
            for (s, prog) in [(&a, pa), (&b, pb)] {
                s.make_current();
                frame(s, prog, &format!("turn {turn}, {}x{}", s.w, s.h));
            }
        }
        /* a switch with a clear pending and a draw being recorded: each
         * context's work names its own storage */
        a.make_current();
        let kicks0 = kicks();
        quad(pa, true, true);
        b.make_current();
        quad(pb, true, true);
        // SAFETY: plain calls on live contexts.
        unsafe {
            glFinish();
            let at = all(&writes_since(kicks0), pe_pipe_depth_addr(0));
            assert_eq!(at.first().copied().map(u64::from), Some(a.depth), "{at:x?}");
            assert_eq!(at.last().copied().map(u64::from), Some(b.depth), "{at:x?}");
            context::gl_context_destroy(b.ctx);
        }
        assert!(!live().contains(&b.depth), "freed: nothing is in flight");
        a.make_current();
        frame(&a, pa, "after the other is gone");
    });
}

/// The context destroyed with a kick in flight, and with a frame still being
/// recorded: its colour and its depth are freed, and the platform holds both
/// until the kick that names them is done.
#[test]
fn destroying_the_context_frees_the_storage_after_its_kick() {
    for submitted in [true, false] {
        on_gc7000(|| {
            let other = surface(16, 16);
            let s = surface(W, H);
            let prog = program(FS);
            let kicks0 = kicks();
            quad(prog, true, true);
            // SAFETY: plain calls on live contexts.
            unsafe {
                if submitted {
                    glFlush();
                    assert_eq!(kicks(), kicks0 + 1, "in flight");
                }
                context::gl_context_destroy(s.ctx);
            }
            let held: Vec<u64> = with_platform(|p| p.held.iter().map(|h| h.0).collect());
            for (gpu, what) in [(s.colour, "colour"), (s.depth, "depth")] {
                assert!(held.contains(&gpu), "submitted {submitted}: the {what} is freed, and held for the kick");
                assert!(live().contains(&gpu), "submitted {submitted}: the {what} is still memory");
            }
            other.make_current();
            // SAFETY: as above.
            unsafe { glFinish() };
            let w = writes_since(kicks0);
            assert!(all(&w, pe_pipe_depth_addr(0)).contains(&(s.depth as u32)), "the kick drew into the storage");
            // SAFETY: the stand-in's own entry.
            unsafe { p_wait(i64::MAX, 0) };
            for gpu in [s.colour, s.depth] {
                assert!(!live().contains(&gpu), "submitted {submitted}: 0x{gpu:x} is given back");
            }
            assert!(live().contains(&other.depth), "another context's stays");
        });
    }
}

/// The slot of a destroyed context, taken again at another size, has storage
/// of that size.
#[test]
fn the_next_context_of_the_slot_has_its_own() {
    on_gc7000(|| {
        for (w, h) in [(W, H), (200, 130), (34, 9)] {
            let s = surface(w, h);
            let prog = program(FS);
            frame(&s, prog, &format!("{w}x{h}"));
            // SAFETY: a live context.
            unsafe { context::gl_context_destroy(s.ctx) };
            assert!(!live().contains(&s.depth) && !live().contains(&s.colour), "{w}x{h}: freed");
        }
    });
}

/// With no memory for the depth the context is as one with no memory for
/// its colour: made, current, without a default surface; nothing is kept.
#[test]
fn no_memory_for_the_depth_is_no_default_surface() {
    let colour = context::linear_surface_bytes(W, H, 4);
    let depth = layout(W, H).bytes as usize;
    assert_ne!(colour, depth, "the two are told apart by their size");
    for refuse in [colour, depth] {
        on_gc7000(|| {
            let before = live();
            with_platform(|p| p.refuse = refuse);
            // SAFETY: plain calls.
            unsafe {
                let ctx = context::gl_context_create(W, H);
                assert!(!ctx.is_null());
                assert!(!(*ctx).default_surface_valid && !(*ctx).default_surface_owned);
                assert_eq!((*ctx).default_surface.gpu, 0);
                assert!(context::gl_default_surface().is_null());
                assert_eq!(live(), before, "nothing kept");
                with_platform(|p| p.refuse = 0);
                context::gl_context_destroy(ctx);
            }
            assert_eq!(live(), before);
            surface(W, H);
        });
    }
}

/// A surface the caller lends, bound in place of the context's own or given
/// at creation: the context's own storage goes with its colour, and it makes
/// none for the lent one.
#[test]
fn a_lent_surface_gets_no_storage_from_the_context() {
    on_gc7000(|| {
        let s = surface(W, H);
        let mut lent = OsalGpuMem::ZERO;
        // SAFETY: the stand-in's own entries; `lent` outlives both contexts.
        unsafe {
            assert_eq!(p_gpu_alloc(0x1000_0000, 64 * 64 * 4, 0, &mut lent), 0);
            let before = live();
            let format = yakogl::backend::GLES_SURF_RGBA8888;
            assert_eq!(context::gl_context_bind_surface(&mut lent, 64, 64, format, 1), 0);
            let want: Vec<u64> = before.into_iter().filter(|a| *a != s.colour && *a != s.depth).collect();
            assert_eq!(live(), want, "its own two are freed and none is made");
            let c = context::gl_context_create_for_surface(&mut lent, 64, 64, format, 1, context::GROUP_NONE);
            assert!(!c.is_null());
            assert_eq!(live(), want, "none is made at creation");
            context::gl_context_destroy(c);
            context::gl_context_destroy(s.ctx);
        }
        assert!(live().contains(&lent.gpu), "the lent surface is the caller's");
    });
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

/// Depth, stencil and both, from the context's surface into a depth-stencil
/// texture of its size and back: the pixels GL's rows say, the other plane
/// kept. The colour is what it was, and glReadPixels reads it after each.
#[test]
fn blits_and_reads_between_the_surface_and_a_depth_texture() {
    const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
    const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;
    let part = [8, 4, 40, 36];
    on_gc7000(|| {
        let s = surface(W, H);
        let prog = program(FS);
        frame(&s, prog, "before the blits");
        let colour = put_colour(&s);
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
        let gpu = {
            let c = context::current().expect("a current context");
            let slot = names::slot_of(c, NameKind::Texture, tex).expect("a texture");
            c.texture_object(slot).expect("a texture object").mem.gpu
        };
        let (ps, pt) = (pattern(W, H, 3), pattern(W, H, 4));
        for mask in [DEPTH, STENCIL, DEPTH | STENCIL] {
            for (from, to) in [(WHOLE, WHOLE), (part, [0, 0, 64, 16]), (part, [50, 36, 18, 4]), (part, part)] {
                let what = format!("mask 0x{mask:x}, {from:?} -> {to:?}");
                s.put(&ps);
                put_texture(gpu, &pt);
                blit(0, fb, from, to, mask);
                assert_words(&texture_words(gpu), &model(&ps, &pt, from, to, mask), &format!("{what}: out"));
                assert_words(&s.words(), &ps, &format!("{what}: the surface is only read"));
                put_texture(gpu, &pt);
                blit(fb, 0, from, to, mask);
                assert_words(&s.words(), &model(&pt, &ps, from, to, mask), &format!("{what}: in"));
                assert_words(&texture_words(gpu), &pt, &format!("{what}: the texture is only read"));
                assert_words(&read_colour(), &colour, &format!("{what}: glReadPixels"));
            }
        }
        // SAFETY: a plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
        frame(&s, prog, "after the blits");
        assert_words(&read_colour(), &colour, "glReadPixels after the draws");
        assert!(!cached(s.colour), "ds_cache holds no surface of the context");
    });
}

/// Put a picture into the context's colour buffer, as the GPU would have;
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
