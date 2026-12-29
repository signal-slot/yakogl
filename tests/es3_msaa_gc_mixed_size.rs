// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 4x framebuffer object of the GC7000UL (i.MX8MP) whose colour and depth
//! renderbuffers differ in size, drawn and resolved with `glBlitFramebuffer`
//! into a single-sample FBO, through the GL API into the Vivante back end
//! (item gc-msaa-mixed-size-tests).
//!
//! HOST-ONLY: the real `yakogl_backend_vivante` runs on host memory behind a
//! stand-in OSAL whose GPU model averages the samples of a 4x scratch; no
//! pixel is rendered by hardware, so what is asserted is what the harness can
//! observe: completeness, the sizes the back end was given for the draw
//! (`GlesDraw::target_w/h`, `ds_w/h`, 4 samples), the pixels `glReadPixels`
//! returns, the destination allocation byte by byte, and the RS resolve
//! words. How the hardware picks the samples is a board fact.
//!
//! ES 3.0 4.4.4 has no size rule: the framebuffer is complete, and drawing
//! and resolving are limited to the intersection of the attachments
//! (`framebuffer::fb_extent`, `clip_to_extent`: the smallest width and the
//! smallest height). Every case runs with owned tiled storage
//! (`vivante::owned`) off and on: the single-sample destination is then
//! linear rows or one TILED level, read where the draw into it says. Sizes
//! include ones that are not multiples of the RS resolve size (16x4), as
//! dEQP's 119x131 (tests/es3_msaa_gc_pad.rs).
//!
//! The harness is that of `tests/es3_msaa_gc_region.rs` (read its module
//! doc), copied, not shared: a test file is its own crate. The model's 4x
//! scratch is the colour attachment's size (`Platform::extent`).
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_mixed_size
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
#![allow(dead_code, unused_imports)]
use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use yakogl::backend::*;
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
use yakogl::vivante::backend::{gc_attachment_gone, gc_draw, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every stream kept -------------------- */

/// What the PE writes into the samples of a 4x scratch for one draw, in
/// sample coordinates (`sx`, `sy` in `[0, 2 * SIZE)`; pixel `(x, y)` holds
/// samples `(2x..2x+1, 2y..2y+1)`).
enum Layer {
    /// The draw's colour where its coverage is, as GL R,G,B,A (the PE stores
    /// an RGBA8888 target as B,G,R,A, `rt_rgba8888_is_bgra`).
    Paint(Box<dyn Fn(u32, u32) -> Option<[u8; 4]> + Send>),
    /// The reload draw: each pixel's texel of the storage at `src` (rows of
    /// `SIZE` pixels) written into its four samples, bytes as they lie.
    Broadcast { src: u64 },
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    /// Each live allocation's heap and size.
    sizes: BTreeMap<u64, (u64, usize)>,
    /// Freed allocations, handed out again to the same heap and size.
    free: Vec<(u64, u64, usize)>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// The layers the next draws into a 4x scratch take, in order.
    layers: VecDeque<Layer>,
    /// The scratch address of every draw into a 4x scratch, in order.
    ms_draws: Vec<u64>,
    /// Every 2x2 RS resolve: (source, destination).
    resolves: Vec<(u64, u64)>,
    /// What the model could not do (a panic inside the OSAL's `submit`
    /// would abort the process): checked by the test after the case.
    model_errors: Vec<String>,
    /// The 4x target's size in pixels, when it is not `SIZE` x `SIZE`: the
    /// samples a layer paints and the storage pitch a reload reads.
    extent: Option<(u32, u32)>,
    /// When set, every draw into a 4x scratch also writes this into the
    /// scratch's padding (the samples past the target's `2w` x `2h`): what
    /// the padding of a real scratch may hold, which no resolve may carry
    /// into the target.
    pad_garbage: Option<[u8; 4]>,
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
        let gpu = match p.free.iter().rposition(|&(h, _, s)| h == heap_base && s == size) {
            Some(i) => p.free.remove(i).1,
            None => {
                let at = p.bump.entry(heap_base).or_insert(0);
                let gpu = heap_base + 0x1000 + *at;
                *at += (size as u64).div_ceil(4096) * 4096;
                gpu
            }
        };
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        p.sizes.insert(gpu, (heap_base, size));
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
            if let Some((heap, size)) = p.sizes.remove(&m.gpu) {
                p.free.push((heap, m.gpu, size));
            }
        });
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    walk(words, |reg, v| out.push((reg, v)), || ());
    out
}

