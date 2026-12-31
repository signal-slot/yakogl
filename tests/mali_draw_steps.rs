// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali arch 10 (CSF, Valhall) back end reports the time of its steps of
//! a draw (src/core/draw_steps.rs; plan #634 item mali-steps): each back-end
//! step a draw passes through has time, a wait for the GPU inside a draw is
//! counted where the other back ends count theirs, and the passes of a
//! mipmap chain (src/mali/mipmap.rs) are no draw.
//!
//! The REAL Mali back end over a mock OSAL: nothing is executed. Its raw
//! counter (OSAL_QUERY_CYCLES, 1 GHz, so a tick is a nanosecond) moves one
//! tick a read, so every lap has time, and [`WAIT_TICKS`] a wait, so the
//! step a wait is in stands out. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_draw_steps
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend;
use yakogl::draw_steps::{OsalCycles, OsalDrawStats, Step, DRAW_STEPS, STEPS};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::{mali_init, mipmap};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_QUERY_CYCLES, OSAL_QUERY_DRAW_STATS};
use yakogl::util::ENOTSUP;

/// The back end's steps.
const BACK: [Step; 7] = [
    Step::BackRest,
    Step::BackDs,
    Step::BackTextures,
    Step::BackFrame,
    Step::BackUniforms,
    Step::BackVertex,
    Step::BackEmit,
];

/// What a wait adds to the counter: far more than the reads of any draw.
const WAIT_TICKS: u64 = 1 << 30;

static TICKS: AtomicU64 = AtomicU64::new(0);
/// The draws' reports (upload calls' left out).
static REPORTS: Mutex<Vec<[u64; STEPS]>> = Mutex::new(Vec::new());
static ALLOCS: AtomicU64 = AtomicU64::new(0);
/// Fences handed out, and the newest the OSAL says completed.
static FENCES: AtomicI64 = AtomicI64::new(0);
static COMPLETED: AtomicI64 = AtomicI64::new(0);
/// A kick completes only when it is waited for.
static LAG: AtomicBool = AtomicBool::new(false);

