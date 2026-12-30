// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a depth/stencil surface of the back end's own cache
//! (`vivante::ds_cache`) starts on a page, as an owned depth image does
//! (issue #24, plan #626 item cached-ds-base-align).
//!
//! Off a 128-byte boundary the rasteriser's early depth and the pixel
//! engine's late depth/stencil stage place a pixel of a super-tiled surface
//! at different bytes (measured on the Armadillo-X2 for owned images,
//! tests/gc_owned_depth_pictures.rs, which draws with both stages). The cache
//! keeps the depth of a target whose depth is no GL object's own storage: a
//! surface the caller lends without EGL here (`gl_context_bind_surface`; the
//! one `gl_context_create` makes has its own, tests/gc_owned_ctx_depth.rs). A 4x renderbuffer's depth and
//! stencil are its own storage, not a cached surface
//! (tests/gc_owned_ms_depth.rs).
//!
//! The stand-in pool is that test's: every block starts 64 bytes off a
//! 128-byte boundary unless `gpu_alloc`'s flags ask for more. On it:
//!
//! - a 4x framebuffer's clear, depth-tested and stencil-tested draws name the
//!   renderbuffer's storage, which is on a page, and the cache makes no
//!   surface for it;
//! - a cached linear surface (the window's) and a super-tiled one that grew
//!   are on a page;
//! - from a pool that does not hear the request no surface is kept and the
//!   draw is refused.
//!
//! The stand-in GPU executes nothing: these are addresses in the stream, not
//! pictures.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_cached_depth_base_align
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};
use yakogl::backend::{GlesDraw, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_draw, gc_refused_draws, yakogl_backend_vivante};
use yakogl::vivante::ds_cache::{self, DsKey};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::layout::Layout;
use yakogl::vivante::owned::SUPER_BASE_ALIGN;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: every block 64 bytes off a 128-byte boundary ----- */

const POOL_ALIGN: u64 = 64;
/// The boundary the early and the late depth stage agree on (the X2 runs).
const STAGES_AGREE: u64 = 128;
const PAGE: u64 = 4096;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    /// The pool does not hear an alignment request (an OSAL without
    /// `OSAL_MEM_ALIGN_SHIFT`).
    deaf: bool,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The alignment `flags` ask for, as include/gles_osal.h defines it
/// (`osal_mem_align`): bits 8 to 12 hold its log2.
fn asked_of(flags: u32) -> u64 {
    1 << ((flags >> 8) & 0x1f)
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let align = if p.deaf { POOL_ALIGN } else { asked_of(flags).max(POOL_ALIGN) };
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let next = p.bump.entry(heap_base).or_insert(heap_base + PAGE);
        let mut gpu = next.next_multiple_of(align);
        if align < STAGES_AGREE && gpu.is_multiple_of(STAGES_AGREE) {
            gpu += POOL_ALIGN; /* 64 modulo 128: the base the board's pool may give */
        }
        *next = gpu + size as u64;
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

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/* ---- the recorder: the depth/stencil key of each draw --------------------- */

static KEYS: Mutex<Vec<DsKey>> = Mutex::new(Vec::new());

unsafe extern "C" fn rec_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw.
    unsafe {
        KEYS.lock().unwrap().push(ds_cache::key_of(&*d, 1));
        gc_draw(d)
    }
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    with_platform(|p| p.deaf = false);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// Bind a 64x64 surface the caller lends in place of the context's own, whose
/// depth and stencil are the context's storage: a lent one's are the cache's.
fn lend_surface() {
    let mut lent = OsalGpuMem::ZERO;
    let heap = yakogl::backend::heap_base(yakogl::backend::GLES_HEAP_DATA);
    // SAFETY: the stand-in's own entry; the memory outlives the context.
    unsafe {
        assert_eq!(p_gpu_alloc(heap, (W * H * 4) as usize, 12 << 8, &mut lent), 0);
        assert_eq!(context::gl_context_bind_surface(&mut lent, W, H, yakogl::backend::GLES_SURF_RGBA8888, 1), 0);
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
const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n";

fn program() -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/* ---- the scenes ---------------------------------------------------------- */

const W: u32 = 64;
const H: u32 = 64;

/// A bound framebuffer of 4-sample renderbuffers, DEPTH24_STENCIL8 and RGBA8;
/// the depth/stencil one's storage.
fn framebuffer_4x() -> OsalGpuMem {
    let (mut fb, mut rbs) = (0, [0; 2]);
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(2, rbs.as_mut_ptr());
        for (rb, format, point) in
            [(rbs[0], GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT), (rbs[1], GL_RGBA8, GL_COLOR_ATTACHMENT0)]
        {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, format, W as GLsizei, H as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let ctx = context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Renderbuffer, rbs[0]).expect("a renderbuffer");
    ctx.renderbuffer_object(slot).expect("a renderbuffer object").mem
}

fn clear(mask: GLbitfield) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(1.0);
        glClearStencil(0);
        glClear(mask);
    }
}

/// Draw the quad depth-tested, or stencil-tested with `stencil`; the writes
/// of the streams it submitted and the GL error.
fn draw(prog: GLuint, stencil: bool) -> (Vec<(u32, u32)>, GLenum) {
    let test = if stencil { GL_STENCIL_TEST } else { GL_DEPTH_TEST };
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glFinish();
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glEnable(test);
        glDepthFunc(GL_LEQUAL);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
    }
    let kicks0 = kicks();
    // SAFETY: as above.
    let e = unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        let e = glGetError();
        glFinish();
        glDisable(test);
        e
    };
    (writes_since(kicks0), e)
}

