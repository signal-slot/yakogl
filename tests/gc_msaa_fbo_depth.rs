// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! HOST-ONLY: the depth state of a draw into a 4x framebuffer object on the
//! GC7000UL (Vivante) back end, and the layout its depth surface is read in
//! (plan #623, item msaa-ds, issue #24).
//!
//! What the Armadillo-X2 showed on 2026-12-30 (i.MX 8M Plus, the Verdin's SoC
//! and GPU; development images, not records): a 4x draw whose RA_EARLY_DEPTH
//! lacks LATE_DEPTH_MSAA writes stencil and no depth (every depth word of the
//! surface stayed 0), and the 4x depth surface is never row-linear: without
//! PE's SUPER_TILED bit the GPU lays it out in 4x4 tiles. Mesa sets the bit
//! for every multisampled draw with a late depth or stencil stage
//! (`etnaviv_state.c:1065-1077`) and makes every depth surface super-tiled.
//!
//! Pinned here, from the streams the back end submits and from its surface:
//!
//! - RA_EARLY_DEPTH of a 4x draw with a depth or stencil stage carries
//!   LATE_DEPTH_MSAA; a 4x draw with no depth and stencil image, a 4x draw
//!   with both tests off and a 1x draw do not;
//! - PE_DEPTH_CONFIG of that 4x draw carries SUPER_TILED and the surface's
//!   layout is `Layout::SuperTiled`;
//! - the plane reads return the word at the super-tiled place of grid
//!   position (2x, 2y), a pixel's first sample.
//!
//! The harness is that of `tests/es3_msaa_ds_gc_sizes.rs`, with the submitted
//! streams kept. The stand-in does not rasterise: these are register words
//! and the CPU's reading, not what the GPU writes.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_msaa_fbo_depth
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
#![allow(dead_code)]
use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_draw, yakogl_backend_vivante};
use yakogl::vivante::ds_cache::{self, DsKey};
use yakogl::vivante::early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The words of every stream submitted, in order.
    kicks: Vec<Vec<u32>>,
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
        with_platform(|p| {
            /* leaked, not dropped: the back end may still hold a CPU view */
            if let Some(a) = p.allocs.remove(&m.gpu) {
                core::mem::forget(a);
            }
        });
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
        let words = unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context; the lock serialises the tests.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = table();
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
    DRAWS.lock().unwrap().clear();
    with_platform(|p| {
        p.kicks.clear();
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the recorder: the depth/stencil identity of each draw ------------------ */

/// `GlesDraw`'s depth and stencil identity and sample count of each draw.
static DRAWS: Mutex<Vec<(DsKey, u8)>> = Mutex::new(Vec::new());

unsafe extern "C" fn rec_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw.
    let g = unsafe { &*d };
    let key = ds_cache::key_of(g, 2);
    DRAWS.lock().unwrap().push((key, g.samples));
    // SAFETY: as above.
    unsafe { gc_draw(d) }
}

/// The Vivante table with the recorder in, built once from the real table.
fn table() -> &'static YakoglBackend {
    static T: OnceLock<usize> = OnceLock::new();
    let p = *T.get_or_init(|| {
        // SAFETY: a bitwise copy of a static table of plain data; leaked and
        // never mutated again.
        let mut t = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        t.draw = Some(rec_draw);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    });
    // SAFETY: the leaked table above.
    unsafe { &*(p as *const YakoglBackend) }
}

/* ---- GL helpers ------------------------------------------------------------- */

/* ---- GL helpers ------------------------------------------------------------- */

const CLEAR_D: f32 = 0.375;
const CLEAR_S: u8 = 0x2a;
const SENTINEL_F: f32 = -7.5;
const SENTINEL_S: u8 = 0xa5;

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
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

fn colour_program() {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(1.0, 0.0, 0.0, 1.0); }\n";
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
        glUseProgram(p);
    }
}

struct Fbo {
    fb: GLuint,
    ds: GLuint,
}

/// A bound `w` x `h` framebuffer with an RGBA8 and a DEPTH24_STENCIL8
/// renderbuffer of `samples` each, checked complete.
fn framebuffer(samples: GLsizei, w: u32, h: u32) -> Fbo {
    let (mut fb, mut rbs) = (0, [0; 2]);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(2, rbs.as_mut_ptr());
        for (rb, format, point) in
            [(rbs[0], GL_RGBA8, GL_COLOR_ATTACHMENT0), (rbs[1], GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT)]
        {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w as GLsizei, h as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glGetError(), GL_NO_ERROR, "{w}x{h} at {samples}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h} at {samples}");
    }
    Fbo { fb, ds: rbs[1] }
}

