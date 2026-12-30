// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the 4x depth/stencil resolve at the dEQP sizes
//! 119x131 and 40x40 (fbo.msaa, renderbuffer_resize; neither is a multiple
//! of 16x4), through the GL API into the Vivante back end on the host (item
//! gc-ds-plane-tests; docs/notes/es3-msaa-renderbuffers.md (g), (h)).
//!
//! A 4x DEPTH24_STENCIL8 renderbuffer is one owned SUPER_TILED D24S8
//! resource that holds its samples: twice the size on each axis, each pixel's
//! four samples a 2x2 block of D24S8 words (`vivante::owned`,
//! gl/framebuffer.rs `ms_depth_scale`, as Mesa's etnaviv lays a multisampled
//! resource out). A 4x FBO draws and clears into it in place; `ds_cache`
//! holds no surface of it. The GPU draws nothing here, so a draw is recorded
//! (the back end's recorder keeps the `GlesDraw`'s depth and stencil
//! identity and where its depth image is) and the test seeds the storage's
//! words itself, a different word in every sample.
//!
//! Per size: one plane of the 4x renderbuffer read after a draw (every pixel,
//! the last row and column included, the destination's other plane
//! untouched), a clear recorded on the renderbuffer's own storage at its
//! samples' pitch, and `glBlitFramebuffer` of depth and stencil
//! into a 1x D24S8 FBO: the GL core reads sample 0 of each source pixel
//! through the texel hooks (gl/framebuffer.rs `owned_read`) and
//! writes it into the destination. The 1x renderbuffer is one owned
//! SUPER_TILED D24S8 resource too, so the write goes through
//! the texel hooks into its storage, where the test reads the words back
//! (`owned::read_rect`).
//!
//! HOST-ONLY: API verdicts on the host back end, not a board result. The 4x
//! renderbuffers need `msaa-fbo`:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_ds_gc_sizes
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind as OwnedKind};

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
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
        if k.magic != GC_KICK_MAGIC || !p.allocs.contains_key(&k.stream_gpu) {
            return -22;
        }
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
    PLACES.lock().unwrap().clear();
    with_platform(|p| {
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

/// Where each draw's owned depth image is (`GlesDraw::depth_owned_gpu`,
/// `depth_owned_pitch`), and what the back end answered.
static PLACES: Mutex<Vec<(u64, u32, i32)>> = Mutex::new(Vec::new());

unsafe extern "C" fn rec_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core passes a live draw.
    let g = unsafe { &*d };
    let key = ds_cache::key_of(g, 2);
    DRAWS.lock().unwrap().push((key, g.samples));
    // SAFETY: as above.
    let rc = unsafe { gc_draw(d) };
    PLACES.lock().unwrap().push((g.depth_owned_gpu, g.depth_owned_pitch, rc));
    rc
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

const SIZES: [(u32, u32); 2] = [(119, 131), (40, 40)];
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

/// The depth plane of `rb` the back end's table keeps, `w` x `h` at pitch
/// `pitch`: 1 (nothing held) for an owned renderbuffer.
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

/// The owned layout and storage of depth renderbuffer `rb`, `w` x `h` texels
/// (a 4x renderbuffer's level is twice its size each way).
fn owned_storage<'a>(rb: GLuint, w: u32, h: u32) -> (owned::Layout, OsalGpuMem, &'a mut [u8]) {
    let l = owned::depth_layout(OwnedKind::Tex2D, w, h, 1, 1).expect("an owned depth layout");
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    let m = c.renderbuffer_object(slot).expect("a renderbuffer").mem;
    assert!(!m.cpu.is_null() && m.size >= l.bytes as usize, "{w}x{h}: the renderbuffer has owned storage");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    (l, m, unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) })
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the
/// single-sampled `w` x `h` renderbuffer `rb`, untiled from its owned
/// storage, row-major.
fn owned_words(rb: GLuint, w: u32, h: u32) -> Vec<u32> {
    let (l, _, st) = owned_storage(rb, w, h);
    let mut out = vec![0u8; (w * h * 4) as usize];
    owned::read_rect(&l, st, 0, 0, 0, 0, w, h, &mut out, w as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// Put `word` at every pixel of the single-sampled `w` x `h` renderbuffer `rb`.
fn fill_words(rb: GLuint, w: u32, h: u32, word: u32) {
    let (l, _, st) = owned_storage(rb, w, h);
    let src: Vec<u8> = (0..w * h).flat_map(|_| word.to_le_bytes()).collect();
    owned::write_rect(&l, st, 0, 0, 0, 0, w, h, &src, w as usize * 4);
}

fn depth_of(word: u32) -> f32 {
    ((word >> 8) as f64 / 16_777_215.0) as f32
}

/// A word for (row, column) of the scale-2 surface, different in every sample
/// of a pixel; the low bits of each plane name the sample.
fn word_at(r: usize, c: usize) -> u32 {
    let mut x = ((r * 4099 + c) as u32).wrapping_mul(0x9e37_79b9) | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    let s = ((r & 1) << 1 | (c & 1)) as u32;
    (x & !0x0300 & !0x03) | s << 8 | s
}

/// Seed the samples of the 4x `w` x `h` renderbuffer `rb` with [`word_at`]:
/// the grid of its level's 2w x 2h texels, row after row, and its row length
/// in words. `key` is the draw's: `ds_cache` holds no surface of it at
/// either scale.
fn seed(key: DsKey, rb: GLuint, w: u32, h: u32) -> (&'static [u32], usize) {
    for scale in [1, 2] {
        assert!(
            ds_cache::memory_of(DsKey { scale, ..key }).is_none(),
            "{w}x{h}: ds_cache holds no scale-{scale} surface of the 4x renderbuffer"
        );
    }
    let (l, _, st) = owned_storage(rb, 2 * w, 2 * h);
    assert!(l.is_super_tiled(), "{w}x{h}: the samples are super-tiled");
    let stride = 2 * w as usize;
    let grid: Vec<u32> = (0..stride * 2 * h as usize).map(|i| word_at(i / stride, i % stride)).collect();
    /* word (r, c) goes to its super-tiled place in the level; no CPU path
     * but this one is involved */
    for (i, v) in grid.iter().enumerate() {
        let (r, c) = ((i / stride) as u32, (i % stride) as u32);
        let at = yakogl::vivante::layout::depth_offset(
            yakogl::vivante::layout::Layout::SuperTiled,
            c,
            r,
            4,
            l.level[0].pitch,
        );
        st[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    (Box::leak(grid.into_boxed_slice()), stride)
}

/* ---- the plane read of a 4x FBO after a draw, and after a clear --------------- */

/// What every pixel of the 1x destination holds before a one-plane read: a
/// depth and a stencil no sample has.
const KEPT: u32 = 0x123456 << 8 | 0x03;

/// A draw into a 4x D24S8 FBO of `w` x `h` keeps 4 samples, in the
/// renderbuffer's own storage; each plane alone is then read as sample 0 of
/// every pixel, the last row and column too, and the read leaves the
/// destination's other plane as it was.
fn check_draw_then_read(w: u32, h: u32) {
    on_gc7000(|| {
        let fbo = framebuffer(4, w, h);
        let (key, samples) = draw_with_ds(w, h);
        assert_eq!(samples, 4, "{w}x{h}: the draw keeps its 4 samples");
        assert_eq!(key.depth_id, ds_id(fbo.ds), "the draw names the renderbuffer");
        /* drawn in place: the draw's depth image is the storage, at the
         * pitch of 2w texels padded to a super-tile, and it was taken */
        let (l, m, _) = owned_storage(fbo.ds, 2 * w, 2 * h);
        let place = PLACES.lock().unwrap().last().copied().expect("a draw");
        assert_eq!(place, (m.gpu, l.level[0].pitch, 0), "{w}x{h}: the draw's depth image and the back end's answer");
        assert_eq!(l.level[0].pitch, (2 * w).div_ceil(64) * 64 * 4, "{w}x{h}: the samples' pitch");
        assert_eq!(read_depth(fbo.ds, w, h, w).0, 1, "{w}x{h}: the back end's table keeps no plane of it");
        let (words, stride) = seed(key, fbo.ds, w, h);
        for (mask, bits) in [(GL_DEPTH_BUFFER_BIT, 0xffff_ff00u32), (GL_STENCIL_BUFFER_BIT, 0xff)] {
            let dst = framebuffer(0, w, h);
            fill_words(dst.ds, w, h, KEPT);
            // SAFETY: plain GL calls on names this test made.
            unsafe {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
                glBlitFramebuffer(0, 0, w as GLint, h as GLint, 0, 0, w as GLint, h as GLint, mask, GL_NEAREST);
            }
            assert_eq!(err(), GL_NO_ERROR, "{w}x{h}: the read of mask 0x{mask:x}");
            let got = owned_words(dst.ds, w, h);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let word = words[2 * y * stride + 2 * x];
                    assert_eq!(word & 3, 0, "{w}x{h}: sample 0's marker at ({x}, {y})");
                    let g = got[y * w as usize + x];
                    assert_eq!(g & bits, word & bits, "{w}x{h}: mask 0x{mask:x} at ({x}, {y})");
                    assert_eq!(g & !bits, KEPT & !bits, "{w}x{h}: the other plane at ({x}, {y})");
                }
            }
        }
    });
}

#[test]
fn a_119x131_4x_ds_draw_reads_sample_0_of_every_pixel() {
    check_draw_then_read(119, 131);
}

#[test]
fn a_40x40_4x_ds_draw_reads_sample_0_of_every_pixel() {
    check_draw_then_read(40, 40);
}

/// A clear of a 4x D24S8 FBO is recorded on the renderbuffer's own storage,
/// 4x, as a draw is: no table keeps a clear value for it, and `ds_cache`
/// holds no surface. (What the pixel engine then writes is the board's to
/// show; the stand-in executes nothing.)
fn check_clear_then_read(w: u32, h: u32) {
    on_gc7000(|| {
        let fbo = framebuffer(4, w, h);
        DRAWS.lock().unwrap().clear();
        PLACES.lock().unwrap().clear();
        clear_ds();
        let (l, m, _) = owned_storage(fbo.ds, 2 * w, 2 * h);
        let (key, samples) = DRAWS.lock().unwrap().last().copied().expect("the clear reached the back end");
        assert_eq!(samples, 4, "{w}x{h}: the clear is drawn 4x");
        let places = PLACES.lock().unwrap().clone();
        assert!(
            places.iter().all(|&p| p == (m.gpu, l.level[0].pitch, 0)),
            "{w}x{h}: the clear's depth image is the storage, and it was taken: {places:x?}"
        );
        for scale in [1, 2] {
            assert!(ds_cache::memory_of(DsKey { scale, ..key }).is_none(), "{w}x{h}: no ds_cache surface");
        }
        assert_eq!(read_depth(fbo.ds, w, h, w).0, 1, "{w}x{h}: the back end's table keeps no depth of it");
        assert_eq!(read_stencil(fbo.ds, w, h, w).0, 1, "{w}x{h}: nor a stencil");
    });
}

#[test]
fn a_119x131_4x_ds_clear_reads_the_clear_everywhere() {
    check_clear_then_read(119, 131);
}

#[test]
fn a_40x40_4x_ds_clear_reads_the_clear_everywhere() {
    check_clear_then_read(40, 40);
}

/* ---- the resolve blit into a 1x FBO -------------------------------------------- */

/// A 4x FBO drawn and seeded, a cleared 1x FBO of the same size beside it,
/// bound as the blit's read and draw framebuffers.
fn blit_setup(w: u32, h: u32) -> (Fbo, Fbo, &'static [u32], usize) {
    let src = framebuffer(4, w, h);
    let (key, _) = draw_with_ds(w, h);
    let (words, stride) = seed(key, src.ds, w, h);
    let dst = framebuffer(0, w, h);
    clear_ds();
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
    }
    (src, dst, words, stride)
}

fn blit_ds(w: u32, h: u32) {
    let (wi, hi) = (w as GLint, h as GLint);
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, wi, hi, 0, 0, wi, hi, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT, GL_NEAREST) };
}

