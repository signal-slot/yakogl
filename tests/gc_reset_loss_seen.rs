// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs
//!
//! GC7000 (i.MX8MP), issue #24: a kick that a GPU reset threw away is
//! reported as lost, once, although its fence reads as complete.
//!
//! The driver's recovery marks the fences it abandons as done, since nothing
//! uses their memory any more. Only the wait on such a fence still says
//! -ECANCELED, and says it every time (driver/src/vivante/gc_render.c,
//! `gc_render_recover` and `gc_render_wait`). The back end used to skip the
//! wait for a complete fence, so glFinish, the swap's wait, the kick wait and
//! the reuse of a stream slot took the lost picture for a drawn one.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that answers `completed` and `wait` as those two functions
//! do. A test resets the "GPU" between a kick's submit and its wait, and
//! looks at the count of lost work, at what glReadPixels hands out, at the
//! next stream's GL_VARYING_COMPONENT_USE and at the waits the OSAL saw.

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{finish_previous, gpu_work_lost, kick_id, wait_kick};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::glReadPixels;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glFlush, glGetError};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glGenerateMipmap, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::GcKick;
use yakogl::vivante::mipmap::gc_backend_mip_chains;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL ------------------------------------------------------------- */

const ECANCELED: i32 = 125;

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: u64,
    /// The last fence handed out.
    fence: i64,
    /// `fence_done`: a wait or a reset moves it.
    done: i64,
    /// `fence_lost`: the highest fence a reset abandoned.
    lost: i64,
    /// The next wait for a running kick finds the GPU hung and resets it.
    hang: bool,
    /// Every submit is refused.
    refuse: bool,
    /// The newest stream `submit` was handed.
    stream: Vec<u32>,
    /// The fence and the timeout of every wait.
    waits: Vec<(i64, i64)>,
}

impl Platform {
    /// `gc_render_recover`: every kick handed out is abandoned.
    fn reset(&mut self) {
        self.lost = self.fence;
        self.done = self.fence;
    }
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and the count are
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
        /* one bump over every heap: no two allocations share an address */
        let gpu = heap_base + 0x1000 + p.bump;
        p.bump += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor, cleared here (the OSAL
    // contract). The block itself is leaked: a static of the library that
    // still names it must find memory.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, _len: usize) -> i64 {
    // SAFETY: the back end passes a live GcKick.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if p.refuse {
            return -5;
        }
        let mem = &p.allocs[&k.stream_gpu];
        // SAFETY: the allocation holds the stream's `stream_bytes` bytes.
        p.stream =
            unsafe { core::slice::from_raw_parts(mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        p.fence += 1;
        p.fence
    })
}

/// `gc_render_wait`: a running kick completes, unless the GPU hangs.
unsafe extern "C" fn p_wait(fence: i64, timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits.push((fence, timeout_us));
        if fence > p.done {
            if core::mem::take(&mut p.hang) {
                p.reset();
            } else {
                p.done = fence;
            }
        }
        if fence <= p.lost {
            -ECANCELED
        } else {
            0
        }
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
}

const fn table(completed: Option<unsafe extern "C" fn() -> i64>) -> OsalOps {
    OsalOps {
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
        completed,
        reg_read: None,
        reg_write: None,
        query: None,
        log: None,
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }
}

static OSAL: OsalOps = table(Some(p_completed));
static OSAL_WITHOUT_COMPLETED: OsalOps = table(None);

/* ---- GL plumbing ------------------------------------------------------------------- */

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

fn program(fs: &str) -> GLuint {
    const VS: &str = "attribute vec4 p;\nvoid main() { gl_PointSize = 8.0; gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

const PLAIN_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";

/// The (register, value) of every GL_VARYING_COMPONENT_USE word the stream
/// loads.
fn component_use(words: &[u32]) -> Vec<(u32, u32)> {
    const USES: [u32; 4] = [
        GC_GL_VARYING_COMPONENT_USE0,
        GC_GL_VARYING_COMPONENT_USE1,
        GC_GL_VARYING_COMPONENT_USE2,
        GC_GL_VARYING_COMPONENT_USE3,
    ];
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    let reg = base + 4 * k as u32;
                    if USES.contains(&reg) {
                        out.push((reg, words[i + 1 + k]));
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

const ALL_GENERIC: [(u32, u32); 4] = [
    (GC_GL_VARYING_COMPONENT_USE0, GC_VARYING_COMPONENT_USE_GENERIC),
    (GC_GL_VARYING_COMPONENT_USE1, GC_VARYING_COMPONENT_USE_GENERIC),
    (GC_GL_VARYING_COMPONENT_USE2, GC_VARYING_COMPONENT_USE_GENERIC),
    (GC_GL_VARYING_COMPONENT_USE3, GC_VARYING_COMPONENT_USE_GENERIC),
];

/* ---- the cases --------------------------------------------------------------------- */

static POINT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// `case` in a fresh 64x64 context with a plain program in use, over `osal`.
fn on_gc7000(osal: &'static OsalOps, case: impl FnOnce()) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: p.bump, allocs: core::mem::take(&mut p.allocs), ..Platform::default() });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(osal);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: plain GL calls; POINT is a static.
        unsafe {
            glUseProgram(program(PLAIN_FS));
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POINT.as_ptr() as *const c_void);
        }
        case()
    }));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// One point, then glFlush: one kick, still running.