/// The id the back end keeps renderbuffer `rb`'s depth and stencil under.
fn ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

/// Draw a whole-target quad with the depth and stencil tests on (both
/// written) and return the draw's depth/stencil key and sample count.
fn draw_with_ds(w: u32, h: u32) -> (DsKey, u8) {
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program();
    DRAWS.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_ALWAYS);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 0x33, 0xff);
        glStencilOp(GL_REPLACE, GL_REPLACE, GL_REPLACE);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR);
    DRAWS.lock().unwrap().last().copied().expect("the draw reached the back end")
}

fn clear_ds() {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClearDepthf(CLEAR_D);
        glClearStencil(CLEAR_S as GLint);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// The depth plane of `rb` through the table, `w` x `h` at pitch `pitch`.
fn read_depth(rb: GLuint, w: u32, h: u32, pitch: u32) -> (i32, Vec<f32>) {
    let mut v = vec![SENTINEL_F; (h * pitch) as usize];
    let f = yakogl_backend_vivante.depth_resolve.expect("depth_resolve");
    // SAFETY: `h` rows of `pitch` floats.
    let r = unsafe { f(ds_id(rb), v.as_mut_ptr(), w, h, pitch) };
    (r, v)
}

fn read_stencil(rb: GLuint, w: u32, h: u32, pitch: u32) -> (i32, Vec<u8>) {
    let mut v = vec![SENTINEL_S; (h * pitch) as usize];
    let f = yakogl_backend_vivante.stencil_resolve.expect("stencil_resolve");
    // SAFETY: `h` rows of `pitch` bytes.
    let r = unsafe { f(ds_id(rb), v.as_mut_ptr(), w, h, pitch) };
    (r, v)
}

/* ---- the stream reading ------------------------------------------------------ */

/// Walk a stream: `state` for every register write, `draw` for every
/// DRAW_INSTANCED, in order (the walk of `tests/es3_msaa_gc_coverage.rs`).
fn walk(words: &[u32], mut state: impl FnMut(u32, u32), mut draw: impl FnMut()) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    state(base + 4 * k as u32, *v);
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => {
                draw();
                4
            }
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
}

/// The depth words a draw of the stream ran under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DepthWords {
    /// RA_EARLY_DEPTH as last written before the draw.
    ra: u32,
    /// PE_DEPTH_CONFIG as last written before the draw.
    pe: u32,
}

/// Finish, and the number of streams submitted so far.
fn kicked() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.len())
}

/// The depth words of every draw of the streams submitted since `mark`.
fn draws_since(mark: usize) -> Vec<DepthWords> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let kicks: Vec<Vec<u32>> = with_platform(|p| p.kicks[mark..].to_vec());
    let now = core::cell::Cell::new(DepthWords { ra: 0, pe: 0 });
    let mut out = Vec::new();
    for k in &kicks {
        walk(
            k,
            |reg, v| {
                let mut w = now.get();
                match reg {
                    GC_RA_EARLY_DEPTH => w.ra = v,
                    GC_PE_DEPTH_CONFIG => w.pe = v,
                    _ => (),
                }
                now.set(w);
            },
            || out.push(now.get()),
        );
    }
    out
}

/// A whole-target quad with the depth test, the stencil test, both or
/// neither: the depth words of the draws it made.
fn quad(w: u32, h: u32, depth: bool, stencil: bool) -> Vec<DepthWords> {
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program();
    let mark = kicked();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        if depth {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
        }
        if stencil {
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 0x33, 0xff);
            glStencilOp(GL_REPLACE, GL_REPLACE, GL_REPLACE);
        }
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let d = draws_since(mark);
    assert!(!d.is_empty(), "the quad reached a stream");
    d
}

/// A bound `w` x `h` framebuffer of `samples` with a colour renderbuffer only.
fn colour_only(samples: GLsizei, w: u32, h: u32) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
}

const W: u32 = 40;
const H: u32 = 24;

fn late(d: &[DepthWords]) -> Vec<bool> {
    d.iter().map(|w| w.ra & RA_EARLY_DEPTH_LATE_DEPTH_MSAA != 0).collect()
}

/* ---- RA_EARLY_DEPTH --------------------------------------------------------- */

/// Depth test, stencil test or both: every draw of a 4x framebuffer object
/// that has a depth or stencil stage says so to the rasteriser. Without the
/// bit the X2 wrote no depth at all.
#[test]
fn a_4x_draw_with_a_depth_or_stencil_stage_sets_late_depth_msaa() {
    on_gc7000(|| {
        let _f = framebuffer(4, W, H);
        clear_ds();
        for (depth, stencil) in [(true, false), (false, true), (true, true)] {
            let d = quad(W, H, depth, stencil);
            assert!(late(&d).iter().all(|b| *b), "depth {depth} stencil {stencil}: {d:x?}");
        }
    });
}

