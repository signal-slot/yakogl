// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A pending glClear lands on the default surface it was issued for when
//! `gl_context_bind_surface` lends the context another one (issue #24, plan
//! #583 item bind-surface-clear; the contract is in src/gl_context.h). The
//! clear is recorded, not carried out, until a draw or a flush: the C entry
//! carries it out on the surface before it, as eglMakeCurrent and
//! eglSwapBuffers do for EGL's surfaces.
//!
//! Runs on the Vivante back end over a stand-in OSAL that carries out the
//! resolve engine's fills on host memory, so each surface's colour and depth
//! and stencil are read back as words.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_bind_surface_clear
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::GLES_SURF_RGBA8888;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::framebuffer::{glBindFramebuffer, glFramebufferRenderbuffer, glGenFramebuffers};
use yakogl::gl::framebuffer::{glBindRenderbuffer, glGenRenderbuffers, glRenderbufferStorage};
use yakogl::gl::state::{glClear, glClearColor, glClearDepthf, glClearStencil, glFinish, glGetError};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the resolve engine's fills ------------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
    /// Given back: kept so that its words can still be read, and so that a
    /// fill recorded for it but not yet submitted is seen (the OSAL holds
    /// such a block until its kick is done, src/osal/gc_frees.h).
    freed: bool,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// Resolve-engine fills carried out.
    fills: usize,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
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
        p.allocs.insert(gpu, Alloc { mem, size, freed: false });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| match p.allocs.get_mut(&m.gpu) {
        Some(a) if !a.freed => a.freed = true,
        _ if !m.impl_.is_null() => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
        _ => {}
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// Every register write of `words`, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(&v) = words.get(i + 1 + k) {
                        out.push((base + 4 * k as u32, v));
                    }
                }
                i += 1 + count;
                /* a LOAD_STATE of an even count is padded to 64 bits */
                if count.is_multiple_of(2) {
                    i += 1;
                }
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

