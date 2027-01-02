// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! GC7000 (i.MX8MP), issue #24: an occlusion query whose stream was lost, or
//! whose draw was refused before it reached one, answers GL_TRUE. Its counter slots were never written (or not by a kick
//! that finished), so the sum of them, 'none passed', would let an
//! application skip an object that is visible.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that answers `completed` and `wait` as the driver does
//! (tests/gc_reset_loss_seen.rs). Nothing writes the counter slots, so a
//! kick that is not lost counts no samples.
//!
//! Not in a `report-es2` build: occlusion queries are ES 3.0, and that build
//! answers glBeginQuery with GL_INVALID_OPERATION.

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::gpu_work_lost;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::es3::{glBeginQuery, glEndQuery, glGenQueries, glGetQueryObjectuiv};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glClear, glFinish, glFlush, glGetError};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};

/* ---- the stand-in OSAL ------------------------------------------------------------- */

const ECANCELED: i32 = 125;
const ETIMEDOUT: i32 = 110;
/// The back end's `GC_HEAP_COMMAND`.
const HEAP_COMMAND: u64 = 0x6000_0000;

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
    /// Every submit is refused.
    refuse: bool,
    /// Every wait fails and completes nothing.
    refuse_wait: bool,
    /// Every allocation from the command heap is refused.
    refuse_command_alloc: bool,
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
        if p.refuse_command_alloc && heap_base == HEAP_COMMAND {
            return -12;
        }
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

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        if p.refuse {
            return -5;
        }
        p.fence += 1;
        p.fence
    })
}

/// `gc_render_wait`: a running kick completes.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        if p.refuse_wait {
            return -ETIMEDOUT;
        }
        p.done = p.done.max(fence);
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
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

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

/* ---- the cases --------------------------------------------------------------------- */

static POINT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// `case` in a fresh 64x64 context with a plain program in use and two query
/// names.
fn on_gc7000(case: impl FnOnce([GLuint; 2])) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: p.bump, allocs: core::mem::take(&mut p.allocs), ..Platform::default() });
    // SAFETY: SERIAL is held; the table is a static.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut q = [0; 2];
        // SAFETY: plain GL calls; POINT is a static, `q` holds two names.
        unsafe {
            glUseProgram(program(PLAIN_FS));
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POINT.as_ptr() as *const c_void);
            glGenQueries(2, q.as_mut_ptr());
        }
        /* The GL core keeps each handle's last kick across contexts, and a
         * begin waits for it: leave both handles at a kick that is over, so
         * no case's begin submits or waits for one of its own kicks. */
        for &name in &q {
            begin(name);
            end();
        }
        draw();
        finish();
        case(q)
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

fn draw() {
    // SAFETY: plain GL calls on the bound array.
    unsafe {
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is recorded");
    }
}

/// A draw of `n` points that the back end cannot record.
fn refused_draw(n: GLsizei) {
    // SAFETY: plain GL calls on the bound array, which holds `n` points.
    unsafe {
        glDrawArrays(GL_POINTS, 0, n);
        assert_eq!(glGetError(), GL_OUT_OF_MEMORY, "the draw is refused");
    }
}