/// The address the hardware is given of `key`'s cached surface: past the
/// guard, which is as large behind the pixels as in front of them.
fn surface_at(key: DsKey) -> u64 {
    let (mem, bytes) = ds_cache::memory_of(key).expect("a surface of the cache");
    mem.gpu + (mem.size - bytes) as u64 / 2
}

/// `w` names `base`, on a page, as the depth surface and nothing else.
fn assert_surface(w: &[(u32, u32)], base: u64, what: &str) {
    let at: Vec<u32> = (0..2).flat_map(|pipe| all(w, pe_pipe_depth_addr(pipe))).collect();
    assert!(!at.is_empty(), "{what}: no depth surface in the stream");
    assert!(at.iter().all(|&a| u64::from(a) == base), "{what}: depth surface at {at:x?}, not 0x{base:x}");
    assert_eq!(base % STAGES_AGREE, 0, "{what}: 0x{base:x} is where the depth stages disagree");
    assert_eq!(base % u64::from(SUPER_BASE_ALIGN), 0, "{what}: 0x{base:x} is off a page");
}

/// The depth/stencil key of the last draw, at `scale`.
fn last_key(scale: u32) -> DsKey {
    DsKey { scale, ..*KEYS.lock().unwrap().last().expect("a draw") }
}

/* ---- the cases ----------------------------------------------------------- */

/// The clear, a depth-tested and a stencil-tested draw of a 4x framebuffer
/// name the depth renderbuffer's storage, on a page, and leave nothing in
/// the cache.
#[test]
fn a_4x_depth_surface_is_its_storage_on_a_page() {
    on_gc7000(|| {
        let prog = program();
        let base = framebuffer_4x().gpu;
        let kicks0 = kicks();
        clear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(err(), GL_NO_ERROR);
        assert_surface(&writes_since(kicks0), base, "the clear");
        for stencil in [false, true] {
            let (w, e) = draw(prog, stencil);
            assert_eq!(e, GL_NO_ERROR);
            assert_surface(&w, base, &format!("stencil {stencil}"));
            for scale in [1, 2] {
                assert!(ds_cache::memory_of(last_key(scale)).is_none(), "a cached surface at scale {scale}");
            }
        }
    });
}

/// A lent window's surface (linear), and one allocated again because it grew.
#[test]
fn a_linear_and_a_grown_surface_are_on_a_page() {
    on_gc7000(|| {
        lend_surface();
        let (w, e) = draw(program(), false);
        assert_eq!(e, GL_NO_ERROR);
        let window = last_key(1);
        assert_eq!(ds_cache::layout_of(window), Layout::Linear);
        assert_surface(&w, surface_at(window), "the window");

        let key = DsKey { depth_id: 7, depth_gen: 1, stencil_id: 7, stencil_gen: 1, scale: 1 };
        for side in [64, 200] {
            let s = ds_cache::select_in(Layout::SuperTiled, key, side, side, 0, 0, None, |_| false, || 0);
            assert!(s.expect("a surface").fresh, "{side}: allocated");
            assert_eq!(surface_at(key) % PAGE, 0, "{side}x{side}: 0x{:x}", surface_at(key));
        }
    });
}

/// A pool that does not hear the request: no surface is kept, and the draw is
/// refused rather than given one off a page.
#[test]
fn a_surface_off_the_alignment_is_refused() {
    on_gc7000(|| {
        lend_surface();
        let prog = program();
        let refused = gc_refused_draws();
        with_platform(|p| p.deaf = true);
        let (w, _) = draw(prog, false);
        assert!(ds_cache::memory_of(last_key(1)).is_none(), "a surface off the alignment was kept");
        assert!(gc_refused_draws() > refused, "the draw was not refused");
        assert!((0..2).all(|pipe| all(&w, pe_pipe_depth_addr(pipe)).is_empty()), "a depth surface in the stream");
    });
}
