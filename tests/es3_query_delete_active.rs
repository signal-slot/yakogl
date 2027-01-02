// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A query deleted while it is active (ES 3.0.6 section 2.14): "its name
//! immediately becomes unused, but the underlying object is not deleted until
//! it is no longer active (see section D.1)". The name is gone at once; the
//! object stays the active query of its target, and counts, until glEndQuery
//! or the end of the context.
//!
//! The back end is a stand-in that counts nothing: it notes the
//! `GlesDraw::occlusion_query` of every draw and the calls of `query_begin`
//! and `query_end`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_query_delete_active
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-bifrost

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

const OCCLUSION: [GLenum; 2] = [GL_ANY_SAMPLES_PASSED, GL_ANY_SAMPLES_PASSED_CONSERVATIVE];
const TF: GLenum = GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN;

/* ---- the platform and the stand-in back end --------------------------------- */

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Call {
    Begin(u32),
    /// The draw's `occlusion_query`.
    Draw(u32),
    End(u32),
}

static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let words = vec![0u64; (size + 4096).div_ceil(8)];
    let base = Box::leak(words.into_boxed_slice()).as_mut_ptr() as usize;
    let cpu = base.next_multiple_of(4096) as *mut c_void;
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
    0
}
unsafe extern "C" fn o_gpu_free(_m: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: a draw of the core's.
    let h = unsafe { (*d).occlusion_query };
    lock(&CALLS).push(Call::Draw(h));
    0
}
unsafe extern "C" fn b_query_begin(h: u32) -> i32 {
    lock(&CALLS).push(Call::Begin(h));
    0
}
unsafe extern "C" fn b_query_end(h: u32) {
    lock(&CALLS).push(Call::End(h));
}
unsafe extern "C" fn b_query_result(_h: u32, out: *mut u64) -> i32 {
    // SAFETY: `out` is the core's.
    unsafe { *out = 0 };
    0
}

static OPS: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(o_gpu_alloc),
    gpu_free: Some(o_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(o_cache),
    cache_invd: Some(o_cache),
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
    name: c"es3-query-delete-active".as_ptr(),
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_ok),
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
    query_begin: Some(b_query_begin),
    query_end: Some(b_query_end),
    query_result: Some(b_query_result),
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/* ---- a context --------------------------------------------------------------- */

static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];

const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nout vec4 c;\nvoid main() { c = vec4(1.0); }\n";

/// The one context of a test, destroyed when the value goes; one test at a
/// time.
struct Rig(*mut GlContext, #[allow(dead_code)] MutexGuard<'static, ()>);

impl Rig {
    fn new() -> Rig {
        static SERIAL: Mutex<()> = Mutex::new(());
        let g = lock(&SERIAL);
        // SAFETY: statics; the lock serialises the tests.
        unsafe {
            osal_set_ops(&OPS);
            yakogl::backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        }
        let rig = Rig(new_context(), g);
        lock(&CALLS).clear();
        rig
    }

    /// The context goes and another one takes its slot.
    fn replace_context(&mut self) {
        // SAFETY: the context `new_context` made, destroyed once.
        unsafe { context::gl_context_destroy(self.0) };
        self.0 = new_context();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // SAFETY: as in `replace_context`.
        unsafe { context::gl_context_destroy(self.0) };
    }
}

/// A context, current, with a program and a client array ready for [`draw`].
fn new_context() -> *mut GlContext {
    // SAFETY: plain calls; TRI and the sources live past them.
    unsafe {
        let c = context::gl_context_create(8, 8);
        assert!(!c.is_null(), "no context");
        context::gl_context_set_current(c);
        let p = glCreateProgram();
        for (kind, src) in [(GL_VERTEX_SHADER, VS), (GL_FRAGMENT_SHADER, FS)] {
            let s = glCreateShader(kind);
            let src = CString::new(src).unwrap();
            let ptr = src.as_ptr();
            glShaderSource(s, 1, &ptr, core::ptr::null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glLinkProgram(p);
        glUseProgram(p);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const GLvoid);
        glEnableVertexAttribArray(0);
        assert_eq!(err(), GL_NO_ERROR);
        c
    }
}

/* ---- the calls --------------------------------------------------------------- */

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// One name from glGenQueries; 0 when the context has none left.
fn gen() -> GLuint {
    let mut q = 77;
    // SAFETY: one name.
    unsafe { glGenQueries(1, &mut q) };
    assert_eq!(err(), GL_NO_ERROR);
    q
}

/// Every name the context has left.
fn gen_the_rest() -> Vec<GLuint> {
    core::iter::repeat_with(gen).take_while(|&q| q != 0).collect()
}

fn delete(q: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteQueries(1, &q) };
    assert_eq!(err(), GL_NO_ERROR);
}

fn begin(target: GLenum, q: GLuint) -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glBeginQuery(target, q) };
    err()
}

fn end(target: GLenum) -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glEndQuery(target) };
    err()
}

fn is_query(q: GLuint) -> bool {
    // SAFETY: plain GL call.
    unsafe { glIsQuery(q) != 0 }
}

fn current(target: GLenum) -> GLuint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetQueryiv(target, GL_CURRENT_QUERY, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v as GLuint
}