/// Carry out the resolve engine's fills of one stream on host memory: a
/// linear or TILED destination (4x4 tiles, RS_DEST_STRIDE a row of tiles),
/// 32 bits a pixel (A8R8G8B8 / X8R8G8B8), every byte of the word
/// (CLEAR_CONTROL BITS 0xffff). Anything else the stream asks of the
/// resolve engine is a fault: the test's sequence needs no more.
fn run_fills(p: &mut Platform, words: &[u32]) {
    let mut regs: BTreeMap<u32, u32> = BTreeMap::new();
    for (r, v) in writes(words) {
        regs.insert(r, v);
        if r != GC_RS_KICKER {
            continue;
        }
        let get = |r: u32| regs.get(&r).copied().unwrap_or(0);
        let clear = get(GC_RS_CLEAR_CONTROL);
        if clear & GC_RS_CLEAR_CONTROL_MODE_ENABLED1 == 0 {
            p.faults.push(format!("a resolve-engine copy (config 0x{:x}), not a fill", get(GC_RS_CONFIG)));
            continue;
        }
        let config = get(GC_RS_CONFIG);
        let stride = get(GC_RS_DEST_STRIDE);
        let fmt = (config >> 8) & 0x1f;
        let tiled = config & GC_RS_DEST_TILED != 0;
        if stride & (GC_RS_DEST_STRIDE_TILING | GC_RS_DEST_STRIDE_SUPER_TILED_NEW) != 0
            || !(fmt == GC_RS_FORMAT_A8R8G8B8 || fmt == GC_RS_FORMAT_X8R8G8B8)
            || clear & 0xffff != 0xffff
        {
            p.faults.push(format!(
                "a fill this stand-in does not carry out: config 0x{config:x} stride 0x{stride:x} clear 0x{clear:x}"
            ));
            continue;
        }
        let window = get(GC_RS_WINDOW_SIZE);
        let (w, h) = (window & 0xffff, window >> 16);
        let dest = get(rs_pipe_dest_addr(0)) as u64;
        let value = get(rs_fill_value(0));
        let Some((&base, a)) = p.allocs.range_mut(..=dest).next_back() else {
            p.faults.push(format!("a fill of 0x{dest:x}, which is no allocation"));
            continue;
        };
        let at = |x: usize, y: usize| {
            if tiled {
                y / 4 * stride as usize + x / 4 * 64 + (y % 4 * 4 + x % 4) * 4
            } else {
                y * stride as usize + x * 4
            }
        };
        let bytes = at((w as usize).saturating_sub(1), (h as usize).saturating_sub(1)) + 4;
        let off = (dest - base) as usize;
        if off + bytes > a.size {
            p.faults.push(format!("a fill of {bytes} bytes at 0x{dest:x}, past its allocation"));
            continue;
        }
        // SAFETY: the allocation holds `size` bytes, checked above.
        let mem = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for y in 0..h as usize {
            for x in 0..w as usize {
                let at = off + at(x, y);
                mem[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        p.fills += 1;
    }
}

/// The stream's resolve-engine fills are carried out, its fence raised;
/// every kick completes at once.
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
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        run_fills(p, &words);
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

/* ---- the surfaces ------------------------------------------------------------ */

/// A multiple of the resolve engine's window, and of a super-tile.
const W: u32 = 64;
const H: u32 = 64;
/// Another size: a surface of it gets depth and stencil storage of its own.
const BIG_H: u32 = 128;

const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;
const COLOR: GLbitfield = GL_COLOR_BUFFER_BIT;
/// D24S8 words: depth 1.0 or 0.0 in bits 31..8, the stencil below.
const FAR_5: u32 = 0xffff_ff05;
const NEAR_9: u32 = 0x0000_0009;

/// The `bytes` of the allocation at `gpu` as words, which may be freed.
fn words(gpu: u64, bytes: usize) -> Vec<u32> {
    with_platform(|p| {
        let a = &p.allocs[&gpu];
        assert!(a.size >= bytes);
        a.mem.iter().flat_map(|&v| [v as u32, (v >> 32) as u32]).take(bytes / 4).collect()
    })
}

/// Every word of `gpu`'s first `w` x `h` pixels is `want`.
#[track_caller]
fn holds(gpu: u64, h: u32, want: u32, what: &str) {
    let got = words(gpu, (W * h * 4) as usize);
    let other = got.iter().find(|&&v| v != want);
    assert!(other.is_none(), "{what}: {:08x}, want {want:08x} everywhere", other.unwrap());
}

/// A colour surface of the caller's, zeroed.
fn lend(h: u32) -> OsalGpuMem {
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: the stand-in's own entry.
    unsafe { assert_eq!(p_gpu_alloc(0x1000_0000, (W * h * 4) as usize, 0, &mut m), 0) };
    m
}

fn bind(m: &OsalGpuMem, h: u32) -> i32 {
    let mut m = *m;
    // SAFETY: the descriptor is read during the call.
    unsafe { context::gl_context_bind_surface(&mut m, W, h, GLES_SURF_RGBA8888, 1) }
}

/// A context on lent surface `m`, current.
fn create(m: &OsalGpuMem) -> *mut GlContext {
    let mut m = *m;
    // SAFETY: as above.
    let c = unsafe { context::gl_context_create_for_surface(&mut m, W, H, GLES_SURF_RGBA8888, 1, context::GROUP_NONE) };
    assert!(!c.is_null(), "a context");
    c
}

/// The live depth and stencil storage of the current context's surface: the
/// newest live allocation of the data pool after `before`.
fn made_since(before: &[u64]) -> u64 {
    let made: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
    assert_eq!(made.len(), 1, "one allocation, the depth and stencil: {made:x?}");
    made[0]
}

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.iter().filter(|(_, a)| !a.freed).map(|(&g, _)| g).collect())
}

/// Surface A of `W` x `H` lent at a context's creation: (colour, depth).
fn surface_a() -> (OsalGpuMem, u64) {
    let a = lend(H);
    let before = live();
    create(&a);
    (a, made_since(&before))
}

fn clear(mask: GLbitfield, rgb: [f32; 3], depth: f32, stencil: GLint) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgb[0], rgb[1], rgb[2], 1.0);
        glClearDepthf(depth);
        glClearStencil(stencil);
        glClear(mask);
    }
}

fn finish() {
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

const R: [f32; 3] = [1.0, 0.0, 0.0];
const G: [f32; 3] = [0.0, 1.0, 0.0];

/// Run `case` on the Vivante back end over the stand-in OSAL and no context;
/// the ones it makes go with it.
fn on_gc7000(case: impl FnOnce()) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        /* the addresses go on: a static may still name an old one */
        *p = Platform { bump: core::mem::take(&mut p.bump), ..Platform::default() };
    });
    // SAFETY: SERIAL is held; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the contexts of this test only; the back end made above.
    unsafe {
        while let Some(c) = context::current() {
            context::gl_context_destroy(c);
        }
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the stand-in: {faults:?}");
}

/* ---- the cases ----------------------------------------------------------------- */

#[test]
fn a_colour_clear_stays_on_its_surface_when_the_next_one_is_cleared() {
    on_gc7000(|| {
        let (a, _) = surface_a();
        let b = lend(H);
        clear(COLOR, R, 1.0, 0);
        assert_eq!(bind(&b, H), 0);
        clear(COLOR, G, 1.0, 0);
        finish();
        holds(a.gpu, H, RED, "surface A");
        holds(b.gpu, H, GREEN, "surface B");
    });
}

#[test]
fn a_colour_clear_stays_on_its_surface_when_nothing_clears_the_next_one() {
    on_gc7000(|| {
        let (a, _) = surface_a();
        let b = lend(H);
        clear(COLOR, R, 1.0, 0);
        assert_eq!(bind(&b, H), 0);
        /* carried out by the bind: the caller may free A now */
        holds(a.gpu, H, RED, "surface A, before any flush");
        finish();
        holds(b.gpu, H, 0, "surface B");
    });
}

