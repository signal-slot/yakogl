// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A program object that an active transform feedback object uses, paused or
//! not, bound or not, in any context of the share group, is only flagged by
//! glDeleteProgram: a resumed capture needs it (ES 3.0 2.15.2 wants the same
//! program active again). It goes when the last such capture and the last
//! "current" use (2.12.3, appendix D) have gone.
//!
//! The back end is a stand-in that keeps the fragment uniform of the last
//! draw, which tells the programs apart; the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_tf_delete_program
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
use yakogl::backend::{GlesDraw, GlesHeap, YakoglBackend, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

/// The first word of the last draw's fragment uniforms.
static SEEN: Mutex<Option<f32>> = Mutex::new(None);

fn seen() -> MutexGuard<'static, Option<f32>> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a live job.
    let d = unsafe { &*d };
    if d.fs_uniform_cpu.is_null() || d.fs_uniform_dwords == 0 {
        return -1; /* the draw raises a GL error, and `draw` sees no value */
    }
    // SAFETY: the core's block of `fs_uniform_dwords` words.
    *seen() = Some(unsafe { *(d.fs_uniform_cpu as *const f32) });
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-tf-delete-program".as_ptr() as *const c_char,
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

fn is_program(p: GLuint) -> bool {
    // SAFETY: a plain GL call.
    unsafe { glIsProgram(p) == GL_TRUE_B }
}

fn is_shader(s: GLuint) -> bool {
    // SAFETY: a plain GL call.
    unsafe { glIsShader(s) == GL_TRUE_B }
}

/// GL_DELETE_STATUS of program `p`.
fn flagged(p: GLuint) -> bool {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe { glGetProgramiv(p, GL_DELETE_STATUS, &mut v) };
    v == 1
}

fn delete(p: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glDeleteProgram(p) };
}

fn use_program(p: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p) };
}

fn current_program() -> GLuint {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(GL_CURRENT_PROGRAM, &mut v) };
    v as GLuint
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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// A linked program whose uniform is `tint`, and its two shaders. The
/// context's current program is what it was before.
fn program(tint: f32) -> (GLuint, [GLuint; 2]) {
    let shaders = [shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS)];
    let before = current_program();
    let mut ok = 0;
    // SAFETY: plain GL calls; NUL-terminated names.
    let p = unsafe {
        let p = glCreateProgram();
        for s in shaders {
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        glUseProgram(p);
        glUniform4f(glGetUniformLocation(p, c"tint".as_ptr()), tint, tint, tint, tint);
        glUseProgram(before);
        p
    };
    assert_eq!((ok, error()), (1, GL_NO_ERROR), "the program");
    (p, shaders)
}

/* ---- transform feedback ----------------------------------------------------- */

fn is_linked(p: GLuint) -> bool {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe { glGetProgramiv(p, GL_LINK_STATUS, &mut v) };
    v == 1
}

/// A linked program that captures gl_Position, whose uniform is `tint`.
fn capturing_program(tint: f32) -> (GLuint, [GLuint; 2]) {
    let (p, shaders) = program(tint);
    let varyings: [*const c_char; 1] = [c"gl_Position".as_ptr()];
    let before = current_program();
    // SAFETY: plain GL calls; NUL-terminated names.
    unsafe {
        glTransformFeedbackVaryings(p, 1, varyings.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        glUseProgram(p);
        glUniform4f(glGetUniformLocation(p, c"tint".as_ptr()), tint, tint, tint, tint);
        glUseProgram(before);
    }
    assert_eq!((is_linked(p), error()), (true, GL_NO_ERROR), "the program");
    (p, shaders)
}

/// The floats of a capture buffer: two draws of the four points of QUAD.
const FLOATS: usize = 32;

/// The current context begins a capture with `p` on its bound transform
/// feedback object: the buffer.
fn begin(p: GLuint) -> GLuint {
    use_program(p);
    let mut b = 0;
    // SAFETY: plain GL calls; one name out, and no initial data.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, (FLOATS * 4) as GLsizeiptr, core::ptr::null(), GL_STATIC_DRAW);
        glBeginTransformFeedback(GL_POINTS);
    }
    assert_eq!(error(), GL_NO_ERROR, "begin");
    b
}