const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8).max(1)].into_boxed_slice()).as_mut_ptr();
    let gpu = 0x40_0000_0000 + n * (16 << 20);
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu: cpu.cast(), gpu, phys: 0, size, impl_: gpu as *mut c_void } };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    let fence = FENCES.fetch_add(1, Ordering::Relaxed) + 1;
    if !LAG.load(Ordering::Relaxed) {
        COMPLETED.store(fence, Ordering::Relaxed);
    }
    fence
}
unsafe extern "C" fn m_wait(fence: i64, _timeout_us: i64) -> i32 {
    TICKS.fetch_add(WAIT_TICKS, Ordering::Relaxed);
    COMPLETED.fetch_max(fence, Ordering::Relaxed);
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    COMPLETED.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    // SAFETY: the caller's buffer of `sz` bytes.
    unsafe {
        match what {
            OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => {
                *out.cast::<OsalMaliGpu>() = OsalMaliGpu::T6
            }
            OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => {
                *out.cast::<OsalMaliHeap>() = HEAP
            }
            OSAL_QUERY_CYCLES if sz == core::mem::size_of::<OsalCycles>() => {
                let cycles = TICKS.fetch_add(1, Ordering::Relaxed);
                *out.cast::<OsalCycles>() = OsalCycles { cycles, hz: 1_000_000_000 };
            }
            OSAL_QUERY_DRAW_STATS if sz == core::mem::size_of::<OsalDrawStats>() => {
                let d = *out.cast::<OsalDrawStats>();
                assert_eq!(d.untimed, 0);
                if d.upload == 0 {
                    REPORTS.lock().unwrap().push(d.ns);
                }
            }
            _ => return -ENOTSUP,
        }
    }
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &yakogl::mali::backend::yakogl_backend_mali;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(mali_init(), 0);
            assert!(!yakogl::gl::context::gl_context_create(64, 64).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    LAG.store(false, Ordering::Relaxed);
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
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

/// A program that samples unit 0 and has a uniform, made current.
fn textured_program() {
    let v = shader(
        GL_VERTEX_SHADER,
        "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { gl_Position = p; uv = p.xy * 0.5 + 0.5; }\n",
    );
    let f = shader(
        GL_FRAGMENT_SHADER,
        "precision mediump float;\nuniform sampler2D t;\nuniform vec4 c;\nvarying vec2 uv;\n\
         void main() { gl_FragColor = texture2D(t, uv) * c; }\n",
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

/// A bound `w` x `h` texture of `internal` format holding `data`.
fn texture(internal: GLenum, ty: GLenum, w: u32, h: u32, data: *const c_void) -> GLuint {
    let format = if internal == GL_DEPTH_COMPONENT24 { GL_DEPTH_COMPONENT } else { internal };
    let mut t = 0;
    // SAFETY: room for one name; the callers' `data` holds the image.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w as GLsizei, h as GLsizei, 0, format, ty, data);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "the {w}x{h} texture");
    t
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// The reports that name a back-end step. A draw makes two: the GL core's
/// timer ends before the core calls the back end, whose own reports after it.
fn back_reports() -> Vec<[u64; STEPS]> {
    let back = |r: &&[u64; STEPS]| BACK.iter().any(|&s| r[s as usize] != 0);
    REPORTS.lock().unwrap().iter().filter(back).copied().collect()
}

/// One quad over the bound framebuffer, and the back end's report of it.
fn draw_quad() -> [u64; STEPS] {
    REPORTS.lock().unwrap().clear();
    // SAFETY: `QUAD` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(err(), GL_NO_ERROR, "the draw");
    let r = back_reports();
    assert_eq!(r.len(), 1, "one back-end report a draw");
    r[0]
}

/// The steps of `report` a wait is in.
fn waited(report: &[u64; STEPS]) -> Vec<usize> {
    (0..DRAW_STEPS).filter(|&s| report[s] >= WAIT_TICKS).collect()
}

#[test]
fn a_draw_reports_each_back_end_step_it_passes_through() {
    let _g = context();
    textured_program();
    texture(GL_RGBA, GL_UNSIGNED_BYTE, 4, 4, [0x80u8; 64].as_ptr().cast());
    // SAFETY: plain GL call.
    unsafe { glEnable(GL_DEPTH_TEST) };
    /* the draw that opens the frame, and one into the open frame */
    for which in ["the first draw", "the second draw"] {
        let r = draw_quad();
        for step in BACK {
            assert_ne!(r[step as usize], 0, "{which}: {step:?} in {r:?}");
        }
        assert_eq!(waited(&r), [0usize; 0], "{which} waits for nothing");
    }
}

#[test]
fn the_wait_for_a_frame_slot_is_counted_in_back_frame() {
    let _g = context();
    textured_program();
    texture(GL_RGBA, GL_UNSIGNED_BYTE, 4, 4, [0x80u8; 64].as_ptr().cast());
    LAG.store(true, Ordering::Relaxed);
    /* two frames in flight: the third takes the first's slot again */
    for _ in 0..2 {
        assert_eq!(waited(&draw_quad()), [0usize; 0]);
        // SAFETY: plain GL call.
        unsafe { glFlush() };
    }
    assert_eq!(waited(&draw_quad()), [Step::BackFrame as usize]);
}

#[test]
fn the_wait_before_cpu_written_depth_is_copied_is_counted_in_back_ds() {
    let _g = context();
    textured_program();
    let depth = [0x8000_0000u32; 64];
    let d = texture(GL_DEPTH_COMPONENT24, GL_UNSIGNED_INT, 8, 8, depth.as_ptr().cast());
    let colour = texture(GL_RGBA, GL_UNSIGNED_BYTE, 8, 8, core::ptr::null());
    let sampled = texture(GL_RGBA, GL_UNSIGNED_BYTE, 4, 4, [0x80u8; 64].as_ptr().cast());
    /* a frame of the window in flight */
    LAG.store(true, Ordering::Relaxed);
    draw_quad();
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls on the textures above.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, d, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindTexture(GL_TEXTURE_2D, sampled);
        glEnable(GL_DEPTH_TEST);
    }
    assert_eq!(waited(&draw_quad()), [Step::BackDs as usize]);
}

#[test]
fn a_mipmap_chain_adds_no_draw() {
    let _g = context();
    texture(GL_RGBA, GL_UNSIGNED_BYTE, 16, 16, [0x40u8; 16 * 16 * 4].as_ptr().cast());
    let (made, refused) = mipmap::mip_chains();
    let kicks = FENCES.load(Ordering::Relaxed);
    REPORTS.lock().unwrap().clear();
    // SAFETY: plain GL call on the bound texture.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(err(), GL_NO_ERROR, "glGenerateMipmap");
    assert_eq!(mipmap::mip_chains(), (made + 1, refused), "the GPU drew the chain");
    assert_eq!(FENCES.load(Ordering::Relaxed), kicks + 1);
    assert_eq!(*REPORTS.lock().unwrap(), Vec::<[u64; STEPS]>::new(), "its passes are no draws");
}
