// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 multisample renderbuffers: the sample count
//! `glRenderbufferStorageMultisample` keeps for a request, and its limits, on
//! the host (docs/notes/es3-msaa-renderbuffers.md (4), (b)1, (b)2; ES 3.0
//! 4.4.2.1).
//!
//! The GL core is driven through the API into the stand-in back end of
//! tests/es3_msaa_gl.rs with `max_samples` 4 (`context_ms4`; copied, that file
//! is owned by another item, and cut to what storage needs: no draws). The
//! rules checked:
//!
//! - samples 0 is single-sample storage: GL_RENDERBUFFER_SAMPLES reads 0;
//! - samples 1..=GL_MAX_SAMPLES gives at least the request, and a count
//!   glGetInternalformativ(GL_SAMPLES) lists;
//! - samples > GL_MAX_SAMPLES is GL_INVALID_OPERATION, the earlier storage
//!   unchanged;
//! - a negative count is GL_INVALID_VALUE, the earlier storage unchanged;
//!
//! and GL_RENDERBUFFER_WIDTH, _HEIGHT and _INTERNAL_FORMAT after every call.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_rbsamples
//! ```
//!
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
unsafe extern "C" fn b_attachment_gone(_id: u32) {}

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
    name: c"es3-msaa-gl-rbsamples".as_ptr() as *const c_char,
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
    attachment_gone: Some(b_attachment_gone),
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

/// The context with a stand-in back end that says `max_samples` 4.
fn context_ms4() -> MutexGuard<'static, ()> {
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
        backend::g_backend = &BACKEND_MS4;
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

fn geti(pname: GLenum) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// glGetInternalformativ(GL_RENDERBUFFER, format, pname) with room for `n`
/// values: the values written (-777 marks one not written).
fn internalformat(format: GLenum, pname: GLenum, n: usize) -> Vec<GLint> {
    let mut v = vec![-777; n];
    // SAFETY: room for `n` GLints.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, n as GLsizei, v.as_mut_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// The sample counts glGetInternalformativ lists for `format`.
fn listed_counts(format: GLenum) -> Vec<GLint> {
    let n = internalformat(format, GL_NUM_SAMPLE_COUNTS, 1)[0];
    assert!(n >= 0, "GL_NUM_SAMPLE_COUNTS of {format:#x} is {n}");
    let counts = internalformat(format, GL_SAMPLES, n as usize);
    assert!(!counts.contains(&-777), "GL_SAMPLES of {format:#x} wrote fewer than {n} counts: {counts:?}");
    counts
}

/// A fresh renderbuffer, left bound. Dropped: deleted.
struct Rb(GLuint);
impl Rb {
    fn new() -> Rb {
        let mut rb = 0;
        // SAFETY: plain GL calls; one name out.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
        }
        assert_eq!(err(), GL_NO_ERROR);
        Rb(rb)
    }
    /// glRenderbufferStorageMultisample on this renderbuffer: its error.
    fn store(&self, samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) -> GLenum {
        // SAFETY: plain GL calls.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, self.0);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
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
        assert_eq!(err(), GL_NO_ERROR);
        v
    }
    /// (GL_RENDERBUFFER_SAMPLES, _WIDTH, _HEIGHT, _INTERNAL_FORMAT).
    fn state(&self) -> (GLint, GLint, GLint, GLenum) {
        (
            self.param(GL_RENDERBUFFER_SAMPLES),
            self.param(GL_RENDERBUFFER_WIDTH),
            self.param(GL_RENDERBUFFER_HEIGHT),
            self.param(GL_RENDERBUFFER_INTERNAL_FORMAT) as GLenum,
        )
    }
}
impl Drop for Rb {
    fn drop(&mut self) {
        // SAFETY: a name this test made.
        unsafe { glDeleteRenderbuffers(1, &self.0) };
    }
}

