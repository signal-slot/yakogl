// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Reads from a multisample read framebuffer: what the other files do not
//! pin (docs/notes/es3-msaa-renderbuffers.md; ES 3.0 4.3.2, 3.8.5).
//!
//! The stand-in back end is the one of tests/es3_msaa_read_errors.rs with
//! `max_samples` 4 (the capability on); no draw reaches it.
//!
//! Already covered, so not repeated here:
//! - tests/es3_msaa_read_errors.rs: glReadPixels, glCopyTexImage2D,
//!   glCopyTexSubImage2D and glCopyTexSubImage3D (3D and 2D array) from a
//!   complete 4x read framebuffer are GL_INVALID_OPERATION with the client
//!   memory or the texture untouched; the 1x read is fine; split read/draw
//!   bindings; the capability off.
//! - tests/es3_msaa_gl_clear.rs: glReadPixels from a 4x read framebuffer.
//! - tests/es3_msaa_gl_copy.rs: the same four calls work after a resolve blit
//!   into a 1x framebuffer (the resolved colour arrives); the 4x source stays
//!   refused afterwards.
//! - tests/es3_msaa_gl_query.rs: GL_SAMPLES / GL_SAMPLE_BUFFERS on 4x, 1x and
//!   incomplete framebuffers and around binding changes.
//!
//! This file adds: GL_SAMPLE_BUFFERS 1 / GL_SAMPLES 4 / GL_RENDERBUFFER_SAMPLES
//! 4 on the very 4x framebuffer whose read is then refused (and unchanged by
//! the refusal); a bound GL_PIXEL_PACK_BUFFER left unwritten by a refused
//! glReadPixels, and the same call into it accepted from the resolved 1x
//! framebuffer; a refused read leaves no second error behind; the refusal
//! follows the read binding, not the draw binding.
//!
//! Features (the set of the es3_msaa_gl_restore row of tools/check.sh,
//! `$V3D_CONFIG`; with `,msaa-fbo` added it passes too):
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_read_errors
//! ```

//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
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
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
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
    name: c"es3-msaa-gl-read-errors".as_ptr() as *const c_char,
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

/// [`BACKEND`] with the multisample capability on: it keeps 4 samples.
static BACKEND_MS4: YakoglBackend = YakoglBackend { max_samples: 4, ..BACKEND };

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context with the stand-in back end of today: no multisample capability.
#[allow(dead_code)]
fn context() -> MutexGuard<'static, ()> {
    context_on(&BACKEND)
}

/// The context with a stand-in back end that says `max_samples` 4.
fn context_ms4() -> MutexGuard<'static, ()> {
    context_on(&BACKEND_MS4)
}

fn context_on(table: &'static YakoglBackend) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: a static table; the lock above serialises the tests. Plain GL calls.
    unsafe {
        backend::g_backend = table;
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// A framebuffer of one 8x8 RGBA8 renderbuffer of `samples`, bound to
/// `target`, with its renderbuffer name.
struct Fbo {
    fb: GLuint,
    rb: GLuint,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(1, &self.rb);
        }
    }
}

fn rbo_fbo(target: GLenum, samples: GLsizei) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls; one name each out.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(target, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, 8, 8);
        assert_eq!(glGetError(), GL_NO_ERROR);
        glFramebufferRenderbuffer(target, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(target), GL_FRAMEBUFFER_COMPLETE);
    }
    Fbo { fb, rb }
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one int out.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

const SENTINEL: u8 = 0x11;

/// A pack buffer of 8x8 RGBA bytes filled with SENTINEL, left bound.
fn pack_buffer() -> GLuint {
    let mut buf = 0;
    let init = vec![SENTINEL; 256];
    // SAFETY: plain GL calls; 256 bytes of data.
    unsafe {
        glGenBuffers(1, &mut buf);
        glBindBuffer(GL_PIXEL_PACK_BUFFER, buf);
        glBufferData(GL_PIXEL_PACK_BUFFER, 256, init.as_ptr() as *const c_void, GL_STREAM_READ);
    }
    assert_eq!(err(), GL_NO_ERROR);
    buf
}

/// The 256 bytes of the bound pack buffer.
fn pack_contents() -> Vec<u8> {
    // SAFETY: the bound buffer holds 256 bytes; mapped and unmapped here.
    unsafe {
        let p = glMapBufferRange(GL_PIXEL_PACK_BUFFER, 0, 256, GL_MAP_READ_BIT) as *const u8;
        assert!(!p.is_null());
        let v = core::slice::from_raw_parts(p, 256).to_vec();
        assert_eq!(glUnmapBuffer(GL_PIXEL_PACK_BUFFER) as u32, GL_TRUE);
        v
    }
}

