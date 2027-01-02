// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (Vivante): a 4x pbuffer keeps its samples between two kicks
//! (gl_test case 214, splitkick; issue #24, plan #583 item msaa-surface-key).
//!
//! A 4x pbuffer owns the image of its samples (`EglSurface::samples_mem`,
//! gl/framebuffer.rs `WINDOW_SAMPLES`): every draw goes into it, and each
//! kick's end averages it into the pbuffer's rows. Nothing is kept for it in
//! the sample store of `src/vivante/msaa_fbo.rs`, and nothing is loaded back:
//! the samples are never stale. Before that the samples were a scratch of the
//! store, keyed on the id EGL names the surface by (`0x8000_0000 | page`);
//! and before that key, on `GlesDraw::target_id`, which is 0 there, so no slot
//! was kept: the second kick of a frame began with a reload of the resolved
//! colour into all four samples, and a half covered pixel drawn twice read
//! 0xbf where 0x80 is right (0xc0 here: the stand-in rounds to nearest).
//!
//! The first case is gl_test 214's: clear, a triangle whose edge half covers the
//! diagonal's pixels, glFinish, the same triangle, glFinish, read back; then
//! eglDestroySurface frees the samples. The others have two small pbuffers in
//! one page, which shared the store's key: neither is drawn from the other's
//! samples, no kick reloads anything, and destroying one neither ends nor loses
//! the frame that is open on the other.
//!
//! The stand-in OSAL packs its blocks at 64 bytes, or the alignment the flags
//! ask for, as the board's does (`src/osal/zephyr_gc.c`, `alloc_align`), and
//! holds a block freed under an open frame until that frame's submit
//! (`src/osal/gc_frees.h`): handed out again at once, it would hide a scratch
//! freed in the middle of a frame.
//! The stand-in OSAL executes the 4x part of a submitted stream, as
//! `tests/es3_msaa_gc.rs` does: each application draw into the supertiled
//! image of samples paints the coverage the test queued for it, a draw more
//! than that at the start of a kick would be a reload (the resolved pixel into
//! its four samples; the cases check that there is none), and the RS averages
//! 2x2 samples into the pbuffer. Which samples the hardware covers is a board
//! fact; two of four is the test's.
//!
//! A file of its own: it counts the 4x draws of a kick process-wide, so its
//! cases take a lock.
//!
//! The 4x config is offered only with `gc_debug_msaa` on (`test-knobs`); the
//! samples need no `msaa-fbo`.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_msaa_surface_split
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo --test gc_msaa_surface_split
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "test-knobs",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_debug_set_msaa, gc_init, gc_refused_draws, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::msaa_fbo;
use yakogl::vivante::regs::*;

/// The split case's pbuffer, width and height: a size the RS resolves in place.
const SIZE: u32 = 32;
/// The shared page's pbuffers: 1 KiB each, resolved in place too.
const SMALL: u32 = 16;

/// The cases share the back end and the stand-in: one at a time.
static LOCK: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, and the 4x draws and resolves ------- */