/// B of another size: new depth and stencil, and A's go after the clear.
#[test]
fn a_depth_and_stencil_clear_stays_on_its_surface() {
    on_gc7000(|| {
        let (_, depth_a) = surface_a();
        let b = lend(BIG_H);
        clear(DEPTH | STENCIL, R, 1.0, 5);
        let before = live();
        assert_eq!(bind(&b, BIG_H), 0);
        let after = live();
        assert!(!after.contains(&depth_a), "A's storage is freed");
        let depth_b = made_since(&before);
        finish();
        holds(depth_a, H, FAR_5, "A's depth and stencil");
        holds(depth_b, BIG_H, 0, "B's, as allocated");
    });
}

#[test]
fn the_next_surface_s_depth_and_stencil_clear_is_its_own() {
    on_gc7000(|| {
        let (a, depth_a) = surface_a();
        let b = lend(BIG_H);
        clear(COLOR | DEPTH | STENCIL, R, 1.0, 5);
        let before = live();
        assert_eq!(bind(&b, BIG_H), 0);
        let depth_b = made_since(&before);
        clear(DEPTH | STENCIL, G, 0.0, 9);
        finish();
        holds(a.gpu, H, RED, "surface A");
        holds(depth_a, H, FAR_5, "A's depth and stencil");
        holds(b.gpu, BIG_H, 0, "surface B's colour");
        holds(depth_b, BIG_H, NEAR_9, "B's depth and stencil");
    });
}

/// A surface of the same size keeps the depth and stencil: a clear pending
/// at the bind is in them.
#[test]
fn a_depth_clear_is_in_the_storage_a_same_sized_surface_keeps() {
    on_gc7000(|| {
        let (a, depth) = surface_a();
        let b = lend(H);
        clear(COLOR | DEPTH | STENCIL, R, 1.0, 5);
        let before = live();
        assert_eq!(bind(&b, H), 0);
        assert_eq!(live(), before, "the storage stays");
        finish();
        holds(a.gpu, H, RED, "surface A");
        holds(b.gpu, H, 0, "surface B");
        holds(depth, H, FAR_5, "the depth and stencil");
    });
}

#[test]
fn the_same_surface_bound_again_keeps_its_clear() {
    on_gc7000(|| {
        let (a, depth) = surface_a();
        clear(COLOR | DEPTH | STENCIL, R, 1.0, 5);
        assert_eq!(bind(&a, H), 0);
        finish();
        holds(a.gpu, H, RED, "surface A");
        holds(depth, H, FAR_5, "the depth and stencil");
    });
}

/// A full clear of the window parked while a framebuffer object is bound is
/// pending as well.
#[test]
fn a_clear_parked_under_a_framebuffer_object_stays_on_its_surface() {
    on_gc7000(|| {
        let (a, _) = surface_a();
        let b = lend(H);
        /* the object is made first: attaching to it would carry the
         * parked clear out */
        let (mut fb, mut rb) = (0, 0);
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 16, 16);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        clear(COLOR, R, 1.0, 0);
        // SAFETY: plain GL calls.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
        holds(a.gpu, H, 0, "the clear is parked, not carried out");
        assert_eq!(bind(&b, H), 0);
        // SAFETY: as above.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
        finish();
        holds(a.gpu, H, RED, "surface A");
        holds(b.gpu, H, 0, "surface B");
    });
}

/// The surface `gl_context_create` owns is freed by the bind: its clear is
/// submitted first.
#[test]
fn an_owned_surface_s_clear_is_done_before_it_is_freed() {
    on_gc7000(|| {
        // SAFETY: a plain call.
        assert!(!unsafe { context::gl_context_create(W, H) }.is_null());
        let own = context::current().expect("a current context").default_surface.gpu;
        let b = lend(H);
        clear(COLOR, R, 1.0, 0);
        assert_eq!(bind(&b, H), 0);
        assert!(!live().contains(&own), "the owned surface is freed");
        finish();
        holds(own, H, RED, "the owned surface, filled before it was freed");
        holds(b.gpu, H, 0, "surface B");
    });
}

/// A context with no default surface: its glClear has no surface, so the
/// first bind drops it as a glFinish would, and the surface is untouched.
#[test]
fn a_clear_with_no_surface_does_not_reach_the_first_one() {
    on_gc7000(|| {
        // SAFETY: a plain call; no size, so no surface.
        assert!(!unsafe { context::gl_context_create(0, 0) }.is_null());
        clear(COLOR, R, 1.0, 0);
        let b = lend(H);
        assert_eq!(bind(&b, H), 0);
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glGetError() }, GL_INVALID_FRAMEBUFFER_OPERATION);
        finish();
        holds(b.gpu, H, 0, "surface B");
    });
}

/// A refused bind leaves the clear pending, on the surface that stays bound.
#[test]
fn a_refused_bind_leaves_the_clear_where_it_was() {
    on_gc7000(|| {
        let (a, _) = surface_a();
        let small = lend(1);
        clear(COLOR, R, 1.0, 0);
        assert!(bind(&small, H) < 0);
        finish();
        holds(a.gpu, H, RED, "surface A");
    });
}