/// Walk a stream: `state` for every register write, `draw` for every
/// DRAW_INSTANCED, in order.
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

/// The bytes `[gpu, gpu + len)` of the allocation holding them.
fn bytes(p: &mut Platform, gpu: u64, len: usize) -> &mut [u8] {
    let (&base, a) = p.allocs.range_mut(..=gpu).next_back().expect("an address in no allocation");
    // SAFETY: the allocation's own bytes.
    let all = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) };
    let off = (gpu - base) as usize;
    &mut all[off..off + len]
}

/// The GPU model of the module doc, over one submitted stream.
fn run_model(words: &[u32], p: &mut Platform) {
    let regs: std::cell::RefCell<BTreeMap<u32, u32>> = Default::default();
    let jobs: std::cell::RefCell<Vec<Job>> = Default::default();
    enum Job {
        Draw(BTreeMap<u32, u32>),
        Rs(BTreeMap<u32, u32>),
    }
    walk(
        words,
        |reg, v| {
            regs.borrow_mut().insert(reg, v);
            if reg == GC_RS_KICKER {
                jobs.borrow_mut().push(Job::Rs(regs.borrow().clone()));
            }
        },
        || jobs.borrow_mut().push(Job::Draw(regs.borrow().clone())),
    );
    let r = |m: &BTreeMap<u32, u32>, reg: u32| m.get(&reg).copied().unwrap_or(0);
    for job in jobs.into_inner() {
        match job {
            Job::Draw(m) => {
                if r(&m, GC_PE_COLOR_FORMAT) & GC_PE_COLOR_FORMAT_SUPER_TILED == 0 {
                    continue; /* a single-sampled draw: not modelled */
                }
                let (addr, pitch) = (u64::from(r(&m, pe_pipe_color_addr(0))), r(&m, GC_PE_COLOR_STRIDE));
                p.ms_draws.push(addr);
                let layer = p.layers.pop_front().expect("a 4x draw the test did not expect");
                let (tw, th) = p.extent.unwrap_or((SIZE, SIZE));
                let (nx, ny) = (2 * tw, 2 * th);
                /* the storage's row in pixels: whole pixel pairs (gl/context.rs `tex_pitch`) */
                let storage_px = (tw + 1) & !1;
                let garbage = p.pad_garbage;
                let (gx, gy) = match garbage {
                    Some(_) => (pitch / 4, yakogl::msaa_hw::gc::scratch_rows(th)),
                    None => (nx, ny),
                };
                for sy in 0..gy {
                    for sx in 0..gx {
                        if sx >= nx || sy >= ny {
                            let off = layout::offset(Layout::SuperTiled, sx, sy, 4, pitch) as u64;
                            bytes(p, addr + off, 4).copy_from_slice(&garbage.unwrap());
                            continue;
                        }
                        let px = match &layer {
                            Layer::Paint(f) => match f(sx, sy) {
                                Some([r, g, b, a]) => [b, g, r, a],
                                None => continue,
                            },
                            Layer::Broadcast { src } => {
                                let at = *src + u64::from((sy / 2) * storage_px * 4 + (sx / 2) * 4);
                                bytes(p, at, 4).try_into().unwrap()
                            }
                        };
                        let off = layout::offset(Layout::SuperTiled, sx, sy, 4, pitch) as u64;
                        bytes(p, addr + off, 4).copy_from_slice(&px);
                    }
                }
            }
            Job::Rs(m) => {
                let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
                let config = r(&m, GC_RS_CONFIG);
                if config & both != both {
                    continue; /* not a resolve: not modelled */
                }
                assert_ne!(config & GC_RS_SOURCE_TILED, 0, "a resolve reads the supertiled scratch");
                assert_eq!(config & 0x1f, GC_RS_FORMAT_A8R8G8B8, "RGBA8 and sRGB resolve as A8R8G8B8");
                let src = u64::from(r(&m, rs_pipe_source_addr(0)));
                let dst = u64::from(r(&m, rs_pipe_dest_addr(0)));
                let sstride = (r(&m, GC_RS_SOURCE_STRIDE) & !(0x8000_0000 | 0x0800_0000)) >> 2;
                let dstride = r(&m, GC_RS_DEST_STRIDE);
                let win = r(&m, GC_RS_WINDOW_SIZE);
                let (w, h) = (win & 0xffff, win >> 16);
                p.resolves.push((src, dst));
                for y in 0..h / 2 {
                    for x in 0..w / 2 {
                        let mut sum = [0u32; 4];
                        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let off = layout::offset(Layout::SuperTiled, 2 * x + i, 2 * y + j, 4, sstride) as u64;
                            for (s, b) in sum.iter_mut().zip(bytes(p, src + off, 4).iter()) {
                                *s += u32::from(*b);
                            }
                        }
                        let px = sum.map(|s| ((s + 2) / 4) as u8);
                        bytes(p, dst + u64::from(y * dstride + x * 4), 4).copy_from_slice(&px);
                    }
                }
            }
        }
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
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_model(&words, p))) {
            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
            p.model_errors.push(why.unwrap_or_else(|| "the GPU model failed".into()));
        }
        p.kicks.push(words);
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