/// What an application draw writes: the grey of sample `(sx, sy)`, or none.
/// Pixel `(x, y)` holds the samples `(2x..2x+1, 2y..2y+1)`.
type Layer = fn(u32, u32) -> Option<u8>;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    /// Each live allocation's heap and size.
    sizes: BTreeMap<u64, (u64, usize)>,
    /// Freed allocations, handed out again to the same heap and size.
    free: Vec<(u64, u64, usize)>,
    /// The back end is recording a frame (OSAL_QUERY_GC_FRAME_OPEN).
    frame_open: bool,
    /// Blocks freed under the open frame: still allocated until its submit.
    held: Vec<u64>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// The width and height of the pbuffers of the case.
    side: u32,
    /// The application draws of the next kick.
    layers: VecDeque<Layer>,
    /// The address of the image of samples of every 4x draw, in order.
    ms_draws: Vec<u64>,
    /// The pbuffer address each 4x kick resolved into, in order.
    resolved: Vec<u64>,
    /// What the model could not do (a panic may not leave `submit`).
    model_errors: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let align = 64.max(1u64 << (flags >> 8 & 0x1f));
        /* a freed block may lie less aligned than this one has to */
        let fits = |&(h, at, s): &(u64, u64, usize)| h == heap_base && s == size && at.is_multiple_of(align);
        let gpu = match p.free.iter().rposition(fits) {
            Some(i) => p.free.remove(i).1,
            None => {
                let at = p.bump.entry(heap_base).or_insert(0);
                let gpu = (heap_base + 0x1000 + *at).next_multiple_of(align);
                *at = gpu + size as u64 - heap_base - 0x1000;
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

/// Give the block at `gpu` back to the pool.
fn release(p: &mut Platform, gpu: u64) {
    /* leaked, not dropped: the back end may still hold a CPU view */
    if let Some(a) = p.allocs.remove(&gpu) {
        core::mem::forget(a);
    }
    if let Some((heap, size)) = p.sizes.remove(&gpu) {
        p.free.push((heap, gpu, size));
    }
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let gpu = (*mem).gpu;
        with_platform(|p| match p.frame_open {
            true => p.held.push(gpu),
            false => release(p, gpu),
        });
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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
    type Regs = BTreeMap<u32, u32>;
    let regs = std::cell::RefCell::new(Regs::new());
    let (mut draws, mut resolves): (Vec<Regs>, Vec<Regs>) = Default::default();
    walk(
        words,
        |reg, v| {
            regs.borrow_mut().insert(reg, v);
            if reg == GC_RS_KICKER {
                resolves.push(regs.borrow().clone());
            }
        },
        || draws.push(regs.borrow().clone()),
    );
    let r = |m: &Regs, reg: u32| m.get(&reg).copied().unwrap_or(0);
    let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
    draws.retain(|m| r(m, GC_PE_COLOR_FORMAT) & GC_PE_COLOR_FORMAT_SUPER_TILED != 0);
    resolves.retain(|m| r(m, GC_RS_CONFIG) & both == both);
    if draws.is_empty() && resolves.is_empty() {
        return;
    }
    assert_eq!(resolves.len(), 1, "one resolve at the end of a 4x kick");
    let rs = &resolves[0];
    let dst = u64::from(r(rs, rs_pipe_dest_addr(0)));
    let dst_stride = r(rs, GC_RS_DEST_STRIDE);
    let side = p.side;
    p.resolved.push(dst);
    let linear = |x: u32, y: u32| dst + u64::from(y * dst_stride + x * 4);

    let reloads = draws.len().checked_sub(p.layers.len()).expect("a 4x draw for each layer");
    assert!(reloads <= 1, "{reloads} 4x draws the application did not make");
    for (i, m) in draws.iter().enumerate() {
        let (addr, pitch) = (u64::from(r(m, pe_pipe_color_addr(0))), r(m, GC_PE_COLOR_STRIDE));
        p.ms_draws.push(addr);
        let layer = if i < reloads { None } else { p.layers.pop_front() };
        for (sx, sy) in (0..2 * side).flat_map(|sy| (0..2 * side).map(move |sx| (sx, sy))) {
            let px: [u8; 4] = match layer {
                None => bytes(p, linear(sx / 2, sy / 2), 4).try_into().unwrap(),
                Some(f) => match f(sx, sy) {
                    Some(v) => [v, v, v, 255],
                    None => continue,
                },
            };
            let off = layout::offset(Layout::SuperTiled, sx, sy, 4, pitch) as u64;
            bytes(p, addr + off, 4).copy_from_slice(&px);
        }
    }

    let src = u64::from(r(rs, rs_pipe_source_addr(0)));
    /* the stride without the tiling bits, over the four rows of a tile */
    let src_stride = (r(rs, GC_RS_SOURCE_STRIDE) & !(0x8000_0000 | 0x0800_0000)) >> 2;
    assert_eq!(r(rs, GC_RS_WINDOW_SIZE), (2 * side) << 16 | (2 * side), "the resolve covers the pbuffer");
    for (x, y) in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
        let mut sum = [0u32; 4];
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let off = layout::offset(Layout::SuperTiled, 2 * x + i, 2 * y + j, 4, src_stride) as u64;
            for (s, b) in sum.iter_mut().zip(bytes(p, src + off, 4).iter()) {
                *s += u32::from(*b);
            }
        }
        bytes(p, linear(x, y), 4).copy_from_slice(&sum.map(|s| ((s + 2) / 4) as u8));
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
        for gpu in std::mem::take(&mut p.held) {
            release(p, gpu);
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
    if what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null() {
        // SAFETY: a u32 of the size checked above.
        let open = unsafe { *(out as *const u32) } != 0;
        with_platform(|p| p.frame_open = open);
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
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

/* ---- EGL and GL helpers --------------------------------------------------- */

/// The RGBA8888 config of `samples` samples (1: the single-sampled one).
fn config(dpy: EGLDisplay, samples: EGLint) -> EGLConfig {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        all[..n as usize]
            .iter()
            .copied()
            .find(|&c| {
                let get = |a| {
                    let mut v = 0;
                    assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
                    v
                };
                get(EGL_SAMPLES).max(1) == samples && get(EGL_RED_SIZE) == 8 && get(EGL_DEPTH_SIZE) == 24
            })
            .expect("a config")
    }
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

/* ---- the case ------------------------------------------------------------ */

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const FS: &str = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(1.0); }\n";

/// A program drawing white.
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

/// The lower right half, `y < x`: its edge is the diagonal.
static TRIANGLE: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// The whole clear to black.
fn black(_sx: u32, _sy: u32) -> Option<u8> {
    Some(0)
}

/// The whole clear to white.
fn white(_sx: u32, _sy: u32) -> Option<u8> {
    Some(255)
}

/// [`TRIANGLE`] in white: every sample right of the diagonal's pixels, and
/// two of the four of a pixel on it.
fn white_half(sx: u32, sy: u32) -> Option<u8> {
    let (x, y) = (sx / 2, sy / 2);
    (x > y || (x == y && sx & 1 == 1)).then_some(255)
}

/// Submit what `gl` records as one kick whose application draws are
/// `layers`; the address of the samples of every 4x draw in it.
fn kick(layers: &[Layer], gl: impl FnOnce()) -> Vec<u64> {
    let (kicks0, draws0) = with_platform(|p| {
        p.layers = layers.iter().copied().collect();
        (p.kicks.len(), p.ms_draws.len())
    });
    gl();
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        assert_eq!(p.kicks.len(), kicks0 + 1, "one kick");
        p.ms_draws[draws0..].to_vec()
    })
}

/// The red, green and blue of pixel `(x, y)`, y up.
fn pixel(x: i32, y: i32) -> [u8; 3] {
    let mut px = [0u8; 4];
    // SAFETY: room for one RGBA8 pixel.
    unsafe {
        glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    [px[0], px[1], px[2]]
}

/// The back end up with its 4x config, and a context of it.
struct Egl {
    dpy: EGLDisplay,
    cfg: EGLConfig,
    ctx: EGLContext,
}

impl Egl {
    /// Bring all of it up for pbuffers of `side` x `side`.
    fn up(side: u32) -> Egl {
        with_platform(|p| p.side = side);
        // SAFETY: the caller holds `LOCK`; the tables are statics, and the
        // attribute list ends with EGL_NONE.
        unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            gc_debug_set_msaa(1); /* the 4x config is offered only then */
            let dpy = eglGetDisplay(core::ptr::null_mut());
            assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
            let cfg = config(dpy, 4);
            let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
            let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), list.as_ptr());
            assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
            Egl { dpy, cfg, ctx }
        }
    }

    /// Two small 4x pbuffers in one page, the first at the page's start or not.
    fn two_in_a_page(&self, at_start: bool) -> (EGLSurface, EGLSurface) {
        /* a page of freed small blocks in the surfaces' heap, as a pool in
         * use has: the depth planes are larger, so only the two colour
         * buffers go there */
        let heap = yakogl::backend::heap_base(yakogl::backend::GLES_HEAP_DATA);
        with_platform(|p| {
            let bytes = u64::from(SMALL * SMALL * 4);
            let at = p.bump.entry(heap).or_insert(0);
            let page = at.next_multiple_of(4096);
            *at = page + 4096;
            p.free.clear();
            p.free.extend((0..4096 / bytes).map(|k| (heap, heap + 0x1000 + page + k * bytes, bytes as usize)));
            /* the last one goes first */
            if at_start {
                p.free.reverse();
            }
        });
        (self.pbuffer(), self.pbuffer())
    }

    /// A 4x pbuffer of the case's size.
    fn pbuffer(&self) -> EGLSurface {
        let side = with_platform(|p| p.side) as EGLint;
        let list = [EGL_WIDTH, side, EGL_HEIGHT, side, EGL_NONE];
        // SAFETY: the attribute list ends with EGL_NONE.
        unsafe {
            let pb = eglCreatePbufferSurface(self.dpy, self.cfg, list.as_ptr());
            assert!(!pb.is_null(), "a 4x pbuffer: 0x{:x}", eglGetError());
            pb
        }
    }

    fn current(&self, pb: EGLSurface) {
        // SAFETY: a surface and a context of this display.
        unsafe {
            assert_eq!(eglMakeCurrent(self.dpy, pb, pb, self.ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());
        }
    }

    fn release_current(&self) {
        let none = core::ptr::null_mut();
        // SAFETY: a live display.
        unsafe { assert_eq!(eglMakeCurrent(self.dpy, none, none, none), 1) };
    }

    fn destroy(&self, pb: EGLSurface) {
        // SAFETY: a surface of this display.
        unsafe { assert_eq!(eglDestroySurface(self.dpy, pb), 1, "eglDestroySurface: 0x{:x}", eglGetError()) };
    }

    fn down(self) {
        // SAFETY: the caller holds `LOCK`.
        unsafe {
            eglTerminate(self.dpy);
            gc_debug_set_msaa(0);
            gc_shutdown();
        }
    }
}

