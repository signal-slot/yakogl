// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (Vivante): a 4x pbuffer keeps its samples between two kicks
//! (gl_test case 214, splitkick; issue #24, plan #583 item msaa-surface-key).
//!
//! In a `msaa-fbo` build a 4x pbuffer is drawn through the 4x framebuffer
//! object path: into a scratch of `src/vivante/msaa_fbo.rs`, resolved into the
//! pbuffer at each kick's end. A surface has no GL object, so its slot is keyed
//! on the id EGL names it by, `0x8000_0000 | page`. Keyed on
//! `GlesDraw::target_id`, which is 0 there, no slot was kept: the second kick
//! of a frame began with a reload of the resolved colour into all four samples,
//! and a half covered pixel drawn twice read 0xbf where 0x80 is right (0xc0
//! here: the stand-in rounds to nearest).
//!
//! The case is gl_test 214's: clear, a triangle whose edge half covers the
//! diagonal's pixels, glFinish, the same triangle, glFinish, read back; then
//! eglDestroySurface leaves no slot.
//!
//! The stand-in OSAL executes the 4x part of a submitted stream, as
//! `tests/es3_msaa_gc.rs` does: each application draw into the supertiled
//! scratch paints the coverage the test queued for it, a draw more than that at
//! the start of a kick is the back end's reload (the resolved pixel into its
//! four samples), and the RS averages 2x2 samples into the pbuffer. Which
//! samples the hardware covers is a board fact; two of four is the test's.
//!
//! A file of its own: it counts the 4x draws of a kick process-wide.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs,msaa-fbo --test gc_msaa_surface_split
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "test-knobs",
    feature = "msaa-fbo",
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

/// The pbuffer's width and height: a size the RS resolves in place.
const SIZE: u32 = 32;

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
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    /// The application draws of the next kick.
    layers: VecDeque<Layer>,
    /// The scratch address of every draw into a 4x scratch, in order.
    ms_draws: Vec<u64>,
    /// What the model could not do (a panic may not leave `submit`).
    model_errors: Vec<String>,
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
    let linear = |x: u32, y: u32| dst + u64::from(y * dst_stride + x * 4);

    let reloads = draws.len().checked_sub(p.layers.len()).expect("a 4x draw for each layer");
    assert!(reloads <= 1, "{reloads} 4x draws the application did not make");
    for (i, m) in draws.iter().enumerate() {
        let (addr, pitch) = (u64::from(r(m, pe_pipe_color_addr(0))), r(m, GC_PE_COLOR_STRIDE));
        p.ms_draws.push(addr);
        let layer = if i < reloads { None } else { p.layers.pop_front() };
        for (sx, sy) in (0..2 * SIZE).flat_map(|sy| (0..2 * SIZE).map(move |sx| (sx, sy))) {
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
    assert_eq!(r(rs, GC_RS_WINDOW_SIZE), (2 * SIZE) << 16 | (2 * SIZE), "the resolve covers the pbuffer");
    for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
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

/// [`TRIANGLE`] in white: every sample right of the diagonal's pixels, and
/// two of the four of a pixel on it.
fn white_half(sx: u32, sy: u32) -> Option<u8> {
    let (x, y) = (sx / 2, sy / 2);
    (x > y || (x == y && sx & 1 == 1)).then_some(255)
}

/// Submit what `gl` records as one kick whose application draws are
/// `layers`; the scratch address of every 4x draw in it.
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

#[test]
fn a_4x_pbuffer_keeps_its_samples_between_two_kicks() {
    // SAFETY: the one test of the process; the tables are statics, the
    // attribute lists end with EGL_NONE, and the vertices are a static.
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
        let list = [EGL_WIDTH, SIZE as EGLint, EGL_HEIGHT, SIZE as EGLint, EGL_NONE];
        let pb = eglCreatePbufferSurface(dpy, cfg, list.as_ptr());
        assert!(!pb.is_null(), "a 4x pbuffer: 0x{:x}", eglGetError());
        assert_eq!(eglMakeCurrent(dpy, pb, pb, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());

        let refused = gc_refused_draws();
        glUseProgram(program());
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRIANGLE.as_ptr().cast());
        glClearColor(0.0, 0.0, 0.0, 1.0);

        let first = kick(&[black, white_half], || {
            glClear(GL_COLOR_BUFFER_BIT);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        });
        assert_eq!(first.len(), 2, "kick 1: the clear and the triangle");
        let second = kick(&[white_half], || glDrawArrays(GL_TRIANGLES, 0, 3));
        assert_eq!(gc_refused_draws(), refused, "nothing refused");

        /* the picture first: it says what a wrong kick 2 did */
        for at in [0, 16, 20, SIZE as i32 - 1] {
            let got = pixel(at, at);
            assert!(
                got.iter().all(|v| v.abs_diff(0x80) <= 2),
                "({at}, {at}) is half covered: {got:02x?}, want 80 (c0: the resolved colour was reloaded)"
            );
        }
        assert_eq!(pixel(20, 10), [0xff; 3], "inside");
        assert_eq!(pixel(10, 20), [0; 3], "outside");
        assert_eq!(second, [first[0]], "kick 2: the triangle alone, into kick 1's samples");
        assert_eq!(msaa_fbo::slots(), 1, "the pbuffer's slot");

        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        assert_eq!(msaa_fbo::slots(), 1, "a surface that is not current keeps its samples");
        assert_eq!(eglDestroySurface(dpy, pb), 1, "eglDestroySurface: 0x{:x}", eglGetError());
        assert_eq!(msaa_fbo::slots(), 0, "the slot goes with the surface");
        assert!(with_platform(|p| !p.allocs.contains_key(&first[0])), "its scratch is freed");

        eglTerminate(dpy);
        gc_debug_set_msaa(0);
        gc_shutdown();
    }
}