/// The clear of a 4x depth and stencil image goes through the same stage.
#[test]
fn a_4x_depth_and_stencil_clear_sets_late_depth_msaa() {
    on_gc7000(|| {
        let _f = framebuffer(4, W, H);
        let mark = kicked();
        clear_ds();
        let d = draws_since(mark);
        assert!(!d.is_empty(), "the clear is a draw");
        assert!(late(&d).iter().all(|b| *b), "{d:x?}");
    });
}

/// Mesa's condition has both halves: no bit without a depth or stencil stage
/// (both tests off, or no image at all), and none on a single-sampled draw.
#[test]
fn late_depth_msaa_is_only_for_4x_draws_with_a_stage() {
    on_gc7000(|| {
        let _f = framebuffer(4, W, H);
        clear_ds();
        let d = quad(W, H, false, false);
        assert!(late(&d).iter().all(|b| !*b), "4x, both tests off: {d:x?}");
    });
    on_gc7000(|| {
        colour_only(4, W, H);
        let d = quad(W, H, true, true);
        assert!(late(&d).iter().all(|b| !*b), "4x, no depth or stencil image: {d:x?}");
    });
    on_gc7000(|| {
        let _f = framebuffer(0, W, H);
        clear_ds();
        let d = quad(W, H, true, true);
        assert!(late(&d).iter().all(|b| !*b), "1x: {d:x?}");
    });
}

/* ---- the surface's layout ----------------------------------------------------- */

/// The 4x depth surface is super-tiled for the GPU (PE_DEPTH_CONFIG) and for
/// the CPU (`ds_cache::layout_of`): it is never row-linear on this core.
#[test]
fn a_4x_depth_surface_is_super_tiled_for_the_gpu_and_the_cpu() {
    on_gc7000(|| {
        let _f = framebuffer(4, W, H);
        clear_ds();
        let d = quad(W, H, true, true);
        assert!(d.iter().all(|w| w.pe & GC_PE_DEPTH_SUPER_TILED != 0), "{d:x?}");
        let (key, samples) = DRAWS.lock().unwrap().last().copied().expect("a draw");
        assert_eq!(samples, 4);
        assert_eq!(ds_cache::layout_of(key), Layout::SuperTiled);
    });
}

/// The plane reads take a pixel's first sample from where the GPU keeps it:
/// the super-tiled place of grid position (2x, 2y). Every word of the surface
/// is seeded with its own grid position, so a row-linear or a 4x4-tiled
/// reading returns other positions.
#[test]
fn the_plane_reads_take_sample_0_at_its_super_tiled_place() {
    on_gc7000(|| {
        let f = framebuffer(4, W, H);
        clear_ds();
        quad(W, H, true, true);
        let (key, _) = DRAWS.lock().unwrap().last().copied().expect("a draw");
        let (mem, bytes) = ds_cache::memory_of(key).expect("the 4x depth surface");
        let stride = ds_cache::stride_of(key).expect("a surface");
        let guard = (mem.size - bytes) / 2;
        // SAFETY: the allocation holds the guard, the pixels and a guard, word
        // aligned past the guard; it lives until the case ends.
        let words = unsafe { core::slice::from_raw_parts_mut((mem.cpu as *mut u8).add(guard) as *mut u32, bytes / 4) };
        /* grid position (r, c): depth r * 4096 + c in bits 31..8, stencil a
         * mix of both */
        let word = |r: u32, c: u32| (r * 4096 + c) << 8 | ((r * 7 + c * 3) & 0xff);
        let rows = bytes as u32 / stride;
        for r in 0..rows {
            for c in 0..stride / 4 {
                words[layout::depth_offset(Layout::SuperTiled, c, r, 4, stride) / 4] = word(r, c);
            }
        }
        let (rc, depth) = read_depth(f.ds, W, H, W);
        assert_eq!(rc, 0, "depth_resolve");
        let (rc, stencil) = read_stencil(f.ds, W, H, W);
        assert_eq!(rc, 0, "stencil_resolve");
        for y in 0..H {
            for x in 0..W {
                let want = word(2 * y, 2 * x);
                let i = (y * W + x) as usize;
                let d = ((want >> 8) as f64 / 16_777_215.0) as f32;
                assert_eq!(depth[i], d, "depth of ({x}, {y})");
                assert_eq!(stencil[i], want as u8, "stencil of ({x}, {y})");
            }
        }
    });
}
