// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 multisample renderbuffers: integer formats are refused for
//! samples > 0, on the host (ES 3.0.6 4.4.2.1 and 6.1.15;
//! docs/notes/es3-msaa-renderbuffers.md (a)).
//!
//! The stand-in back end of tests/es3_msaa_gl.rs (copied, trimmed: nothing
//! here draws) with `max_samples` 4 (`context_ms4`) and 0 (`context`).
//!
//! Already covered elsewhere, so not repeated here (grep of
//! tests/es3_msaa_gl*.rs): tests/es3_msaa_gl_formats.rs
//! `integer_formats_refuse_samples` (NUM_SAMPLE_COUNTS 0, SAMPLES writes
//! none, samples 1/2/4 INVALID_OPERATION, samples 0 stores, on both back
//! ends), `samples_past_max_samples` (colour and depth/stencil only),
//! `non_renderable_formats_and_bad_targets` (INVALID_ENUM),
//! `capability_off_reports_what_max_samples_1_allows`;
//! tests/es3_msaa_gl_iformat.rs `counts_capability_*`, `storage_capability_*`
//! (every sized format, counts and 4 in GL_SAMPLES for the non-integer
//! ones); tests/es3_msaa_gl_rbsamples.rs (rounding, past-max and negative
//! counts on colour formats, storage kept). Added here: the integer formats
//! with samples past GL_MAX_SAMPLES and negative (error precedence), the old
//! storage left in place by every refused integer call (all four parameters
//! and a framebuffer attachment), samples 0 then re-specified, and
//! glRenderbufferStorage on an integer format. The dropped "max_samples
//! below 4" work is not part of it.
//!
//! Feature set of the file (`$V3D_CONFIG` of tools/check.sh, the set of the
//! es3_msaa_gl_iformat and es3_msaa_gl_restore rows). The stand-in sets
//! `max_samples` itself, so the file passes with `msaa-fbo` added as well:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_int_formats
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_gl_int_formats
//! ```

#![allow(dead_code)]
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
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
    name: c"es3-msaa-gl".as_ptr() as *const c_char,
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
fn context() -> MutexGuard<'static, ()> {
    context_on(&BACKEND)
}

/// The context with `table` as the back end (a test that swapped in the 4x
/// one does not leak it into the next).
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

/// The context with a stand-in back end that says `max_samples` 4.
fn context_ms4() -> MutexGuard<'static, ()> {
    context_on(&BACKEND_MS4)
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

/* ---- the formats ------------------------------------------------------- */

/// Colour-renderable integer formats (table 3.13): 0 sample counts.
const INT_RENDERABLE: [GLenum; 19] = [
    GL_R8I,
    GL_R8UI,
    GL_R16I,
    GL_R16UI,
    GL_R32I,
    GL_R32UI,
    GL_RG8I,
    GL_RG8UI,
    GL_RG16I,
    GL_RG16UI,
    GL_RG32I,
    GL_RG32UI,
    GL_RGBA8I,
    GL_RGBA8UI,
    GL_RGBA16I,
    GL_RGBA16UI,
    GL_RGBA32I,
    GL_RGBA32UI,
    GL_RGB10_A2UI,
];

/// A renderbuffer with `samples` of `format` (8x8), bound; deleted on drop.
struct Rb(GLuint);

impl Rb {
    fn new(samples: GLsizei, format: GLenum) -> (Rb, GLenum) {
        let mut rb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            while glGetError() != GL_NO_ERROR {}
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, 8, 8);
        }
        (Rb(rb), err())
    }

    /// `glRenderbufferStorageMultisample` again on this renderbuffer (size 8x8).
    fn restore(&self, samples: GLsizei, format: GLenum) -> GLenum {
        // SAFETY: plain GL calls.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, self.0);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, 8, 8);
        }
        err()
    }

    fn param(&self, pname: GLenum) -> GLint {
        let mut v: GLint = -777;
        // SAFETY: plain GL calls; one GLint out.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, self.0);
            glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v);
        }
        assert_eq!(err(), GL_NO_ERROR, "param {pname:#x}");
        v
    }

    /// (internal format, samples, width, height).
    fn state(&self) -> (GLint, GLint, GLint, GLint) {
        (
            self.param(GL_RENDERBUFFER_INTERNAL_FORMAT),
            self.param(GL_RENDERBUFFER_SAMPLES),
            self.param(GL_RENDERBUFFER_WIDTH),
            self.param(GL_RENDERBUFFER_HEIGHT),
        )
    }
}

