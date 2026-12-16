// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 3.0 multisample renderbuffers side by side: one GL context, the back
//! end's `max_samples` switched between 2, 4 and 8, and the same questions
//! asked of each. Does every count the GL core reports or keeps follow the
//! table installed at the moment, with no stale answer from the one before?
//! (docs/notes/es3-msaa-renderbuffers.md (b)1, (b)2, (b)10.)
//!
//! Each count on its own is covered elsewhere: 4 in tests/es3_msaa_gl.rs and
//! tests/es3_msaa_gl_query.rs, 2 in tests/es3_msaa_gl_counts2.rs, 8 in
//! tests/es3_msaa_gl_counts8.rs (with their own `#[ignore]`d expectations).
//! This file adds the comparison across the three in one process, and the
//! bound framebuffer's GL_SAMPLES next to GL_RENDERBUFFER_SAMPLES and
//! `GlesDraw::samples` for each. The stand-in back end is trimmed from
//! tests/es3_msaa_gl.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_counts
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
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

/// `GlesDraw::samples` of every application draw (vertices) handed over.
static SEEN: Mutex<Vec<u8>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count != 0 {
        SEEN.lock().unwrap().push(d.samples);
    }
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
    name: c"es3-msaa-gl-counts".as_ptr() as *const c_char,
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

static BACKEND_MS2: YakoglBackend = YakoglBackend { max_samples: 2, ..BACKEND };
static BACKEND_MS4: YakoglBackend = YakoglBackend { max_samples: 4, ..BACKEND };
static BACKEND_MS8: YakoglBackend = YakoglBackend { max_samples: 8, ..BACKEND };

/// The stand-ins in the order the tests visit them, then back again, so a
/// count left over from the previous table would show.
const TABLES: [&YakoglBackend; 5] = [&BACKEND_MS2, &BACKEND_MS4, &BACKEND_MS8, &BACKEND_MS4, &BACKEND_MS2];

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context, with no table swapped in yet.
fn context() -> MutexGuard<'static, ()> {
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
    use_table(&BACKEND);
    g
}

/// Install `table` as the back end, on the window with no error pending.
fn use_table(table: &'static YakoglBackend) {
    // SAFETY: a static table; the caller holds the lock. Plain GL calls.
    unsafe {
        backend::g_backend = table;
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    SEEN.lock().unwrap().clear();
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

/// glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8): GL_SAMPLES as many as
/// GL_NUM_SAMPLE_COUNTS says, with one slot more that must stay unwritten.
fn rgba8_sample_counts() -> Vec<GLint> {
    let mut n: GLint = -777;
    // SAFETY: one GLint out.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_NUM_SAMPLE_COUNTS, 1, &mut n) };
    assert_eq!(err(), GL_NO_ERROR);
    assert!(n >= 1, "GL_NUM_SAMPLE_COUNTS {n}");
    let mut v = vec![-777; n as usize + 1];
    // SAFETY: room for n + 1 GLints.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_SAMPLES, v.len() as GLsizei, v.as_mut_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    assert_eq!(v.pop(), Some(-777), "nothing written past GL_NUM_SAMPLE_COUNTS");
    v
}

/// `glRenderbufferStorageMultisample(.., samples, GL_RGBA8, 8, 8)` on a fresh
/// renderbuffer: its error and the renderbuffer.
fn storage(samples: GLsizei) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls; one name out.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, 8, 8);
    }
    (err(), rb)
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

/// A program with one float output, made current; its name.
fn program() -> GLuint {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
    );
    // SAFETY: plain GL calls on names made above.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glDeleteShader(v);
        glDeleteShader(f);
        glUseProgram(p);
        p
    }
}

/// Draw one triangle over the bound framebuffer; `GlesDraw::samples` of it.
fn draw_samples() -> u8 {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    SEEN.lock().unwrap().clear();
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let seen = core::mem::take(&mut *SEEN.lock().unwrap());
    *seen.last().expect("the draw reached the back end")
}

/// What one framebuffer made from a request of `samples` answers:
/// (GL_RENDERBUFFER_SAMPLES, the bound FBO's GL_SAMPLES, `GlesDraw::samples`).
fn fbo_counts(samples: GLsizei) -> (GLint, GLint, u8) {
    let (e, rb) = storage(samples);
    assert_eq!(e, GL_NO_ERROR, "request {samples}");
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "request {samples}");
    }
    let stored = rb_samples(rb);
    let bound = geti(GL_SAMPLES);
    let prog = program();
    let drawn = draw_samples();
    // SAFETY: names this test made.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(prog);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(1, &rb);
    }
    (stored, bound, drawn)
}