/// The state every draw of a case uses, with the context current.
fn draw_state() {
    let side = with_platform(|p| p.side) as GLsizei;
    // SAFETY: plain GL calls; the vertices are a static.
    unsafe {
        glUseProgram(program());
        glViewport(0, 0, side, side);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRIANGLE.as_ptr().cast());
    }
}

/// Record a whole clear to the grey `v`.
fn clear(v: f32) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(v, v, v, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
}

/// Record [`TRIANGLE`].
fn triangle() {
    // SAFETY: a plain GL call; `draw_state` set the vertices.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
}

/// The pixels `(at, at)` are half covered by white over black.
fn assert_diagonal(at: &[i32]) {
    for &at in at {
        let got = pixel(at, at);
        assert!(
            got.iter().all(|v| v.abs_diff(0x80) <= 2),
            "({at}, {at}) is half covered: {got:02x?}, want 80 (c0: the resolved colour was reloaded)"
        );
    }
}

#[test]
fn a_4x_pbuffer_keeps_its_samples_between_two_kicks() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let egl = Egl::up(SIZE);
    let pb = egl.pbuffer();
    egl.current(pb);
    let refused = gc_refused_draws();
    draw_state();

    let first = kick(&[black, white_half], || {
        clear(0.0);
        triangle();
    });
    assert_eq!(first.len(), 2, "kick 1: the clear and the triangle");
    let second = kick(&[white_half], triangle);
    assert_eq!(gc_refused_draws(), refused, "nothing refused");

    /* the picture first: it says what a wrong kick 2 did */
    assert_diagonal(&[0, 16, 20, SIZE as i32 - 1]);
    assert_eq!(pixel(20, 10), [0xff; 3], "inside");
    assert_eq!(pixel(10, 20), [0; 3], "outside");
    assert_eq!(second, [first[0]], "kick 2: the triangle alone, into kick 1's samples");
    assert_eq!(first[1], first[0], "kick 1: both into the same samples");
    assert_eq!(msaa_fbo::slots(), 0, "the samples are the surface's own: the store keeps none");

    egl.release_current();
    assert!(with_platform(|p| p.allocs.contains_key(&first[0])), "a surface that is not current keeps its samples");
    egl.destroy(pb);
    assert!(with_platform(|p| !p.allocs.contains_key(&first[0])), "the samples go with the surface");
    assert_eq!(msaa_fbo::slots(), 0);
    egl.down();
}

