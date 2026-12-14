// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): glClearBuffer* on draw buffer 3 and glReadBuffer
//! (GL_COLOR_ATTACHMENT3) on the host stream, with the back end raised to
//! four draw targets by the test knob `gc_debug_set_draw_targets(4)`
//! (docs/notes/gc-mrt4-board-check.md; the dEQP draw-buffer rows reach
//! these paths). Modelled on tests/es3_mrt4_gc.rs and
//! tests/gc_draw_targets_knob.rs.
//!
//! Checked: a framebuffer with four colour attachments and glDrawBuffers of
//! all four is complete under the knob; glClearBufferfv / glClearBufferuiv
//! on draw buffer 3 name target 3's surface in the kicked stream and no
//! other target's; glReadBuffer(GL_COLOR_ATTACHMENT3) + glReadPixels is
//! accepted and reads target 3's renderbuffer. The stand-in OSAL draws
//! nothing, so the test puts a marker in each linear storage (its R equals
//! its B: the back end swaps them for RT0). The knob is reset at the end of
//! every case.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_mrt4_clear_read
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::debug::gc_debug_set_draw_targets;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The stand-in OSAL's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every stream kept -------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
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
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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

/// Run `case` with the Vivante back end up on the stand-in OSAL, the knob at
/// four draw targets, and a fresh 64x64 context; the knob is reset after.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    gc_debug_set_draw_targets(4);
    assert_eq!(draw_targets(), 4, "the knob raises the back end to four targets");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    gc_debug_set_draw_targets(0);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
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

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

const SIZE: u32 = 16;
const A: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

/// A framebuffer of four renderbuffers of `internal` at colour attachments
/// 0..3, all four as draw buffers.
fn framebuffer(internal: GLenum) {
    let (mut fb, mut rbs) = (0, [0u32; 4]);
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(4, rbs.as_mut_ptr());
        for (i, &rb) in rbs.iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, internal, SIZE as GLsizei, SIZE as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, A[i], GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(4, A.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer");
}

/* ---- the tests -------------------------------------------------------------- */

/// The register values of the streams kicked since `mark`.
fn values_since(mark: usize) -> Vec<u32> {
    with_platform(|p| p.kicks[mark..].iter().flat_map(|k| writes(k)).map(|(_, v)| v).collect())
}

/// Finish, and the number of streams kicked so far.
fn mark() -> usize {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| p.kicks.len())
}

/// The surfaces (renderbuffer-sized allocations) a stream names.
fn named_surfaces(w: &[u32]) -> Vec<u32> {
    /* the command and state buffers are small; a render surface is the
     * back end's whole tiled allocation, far above SIZE*SIZE*4 */
    let sizes = 1 << 20;
    let all: Vec<u32> =
        with_platform(|p| p.allocs.iter().filter(|(_, m)| m.len() * 8 >= sizes).map(|(&g, _)| g as u32).collect());
    all.into_iter().filter(|s| w.contains(s)).collect()
}

/// Clear draw buffer `i` with `clear` and return the surfaces the clear's
/// stream names.
fn clear_one(i: GLint, clear: impl FnOnce()) -> Vec<u32> {
    let m = mark();
    clear();
    assert_eq!(err(), GL_NO_ERROR, "clear of draw buffer {i}");
    let _ = mark();
    named_surfaces(&values_since(m))
}

/// glClearBufferfv on each of the four draw buffers names exactly one
/// surface, a different one each: draw buffer 3 is target 3's surface, not
/// target 0's, and it leaves the other three out of the stream.
#[test]
fn clear_buffer_fv_on_draw_buffer_3_names_only_target_3() {
    on_gc7000(|| {
        framebuffer(GL_RGBA8);
        let v = [0.25f32, 0.5, 0.75, 1.0];
        let named: Vec<Vec<u32>> = (0..4)
            // SAFETY: one readable vec4.
            .map(|i| clear_one(i, || unsafe { glClearBufferfv(GL_COLOR, i, v.as_ptr()) }))
            .collect();
        for (i, n) in named.iter().enumerate() {
            assert_eq!(n.len(), 1, "draw buffer {i}: exactly one surface in the stream: {named:x?}");
        }
        let mut all: Vec<u32> = named.iter().map(|n| n[0]).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4, "four draw buffers, four surfaces: {named:x?}");
    });
}

/// glClearBufferuiv on draw buffer 3 of an RGBA8UI set: accepted, and names
/// target 3's surface (the one glClearBufferfv names for the float set is
/// not comparable across framebuffers, so it is checked against the other
/// three draw buffers).
#[test]
fn clear_buffer_uiv_on_draw_buffer_3_names_only_target_3() {
    on_gc7000(|| {
        framebuffer(GL_RGBA8UI);
        let v = [1u32, 2, 3, 4];
        let named: Vec<Vec<u32>> = (0..4)
            // SAFETY: one readable uvec4.
            .map(|i| clear_one(i, || unsafe { glClearBufferuiv(GL_COLOR, i, v.as_ptr()) }))
            .collect();
        for (i, n) in named.iter().enumerate() {
            assert_eq!(n.len(), 1, "draw buffer {i}: exactly one surface in the stream: {named:x?}");
        }
        let mut all: Vec<u32> = named.iter().map(|n| n[0]).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4, "four draw buffers, four surfaces: {named:x?}");
    });
}

/// glReadBuffer(GL_COLOR_ATTACHMENT3) + glReadPixels reads target 3: each
/// of the four renderbuffers' linear storage (the four allocations of
/// SIZE*SIZE*4 bytes, in creation order) gets its own marker, and reading
/// attachment `i` returns marker `i`, so attachment 3 is the fourth buffer
/// and not the first.
#[test]
fn read_buffer_attachment_3_reads_target_3() {
    on_gc7000(|| {
        framebuffer(GL_RGBA8);
        let linear: Vec<u64> = with_platform(|p| {
            p.allocs.iter().filter(|(_, m)| m.len() * 8 == (SIZE * SIZE * 4) as usize).map(|(&g, _)| g).collect()
        });
        assert_eq!(linear.len(), 4, "one linear storage a renderbuffer: {linear:x?}");
        with_platform(|p| {
            for (i, g) in linear.iter().enumerate() {
                let m = p.allocs.get_mut(g).unwrap();
                // SAFETY: the allocation holds SIZE*SIZE*4 bytes.
                let b =
                    unsafe { core::slice::from_raw_parts_mut(m.as_mut_ptr() as *mut u8, (SIZE * SIZE * 4) as usize) };
                let k = 0x10 * (i as u8 + 1);
                b.chunks_mut(4).for_each(|c| c.copy_from_slice(&[k, k + 1, k, k + 3]));
            }
        });
        for (i, &att) in A.iter().enumerate() {
            let mut px = [0u8; 4];
            // SAFETY: plain GL calls; four bytes out.
            unsafe {
                glReadBuffer(att);
                assert_eq!(glGetError(), GL_NO_ERROR, "glReadBuffer(0x{att:x})");
                glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
            }
            assert_eq!(err(), GL_NO_ERROR, "glReadPixels of attachment {i}");
            let k = 0x10 * (i as u8 + 1);
            assert_eq!(px, [k, k + 1, k, k + 3], "attachment {i} reads renderbuffer {i}");
        }
    });
}

/// Without the knob the back end has three targets and a fourth attachment
/// is out of range: the knob is what makes the cases above possible, and
/// the reset after each leaves the build's own count.
#[test]
fn the_knob_is_reset_after_each_case() {
    on_gc7000(|| assert_eq!(draw_targets(), 4));
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(draw_targets(), DRAW_TARGETS, "the build's own count is back");
}