/* ---- what holds for every max_samples today ------------------------------ */

/// For each table in turn: GL_MAX_SAMPLES is its `max_samples`; the GL_SAMPLES
/// list has GL_NUM_SAMPLE_COUNTS entries, descending, none above the maximum;
/// a request above the maximum is GL_INVALID_OPERATION and leaves no storage;
/// every request from 1 to the maximum stores a listed count, and the bound
/// framebuffer's GL_SAMPLES and the draw's `GlesDraw::samples` are that count.
#[test]
fn counts_follow_the_installed_table() {
    let _g = context();
    for table in TABLES {
        use_table(table);
        let max = table.max_samples as GLint;
        assert_eq!(geti(GL_MAX_SAMPLES), max, "max_samples {max}");

        let list = rgba8_sample_counts();
        assert!(list.windows(2).all(|w| w[0] > w[1]), "max_samples {max}: descending {list:?}");
        assert!(list.iter().all(|&c| (1..=max).contains(&c)), "max_samples {max}: {list:?}");

        let (e, rb) = storage(max + 1);
        assert_eq!(e, GL_INVALID_OPERATION, "max_samples {max}: request {}", max + 1);
        assert_eq!(rb_samples(rb), 0, "max_samples {max}: a refused request stores nothing");
        // SAFETY: a name this test made.
        unsafe { glDeleteRenderbuffers(1, &rb) };

        for request in 1..=max {
            let (stored, bound, drawn) = fbo_counts(request);
            assert!(list.contains(&stored), "max_samples {max}: request {request} stored {stored}, listed {list:?}");
            assert_eq!(bound, stored, "max_samples {max}: request {request}: bound GL_SAMPLES");
            assert_eq!(drawn as GLint, stored, "max_samples {max}: request {request}: GlesDraw.samples");
        }
    }
}

/// The rule of src/gl/msaa.rs, stated here from its documentation and not as
/// a list of what the tables of today give (owner: GL core): at and above 4
/// the list is `max` followed by every power of two from 4 below it, and a
/// request of `max` stores `max` for a power-of-two maximum; below 4 the list
/// and the stored count know 1 only (so a request of the maximum 2 stores 1).
/// The ignored test below states the expected behaviour for that last case.
/// Whatever tables `TABLES` holds, each is checked against the rule.
#[test]
fn list_and_storage_follow_max_above_four_and_know_one_below() {
    let _g = context();
    for table in TABLES {
        use_table(table);
        let max = table.max_samples as GLint;
        let list = rgba8_sample_counts();
        let stored = fbo_counts(max);
        if max >= 4 {
            let mut want = vec![max];
            want.extend((2..31).rev().map(|b| 1 << b).filter(|&p| p < max));
            assert_eq!(list, want, "max_samples {max}");
            if (max as u32).is_power_of_two() {
                assert_eq!(stored, (max, max, max as u8), "max_samples {max}: a request of the maximum");
            }
        } else {
            assert_eq!(list, [1], "max_samples {max}");
            assert_eq!(stored, (1, 1, 1), "max_samples {max}: a request of the maximum");
        }
    }
    // A floor: the three counts this file exists for are among the tables.
    for max in [2, 4, 8] {
        assert!(TABLES.iter().any(|t| t.max_samples as GLint == max), "no table with max_samples {max}");
    }
}

/// Expected (ES 3.0 4.4.2.1, 6.1.15): GL_SAMPLES is led by GL_MAX_SAMPLES,
/// and every request from 1 to the maximum stores at least what was asked.
#[test]
#[ignore = "owner: GL core (src/gl/msaa.rs), the sample list and the stored count are 1 below max_samples 4"]
fn list_is_led_by_the_maximum_and_storage_keeps_the_request() {
    let _g = context();
    for table in TABLES {
        use_table(table);
        let max = table.max_samples as GLint;
        let list = rgba8_sample_counts();
        assert_eq!(list[0], max, "max_samples {max}: {list:?}");
        for request in 1..=max {
            let (stored, _, _) = fbo_counts(request);
            assert!((request..=max).contains(&stored), "max_samples {max}: request {request} stored {stored}");
        }
    }
}