/// Two live pbuffers of one size and format in one 4 KiB page had one key in
/// the sample store (`0x8000_0000 | page`). Each has its own image of samples:
/// a draw into one does not begin from the samples of the other, which would
/// show one surface's pixels in the other, and nothing is loaded back.
#[test]
fn two_pbuffers_in_one_page_do_not_share_samples() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let egl = Egl::up(SMALL);
    let (a, b) = egl.two_in_a_page(false);

    egl.current(b);
    let refused = gc_refused_draws();
    draw_state();
    kick(&[black], || clear(0.0));
    egl.current(a);
    kick(&[white], || clear(1.0));
    let at = with_platform(|p| p.resolved[p.resolved.len() - 2..].to_vec());
    assert_ne!(at[0], at[1], "two pbuffers");
    assert_eq!(at[0] >> 12, at[1] >> 12, "in one page: {at:x?}");

    /* `a`'s samples, all white, are the newest of the page */
    egl.current(b);
    let draws = kick(&[white_half], triangle);
    assert_eq!(pixel(4, 12), [0; 3], "outside the triangle: b's own black, not a's white");
    assert_eq!(pixel(12, 4), [0xff; 3], "inside");
    assert_diagonal(&[0, 7, SMALL as i32 - 1]);
    assert_eq!(draws.len(), 1, "the triangle alone, into b's own samples: nothing is loaded back");
    egl.current(a);
    for (x, y) in [(4, 12), (12, 4), (7, 7)] {
        assert_eq!(pixel(x, y), [0xff; 3], "a is still white at ({x}, {y})");
    }
    assert_eq!(gc_refused_draws(), refused, "nothing refused");

    egl.release_current();
    egl.destroy(a);
    egl.destroy(b);
    assert_eq!(msaa_fbo::slots(), 0, "no slot outlives the surfaces");
    egl.down();
}

