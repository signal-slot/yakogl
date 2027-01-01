// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! Program objects belong to the share group, and "current" to the context
//! (ES 3.0 2.12.3 and appendix D): a program that is current in any context
//! of the group is only flagged by glDeleteProgram, and it goes when the last
//! of those contexts leaves it or is destroyed.
//!
//! The back end is a stand-in that keeps the fragment uniform of the last
//! draw, which tells the programs apart; the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_program_share_group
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
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::draw::*;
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
    name: c"es3-program-share-group".as_ptr() as *const c_char,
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

/// Draw with the program the current context already uses: the tint the back
/// end is given.
fn draw() -> f32 {
    *seen() = None;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 16, 16);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(error(), GL_NO_ERROR, "draw");
    seen().expect("the draw reached the back end")
}

/* ---- the tests -------------------------------------------------------------- */

/// (a)
#[test]
fn a_program_current_in_another_context_still_draws_after_its_deletion() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (old, _) = program(0.25);
    let b = Ctx::new(a.group());
    use_program(old);
    assert_eq!(draw(), 0.25);

    a.current();
    delete(old);
    let (new, _) = program(0.75);
    b.current();
    assert_eq!(draw(), 0.25, "the draw uses the program that is current here, not the one made after it");
    assert_ne!(new, old, "a program in use keeps its name");
    assert_eq!(current_program(), old);
    use_program(new);
    assert_eq!(draw(), 0.75);
    assert_eq!(error(), GL_NO_ERROR);
}

/// (b)
#[test]
fn a_flagged_program_is_a_program_in_the_whole_group_until_it_is_left() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = program(0.25);
    let b = Ctx::new(a.group());
    use_program(p);
    assert!(!flagged(p));

    a.current();
    delete(p);
    assert!(is_program(p) && flagged(p), "in the context that deletes it");
    delete(p);
    assert!(is_program(p) && flagged(p), "a second delete changes nothing");
    b.current();
    assert!(is_program(p) && flagged(p), "in the context that uses it");
    use_program(p);
    assert!(is_program(p), "using it again does not leave it");

    use_program(0);
    assert!(!is_program(p), "gone when it is left");
    a.current();
    assert!(!is_program(p), "for the whole group");
    assert_eq!(error(), GL_NO_ERROR);
}

/// (c)
#[test]
fn a_program_current_in_two_contexts_goes_with_the_last_of_them() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = program(0.25);
    use_program(p);
    let b = Ctx::new(a.group());
    use_program(p);

    a.current();
    delete(p);
    use_program(0);
    assert!(is_program(p) && flagged(p), "the other context still uses it");
    let (other, _) = program(0.75);
    b.current();
    assert_eq!(draw(), 0.25);
    assert_ne!(other, p);

    use_program(other);
    assert!(!is_program(p));
    assert_eq!(draw(), 0.75);
    assert_eq!(program(0.5).0, p, "its slot is free again");
    assert_eq!(error(), GL_NO_ERROR);
}

/// (d)
#[test]
fn a_destroyed_context_lets_go_of_its_flagged_program() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = program(0.25);
    let (kept, _) = program(0.5);
    let b = Ctx::new(a.group());
    use_program(p);
    a.current();
    delete(p);
    assert!(is_program(p));
    drop(b);
    a.current();
    assert!(!is_program(p), "no context uses it any more");
    assert_eq!(program(0.75).0, p, "its slot is free again");

    /* a program that is not flagged stays, and the slot's next context does
     * not count as one that uses it */
    let b = Ctx::new(a.group());
    use_program(kept);
    drop(b);
    a.current();
    assert!(is_program(kept) && !flagged(kept));
    let _b = Ctx::new(a.group());
    a.current();
    delete(kept);
    assert!(!is_program(kept));
    assert_eq!(error(), GL_NO_ERROR);
}

/// (d), with the program current in the context that stays as well.
#[test]
fn a_destroyed_context_leaves_a_program_another_one_uses() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = program(0.25);
    use_program(p);
    let b = Ctx::new(a.group());
    use_program(p);
    delete(p);
    drop(b);
    a.current();
    assert!(is_program(p) && flagged(p));
    assert_eq!(draw(), 0.25);
    use_program(0);
    assert!(!is_program(p));
    assert_eq!(error(), GL_NO_ERROR);
}

/// (e)
#[test]
fn flagged_shaders_go_with_the_flagged_program() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    /* left by glUseProgram, then by the destruction of the context */
    for destroy in [false, true] {
        a.current();
        let (p, shaders) = program(0.25);
        let b = Ctx::new(a.group());
        use_program(p);
        a.current();
        for s in shaders {
            // SAFETY: a plain GL call.
            unsafe { glDeleteShader(s) };
        }
        delete(p);
        assert!(shaders.iter().all(|s| is_shader(*s)), "attached to a program that is in use");
        b.current();
        if destroy {
            drop(b);
        } else {
            use_program(0);
        }
        a.current();
        assert!(!is_program(p));
        assert!(!shaders.iter().any(|s| is_shader(*s)), "destroy: {destroy}");
        assert_eq!(error(), GL_NO_ERROR);
    }
}

/// (f)
#[test]
fn another_group_with_the_same_number_is_not_affected() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let (p, _) = program(0.25);
    let b = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), b.group());
    let (q, _) = program(0.75);
    assert_eq!(p, q, "one number in both groups, or this proves nothing");
    use_program(q);

    a.current();
    delete(p);
    assert!(!is_program(p), "the other group's use of its own program does not hold this one");
    b.current();
    assert!(is_program(q) && !flagged(q));
    assert_eq!(draw(), 0.75);
    assert_eq!(error(), GL_NO_ERROR);
}