/// What a working blit leaves: no error, the destination holds sample 0 of
/// each source pixel in both planes.
fn check_blit_resolves(w: u32, h: u32) {
    on_gc7000(|| {
        let (_src, dst, words, stride) = blit_setup(w, h);
        blit_ds(w, h);
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h}: the blit works");
        /* the destination is owned storage: the back end keeps no plane
         * of it, and its words are the source's sample 0 */
        assert_ne!(read_depth(dst.ds, w, h, w).0, 0, "{w}x{h}: ds_cache holds no depth of the 1x renderbuffer");
        let got = owned_words(dst.ds, w, h);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let word = words[2 * y * stride + 2 * x];
                let g = got[y * w as usize + x];
                assert!((depth_of(g) - depth_of(word)).abs() <= 0.5 / 16_777_215.0, "{w}x{h}: depth ({x}, {y})");
                assert_eq!(g & 0xff, word & 0xff, "{w}x{h}: stencil ({x}, {y})");
            }
        }
    });
}

#[test]
fn a_119x131_4x_ds_resolve_blit_keeps_sample_0() {
    check_blit_resolves(119, 131);
}

#[test]
fn a_40x40_4x_ds_resolve_blit_keeps_sample_0() {
    check_blit_resolves(40, 40);
}

/// The sizes the file covers are the dEQP ones, not multiples of 16x4.
#[test]
fn the_sizes_are_not_aligned() {
    for (w, h) in SIZES {
        assert!(w % 16 != 0 || h % 4 != 0, "{w}x{h}");
    }
}