/// eglDestroySurface of `a`, in the page of the current `b`, while a frame is
/// open on `b`. At the page's start `a`'s id (`context::ds_window_id`) was the
/// key of `b`'s slot in the sample store, and the destroy had to submit the
/// frame before the slot went. `b`'s samples are its own now: wherever `a`
/// lies, the frame stays open and `b` gets all of it.
#[test]
fn destroying_a_page_neighbour_keeps_what_the_open_frame_drew() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for at_start in [true, false] {
        destroy_a_page_neighbour(at_start);
    }
}

fn destroy_a_page_neighbour(at_start: bool) {
    let egl = Egl::up(SMALL);
    let (a, b) = egl.two_in_a_page(at_start);
    egl.current(a);
    let refused = gc_refused_draws();
    draw_state();
    kick(&[black], || clear(0.0));
    egl.current(b);

    let kicks = with_platform(|p| {
        p.layers = [white as Layer, white_half].into_iter().collect();
        p.kicks.len()
    });
    clear(1.0);
    triangle();
    assert_eq!(with_platform(|p| p.kicks.len()), kicks, "b's frame is open");
    egl.destroy(a);
    /* a frame left open takes the next triangle's layer too */
    let open = with_platform(|p| p.kicks.len()) == kicks;
    with_platform(|p| p.layers.push_back(white_half));
    triangle();
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    for (x, y) in [(4, 12), (0, 15), (12, 4), (7, 7)] {
        assert_eq!(pixel(x, y), [0xff; 3], "b keeps its white at ({x}, {y})");
    }
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        /* a's kick, then b's one */
        let at = &p.resolved[p.resolved.len() - 2..];
        assert_ne!(at[0], at[1], "two pbuffers");
        assert_eq!(at[0] >> 12, at[1] >> 12, "in one page: {at:x?}");
        assert_eq!(at[0] & 4095 == 0, at_start, "a's place: {at:x?}");
    });
    assert!(open, "the destroy of a leaves b's frame open (at the page's start: {at_start})");
    assert_eq!(gc_refused_draws(), refused, "nothing refused");

    egl.release_current();
    egl.destroy(b);
    assert_eq!(msaa_fbo::slots(), 0, "no slot outlives the surfaces");
    egl.down();
}