fn begin(q: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

fn end() {
    // SAFETY: plain GL calls.
    unsafe {
        glEndQuery(GL_ANY_SAMPLES_PASSED);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// One query `q` around one point, recorded and not yet submitted.
fn counted(q: GLuint) {
    begin(q);
    draw();
    end();
}

fn result(q: GLuint) -> GLuint {
    let mut v = 7;
    // SAFETY: plain GL calls; one GLuint.
    unsafe {
        glGetQueryObjectuiv(q, GL_QUERY_RESULT, &mut v);
        assert_eq!(glGetError(), GL_NO_ERROR, "a lost stream has no GL error");
    }
    v
}

fn flush() {
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
}

fn refuse(on: bool) {
    with_platform(|p| p.refuse = on);
}

fn reset() {
    with_platform(Platform::reset);
}

/// The control: a kick that completes and counted nothing.
#[test]
fn a_query_that_counts_no_samples_gives_0() {
    on_gc7000(|[q, _]| {
        counted(q);
        assert_eq!(result(q), 0);
        counted(q);
        flush();
        finish();
        assert_eq!(result(q), 0);
    });
}

#[test]
fn a_submit_refused_at_glflush_gives_1() {
    on_gc7000(|[q, _]| {
        counted(q);
        refuse(true);
        flush();
        refuse(false);
        assert_eq!(result(q), 1);
    });
}

#[test]
fn a_submit_refused_while_the_result_is_asked_for_gives_1() {
    on_gc7000(|[q, _]| {
        counted(q);
        refuse(true);
        assert_eq!(result(q), 1);
        refuse(false);
    });
}

/// Nobody waited for the abandoned kick: its fence reads as complete, and
/// asking for the result is what finds the loss.
#[test]
fn a_reset_before_the_result_is_asked_for_gives_1() {
    on_gc7000(|[q, _]| {
        counted(q);
        flush();
        reset();
        let before = gpu_work_lost();
        assert_eq!(result(q), 1);
        assert_eq!(gpu_work_lost() - before, 1, "the loss is given once: it is counted");
        finish();
        assert_eq!(gpu_work_lost() - before, 1);
    });
}

/// glFinish met the loss first; every query the kick counted keeps it.
#[test]
fn a_reset_that_glfinish_reported_gives_1() {
    on_gc7000(|[a, b]| {
        counted(a);
        counted(b);
        flush();
        reset();
        finish();
        assert_eq!(result(a), 1);
        assert_eq!(result(b), 1);
    });
}

/// The draw that reused the kick's stream slot met the loss, and the slot
/// holds another kick now.
#[test]
fn a_reset_found_when_the_stream_slot_is_reused_gives_1() {
    on_gc7000(|[q, _]| {
        counted(q);
        flush();
        reset();
        for _ in 0..8 {
            draw();
            flush();
        }
        assert_eq!(result(q), 1);
    });
}

/// One of the query's two kicks is lost.
#[test]
fn a_query_over_two_kicks_with_one_refused_gives_1() {
    on_gc7000(|[q, _]| {
        begin(q);
        draw();
        refuse(true);
        flush();
        refuse(false);
        draw();
        end();
        assert_eq!(result(q), 1);
    });
}

/// A loss belongs to the queries that counted in the lost stream, and to one
/// run of each: the name begun again starts clean.
#[test]
fn a_loss_does_not_outlive_its_query() {
    on_gc7000(|[a, b]| {
        counted(a);
        refuse(true);
        flush();
        refuse(false);
        counted(b);
        flush();
        assert_eq!(result(b), 0, "b counted in no lost stream");
        assert_eq!(result(a), 1);
        counted(a);
        assert_eq!(result(a), 0);
        counted(a);
        flush();
        reset();
        assert_eq!(result(a), 1);
        counted(a);
        assert_eq!(result(a), 0);
    });
}

/// The draw needs a stream slot whose kick is still running, and the wait for
/// it fails: the draw enters no stream.
#[test]
fn a_draw_refused_by_a_failed_slot_wait_gives_1() {
    on_gc7000(|[q, _]| {
        /* every stream slot (GC_FRAMES) holds a kick nobody waited for */
        for _ in 0..4 {
            draw();
            flush();
        }
        begin(q);
        with_platform(|p| p.refuse_wait = true);
        refused_draw(1);
        with_platform(|p| p.refuse_wait = false);
        end();
        assert_eq!(result(q), 1);
        counted(q);
        assert_eq!(result(q), 0, "the name begun again starts clean");
    });
}

/// Client arrays larger than a frame's arena take a block of their own, and
/// there is none: the draw does not fit.
#[test]
fn a_draw_that_does_not_fit_gives_1() {
    /* 16 bytes a vertex: past the 1 MiB arena */
    let points = vec![POINT; 70_000];
    on_gc7000(|[q, _]| {
        // SAFETY: `points` outlives the context's draws.
        unsafe { glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, points.as_ptr() as *const c_void) };
        begin(q);
        with_platform(|p| p.refuse_command_alloc = true);
        refused_draw(points.len() as GLsizei);
        with_platform(|p| p.refuse_command_alloc = false);
        end();
        assert_eq!(result(q), 1);
    });
}

/// Nothing to count: no draw, a draw without vertices and a clear. The empty
/// draw also runs while a draw with vertices could not be recorded.
#[test]
fn a_query_without_vertices_gives_0() {
    on_gc7000(|[q, _]| {
        begin(q);
        end();
        assert_eq!(result(q), 0);
        for _ in 0..4 {
            draw();
            flush();
        }
        begin(q);
        with_platform(|p| p.refuse_wait = true);
        // SAFETY: plain GL calls.
        unsafe {
            glDrawArrays(GL_POINTS, 0, 0);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        with_platform(|p| p.refuse_wait = false);
        end();
        assert_eq!(result(q), 0);
        begin(q);
        // SAFETY: a plain GL call.
        unsafe { glClear(GL_COLOR_BUFFER_BIT) };
        end();
        assert_eq!(result(q), 0);
    });
}