/// A capture of `p`, paused, and no program current.
fn paused(p: GLuint) {
    begin(p);
    pause();
    use_program(0);
}

fn pause() {
    // SAFETY: a plain GL call.
    unsafe { glPauseTransformFeedback() };
    assert_eq!(error(), GL_NO_ERROR, "pause");
}

fn resume() {
    // SAFETY: a plain GL call.
    unsafe { glResumeTransformFeedback() };
    assert_eq!(error(), GL_NO_ERROR, "resume");
}

fn end() {
    // SAFETY: a plain GL call.
    unsafe { glEndTransformFeedback() };
    assert_eq!(error(), GL_NO_ERROR, "end");
}

fn feedback() -> GLuint {
    let mut id = 0;
    // SAFETY: one name out.
    unsafe { glGenTransformFeedbacks(1, &mut id) };
    id
}

fn bind_feedback(id: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindTransformFeedback(GL_TRANSFORM_FEEDBACK, id) };
    assert_eq!(error(), GL_NO_ERROR, "bind");
}

/// Four points of QUAD: the tint the back end is given.
fn draw_points() -> f32 {
    *seen() = None;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 16, 16);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_POINTS, 0, 4);
    }
    assert_eq!(error(), GL_NO_ERROR, "draw");
    seen().expect("the draw reached the back end")
}

fn captured(b: GLuint) -> [f32; FLOATS] {
    let mut out = [0.0; FLOATS];
    // SAFETY: the mapping holds FLOATS floats, as `begin` sized the buffer.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, b);
        let m = glMapBufferRange(GL_ARRAY_BUFFER, 0, (FLOATS * 4) as GLsizeiptr, GL_MAP_READ_BIT);
        assert!(!m.is_null(), "map");
        core::ptr::copy_nonoverlapping(m.cast::<f32>(), out.as_mut_ptr(), FLOATS);
        glUnmapBuffer(GL_ARRAY_BUFFER);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
    }
    assert_eq!(error(), GL_NO_ERROR, "read the capture");
    out
}

/// A new program made while `old` is flagged: it has its own slot, and no
/// capture holds its link.
fn new_program_beside(old: GLuint) -> GLuint {
    let (new, _) = program(0.75);
    assert_eq!(current_program(), 0, "the callers have left their programs");
    // SAFETY: plain GL calls; a NUL-terminated name.
    unsafe {
        glLinkProgram(new);
        assert_eq!(error(), GL_NO_ERROR, "no capture uses the new program");
        /* the link has put the uniform back to 0 */
        glUseProgram(new);
        glUniform4f(glGetUniformLocation(new, c"tint".as_ptr()), 0.75, 0.75, 0.75, 0.75);
        glUseProgram(0);
    }
    assert!(is_linked(new));
    assert_ne!(new, old, "a program a capture uses keeps its slot");
    new
}

/// `p` is destroyed, and its slot is the next one handed out.
fn gone(p: GLuint) {
    assert!(!is_program(p), "destroyed");
    assert_eq!(program(0.5).0, p, "its slot is free again");
    assert_eq!(error(), GL_NO_ERROR);
}

fn kept(p: GLuint) {
    assert!(is_program(p) && flagged(p), "flagged, not destroyed");
    assert_eq!(error(), GL_NO_ERROR);
}

/* ---- the tests -------------------------------------------------------------- */

#[test]
fn a_paused_capture_keeps_a_deleted_program_until_its_end() {
    let _rig = rig();
    let _a = Ctx::new(GROUP_NONE);
    let (p, shaders) = capturing_program(0.25);
    paused(p);
    for s in shaders {
        // SAFETY: a plain GL call.
        unsafe { glDeleteShader(s) };
    }
    delete(p);
    new_program_beside(p);
    kept(p);
    delete(p);
    kept(p);
    assert!(shaders.iter().all(|s| is_shader(*s)));

    end();
    assert!(!shaders.iter().any(|s| is_shader(*s)), "the flagged shaders go with it");
    gone(p);
}

