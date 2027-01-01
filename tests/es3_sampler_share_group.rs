// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Sampler objects belong to the share group (ES 3.0 2.6.1 and appendix D;
//! issue #31166), and their bindings to the context:
//!
//! - a sampler made in one context is seen, bound and changed in another one
//!   of the group, and a draw there samples with it;
//! - another group does not see it;
//! - a deletion takes the name away for the whole group and unbinds it in the
//!   current context only: a context that still has it bound goes on sampling
//!   with it, and the name is not given out again before that context lets go
//!   (ES 3.0 D.1.2);
//! - a context slot and a group slot that are used again hold no sampler and
//!   no binding of the ones before.
//!
//! The back end is a stand-in that keeps the texture bind of the last draw;
//! the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_sampler_share_group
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
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

/// What a draw's texture bind says of the sampler state.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sampled {
    mag_linear: bool,
    compare_op: u8,
    lod: (f32, f32),
}

/// The first texture bind of the last draw.
static SEEN: Mutex<Option<Sampled>> = Mutex::new(None);

fn seen() -> MutexGuard<'static, Option<Sampled>> {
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
    if d.num_textures == 0 {
        return -1; /* the draw raises a GL error, and `draw` sees no bind */
    }
    let t = &d.textures[0];
    *seen() = Some(Sampled { mag_linear: t.linear_filter != 0, compare_op: t.compare_op, lod: t.lod_range() });
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-sampler-share-group".as_ptr() as *const c_char,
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

fn gen() -> GLuint {
    let mut s = 0;
    // SAFETY: room for one name.
    unsafe { glGenSamplers(1, &mut s) };
    assert_ne!(s, 0);
    s
}

fn delete(s: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteSamplers(1, &s) };
}

fn is_sampler(s: GLuint) -> bool {
    // SAFETY: a plain GL call.
    unsafe { glIsSampler(s) == GL_TRUE_B }
}

fn bind(unit: GLuint, s: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindSampler(unit, s) };
}

/// GL_SAMPLER_BINDING of `unit`.
fn bound(unit: GLuint) -> GLuint {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glGetIntegerv(GL_SAMPLER_BINDING, &mut v);
        glActiveTexture(GL_TEXTURE0);
    }
    v as GLuint
}

fn set(s: GLuint, pname: GLenum, v: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glSamplerParameteri(s, pname, v as GLint) };
}

fn get(s: GLuint, pname: GLenum) -> GLenum {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe { glGetSamplerParameteriv(s, pname, &mut v) };
    v as GLenum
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

const VS: &str = "#version 300 es\nin vec4 p;\nout vec2 v;\nvoid main() { v = p.xy; gl_Position = p; }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nuniform sampler2D s;\nin vec2 v;\nout vec4 c;\n\
                  void main() { c = texture(s, v); }\n";

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// A program that samples unit 0 and a NEAREST texture, objects of the group.
fn scene() -> (GLuint, GLuint) {
    let texels = [0u8; 4 * 4 * 4];
    let (mut t, mut ok) = (0, 0);
    // SAFETY: plain GL calls; `texels` is a 4x4 RGBA image.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let px = texels.as_ptr() as *const c_void;
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
        for filter in [GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER] {
            glTexParameteri(GL_TEXTURE_2D, filter, GL_NEAREST as GLint);
        }
        p
    };
    assert_eq!((ok, error()), (1, GL_NO_ERROR), "the scene");
    (p, t)
}

/// Draw with the scene's objects in the current context: what the back end is
/// told of the sampler state on unit 0.
fn draw((program, texture): (GLuint, GLuint)) -> Sampled {
    *seen() = None;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 16, 16);
        glUseProgram(program);
        glBindTexture(GL_TEXTURE_2D, texture);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(error(), GL_NO_ERROR, "draw");
    seen().expect("the draw reached the back end")
}

/// The texture's own state, no sampler bound: GL's default LODs, which reach
/// a back end within the levels a texture can have.
const OWN: Sampled = Sampled { mag_linear: false, compare_op: 16, lod: (-127.0, 127.0) };
/// The state [`configure`] gives a sampler.
const SET: Sampled = Sampled { mag_linear: true, compare_op: 16, lod: (1.0, 3.0) };