fn object(q: GLuint, pname: GLenum) -> (GLuint, GLenum) {
    let mut v = 77;
    // SAFETY: room for one value.
    unsafe { glGetQueryObjectuiv(q, pname, &mut v) };
    (v, err())
}

fn draw() {
    // SAFETY: the array `new_context` set up is a static.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    assert_eq!(err(), GL_NO_ERROR);
}

/* ---- the tests --------------------------------------------------------------- */

/// The name is unused for every call that takes one, while the object is
/// still the active query of its target.
#[test]
fn the_name_is_unused_and_the_object_stays_active() {
    let _rig = Rig::new();
    for target in [OCCLUSION[0], OCCLUSION[1], TF] {
        let q = gen();
        assert_eq!(begin(target, q), GL_NO_ERROR);
        delete(q);
        assert!(!is_query(q), "{target:#x}");
        assert_eq!(current(target), q, "{target:#x}: still the active query");
        for pname in [GL_QUERY_RESULT, GL_QUERY_RESULT_AVAILABLE] {
            assert_eq!(object(q, pname), (77, GL_INVALID_OPERATION), "{target:#x}");
        }
        delete(q); /* an unused name: ignored */
        assert_eq!(current(target), q, "{target:#x}");
        assert_eq!(end(target), GL_NO_ERROR, "{target:#x}");
        assert_eq!(current(target), 0, "{target:#x}");
        assert!(!is_query(q), "{target:#x}");
        assert_eq!(begin(target, q), GL_INVALID_OPERATION, "{target:#x}: a deleted name");
        assert_eq!(end(target), GL_INVALID_OPERATION, "{target:#x}");
    }
}

/// The active query name of the target is non-zero until glEndQuery, so no
/// other query begins on it (the two occlusion targets are one); the other
/// binding point is free.
#[test]
fn the_target_stays_busy_until_end_query() {
    let _rig = Rig::new();
    for (target, same, other) in [(OCCLUSION[0], &OCCLUSION[..], TF), (TF, &[TF][..], OCCLUSION[0])] {
        let (q, next, third) = (gen(), gen(), gen());
        assert_eq!(begin(target, q), GL_NO_ERROR);
        delete(q);
        for &t in same {
            assert_eq!(begin(t, next), GL_INVALID_OPERATION, "{t:#x} while {target:#x} is active");
        }
        assert_eq!(begin(other, q), GL_INVALID_OPERATION, "the deleted name, on a free target");
        assert_eq!(begin(other, third), GL_NO_ERROR);
        assert_eq!(end(other), GL_NO_ERROR);
        assert_eq!(end(target), GL_NO_ERROR);
        assert_eq!(begin(target, next), GL_NO_ERROR);
        assert_eq!(end(target), GL_NO_ERROR);
        delete(next);
        delete(third);
    }
}

/// An occlusion query goes on counting: the draws after the delete carry its
/// handle, and the back end's query ends at glEndQuery.
#[test]
fn a_deleted_active_occlusion_query_counts_until_end_query() {
    let _rig = Rig::new();
    for target in OCCLUSION {
        lock(&CALLS).clear();
        let q = gen();
        assert_eq!(begin(target, q), GL_NO_ERROR);
        draw();
        delete(q);
        draw();
        assert_eq!(end(target), GL_NO_ERROR);
        draw();
        let calls = lock(&CALLS).clone();
        let Call::Begin(h) = calls[0] else { panic!("{calls:?}") };
        assert_ne!(h, 0);
        assert_eq!(calls, [Call::Begin(h), Call::Draw(h), Call::Draw(h), Call::End(h), Call::Draw(0)]);
    }
}

/// The name of an active object is not handed out again, so a new query never
/// shares its state; glEndQuery frees it, with no target left behind.
#[test]
fn the_name_comes_back_only_after_end_query() {
    let _rig = Rig::new();
    for (target, next_target) in [(OCCLUSION[0], TF), (TF, OCCLUSION[1])] {
        let q = gen();
        assert_eq!(begin(target, q), GL_NO_ERROR);
        let rest = gen_the_rest();
        delete(q);
        assert_eq!(gen(), 0, "{target:#x}: the object is still there");
        assert_eq!(end(target), GL_NO_ERROR);
        assert_eq!(gen(), q, "{target:#x}");
        assert!(!is_query(q));
        assert_eq!(begin(next_target, q), GL_NO_ERROR, "a new object, of any target");
        assert_eq!(end(next_target), GL_NO_ERROR);
        for n in rest.into_iter().chain([q]) {
            delete(n);
        }
    }
}

/// The end of the context ends the object too: a context in the same slot has
/// every name and no active query.
#[test]
fn the_end_of_the_context_frees_a_deleted_active_query() {
    let mut rig = Rig::new();
    let names = gen_the_rest().len();
    rig.replace_context();
    let (a, b) = (gen(), gen());
    assert_eq!(begin(OCCLUSION[0], a), GL_NO_ERROR);
    assert_eq!(begin(TF, b), GL_NO_ERROR);
    delete(a);
    delete(b);
    rig.replace_context();
    assert_eq!((current(OCCLUSION[0]), current(TF)), (0, 0));
    assert_eq!(gen_the_rest().len(), names);
}