/* ---- the recorders: what the GL core hands the back end -------------------- */

/// One draw as the back end got it.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `GlesDraw::samples`.
    samples: u8,
    /// `targets[..num_targets]`: (gpu, format).
    targets: Vec<(u64, u8)>,
    /// `GlesDraw::target_w`, `target_h`.
    size: (u32, u32),
    /// `GlesDraw::target_tiled` bit 0: the target is in the back end's own
    /// (TILED) layout, not in linear rows.
    tiled: bool,
    /// `GlesDraw::target_pitch`: the target's row in pixels, 0 for the packed
    /// one (whole pixel pairs).
    pitch: u32,
    /// `GlesDraw::target_id`, `target_gen`.
    ident: (u32, u32),
    /// `GlesDraw::ds_w`, `ds_h`: the depth/stencil plane's own size.
    ds: (u32, u32),
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The ids `attachment_gone` was called with.
static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

unsafe extern "C" fn rec_draw(d: *const GlesDraw) -> i32 {
    let g = &*d;
    let n = (g.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    SEEN.lock().unwrap().push(Seen {
        draws: g.index_count != 0,
        samples: g.samples,
        targets: g.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
        size: (g.target_w, g.target_h),
        tiled: g.target_tiled & 1 != 0,
        pitch: g.target_pitch,
        ident: (g.target_id, g.target_gen),
        ds: (g.ds_w, g.ds_h),
    });
    gc_draw(d)
}

unsafe extern "C" fn rec_gone(id: u32) {
    GONE.lock().unwrap().push(id);
    gc_attachment_gone(id)
}

/// The Vivante table with the two recorders in; built once, from the real
/// table, so a field added to `YakoglBackend` needs no change here.
fn table() -> &'static YakoglBackend {
    static T: OnceLock<usize> = OnceLock::new();
    let p = *T.get_or_init(|| {
        // SAFETY: a bitwise copy of a static table of plain data (pointers and
        // function pointers); the copy is leaked and never mutated again.
        let mut t = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        t.draw = Some(rec_draw);
        t.attachment_gone = Some(rec_gone);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    });
    // SAFETY: the leaked table above.
    unsafe { &*(p as *const YakoglBackend) }
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage `owned_on` (`vivante::owned::set_enabled`, put back after), and a
/// fresh 64x64 context; the lock serialises the tests.
fn on_gc7000(owned_on: bool, case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    SEEN.lock().unwrap().clear();
    GONE.lock().unwrap().clear();
    // SAFETY: the guard serialises the tests; the tables are statics.
    let (ctx, was) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = table();
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any object has storage */
        let was = owned::set_enabled(owned_on);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        (c, was)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    let model_errors = with_platform(|p| core::mem::take(&mut p.model_errors));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(was);
    HOST_DRAW_TARGETS.store(0, Ordering::Relaxed);
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        p.sizes.clear();
        p.free.clear();
        p.layers.clear();
        p.ms_draws.clear();
        p.resolves.clear();
        p.extent = None;
        p.pad_garbage = None;
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(model_errors.is_empty(), "the GPU model: {model_errors:?}");
}

/* ---- GL helpers ------------------------------------------------------------ */

/// A multiple of 16 wide and of 4 high: the RS can resolve it (`ms_resolvable`).
const SIZE: u32 = 16;

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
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

/// Use a program writing the constant `rgba`.
fn colour_program(rgba: [f32; 4]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:?}, {:?}, {:?}, {:?}); }}\n",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, SIZE, SIZE)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
    }
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, SIZE as GLsizei, SIZE as GLsizei) };
    (err(), rb)
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