fn kick() {
    // SAFETY: plain GL calls on the bound array.
    unsafe {
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is recorded");
        glFlush();
    }
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
}

fn reset() {
    with_platform(Platform::reset);
}

/// How many losses `f` adds to the count.
fn losses(f: impl FnOnce()) -> u32 {
    let before = gpu_work_lost();
    f();
    gpu_work_lost().wrapping_sub(before)
}

/// Did glReadPixels write the caller's buffer? It writes all of it or none.
fn read_fills() -> bool {
    const KEPT: u8 = 0xa5;
    let mut px = [KEPT; 4 * 4 * 4];
    // SAFETY: room for 4x4 RGBA8 pixels.
    unsafe {
        glReadPixels(0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        assert_eq!(glGetError(), GL_NO_ERROR, "a lost picture has no GL error");
    }
    let kept = px.iter().filter(|&&b| b == KEPT).count();
    assert!(kept == 0 || kept == px.len(), "half a picture: {px:x?}");
    kept == 0
}

/// Mipmap chains the back end left to the CPU.
fn refused_chains() -> u32 {
    let (mut made, mut refused) = (0, 0);
    // SAFETY: room for both counts.
    unsafe { gc_backend_mip_chains(&mut made, &mut refused) };
    refused
}

/// GL_VARYING_COMPONENT_USE as the newest stream writes it.
fn last_component_use() -> Vec<(u32, u32)> {
    component_use(&with_platform(|p| p.stream.clone()))
}

#[test]
fn a_reset_between_submit_and_wait_is_one_loss() {
    on_gc7000(&OSAL, || {
        kick();
        finish();
        assert!(read_fills(), "nothing is lost yet");
        kick();
        assert_eq!(last_component_use(), [], "the control: GENERIC is what the register holds");

        reset();
        assert_eq!(losses(finish), 1, "glFinish meets the abandoned fence");
        assert!(!read_fills(), "the picture was never drawn, and glReadPixels hands it out");
        assert_eq!(losses(finish), 0, "the loss is reported already");

        kick();
        assert_eq!(last_component_use(), ALL_GENERIC, "the reset left the register unknown");
        assert_eq!(losses(finish), 0);
        assert!(read_fills(), "nothing was lost since");
    });
}

/// Three kicks in flight when the reset comes: one reset, one glFinish, one
/// loss.
#[test]
fn a_reset_that_abandons_several_kicks_is_one_loss_to_glfinish() {
    on_gc7000(&OSAL, || {
        (0..3).for_each(|_| kick());
        reset();
        assert_eq!(losses(finish), 1);
        assert_eq!(losses(finish), 0, "the other two went with it");
    });
}

/// The wait itself finds the GPU hung and resets it. Its error is the
/// report: the fence, complete from then on, is not asked about again.
#[test]
fn a_loss_the_wait_itself_met_is_not_reported_again() {
    on_gc7000(&OSAL, || {
        (0..3).for_each(|_| kick());
        with_platform(|p| p.hang = true);
        assert_eq!(losses(finish), 1);
        assert_eq!(losses(finish), 0);
        kick();
        assert_eq!(last_component_use(), ALL_GENERIC, "the reset left the register unknown");
    });
}

/// The kick wait meets the loss first.
#[test]
fn the_kick_wait_reports_an_abandoned_kick_once() {
    on_gc7000(&OSAL, || {
        let id = kick_id();
        kick();
        reset();
        assert_eq!(losses(|| assert_eq!(wait_kick(id), Some(-ECANCELED))), 1);
        assert_eq!(losses(|| assert_eq!(wait_kick(id), Some(0))), 0);
        assert_eq!(losses(finish), 0);
    });
}

/// The swap's wait for the frame before meets the loss first.
#[test]
fn the_swap_wait_reports_an_abandoned_kick_once() {
    on_gc7000(&OSAL, || {
        kick();
        assert_eq!(losses(|| assert_eq!(finish_previous(), 0)), 0, "nothing before this frame");
        reset();
        assert_eq!(losses(|| assert_eq!(finish_previous(), -ECANCELED)), 1);
        assert_eq!(losses(|| assert_eq!(finish_previous(), 0)), 0);
        assert_eq!(losses(finish), 0);
    });
}

/// Nobody waits: the draw that reuses the kick's stream slot meets the loss.
/// That slot is free, so the draw itself is recorded.
#[test]
fn the_reuse_of_a_stream_slot_reports_an_abandoned_kick_once() {
    on_gc7000(&OSAL, || {
        kick();
        reset();
        /* more kicks than there are slots; `kick` checks for a GL error */
        assert_eq!(losses(|| (0..8).for_each(|_| kick())), 1);
        assert_eq!(losses(finish), 0);
        assert!(!read_fills(), "a picture since the last read was lost");
    });
}

/// glGenerateMipmap's own kick is refused, and the back end waits for every
/// kick before the CPU filters: that wait meets the application's abandoned
/// kick, and no later one is told of it. The loss does not say whose picture it
/// was, level 0's perhaps, so the call is GL_OUT_OF_MEMORY and filters nothing.
#[test]
fn a_refused_mipmap_chain_reports_an_abandoned_kick_once() {
    on_gc7000(&OSAL, || {
        let texels = [0x40u8; 16 * 16 * 4];
        let mut tex = 0;
        // SAFETY: plain GL calls; the texels outlive the upload.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as GLint,
                16,
                16,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                texels.as_ptr().cast(),
            );
        }
        kick();
        reset();
        let refused = refused_chains();
        with_platform(|p| p.refuse = true);
        // SAFETY: a plain GL call.
        assert_eq!(losses(|| unsafe { glGenerateMipmap(GL_TEXTURE_2D) }), 1);
        with_platform(|p| p.refuse = false);
        assert_eq!(refused_chains(), refused + 1, "the scenario: the GPU made no chain");
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glGetError() }, GL_OUT_OF_MEMORY, "no level is made after a loss");
        assert!(!read_fills(), "the picture before the chain was never drawn, and glReadPixels hands it out");
        assert_eq!(losses(finish), 0, "the loss is reported already");
    });
}