fn read_into_pack_buffer() -> GLenum {
    // SAFETY: with a pack buffer bound the pointer is an offset (0).
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glReadPixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null_mut());
    }
    err()
}

/// ES 3.0 6.1.7 / 4.3.2: the 4x framebuffer reports one sample buffer and 4
/// samples, and is complete; the read of it is what is refused.
#[test]
fn the_refused_read_framebuffer_reports_4_samples() {
    let _g = context_ms4();
    let src = rbo_fbo(GL_FRAMEBUFFER, 4);
    assert_eq!(geti(GL_SAMPLE_BUFFERS), 1);
    assert_eq!(geti(GL_SAMPLES), 4);
    let mut rbs = -1;
    // SAFETY: one int out; the renderbuffer is bound.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, src.rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut rbs);
    }
    assert_eq!(rbs, 4);
    let mut px = [SENTINEL; 4];
    // SAFETY: room for one pixel.
    unsafe {
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        assert_eq!(glGetError(), GL_INVALID_OPERATION);
    }
    assert_eq!(px, [SENTINEL; 4]);
    /* the queries are unchanged by the refused read */
    assert_eq!(geti(GL_SAMPLE_BUFFERS), 1);
    assert_eq!(geti(GL_SAMPLES), 4);
}

/// A refused glReadPixels into a pack buffer writes nothing into it.
#[test]
fn pack_buffer_is_untouched_by_a_refused_read() {
    let _g = context_ms4();
    let buf = pack_buffer();
    let src = rbo_fbo(GL_FRAMEBUFFER, 4);
    assert_eq!(read_into_pack_buffer(), GL_INVALID_OPERATION);
    // SAFETY: plain GL call.
    unsafe { glBindBuffer(GL_PIXEL_PACK_BUFFER, buf) };
    assert!(pack_contents().iter().all(|b| *b == SENTINEL), "nothing written");
    assert_eq!(err(), GL_NO_ERROR, "the refusal left no second error");
    drop(src);
    // SAFETY: a name this test made.
    unsafe {
        glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
        glDeleteBuffers(1, &buf);
    }
}

/// After a resolve blit into a 1x framebuffer the same read into the same
/// pack buffer is accepted; the 4x one is still refused.
#[test]
fn pack_buffer_read_works_from_the_resolved_framebuffer() {
    let _g = context_ms4();
    let buf = pack_buffer();
    let src = rbo_fbo(GL_READ_FRAMEBUFFER, 4);
    let dst = rbo_fbo(GL_DRAW_FRAMEBUFFER, 0);
    // SAFETY: names this test made; plain GL calls.
    unsafe {
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(glGetError(), GL_NO_ERROR, "the resolve blit");
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
    }
    assert_eq!(read_into_pack_buffer(), GL_NO_ERROR, "read of the 1x framebuffer");
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb) };
    assert_eq!(read_into_pack_buffer(), GL_INVALID_OPERATION, "the 4x source stays refused");
    // SAFETY: a name this test made.
    unsafe {
        glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
        glDeleteBuffers(1, &buf);
    }
}

/// The refusal follows the read binding: switching the draw framebuffer does
/// not change it, switching the read framebuffer to a 1x one lifts it.
#[test]
fn the_refusal_follows_the_read_binding() {
    let _g = context_ms4();
    let src = rbo_fbo(GL_READ_FRAMEBUFFER, 4);
    let one = rbo_fbo(GL_DRAW_FRAMEBUFFER, 0);
    let mut px = [SENTINEL; 4];
    let read = |px: &mut [u8; 4]| -> GLenum {
        // SAFETY: room for one pixel.
        unsafe {
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            while glGetError() != GL_NO_ERROR {}
            glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
            glGetError()
        }
    };
    assert_eq!(read(&mut px), GL_INVALID_OPERATION);
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_DRAW_FRAMEBUFFER, src.fb) };
    assert_eq!(read(&mut px), GL_INVALID_OPERATION, "4x on both bindings");
    // SAFETY: a name this test made.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, one.fb) };
    assert_eq!(read(&mut px), GL_NO_ERROR, "1x read, 4x draw");
    assert_ne!(px, [SENTINEL; 4]);
}