impl Drop for Rb {
    fn drop(&mut self) {
        // SAFETY: a name this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteRenderbuffers(1, &self.0)
        };
    }
}

fn store_err(samples: GLsizei, format: GLenum) -> GLenum {
    Rb::new(samples, format).1
}

fn counts(format: GLenum) -> GLint {
    let mut n: GLint = -777;
    // SAFETY: one GLint out.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, GL_NUM_SAMPLE_COUNTS, 1, &mut n) };
    assert_eq!(err(), GL_NO_ERROR, "{format:#x}");
    n
}

/* ---- tests ------------------------------------------------------------- */

/// ES 3.0.6 4.4.2.1: the integer format with samples past GL_MAX_SAMPLES is
/// GL_INVALID_OPERATION, a negative count GL_INVALID_VALUE (the value check
/// comes first), at any capability. With the capability on and off.
#[test]
fn integer_formats_past_max_and_negative() {
    for table in [&BACKEND, &BACKEND_MS4] {
        let _g = context_on(table);
        let max = geti(GL_MAX_SAMPLES);
        for f in INT_RENDERABLE {
            for samples in [max + 1, 8, 16, i32::MAX] {
                assert_eq!(store_err(samples, f), GL_INVALID_OPERATION, "{f:#x} x{samples} (max {max})");
            }
            assert_eq!(store_err(-1, f), GL_INVALID_VALUE, "{f:#x} x-1");
            assert_eq!(store_err(i32::MIN, f), GL_INVALID_VALUE, "{f:#x} xMIN");
        }
    }
}

/// A refused integer call leaves the old storage: all four parameters of a
/// 4x RGBA8 renderbuffer (or a 1x one) are unchanged, for every integer
/// format and for the error classes (operation, value).
#[test]
fn refused_integer_storage_keeps_the_old_storage() {
    let _g = context_ms4();
    let (rb, e) = Rb::new(4, GL_RGBA8);
    assert_eq!(e, GL_NO_ERROR);
    let before = rb.state();
    assert_eq!(before, (GL_RGBA8 as GLint, 4, 8, 8));
    for f in INT_RENDERABLE {
        for samples in [1, 4, 5, -1] {
            let want = if samples < 0 { GL_INVALID_VALUE } else { GL_INVALID_OPERATION };
            assert_eq!(rb.restore(samples, f), want, "{f:#x} x{samples}");
            assert_eq!(rb.state(), before, "{f:#x} x{samples}: storage changed");
        }
    }
    /* the same on a single-sample one */
    let (rb1, e) = Rb::new(0, GL_RGBA8);
    assert_eq!(e, GL_NO_ERROR);
    let before1 = rb1.state();
    assert_eq!(before1.1, 0);
    for f in INT_RENDERABLE {
        assert_eq!(rb1.restore(4, f), GL_INVALID_OPERATION, "{f:#x}");
        assert_eq!(rb1.state(), before1, "{f:#x}: 1x storage changed");
    }
}

/// The old storage that stays is also what a framebuffer sees: a 4x
/// renderbuffer attached to colour 0 stays complete after a refused integer
/// re-storage, and an integer renderbuffer made with samples 0 is a complete
/// 1x attachment (and stays one after a refused 4x re-storage).
#[test]
fn refused_integer_storage_keeps_the_attachment() {
    for table in [&BACKEND, &BACKEND_MS4] {
        let _g = context_on(table);
        let on = table.max_samples == 4;
        let mut fb = 0;
        // SAFETY: plain GL calls on names this test makes.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        let (rb, e) = Rb::new(if on { 4 } else { 0 }, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: plain GL calls.
        let status = unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb.0);
            glCheckFramebufferStatus(GL_FRAMEBUFFER)
        };
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(rb.restore(4, GL_RGBA8UI), GL_INVALID_OPERATION);
        // SAFETY: plain GL call.
        let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "on={on}");
        assert_eq!(rb.param(GL_RENDERBUFFER_SAMPLES), if on { 4 } else { 0 });
        assert_eq!(rb.param(GL_RENDERBUFFER_INTERNAL_FORMAT), GL_RGBA8 as GLint);

        /* an integer renderbuffer with samples 0: a complete 1x attachment */
        let (irb, e) = Rb::new(0, GL_RGBA8UI);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: plain GL calls.
        let status = unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, irb.0);
            glCheckFramebufferStatus(GL_FRAMEBUFFER)
        };
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "RGBA8UI x0, on={on}");
        assert_eq!(irb.restore(4, GL_RGBA8UI), GL_INVALID_OPERATION);
        assert_eq!(irb.state(), (GL_RGBA8UI as GLint, 0, 8, 8));
        // SAFETY: plain GL call.
        let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
        assert_eq!(status, GL_FRAMEBUFFER_COMPLETE);
        // SAFETY: names this test made.
        unsafe { glDeleteFramebuffers(1, &fb) };
    }
}