struct Fbo {
    fb: GLuint,
    colour: GLuint,
    depth: Option<GLuint>,
}

/// A bound `SIZE` x `SIZE` framebuffer with a `colour_format` renderbuffer of
/// `samples` and, when `depth` names a format, a depth renderbuffer of the
/// same count. A storage error comes back as `Err(error)`.
fn framebuffer_of(samples: GLsizei, colour_format: GLenum, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (e, colour) = storage(samples, colour_format);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour) };
    let depth = match depth {
        Some(f) => {
            let (e, rb) = storage(samples, f);
            if e != GL_NO_ERROR {
                return Err(e);
            }
            let attach = if f == GL_DEPTH24_STENCIL8 { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_DEPTH_ATTACHMENT };
            // SAFETY: a renderbuffer this test made.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attach, GL_RENDERBUFFER, rb) };
            Some(rb)
        }
        None => None,
    };
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "samples {samples}");
    Ok(Fbo { fb, colour, depth })
}

/// [`framebuffer_of`] with an RGBA8 colour renderbuffer.
fn framebuffer(samples: GLsizei, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    framebuffer_of(samples, GL_RGBA8, depth)
}

/// Draw the quad `[left, right] x [-1, 1]` at depth `z` in `rgba` and hand
/// back what the back end was given for it. The NDC x of pixel edge `px` is
/// `px / SIZE * 2 - 1`.
fn draw_quad(left: f32, right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    let quad = [left, -1.0, z, 1.0, right, -1.0, z, 1.0, left, 1.0, z, 1.0, right, 1.0, z, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// Draw the quad `[-1, right] x [-1, 1]` (see [`draw_quad`]).
fn draw_left_of(right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    draw_quad(-1.0, right, z, rgba)
}

/// A whole-target draw of `rgba`.
fn draw(rgba: [f32; 4]) -> Seen {
    draw_left_of(1.0, 0.5, rgba)
}

fn clear(rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
}

/// Resolve blit of `read` into a fresh single-sample framebuffer of the same
/// size (with a depth/stencil renderbuffer), `mask` as the buffers; the GL
/// error and the target, left bound as the read framebuffer.
fn resolve_blit(read: &Fbo, mask: GLbitfield) -> (GLenum, Fbo) {
    let dst = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, mask, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

/// RGBA8 of pixel (`x`, 8) of the bound read framebuffer.
fn pixel(x: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    p
}

/// The register writes of the streams kicked since `mark`, after a finish.
fn kicks_since(mark: usize) -> Vec<(u32, u32)> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks[mark..].iter().flat_map(|k| writes(k)).collect())
}

/// Finish, and the number of streams kicked so far.
fn kicked() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.len())
}

/// Does a write of RS_CONFIG ask for the 2x2 downsample?
fn downsamples(w: &[(u32, u32)]) -> bool {
    let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
    w.iter().any(|(r, v)| *r == GC_RS_CONFIG && v & both == both)
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// NDC x of the right edge of the quad that half-covers pixel column 8: the
/// edge runs through the middle of the pixel, so two of its four samples (any
/// of the 4x patterns split a pixel evenly on a vertical line) are inside.
const HALF_EDGE_X: f32 = 8.5 / SIZE as f32 * 2.0 - 1.0;

/* ---- msaa-fbo: attachments of different sizes ------------------------------------ */

const RED8: [u8; 4] = [255, 0, 0, 255];
const BLACK8: [u8; 4] = [0, 0, 0, 255];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
/// What a destination holds before the blit; a byte that is still this
/// afterwards was not written.
const SENTINEL: u8 = 0x5a;

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

fn expect_layers(layers: impl IntoIterator<Item = Layer>) {
    with_platform(|p| p.layers.extend(layers));
}

fn all(rgba: [u8; 4]) -> Layer {
    Layer::Paint(Box::new(move |_, _| Some(rgba)))
}

/// The colour of pixel (`x`, `y`) of the drawn pattern: distinct per pixel.
fn pat(x: u32, y: u32) -> [u8; 4] {
    [(x * 7 % 251) as u8, (y * 5 % 251) as u8, 100, 255]
}

/// Every sample of pixel (x, y) holds `pat(x, y)`.
fn pattern() -> Layer {
    Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))
}

