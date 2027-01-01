// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! Program objects belong to the share group and transform feedback objects
//! to one context: glLinkProgram is GL_INVALID_OPERATION while any active
//! transform feedback object of any context of the group uses the program,
//! bound or not, paused or not (ES 3.0 2.11.7 and 2.14).
//!
//! The back end is a stand-in; the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_tf_relink_share_group
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesHeap, YakoglBackend, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-tf-relink-share-group".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_ok),
    shutdown: None,
    draw: None,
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

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* on a page, as a back end that lays storage out itself asks */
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

static OSAL: OsalOps = OsalOps {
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

/* ---- contexts --------------------------------------------------------------- */

static SERIAL: Mutex<()> = Mutex::new(());

/// One test at a time, on the stand-ins.
fn rig() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &BACKEND;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
    }
    g
}

/// A context, destroyed when the value goes.
struct Ctx(*mut GlContext);

impl Ctx {
    /// A new context in share group `group` (`GROUP_NONE`: its own), current.
    fn new(group: u8) -> Ctx {
        const SIDE: u32 = 16;
        let mut m = OsalGpuMem::ZERO;
        // SAFETY: a live descriptor of a surface of SIDE x SIDE RGBA8888
        // texels, never freed.
        let c = unsafe {
            assert_eq!(o_gpu_alloc(0, (SIDE * SIDE * 4) as usize, 0, &mut m), 0);
            context::gl_context_create_for_surface(&mut m, SIDE, SIDE, GLES_SURF_RGBA8888, 1, group)
        };
        assert!(!c.is_null(), "no context");
        Ctx(c)
    }

    /// (context slot, share group).
    fn slots(&self) -> (u8, u8) {
        // SAFETY: live until the drop.
        unsafe { ((*self.0).index, (*self.0).group) }
    }

    fn group(&self) -> u8 {
        self.slots().1
    }

    fn current(&self) {
        // SAFETY: live until the drop.
        unsafe { context::gl_context_set_current(self.0) };
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: made by `new`, destroyed once.
        unsafe { context::gl_context_destroy(self.0) };
    }
}

/* ---- GL plumbing ------------------------------------------------------------ */

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn use_program(p: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p) };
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

const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "#version 300 es\nprecision highp float;\nuniform vec4 tint;\nout vec4 c;\n\
                  void main() { c = tint; }\n";
/// The value given to `tint`: a link that succeeds puts the uniform back to 0.
const TINT: f32 = 0.25;

fn link(p: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glLinkProgram(p) };
}

fn linked(p: GLuint) -> bool {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe { glGetProgramiv(p, GL_LINK_STATUS, &mut v) };
    v == 1
}

fn tint(p: GLuint) -> f32 {
    let mut v = [-1.0f32; 4];
    // SAFETY: a NUL-terminated name, and a vec4 out.
    unsafe { glGetUniformfv(p, glGetUniformLocation(p, c"tint".as_ptr()), v.as_mut_ptr()) };
    v[0]
}

/// A linked program that captures gl_Position, with `tint` set to TINT.
fn program() -> GLuint {
    let varyings: [*const c_char; 1] = [c"gl_Position".as_ptr()];
    // SAFETY: plain GL calls; NUL-terminated names.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glTransformFeedbackVaryings(p, 1, varyings.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        glUseProgram(p);
        glUniform4f(glGetUniformLocation(p, c"tint".as_ptr()), TINT, TINT, TINT, TINT);
        glUseProgram(0);
        p
    };
    assert_eq!((linked(p), tint(p), error()), (true, TINT, GL_NO_ERROR), "the program");
    p
}

/// The current context begins a capture with `p` on its bound transform
/// feedback object.
fn begin(p: GLuint) {
    use_program(p);
    let mut b = 0;
    // SAFETY: plain GL calls; one name out, and no initial data.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 256, core::ptr::null(), GL_STATIC_DRAW);
        glBeginTransformFeedback(GL_POINTS);
    }
    assert_eq!(error(), GL_NO_ERROR, "begin");
}

fn pause() {
    // SAFETY: a plain GL call.
    unsafe { glPauseTransformFeedback() };
    assert_eq!(error(), GL_NO_ERROR, "pause");
}

fn end() {
    // SAFETY: a plain GL call.
    unsafe { glEndTransformFeedback() };
    assert_eq!(error(), GL_NO_ERROR, "end");
}

fn bind_feedback(id: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, id) };
    assert_eq!(error(), GL_NO_ERROR, "bind");
}

/// The current context may not link `p`, and the last link stays.
fn refused(p: GLuint) {
    link(p);
    assert_eq!(error(), GL_INVALID_OPERATION, "a capture uses the program");
    assert_eq!((linked(p), tint(p)), (true, TINT), "the link result is unchanged");
    assert_eq!(error(), GL_NO_ERROR);
}

/// The current context links `p` anew.
fn links(p: GLuint) {
    link(p);
    assert_eq!(error(), GL_NO_ERROR, "no capture uses the program");
    assert_eq!((linked(p), tint(p)), (true, 0.0), "linked anew");
}

/* ---- the tests -------------------------------------------------------------- */

#[test]
fn a_capture_in_another_context_holds_the_link() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let b = Ctx::new(a.group());
    begin(p);

    a.current();
    refused(p);
    b.current();
    end();
    a.current();
    links(p);
}

/// The linking context has the higher slot: the slots before it are asked too.
#[test]
fn a_capture_in_an_earlier_context_holds_the_link() {
    let _rig = rig();
    let b = Ctx::new(GROUP_NONE);
    let p = program();
    let a = Ctx::new(b.group());
    assert!(b.slots().0 < a.slots().0);
    b.current();
    begin(p);

    a.current();
    refused(p);
    b.current();
    end();
    a.current();
    links(p);
}

#[test]
fn a_paused_capture_holds_the_link_bound_or_not() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let b = Ctx::new(a.group());
    let mut id = 0;
    // SAFETY: one name out.
    unsafe { glGenTransformFeedbacks(1, &mut id) };
    bind_feedback(id);
    begin(p);
    pause();

    a.current();
    refused(p);

    /* the paused object is no longer the bound one, and the program no longer
     * the current one */
    b.current();
    bind_feedback(0);
    use_program(0);
    a.current();
    refused(p);

    b.current();
    bind_feedback(id);
    end();
    a.current();
    links(p);
}

#[test]
fn another_group_with_the_same_number_is_not_affected() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let b = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), b.group());
    let q = program();
    assert_eq!(p, q, "one number in both groups, or this proves nothing");
    begin(q);

    a.current();
    links(p);
    b.current();
    refused(q);
    end();
}

#[test]
fn a_destroyed_context_no_longer_holds_the_link() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let b = Ctx::new(a.group());
    let slot = b.slots().0;
    begin(p);
    a.current();
    refused(p);

    drop(b);
    a.current();
    links(p);

    /* nor does the next context of that slot */
    let b = Ctx::new(a.group());
    assert_eq!(b.slots().0, slot);
    a.current();
    links(p);
}