#[test]
fn a_capture_in_another_context_keeps_a_deleted_program() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    let b = Ctx::new(a.group());
    paused(p);

    a.current();
    delete(p);
    new_program_beside(p);
    kept(p);
    b.current();
    kept(p);
    end();
    assert!(!is_program(p));
    a.current();
    gone(p);
}

#[test]
fn a_resumed_capture_draws_with_the_flagged_program() {
    let _rig = rig();
    let _a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    let buffer = begin(p);
    assert_eq!(draw_points(), 0.25);
    pause();
    use_program(0);
    delete(p);
    let new = new_program_beside(p);
    use_program(new);
    assert_eq!(draw_points(), 0.75);

    use_program(p);
    resume();
    assert_eq!(draw_points(), 0.25);
    let words = captured(buffer);
    assert_eq!((&words[..16], &words[16..]), (&QUAD[..], &QUAD[..]), "both draws captured");

    end();
    kept(p); /* it is still current */
    assert_eq!(draw_points(), 0.25);
    use_program(0);
    assert!(!is_program(p), "gone when both uses have gone");
}

#[test]
fn a_deleted_program_goes_with_the_last_of_its_captures() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    let id = feedback();
    paused(p);
    bind_feedback(id);
    paused(p);
    let b = Ctx::new(a.group());
    paused(p);
    a.current();
    delete(p);

    end();
    kept(p);
    b.current();
    end();
    kept(p);
    a.current();
    bind_feedback(0);
    end();
    gone(p);
}

#[test]
fn an_active_feedback_object_cannot_be_deleted_from_under_its_program() {
    let _rig = rig();
    let _a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    let id = feedback();
    bind_feedback(id);
    paused(p);
    bind_feedback(0);
    delete(p);

    // SAFETY: one name in.
    unsafe { glDeleteTransformFeedbacks(1, &id) };
    assert_eq!(error(), GL_INVALID_OPERATION, "the object is active");
    kept(p);
    bind_feedback(id);
    end();
    // SAFETY: one name in.
    unsafe { glDeleteTransformFeedbacks(1, &id) };
    gone(p);
}

#[test]
fn a_destroyed_context_ends_the_use_its_paused_captures_made() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    let (q, _) = capturing_program(0.5);
    let b = Ctx::new(a.group());
    let slot = b.slots().0;
    /* p on an object that is not bound, q on the bound one and current */
    let id = feedback();
    bind_feedback(id);
    paused(p);
    bind_feedback(0);
    begin(q);
    pause();
    a.current();
    delete(p);
    delete(q);
    kept(p);
    kept(q);

    drop(b);
    a.current();
    assert!(!is_program(p) && !is_program(q), "no context uses them any more");
    let (x, _) = program(0.75);
    let (y, _) = program(0.75);
    assert_eq!((x, y), (p, q), "their slots are free again");

    /* the next context of that slot holds nothing */
    let b = Ctx::new(a.group());
    assert_eq!(b.slots().0, slot);
    a.current();
    delete(x);
    assert!(!is_program(x));
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_destroyed_context_leaves_a_program_another_capture_uses() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    paused(p);
    let b = Ctx::new(a.group());
    paused(p);
    delete(p);
    drop(b);
    a.current();
    kept(p);
    end();
    gone(p);
}

#[test]
fn a_capture_in_another_group_does_not_keep_the_same_number() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = capturing_program(0.25);
    let b = Ctx::new(GROUP_NONE);
    let (q, _) = capturing_program(0.75);
    assert_eq!(p, q, "one number in both groups, or this proves nothing");
    paused(q);

    a.current();
    delete(p);
    gone(p);
    b.current();
    assert!(is_program(q) && !flagged(q));
    end();
}

#[test]
fn without_a_capture_a_program_goes_as_before() {
    let _rig = rig();
    let _a = Ctx::new(GROUP_NONE);
    /* a capture that has ended holds nothing */
    let (p, _) = capturing_program(0.25);
    paused(p);
    end();
    delete(p);
    gone(p);

    let (q, _) = capturing_program(0.5);
    use_program(q);
    delete(q);
    kept(q);
    use_program(0);
    gone(q);
}