/// Samples 0 (and glRenderbufferStorage, which is samples 0) on every integer
/// format stores with GL_RENDERBUFFER_SAMPLES 0, at both capabilities; a
/// non-integer colour format re-specified over an integer one with samples 4
/// works with the capability on.
#[test]
fn integer_formats_store_at_zero_samples() {
    for table in [&BACKEND, &BACKEND_MS4] {
        let _g = context_on(table);
        for f in INT_RENDERABLE {
            let (rb, e) = Rb::new(0, f);
            assert_eq!(e, GL_NO_ERROR, "{f:#x}");
            assert_eq!(rb.state(), (f as GLint, 0, 8, 8), "{f:#x}");
            // SAFETY: plain GL call on the bound renderbuffer.
            unsafe { glRenderbufferStorage(GL_RENDERBUFFER, f, 4, 4) };
            assert_eq!(err(), GL_NO_ERROR, "{f:#x} glRenderbufferStorage");
            assert_eq!(rb.state(), (f as GLint, 0, 4, 4), "{f:#x} plain storage");
            if table.max_samples == 4 {
                assert_eq!(rb.restore(4, GL_RGBA8), GL_NO_ERROR, "{f:#x} -> RGBA8 x4");
                assert_eq!(rb.state(), (GL_RGBA8 as GLint, 4, 8, 8));
                assert_eq!(rb.restore(4, f), GL_INVALID_OPERATION, "{f:#x} x4 over RGBA8 x4");
                assert_eq!(rb.state(), (GL_RGBA8 as GLint, 4, 8, 8), "{f:#x}: kept");
            }
        }
    }
}

/// glGetInternalformativ: an integer format has 0 counts at both
/// capabilities, a colour-renderable non-integer one at least 1 with 4 first
/// when the capability is on (1 or none with it off), and a format that is
/// not renderable is GL_INVALID_ENUM for both pnames.
#[test]
fn internalformat_queries_integer_against_others() {
    for table in [&BACKEND, &BACKEND_MS4] {
        let _g = context_on(table);
        let on = table.max_samples == 4;
        for f in INT_RENDERABLE {
            assert_eq!(counts(f), 0, "{f:#x}");
        }
        for f in [GL_RGBA8, GL_RGB10_A2, GL_SRGB8_ALPHA8, GL_R8, GL_RG8, GL_RGB565] {
            let n = counts(f);
            if on {
                assert!(n >= 1, "{f:#x}: {n}");
                let mut v = vec![-777; n as usize];
                // SAFETY: room for n GLints.
                unsafe { glGetInternalformativ(GL_RENDERBUFFER, f, GL_SAMPLES, n, v.as_mut_ptr()) };
                assert_eq!(err(), GL_NO_ERROR);
                assert_eq!(v[0], 4, "{f:#x}: {v:?}");
            } else {
                assert!(n <= 1, "{f:#x}: {n}");
            }
        }
        for f in [GL_RGB8I, GL_RGB8UI, GL_RGB16UI, GL_R8_SNORM, GL_RGB9_E5, GL_RGBA, 0xdead] {
            for pname in [GL_NUM_SAMPLE_COUNTS, GL_SAMPLES] {
                let mut v: GLint = -777;
                // SAFETY: one GLint out.
                unsafe { glGetInternalformativ(GL_RENDERBUFFER, f, pname, 1, &mut v) };
                assert_eq!(err(), GL_INVALID_ENUM, "{f:#x} {pname:#x}");
                assert_eq!(v, -777);
            }
        }
    }
}
