// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Many draws in one frame with no flush: the frame that fills its room is
//! submitted and the draws go on in a second frame, with no draw and no
//! frame lost (issue #25327).
//!
//! The draw is dEQP-GLES2.functional.flush_finish's (es2fFlushFinishTests
//! .cpp `setupRenderState` and `render`): a clear, then `n` calls of
//! `glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_BYTE, indices)` of a quad
//! from a client-side `vec2` array, blending GL_ONE + GL_ONE, into a
//! 128x128 target. Its calibration doubles `n` from 1 until a frame takes a
//! second; on the Verdin iMX95 the round of 2048 draws filled the frame's
//! `desc` arena at its 1489th draw, and the frame could then not be ended:
//! its end (the framebuffer descriptor and the fragment job's blocks) had
//! no room left, so the frame and every draw in it were lost
//! (tools/cts/log/2026-12-06-imx95-gles2-S1a-25eb7f04-snir, row T6S1R07).
//!
//! The test runs the real Mali back end over a mock of its OSAL that counts
//! submits, draws one round of [`DRAWS`] (more than one frame holds), reads
//! a pixel, and asserts: no GL error, no draw refused, no GPU work lost,
//! and more than one kick. The fragment shader is a plain varying (the
//! dEQP's `sin` loop is a compiler matter, not the frame's room); the
//! draw's descriptors do not depend on the shader's code.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_frame_room
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use yakogl::backend;
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/// The draws of one round: dEQP's round after 1024, the first that did not
/// fit one frame on the board.
const DRAWS: usize = 4096;

/// dEQP's viewport (MAX_VIEWPORT_SIZE).
const SIZE: i32 = 128;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

/// Buffers made so far: each one's GPU VA is its number times 16 MiB, far
/// from any CPU address. Nothing is given back (a few MiB for the run).
static ALLOCS: AtomicU64 = AtomicU64::new(0);
/// Kicks submitted, each its fence.
static FENCES: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
    assert!(size <= 16 << 20);
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    *out = OsalGpuMem { cpu, gpu: 0x40_0000_0000 + n * (16 << 20), phys: 0, size, impl_: n as *mut c_void };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    match what {
        OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => *out.cast::<OsalMaliGpu>() = GPU,
        OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => *out.cast::<OsalMaliHeap>() = HEAP,
        _ => return -ENOTSUP,
    }
    0
}

/// The OSAL's log hook: the library only calls it as `log("%s", line)`, so a
/// two-pointer function takes its place (the same calling convention for
/// these arguments).
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    eprintln!("osal log: {}", core::ffi::CStr::from_ptr(line).to_string_lossy());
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
    // SAFETY: see `m_log`.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

fn compile(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile of {ty:#x}");
        s
    }
}

/// dEQP's vertex shader.
const VS: &str = "attribute highp vec4 a_position;\nvarying highp vec4 v_coord;\n\
                  void main (void)\n{\n    gl_Position = a_position;\n    v_coord = a_position;\n}\n";
/// dEQP's varying, written as it is.
const FS: &str = "varying mediump vec4 v_coord;\nvoid main (void)\n{\n    gl_FragColor = v_coord;\n}\n";

static POSITIONS: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
static INDICES: [u8; 6] = [0, 1, 2, 2, 1, 3];

#[test]
fn a_frame_that_fills_its_room_goes_on_in_the_next_and_loses_nothing() {
    backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
    // SAFETY: static tables and one context; this is the only test of the
    // file. The client arrays are static and outlive every draw.
    unsafe {
        osal_set_ops(&OSAL);
        backend::g_backend = &yakogl::mali::backend::yakogl_backend_mali;
        assert_eq!(yakogl::mali::backend::mali_init(), 0);
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert!(!yakogl::gl::context::gl_context_create(SIZE as u32, SIZE as u32).is_null());
        let (mut fb, mut rb) = (0, 0);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);

        let p = glCreateProgram();
        glAttachShader(p, compile(GL_VERTEX_SHADER, VS));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link");
        let pos = glGetAttribLocation(p, c"a_position".as_ptr());
        assert!(pos >= 0);
        glViewport(0, 0, SIZE, SIZE);
        glUseProgram(p);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(pos as GLuint);
        glVertexAttribPointer(pos as GLuint, 2, GL_FLOAT, 0, 0, POSITIONS.as_ptr().cast());
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
        glBlendEquation(GL_FUNC_ADD);
        assert_eq!(glGetError(), GL_NO_ERROR, "render state");

        let (kicks, lost, refused) =
            (FENCES.load(Ordering::Relaxed), backend::gpu_work_lost(), backend::draws_refused());
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        for k in 0..DRAWS {
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_BYTE, INDICES.as_ptr().cast());
            assert_eq!(glGetError(), GL_NO_ERROR, "draw {k} of {DRAWS}");
        }
        let mut px = [0u8; 4];
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        assert_eq!(glGetError(), GL_NO_ERROR, "read");
        assert_eq!(backend::gpu_work_lost(), lost, "a frame was lost");
        assert_eq!(backend::draws_refused(), refused, "a draw was refused");
        let kicks = FENCES.load(Ordering::Relaxed) - kicks;
        eprintln!("{DRAWS} draws in {kicks} kicks");
        assert!(kicks >= 2, "{DRAWS} draws fit one frame ({kicks} kicks): the test no longer fills it");
    }
}