/// Multisample-renderable formats the tests store: colour, depth, stencil.
const FORMATS: [GLenum; 4] = [GL_RGBA8, GL_RGB565, GL_DEPTH_COMPONENT16, GL_DEPTH24_STENCIL8];

/* ---- the rules ----------------------------------------------------------- */

#[test]
fn max_samples_is_four() {
    let _g = context_ms4();
    assert_eq!(geti(GL_MAX_SAMPLES), 4);
    for f in FORMATS {
        let counts = listed_counts(f);
        assert!(!counts.is_empty(), "{f:#x} lists no sample count");
        assert!(counts.iter().all(|s| (1..=4).contains(s)), "{f:#x} lists {counts:?}");
        assert!(counts.contains(&4), "{f:#x} does not list GL_MAX_SAMPLES: {counts:?}");
    }
}

#[test]
fn zero_samples_is_single_sample() {
    let _g = context_ms4();
    for f in FORMATS {
        let rb = Rb::new();
        assert_eq!(rb.store(0, f, 9, 7), GL_NO_ERROR, "{f:#x}");
        assert_eq!(rb.state(), (0, 9, 7, f), "{f:#x}");
        /* after a multisampled store, 0 goes back to single-sample */
        assert_eq!(rb.store(4, f, 9, 7), GL_NO_ERROR, "{f:#x}");
        assert_eq!(rb.store(0, f, 5, 3), GL_NO_ERROR, "{f:#x}");
        assert_eq!(rb.state(), (0, 5, 3, f), "{f:#x}");
    }
}

#[test]
fn one_to_max_rounds_up_to_a_listed_count() {
    let _g = context_ms4();
    for f in FORMATS {
        let listed = listed_counts(f);
        for n in 1..=4 {
            let rb = Rb::new();
            let (w, h) = (8 + n, 16 - n);
            assert_eq!(rb.store(n, f, w, h), GL_NO_ERROR, "{f:#x} samples {n}");
            let (s, rw, rh, rf) = rb.state();
            assert!(s >= n, "{f:#x}: {n} requested, GL_RENDERBUFFER_SAMPLES {s}");
            assert!(listed.contains(&s), "{f:#x}: {n} requested, {s} kept, not in GL_SAMPLES {listed:?}");
            /* the smallest listed count that is >= the request */
            let smallest = *listed.iter().filter(|&&c| c >= n).min().unwrap();
            assert_eq!(s, smallest, "{f:#x}: {n} requested, listed {listed:?}");
            assert_eq!((rw, rh, rf), (w, h, f), "{f:#x} samples {n}");
        }
    }
}

#[test]
fn past_max_samples_is_invalid_operation_and_keeps_storage() {
    let _g = context_ms4();
    let max = geti(GL_MAX_SAMPLES);
    for (f, earlier) in FORMATS.iter().zip([0, 4, 2, 1]) {
        let rb = Rb::new();
        assert_eq!(rb.store(earlier, *f, 12, 6), GL_NO_ERROR, "{f:#x}");
        let before = rb.state();
        for n in [max + 1, max + 4, 64, GLsizei::MAX] {
            /* another format and size, so a partial store would show */
            assert_eq!(rb.store(n, GL_RGBA4, 3, 5), GL_INVALID_OPERATION, "{f:#x} samples {n}");
            assert_eq!(rb.state(), before, "{f:#x} samples {n}");
        }
    }
}

#[test]
fn negative_samples_is_invalid_value_and_keeps_storage() {
    let _g = context_ms4();
    for (f, earlier) in FORMATS.iter().zip([4, 0, 3, 1]) {
        let rb = Rb::new();
        assert_eq!(rb.store(earlier, *f, 10, 4), GL_NO_ERROR, "{f:#x}");
        let before = rb.state();
        for n in [-1, -4, GLsizei::MIN] {
            assert_eq!(rb.store(n, GL_RGBA4, 3, 5), GL_INVALID_VALUE, "{f:#x} samples {n}");
            assert_eq!(rb.state(), before, "{f:#x} samples {n}");
        }
    }
}