/// A bound framebuffer with a `cw` x `ch` RGBA8 colour renderbuffer and, when
/// `depth` is a size, a `dw` x `dh` DEPTH_COMPONENT24 renderbuffer, both of
/// `samples`. Complete; the renderbuffers keep their count.
fn sized_fbo(samples: GLsizei, (cw, ch): (u32, u32), depth: Option<(u32, u32)>) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let attach = |format: GLenum, point: GLenum, w: u32, h: u32| {
        let mut rb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w as GLsizei, h as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples}");
        assert_eq!(rb_samples(rb), samples, "{w}x{h}: the renderbuffer keeps its real count");
    };
    attach(GL_RGBA8, GL_COLOR_ATTACHMENT0, cw, ch);
    if let Some((dw, dh)) = depth {
        attach(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, dw, dh);
    }
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "colour {cw}x{ch}, depth {depth:?}");
    fb
}

/// Draw the whole-viewport quad in the bound framebuffer, the viewport the
/// colour size; what the back end got for it.
fn draw_whole((w, h): (u32, u32), rgba: [f32; 4]) -> Seen {
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned();
    s.expect("the draw reached the back end")
}

/// The allocation holding `gpu`: its base and length.
fn allocation_of(gpu: u64) -> (u64, usize) {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an address in no allocation");
        (base, a.len() * 8)
    })
}

fn fill_allocation(base: u64, len: usize, v: u8) {
    with_platform(|p| bytes(p, base, len).fill(v));
}

fn snapshot(base: u64, len: usize) -> Vec<u8> {
    with_platform(|p| bytes(p, base, len).to_vec())
}

/// The (source, dest, source stride, dest stride, window) of the RS
/// resolves in the streams kicked since `mark`.
fn resolve_words(mark: usize) -> Vec<(u32, u32, u32, u32, u32)> {
    let w = kicks_since(mark);
    let mut cur = BTreeMap::new();
    let mut out = Vec::new();
    for (reg, v) in w {
        cur.insert(reg, v);
        if reg == GC_RS_KICKER && cur.get(&GC_RS_CONFIG).is_some_and(|c| c & GC_RS_DOWNSAMPLE_X != 0) {
            let g = |r: u32| cur.get(&r).copied().unwrap_or(0);
            out.push((
                g(rs_pipe_source_addr(0)),
                g(rs_pipe_dest_addr(0)),
                g(GC_RS_SOURCE_STRIDE),
                g(GC_RS_DEST_STRIDE),
                g(GC_RS_WINDOW_SIZE),
            ));
        }
    }
    out
}

/// Where a single-sampled `w` x `h` RGBA8 colour renderbuffer's pixels lie in
/// its storage, as the draw `t` into it was told (`GlesDraw::target_tiled`,
/// `target_pitch`): the layout, its row in bytes and the storage's bytes.
/// With owned storage on it is one TILED level of `vivante::owned`, with it
/// off the GL core's linear rows of whole pixel pairs; anything else fails.
fn storage_of(t: &Seen, (w, h): (u32, u32)) -> (Layout, u32, u32) {
    let packed = (w + 1) & !1;
    let (layout, stride, bytes) = if owned::enabled() {
        let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, w, h, 1, 1).expect("an owned layout");
        (Layout::Tiled, l.level[0].pitch, l.bytes)
    } else {
        (Layout::Linear, packed * 4, packed * 4 * h)
    };
    let row = if t.pitch == 0 { packed } else { t.pitch };
    assert_eq!((t.tiled, row * 4), (layout == Layout::Tiled, stride), "{w}x{h}: the draw's layout and row");
    (layout, stride, bytes)
}