/// Give sampler `s` a state no texture here has.
fn configure(s: GLuint) {
    set(s, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    set(s, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    set(s, GL_TEXTURE_MIN_LOD, 1);
    set(s, GL_TEXTURE_MAX_LOD, 3);
    assert_eq!(error(), GL_NO_ERROR, "configure");
}

/* ---- the tests -------------------------------------------------------------- */

#[test]
fn a_sampler_is_seen_bound_and_changed_in_the_whole_group() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let scene = scene();
    let s = gen();
    configure(s);
    bind(0, s);

    let _b = Ctx::new(a.group());
    assert!(is_sampler(s), "the other context sees the name");
    assert_eq!(get(s, GL_TEXTURE_MAG_FILTER), GL_LINEAR, "and the parameters");
    assert_eq!(bound(0), 0, "the binding is the first context's own");
    assert_eq!(draw(scene), OWN);
    bind(0, s);
    assert_eq!((error(), bound(0)), (GL_NO_ERROR, s));
    assert_eq!(draw(scene), SET, "a draw samples with the other context's sampler");
    assert_ne!(gen(), s, "the name is taken in the whole group");

    /* a change made here reaches the draws of the context that made the sampler */
    set(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    set(s, GL_TEXTURE_MAX_LOD, 7);
    bind(0, 0);
    assert_eq!(draw(scene), OWN);
    a.current();
    assert_eq!(get(s, GL_TEXTURE_MAG_FILTER), GL_NEAREST);
    assert_eq!(bound(0), s, "unbinding it in the other context changed nothing here");
    assert_eq!(draw(scene), Sampled { mag_linear: false, lod: (1.0, 7.0), ..SET });
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_sampler_outlives_the_context_that_made_it() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let b = Ctx::new(a.group());
    a.current();
    let s = gen();
    configure(s);
    bind(3, s);
    drop(a);
    b.current();
    assert!(is_sampler(s), "the group has a context left");
    assert_eq!(get(s, GL_TEXTURE_MIN_LOD), 1);
    delete(s);
    assert!(!is_sampler(s));
    assert_eq!(gen(), s, "the context that went holds the object no more");
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn another_group_does_not_see_it() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let s = gen();
    configure(s);
    let b = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), b.group());
    assert!(!is_sampler(s));
    bind(0, s);
    assert_eq!((error(), bound(0)), (GL_INVALID_OPERATION, 0), "no such name in this group");
    set(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    assert_eq!(error(), GL_INVALID_OPERATION);
    delete(s);
    /* the same number is another object here */
    assert_eq!(gen(), s);
    set(s, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    assert_eq!(error(), GL_NO_ERROR);
    a.current();
    assert!(is_sampler(s));
    assert_eq!((get(s, GL_TEXTURE_MAG_FILTER), get(s, GL_TEXTURE_WRAP_S)), (GL_LINEAR, GL_REPEAT));
}

#[test]
fn a_deletion_is_seen_by_the_group_and_unbinds_in_the_current_context_only() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let scene = scene();
    let s = gen();
    configure(s);
    bind(0, s);
    bind(4, s);
    let b = Ctx::new(a.group());
    bind(0, s);
    bind(5, s);

    a.current();
    delete(s);
    assert_eq!((bound(0), bound(4)), (0, 0), "unbound in the context that deletes it");
    assert_eq!(draw(scene), OWN);
    assert!(!is_sampler(s));
    let other = gen();
    assert_ne!(other, s, "the object is in use, so its name is not given out again");

    b.current();
    assert!(!is_sampler(s), "the name is gone here too");
    assert_eq!((bound(0), bound(5)), (s, s), "the binding of this context stays");
    assert_eq!(draw(scene), SET, "and the draw samples with the object");
    set(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    assert_eq!(error(), GL_INVALID_OPERATION, "no name to change it by");
    bind(1, s);
    assert_eq!((error(), bound(1)), (GL_INVALID_OPERATION, 0), "or to bind it by");
    delete(s);
    assert_eq!(draw(scene), SET, "a second delete names nothing");

    /* the last binding goes: the object with it, and the name is free */
    bind(0, 0);
    assert_ne!(gen(), s, "unit 5 still holds it");
    bind(5, other);
    assert_eq!(gen(), s);
    assert_eq!(get(s, GL_TEXTURE_MAG_FILTER), GL_LINEAR, "a new object of the defaults");
    assert_eq!(get(s, GL_TEXTURE_MIN_FILTER), GL_NEAREST_MIPMAP_LINEAR);
    assert_eq!((bound(0), bound(5)), (0, other));
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_context_that_goes_lets_go_of_a_deleted_sampler() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let s = gen();
    let b = Ctx::new(a.group());
    bind(2, s);
    a.current();
    delete(s);
    assert_ne!(gen(), s);
    drop(b);
    a.current();
    assert_eq!(gen(), s, "no context holds the deleted object any more");
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_reused_context_slot_holds_no_old_binding() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let scene = scene();
    let s = gen();
    configure(s);
    let b = Ctx::new(a.group());
    let slots = b.slots();
    bind(0, s);
    bind(7, s);
    drop(b);
    let b = Ctx::new(a.group());
    assert_eq!(b.slots(), slots, "the slot is used again, or this proves nothing");
    assert_eq!((bound(0), bound(7)), (0, 0));
    assert_eq!(draw(scene), OWN);
    assert!(is_sampler(s), "the group kept its sampler");
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_reused_group_slot_holds_no_old_sampler() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let slots = a.slots();
    let s = gen();
    configure(s);
    bind(0, s);
    drop(a);
    let a = Ctx::new(GROUP_NONE);
    assert_eq!(a.slots(), slots, "the slots are used again, or this proves nothing");
    assert!(!is_sampler(s));
    assert_eq!(bound(0), 0);
    assert_eq!(gen(), s, "the names start anew");
    assert_eq!(get(s, GL_TEXTURE_MAG_FILTER), GL_LINEAR);
    assert_eq!(get(s, GL_TEXTURE_MIN_FILTER), GL_NEAREST_MIPMAP_LINEAR, "with the defaults");
    assert_eq!(error(), GL_NO_ERROR);
}
