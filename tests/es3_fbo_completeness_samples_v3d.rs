// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 `fbo.completeness.samples.*` on the V3D 4.2 `msaa-fbo` build,
//! on the host (RC8, family RC8-ns-gap-max-samples; ES 3.0.6 sections 4.4.2
//! and 4.4.4).
//!
//! The 13 sequences of es3fFboCompletenessTests.cpp (`s_samplesParams`)
//! are replayed with its formats (RGBA8, RGB565, DEPTH_COMPONENT24, 64x64) on
//! the GL core with the V3D table's own `max_samples` (the stand-in back end
//! of es3_msaa_gl_complete.rs takes it from `yakogl_backend_v3d`, so the
//! test fails if `msaa-fbo` is off). For each: no request is refused (the
//! case is not NotSupported), the stored `GL_RENDERBUFFER_SAMPLES` is at
//! least the request and a listed count, and `glCheckFramebufferStatus`
//! gives what the dEQP checker accepts (multi- and single-sampled mixed:
//! only INCOMPLETE_MULTISAMPLE; different non-zero counts: either; else
//! COMPLETE). Plus: glGetInternalformativ GL_SAMPLES for the three formats
//! lists the counts the back end keeps, and GL_MAX_SAMPLES is 4.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_fbo_completeness_samples_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    feature = "gpu-v3d",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::v3d::backend::yakogl_backend_v3d;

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

/// `GlesDraw::index_count != 0` of each draw the back end was handed.
static SEEN: Mutex<Vec<bool>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    SEEN.lock().unwrap().push((*d).index_count != 0);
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
static BACKEND_MS4: YakoglBackend = YakoglBackend { max_samples: yakogl_backend_v3d.max_samples, ..BACKEND };

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context with `table` as the back end.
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
    SEEN.lock().unwrap().clear();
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

const NONE: i32 = -2;
const TEX: i32 = -1;

/// `s_samplesParams` of es3fFboCompletenessTests.cpp.
const SEQUENCES: [[i32; 3]; 13] = [
    [0, NONE, NONE],
    [1, NONE, NONE],
    [2, NONE, NONE],
    [0, TEX, NONE],
    [1, TEX, NONE],
    [2, TEX, NONE],
    [2, 1, NONE],
    [2, 2, NONE],
    [0, 0, TEX],
    [1, 2, 0],
    [2, 2, 0],
    [1, 1, 1],
    [1, 2, 4],
];

const TARGETS: [GLenum; 3] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_DEPTH_ATTACHMENT];
const FORMATS: [GLenum; 3] = [GL_RGBA8, GL_RGB565, GL_DEPTH_COMPONENT24];

fn internalformat_samples(format: GLenum) -> Vec<GLint> {
    let mut n: GLint = -1;
    // SAFETY: one int out.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, GL_NUM_SAMPLE_COUNTS, 1, &mut n) };
    assert_eq!(err(), GL_NO_ERROR);
    let mut v = vec![0 as GLint; n.max(0) as usize];
    // SAFETY: room for `n` ints.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, GL_SAMPLES, n, v.as_mut_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one int out.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

#[test]
fn max_samples_and_listed_counts() {
    let _g = context_ms4();
    assert_eq!(yakogl_backend_v3d.max_samples, 4, "the V3D keeps 4x with msaa-fbo");
    assert_eq!(geti(GL_MAX_SAMPLES), 4);
    for f in FORMATS {
        assert_eq!(internalformat_samples(f), [4], "format {f:#x}");
    }
}

#[test]
fn every_deqp_sequence_is_accepted() {
    let _g = context_ms4();
    for seq in SEQUENCES {
        let mut fb = 0;
        let mut rbs = Vec::new();
        let mut stored: Vec<GLint> = Vec::new();
        // SAFETY: plain GL calls on names made here.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            for i in 0..3 {
                let ns = seq[i];
                if ns == NONE {
                    continue;
                }
                if ns == TEX {
                    let mut tex = 0;
                    glGenTextures(1, &mut tex);
                    glBindTexture(GL_TEXTURE_2D, tex);
                    let (ifmt, fmt, ty) = match FORMATS[i] {
                        GL_RGBA8 => (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE),
                        GL_RGB565 => (GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5),
                        _ => (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
                    };
                    glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 64, 64, 0, fmt, ty, core::ptr::null());
                    assert_eq!(err(), GL_NO_ERROR, "{seq:?} texture {i}");
                    glFramebufferTexture2D(GL_FRAMEBUFFER, TARGETS[i], GL_TEXTURE_2D, tex, 0);
                    assert_eq!(err(), GL_NO_ERROR, "{seq:?} attach texture {i}");
                    stored.push(0);
                } else {
                    let mut rb = 0;
                    glGenRenderbuffers(1, &mut rb);
                    glBindRenderbuffer(GL_RENDERBUFFER, rb);
                    glRenderbufferStorageMultisample(GL_RENDERBUFFER, ns, FORMATS[i], 64, 64);
                    // the case throws NotSupported on GL_INVALID_OPERATION
                    assert_eq!(err(), GL_NO_ERROR, "{seq:?} storage {i} request {ns}");
                    let mut s = -1;
                    glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut s);
                    assert_eq!(err(), GL_NO_ERROR);
                    assert!(s >= ns, "{seq:?} attachment {i}: stored {s} below request {ns}");
                    if ns == 0 {
                        assert_eq!(s, 0, "{seq:?} attachment {i}");
                    } else {
                        assert_eq!(s, 4, "{seq:?} attachment {i}: a request of {ns} stores the 4x");
                    }
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, TARGETS[i], GL_RENDERBUFFER, rb);
                    assert_eq!(err(), GL_NO_ERROR, "{seq:?} attach rb {i}");
                    stored.push(s);
                    rbs.push(rb);
                }
            }
        }
        // the dEQP checker, on the stored counts (a texture counts 0)
        let mixed = stored.iter().any(|&s| s == 0) && stored.iter().any(|&s| s != 0);
        let differ = stored.iter().any(|&s| s != stored[0]);
        // SAFETY: plain GL call.
        let st = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
        assert_eq!(err(), GL_NO_ERROR);
        if mixed {
            assert_eq!(st, GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE, "{seq:?} stored {stored:?}");
        } else if differ {
            assert!(st == GL_FRAMEBUFFER_COMPLETE || st == GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE, "{seq:?}");
        } else {
            assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "{seq:?} stored {stored:?}");
        }
        // SAFETY: names made above.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fb);
            glDeleteRenderbuffers(rbs.len() as GLsizei, rbs.as_ptr());
        }
    }
}

/// The two shapes where the dEQP checker accepts only INCOMPLETE_MULTISAMPLE
/// (requests 1 or 2 beside a texture or a zero-sample renderbuffer).
#[test]
fn mixed_counts_are_incomplete_multisample() {
    let _g = context_ms4();
    // seqs [1,TEX], [2,TEX], [1,2,0] are in the sweep above; a depth of 4
    // beside a no-sample colour is the same class.
    let mut fb = 0;
    let (mut c, mut d) = (0, 0);
    // SAFETY: plain GL calls on names made here.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut c);
        glBindRenderbuffer(GL_RENDERBUFFER, c);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, 64, 64);
        glGenRenderbuffers(1, &mut d);
        glBindRenderbuffer(GL_RENDERBUFFER, d);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_DEPTH_COMPONENT24, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, c);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, d);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(1, &c);
        glDeleteRenderbuffers(1, &d);
    }
    assert_eq!(err(), GL_NO_ERROR);
}
