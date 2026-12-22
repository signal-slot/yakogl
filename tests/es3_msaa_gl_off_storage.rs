// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! With the multisample capability off (`max_samples` 0, GL_MAX_SAMPLES 1),
//! glRenderbufferStorageMultisample with more samples than GL_MAX_SAMPLES is
//! GL_INVALID_OPERATION and leaves the renderbuffer as it was; a negative
//! count is GL_INVALID_VALUE; 0 and 1 samples are plain 1x storage
//! (docs/notes/es3-msaa-renderbuffers.md section 4). The stand-in back end
//! says 0 whatever features the library is built with.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_off_storage
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_gl_off_storage
//! ```

//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed by one draw.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `GlesDraw::samples`.
    samples: u8,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    SEEN.lock().unwrap().push(Seen { draws: d.index_count != 0, samples: d.samples });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-msaa-gl-off-storage".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context of the file, on the stand-in with `max_samples` 0.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: the tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn geti(pname: GLenum) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// glGetInternalformativ(GL_RENDERBUFFER, format, pname) with room for `n`
/// values: the values written (-777 marks one not written) and the error.
fn internalformat(format: GLenum, pname: GLenum, n: usize) -> (Vec<GLint>, GLenum) {
    let mut v = vec![-777; n];
    // SAFETY: room for `n` GLints.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, n as GLsizei, v.as_mut_ptr()) };
    (v, err())
}

/* ---- framebuffers, the program, the draw ------------------------------- */

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// `glRenderbufferStorageMultisample(.., samples, format, w, h)` on a fresh
/// renderbuffer: its error and the renderbuffer (left bound).
fn storage_sized(samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
    }
    (err(), rb)
}

fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    storage_sized(samples, format, 8, 8)
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// GL_SAMPLE_BUFFERS and GL_SAMPLES of the bound framebuffer.
fn sample_state() -> (GLint, GLint) {
    (geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES))
}

/// GL_RENDERBUFFER_SAMPLES of `rb`.
fn rb_samples(rb: GLuint) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: plain GL calls; one GLint out.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// One renderbuffer parameter of `rb`.
fn rb_param(rb: GLuint, pname: GLenum) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: plain GL calls; one GLint out.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

fn dims(rb: GLuint) -> (GLint, GLint, GLint) {
    (rb_param(rb, GL_RENDERBUFFER_WIDTH), rb_param(rb, GL_RENDERBUFFER_HEIGHT), rb_param(rb, GL_RENDERBUFFER_SAMPLES))
}

/// Samples 2 and 4 (and 8) are GL_INVALID_OPERATION.
#[test]
fn more_than_one_sample_is_refused() {
    let _g = context();
    for f in [GL_RGBA8, GL_DEPTH24_STENCIL8] {
        for n in [2, 4, 8] {
            assert_eq!(storage(n, f).0, GL_INVALID_OPERATION, "{f:#x} with {n}");
        }
    }
}

/// A refusal leaves samples, width and height as they were, whether the
/// renderbuffer had no storage, 1x storage or an earlier size.
#[test]
fn refusal_keeps_the_old_storage() {
    let _g = context();
    let (e, rb) = storage_sized(1, GL_RGBA8, 8, 8);
    assert_eq!(e, GL_NO_ERROR);
    assert_eq!(dims(rb), (8, 8, 1));
    for n in [2, 4] {
        // SAFETY: plain GL call on the bound renderbuffer.
        unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, n, GL_RGBA8, 16, 12) };
        assert_eq!(err(), GL_INVALID_OPERATION, "{n}");
        assert_eq!(dims(rb), (8, 8, 1), "after {n}");
    }
    // Never given storage: still 0 samples, size 0.
    let (e, fresh) = storage(4, GL_RGBA8);
    assert_eq!(e, GL_INVALID_OPERATION);
    assert_eq!(dims(fresh), (0, 0, 0));
}

/// 0 and 1 samples succeed. GL_RENDERBUFFER_SAMPLES reports what was asked
/// (0 for 0, 1 for 1), as the code returns today.
#[test]
fn zero_and_one_sample_succeed() {
    let _g = context();
    for n in [0, 1] {
        let (e, rb) = storage_sized(n, GL_RGBA8, 8, 8);
        assert_eq!(e, GL_NO_ERROR, "{n}");
        assert_eq!(dims(rb), (8, 8, n));
    }
}

/// A negative sample count is GL_INVALID_VALUE (checked before the maximum).
#[test]
fn negative_samples_are_invalid_value() {
    let _g = context();
    let (e, rb) = storage_sized(1, GL_RGBA8, 8, 8);
    assert_eq!(e, GL_NO_ERROR);
    for n in [-1, -4] {
        // SAFETY: plain GL call on the bound renderbuffer.
        unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, n, GL_RGBA8, 4, 4) };
        assert_eq!(err(), GL_INVALID_VALUE, "{n}");
        assert_eq!(dims(rb), (8, 8, 1));
    }
}