/// The bytes of an allocation that are not what they must be, as (offset in
/// the allocation, the pixel whose byte it is, got, want), the first 8. The
/// `w` x `h` image starts `start` bytes in, laid out by `layout` at `stride`;
/// `want` gives a pixel's bytes as they lie, `None` for one that must keep
/// [`SENTINEL`], as must every byte that is no pixel's (padding included).
#[allow(clippy::type_complexity)]
fn wrong_bytes(
    all: &[u8],
    start: usize,
    (layout, stride): (Layout, u32),
    (w, h): (u32, u32),
    want: impl Fn(u32, u32) -> Option<[u8; 4]>,
) -> Vec<(usize, Option<(u32, u32)>, u8, u8)> {
    let mut must = vec![(None, SENTINEL); all.len()];
    for y in 0..h {
        for x in 0..w {
            let at = start + layout::offset(layout, x, y, 4, stride);
            for (m, v) in must[at..at + 4].iter_mut().zip(want(x, y).unwrap_or([SENTINEL; 4])) {
                assert!(m.0.is_none(), "two pixels share a byte");
                *m = (Some((x, y)), v);
            }
        }
    }
    let bytes = all.iter().zip(must).enumerate();
    bytes.filter(|(_, (b, m))| b.abs_diff(m.1) > 1).map(|(i, (b, m))| (i, m.0, *b, m.1)).take(8).collect()
}

/// [`mixed_case_in`] with owned storage off and on: the same pixels and the
/// same untouched bytes, wherever the layout puts them.
fn mixed_case(c: (u32, u32), d: (u32, u32)) {
    for owned_on in [false, true] {
        mixed_case_in(owned_on, c, d);
    }
}