/// Kicks that finish, some waited for and some on their own: the OSAL is
/// asked at most once about each, and nothing is lost.
#[test]
fn a_finished_kick_is_asked_about_at_most_once() {
    on_gc7000(&OSAL, || {
        let lost = losses(|| {
            for n in 0..20 {
                let id = kick_id();
                kick();
                if n % 3 == 0 {
                    with_platform(|p| p.done = p.fence);
                }
                assert_eq!(finish_previous(), 0);
                if n % 4 == 0 {
                    assert_eq!(wait_kick(id), Some(0));
                }
                if n % 5 == 0 {
                    finish();
                    finish();
                }
            }
        });
        assert_eq!(lost, 0);
        let mut fences: Vec<i64> = with_platform(|p| p.waits.iter().map(|w| w.0).collect());
        assert!(!fences.is_empty());
        fences.sort_unstable();
        let asked = fences.len();
        fences.dedup();
        assert_eq!(fences.len(), asked, "a fence was asked about twice");
    });
}

/// An OSAL that cannot say what has completed is not asked with a timeout of
/// 0: a kick still running would look hung.
#[test]
fn an_osal_without_completed_is_not_asked() {
    on_gc7000(&OSAL_WITHOUT_COMPLETED, || {
        assert_eq!(losses(|| (0..8).for_each(|_| kick())), 0);
        assert_eq!(losses(finish), 0);
        assert_eq!(with_platform(|p| p.waits.clone()), []);
    });
}

/// A GPU reset asked for between two kicks (a measurement's,
/// `gc_render_reset_when_idle`) loses nothing, but the registers are gone: the
/// kick after it is, word for word, the one a fresh back end sends first.
#[cfg(feature = "test-knobs")]
#[test]
fn the_kick_after_a_requested_reset_sends_the_whole_state() {
    use yakogl::vivante::backend::gc_debug_gpu_was_reset;
    let stream = || with_platform(|p| p.stream.clone());
    on_gc7000(&OSAL, || {
        kick();
        let first = stream();
        /* the other three stream slots, then the first one's again: its
         * addresses are the first kick's */
        (0..3).for_each(|_| kick());
        finish();
        kick();
        assert_ne!(stream(), first, "the control: a later kick leaves a register out");
        assert_eq!(last_component_use(), []);

        (0..3).for_each(|_| kick());
        finish();
        assert_eq!(losses(|| gc_debug_gpu_was_reset()), 0);
        kick();
        assert_eq!(stream(), first, "after the reset nothing is left out");
        assert_eq!(losses(finish), 0);
        assert!(read_fills(), "no kick was lost");
        kick();
        assert_eq!(last_component_use(), [], "known again");
    });
}