/// A 4x FBO of colour `c` and depth `d`, drawn with [`pattern`] and resolved
/// by `glBlitFramebuffer(0, 0, c, 0, 0, c)` into a single-sample FBO of the
/// colour size whose storage holds [`SENTINEL`]. Checked: completeness, the
/// sizes the back end was given, the pixels (the intersection `c` ∩ `d` is
/// the pattern, the rest stays [`SENTINEL`]), the destination's allocation
/// byte by byte, the 4x colour storage's allocation past its last row, and
/// that every RS resolve stays inside the colour scratch and storage.
fn mixed_case_in(owned_on: bool, c: (u32, u32), d: (u32, u32)) {
    let (iw, ih) = (c.0.min(d.0), c.1.min(d.1));
    let what = format!("owned {owned_on}, colour {}x{}, depth {}x{}", c.0, c.1, d.0, d.1);
    on_gc7000(owned_on, || {
        with_platform(|p| {
            p.extent = Some(c);
            p.pad_garbage = Some([0x11, 0x22, 0x33, 0x44]);
        });
        let mark = kicked();
        let src = sized_fbo(4, c, Some(d));
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        }
        expect_layers([all(BLACK8), pattern()]);
        let s = draw_whole(c, RED);
        assert_eq!(s.samples, 4, "{what}: the draw keeps 4 samples");
        assert_eq!(s.size, c, "{what}: the frame attachment's own size");
        assert_eq!(s.ds, d, "{what}: the depth plane's own size");
        with_platform(|p| {
            assert!(p.model_errors.is_empty(), "{what}: the GPU model: {:?}", p.model_errors);
            assert!(p.layers.is_empty(), "{what}: {} queued 4x draws were not made", p.layers.len());
        });
        let (colour_gpu, _) = s.targets[0];
        let (scratch,) = {
            let d = with_platform(|p| p.ms_draws.clone());
            (*d.last().expect("a 4x draw"),)
        };

        /* the destination: a draw tells where its storage is; the whole
         * allocation is then filled with the guard byte */
        let dst = sized_fbo(0, c, None);
        let t = draw_whole(c, GREEN);
        assert_eq!(t.samples, 1);
        let (dbase, dlen) = allocation_of(t.targets[0].0);
        fill_allocation(dbase, dlen, SENTINEL);
        let (dlayout, dstride, dbytes) = storage_of(&t, c);
        assert!(t.targets[0].0 - dbase + u64::from(dbytes) <= dlen as u64, "{what}: the destination fits");

        /* the 4x colour's storage (linear rows in both states): guard everything, then the resolve writes it again */
        assert!(!s.tiled, "{what}: a multisampled renderbuffer's storage is not owned");
        let (cbase, clen) = allocation_of(colour_gpu);
        let cstride = u64::from(((c.0 + 1) & !1) * 4);
        let cend = colour_gpu + cstride * u64::from(c.1);
        assert!(cend <= cbase + clen as u64, "{what}: the colour storage fits its allocation");
        let tail = (cend - cbase) as usize;
        fill_allocation(cend, clen - tail, SENTINEL);
        let (sbase, slen) = allocation_of(scratch);

        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            clear_errors();
            glBlitFramebuffer(
                0,
                0,
                c.0 as GLint,
                c.1 as GLint,
                0,
                0,
                c.0 as GLint,
                c.1 as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
        }
        assert_eq!(err(), GL_NO_ERROR, "{what}: the blit");
        // SAFETY: a plain GL call.
        unsafe { glFinish() };

        /* the pixels */
        let (w, h) = c;
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: room for w x h RGBA8 pixels.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let mut bad = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                let want = if x < iw && y < ih { pat(x, y) } else { [SENTINEL; 4] };
                if !near(got, want) && bad.len() < 8 {
                    bad.push((x, y, got, want));
                }
            }
        }
        assert!(bad.is_empty(), "{what}: intersection {iw}x{ih}: (x, y, got, want) {bad:?}");

        /* the destination allocation: the intersection and not a byte else */
        let all = snapshot(dbase, dlen);
        let wrong = wrong_bytes(&all, (t.targets[0].0 - dbase) as usize, (dlayout, dstride), c, |x, y| {
            let [r, g, b, a] = pat(x, y);
            (x < iw && y < ih).then_some([b, g, r, a])
        });
        assert!(wrong.is_empty(), "{what}: destination (offset, pixel, got, want) {wrong:?}");

        /* the 4x colour's storage: nothing past its last row */
        let after = snapshot(cend, clen - tail);
        assert!(after.iter().all(|&b| b == SENTINEL), "{what}: a write past the colour storage's last row");

        /* the RS resolves: source in the scratch, destination in the storage, window the colour's */
        for (rsrc, rdst, _, rstride, win) in resolve_words(mark) {
            let (rw, rh) = (win & 0xffff, win >> 16);
            assert!(
                rw <= 2 * ((w + 15) & !15) && rh <= 2 * ((h + 3) & !3),
                "{what}: window {rw}x{rh} samples past the colour's"
            );
            assert!(
                u64::from(rsrc) >= sbase && u64::from(rsrc) < sbase + slen as u64,
                "{what}: source {rsrc:#x} outside the scratch"
            );
            let dest = u64::from(rdst);
            let (b, l) = allocation_of(dest);
            assert!(
                dest + u64::from(rstride) * u64::from(rh / 2) <= b + l as u64,
                "{what}: resolve destination {dest:#x} runs past its allocation"
            );
        }
    });
}

/// Depth smaller than colour on both axes, neither a multiple of 16x4.
#[test]
fn depth_smaller_on_both_axes() {
    mixed_case((119, 131), (64, 40));
}

/// Colour smaller than depth (dEQP's 40x40 under 119x131).
#[test]
fn colour_smaller_on_both_axes() {
    mixed_case((40, 40), (119, 131));
}

/// Each attachment is smaller on one axis: the intersection is the smaller of each.
#[test]
fn each_attachment_smaller_on_one_axis() {
    mixed_case((119, 40), (40, 131));
    mixed_case((40, 131), (119, 40));
}

/// Aligned colour, an odd-sized depth below it.
#[test]
fn aligned_colour_odd_depth() {
    mixed_case((32, 32), (17, 5));
}

/// Odd colour, an aligned depth above it.
#[test]
fn odd_colour_aligned_depth() {
    mixed_case((17, 5), (32, 32));
}

/// A pixel-wide depth: the intersection is one column.
#[test]
fn one_pixel_wide_intersection() {
    mixed_case((33, 9), (1, 64));
}
