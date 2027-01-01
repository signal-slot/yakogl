// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A texture deleted in one context of a share group lives on for the others
//! (ES 3.0 D.1.1 to D.1.3):
//!
//! - the name goes at once, in the whole group, and so do the bindings of the
//!   context that deletes it;
//! - a unit of another context keeps the object: a draw there samples the old
//!   texels, whatever is made under the next free name or under the same one;
//! - the storage is given back when the last holder lets go, a unit or a
//!   framebuffer of any context of the group, or when that context goes;
//! - another share group neither keeps the object nor loses its own.
//!
//! The back end is a stand-in that keeps the texture bind of the last draw;
//! the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_texture_share_group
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
use yakogl::gl::context::{self, GlContext, GROUP_NONE, MAX_TEXTURES};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::high_water::{self, Table};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

/// What the first texture bind of a draw names.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sampled {
    /// The storage's address.
    base: u64,
    /// Its first texel; every texture here is of one value.
    texel: [u8; 4],
    incomplete: bool,
}

/// The first texture bind of the last draw.
static SEEN: Mutex<Option<Sampled>> = Mutex::new(None);
/// The addresses of the storages given back, in order.
static FREED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn seen() -> MutexGuard<'static, Option<Sampled>> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// How often the storage at `base` was given back.
fn frees(base: u64) -> usize {
    // SAFETY: a plain GL call; the OSAL may keep a free until the GPU is done.
    unsafe { glFinish() };
    FREED.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|&&b| b == base).count()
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
    /* the stand-in's GPU addresses are CPU addresses, never unmapped */
    // SAFETY: a texture's storage holds at least one RGBA8 texel.
    let texel = if t.incomplete != 0 { [0; 4] } else { unsafe { *(t.base_gpu as *const [u8; 4]) } };
    *seen() = Some(Sampled { base: t.base_gpu, texel, incomplete: t.incomplete != 0 });
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-texture-share-group".as_ptr() as *const c_char,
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
unsafe extern "C" fn o_gpu_free(m: *mut OsalGpuMem) -> i32 {
    /* noted and overwritten, and not handed out again: a draw that still
     * names it is seen */
    // SAFETY: a live allocation of `o_gpu_alloc`, whose block is leaked.
    unsafe {
        core::ptr::write_bytes((*m).cpu as *mut u8, 0xdd, (*m).size);
        FREED.lock().unwrap_or_else(|e| e.into_inner()).push((*m).gpu);
    }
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
    /* the Mali-G31's programs: the arch-10 compile has no look-up of an array */
    #[cfg(feature = "gpu-mali")]
    yakogl::shaderc::online::mali_codegen::set_arch7_gpu(0x7093_0000);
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

/// A kind of texture: its target, its binding query, its sampler in a shader.
#[derive(Clone, Copy)]
struct Kind {
    target: GLenum,
    binding: GLenum,
    sampler: &'static str,
    coord: &'static str,
}

const D2: Kind = Kind { target: GL_TEXTURE_2D, binding: GL_TEXTURE_BINDING_2D, sampler: "sampler2D", coord: "v.xy" };
const CUBE: Kind =
    Kind { target: GL_TEXTURE_CUBE_MAP, binding: GL_TEXTURE_BINDING_CUBE_MAP, sampler: "samplerCube", coord: "v" };
const ARRAY: Kind =
    Kind { target: GL_TEXTURE_2D_ARRAY, binding: GL_TEXTURE_BINDING_2D_ARRAY, sampler: "sampler2DArray", coord: "v" };
const D3: Kind = Kind { target: GL_TEXTURE_3D, binding: GL_TEXTURE_BINDING_3D, sampler: "sampler3D", coord: "v" };
const KINDS: [Kind; 4] = [D2, CUBE, ARRAY, D3];

fn gen() -> GLuint {
    let mut t = 0;
    // SAFETY: room for one name.
    unsafe { glGenTextures(1, &mut t) };
    assert_ne!(t, 0);
    t
}

fn delete(t: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteTextures(1, &t) };
}

fn is_texture(t: GLuint) -> bool {
    // SAFETY: a plain GL call.
    unsafe { glIsTexture(t) == GL_TRUE_B }
}

fn bind_at(k: Kind, unit: GLuint, t: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glBindTexture(k.target, t);
        glActiveTexture(GL_TEXTURE0);
    }
}

fn bind(k: Kind, t: GLuint) {
    bind_at(k, 0, t);
}

/// What `unit` has bound.
fn bound_at(k: Kind, unit: GLuint) -> GLuint {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + unit);
        glGetIntegerv(k.binding, &mut v);
        glActiveTexture(GL_TEXTURE0);
    }
    v as GLuint
}

fn bound(k: Kind) -> GLuint {
    bound_at(k, 0)
}

/// Give the texture bound on unit 0 an image whose every byte is `v`.
fn fill(k: Kind, v: u8) {
    let texels = [v; 4 * 4 * 2 * 4];
    let px = texels.as_ptr() as *const c_void;
    let (f, ty) = (GL_RGBA, GL_UNSIGNED_BYTE);
    // SAFETY: plain GL calls; `texels` is two 4x4 RGBA images.
    unsafe {
        match k.target {
            GL_TEXTURE_2D => glTexImage2D(k.target, 0, f as GLint, 4, 4, 0, f, ty, px),
            GL_TEXTURE_CUBE_MAP => {
                for face in 0..6 {
                    glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, 0, f as GLint, 4, 4, 0, f, ty, px);
                }
            }
            _ => glTexImage3D(k.target, 0, GL_RGBA8 as GLint, 4, 4, 2, 0, f, ty, px),
        }
        for filter in [GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER] {
            glTexParameteri(k.target, filter, GL_NEAREST as GLint);
        }
    }
    assert_eq!(error(), GL_NO_ERROR, "the image");
}

/// A new texture of `v`, bound on unit 0.
fn texture(k: Kind, v: u8) -> GLuint {
    let t = gen();
    bind(k, t);
    fill(k, v);
    t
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

/// A program of the group that samples unit 0.
fn program(k: Kind) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nout vec3 v;\nvoid main() { v = p.xyz; gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {} s;\nin vec3 v;\nout vec4 c;\n\
         void main() {{ c = texture(s, {}); }}\n",
        k.sampler, k.coord
    );
    let mut ok = 0;
    // SAFETY: plain GL calls.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        p
    };
    assert_eq!((ok, error()), (1, GL_NO_ERROR), "the program");
    p
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Draw with what is bound on unit 0 of the current context.
fn draw(program: GLuint) -> Sampled {
    *seen() = None;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 16, 16);
        glUseProgram(program);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(error(), GL_NO_ERROR, "draw");
    seen().expect("the draw reached the back end")
}

/// A framebuffer of the current context with 2D texture `t` attached, left
/// unbound.
fn framebuffer_with(t: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    assert_eq!(error(), GL_NO_ERROR, "the framebuffer");
    fb
}

fn delete_framebuffer(fb: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteFramebuffers(1, &fb) };
}

/// The texture slots share group `group` has in use.
fn in_use(group: u8) -> usize {
    high_water::live(Table::Textures, group)
}

const OLD: u8 = 0x40;
const NEW: u8 = 0xa0;

/* ---- the tests -------------------------------------------------------------- */

/// B has a texture bound, A deletes it and makes another one.
fn a_deleted_texture_is_still_sampled(k: Kind) {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program(k);
    let old = texture(k, OLD);
    let b = Ctx::new(a.group());
    bind(k, old);
    let before = draw(p);
    assert_eq!((before.texel, before.incomplete), ([OLD; 4], false));

    a.current();
    delete(old);
    let new = texture(k, NEW);
    assert_eq!(draw(p).texel, [NEW; 4], "A samples its new texture");

    b.current();
    assert_eq!(draw(p), before, "B still samples the deleted texture's texels");
    assert_ne!(new, old, "the object is in use, so its name is not given out again");
    assert_ne!(bound(k), new, "B's binding does not show the new texture");
    assert_eq!(frees(before.base), 0);

    /* the last unit lets go: the storage goes, and the slot with it */
    bind(k, new);
    assert_eq!(frees(before.base), 1);
    assert_eq!(in_use(a.group()), 1);
    assert_eq!(draw(p).texel, [NEW; 4]);
    assert_eq!(gen(), old);
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_deleted_2d_texture_is_still_sampled_where_another_context_has_it_bound() {
    a_deleted_texture_is_still_sampled(D2);
}

#[test]
fn a_deleted_cube_map_is_still_sampled_where_another_context_has_it_bound() {
    a_deleted_texture_is_still_sampled(CUBE);
}

#[test]
fn a_deleted_2d_array_is_still_sampled_where_another_context_has_it_bound() {
    a_deleted_texture_is_still_sampled(ARRAY);
}

#[test]
fn a_deleted_3d_texture_is_still_sampled_where_another_context_has_it_bound() {
    a_deleted_texture_is_still_sampled(D3);
}

#[test]
fn the_name_goes_in_the_whole_group_and_the_bindings_in_the_deleting_context() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let b = Ctx::new(a.group());
    for k in KINDS {
        a.current();
        let t = texture(k, OLD);
        bind_at(k, 4, t);
        b.current();
        bind(k, t);
        bind_at(k, 5, t);

        a.current();
        delete(t);
        assert!(!is_texture(t));
        assert_eq!((bound(k), bound_at(k, 4)), (0, 0));
        b.current();
        assert!(!is_texture(t));
        assert_eq!((bound(k), bound_at(k, 5)), (t, t), "the bindings of this context stay");
        delete(t);
        assert_eq!((bound(k), bound_at(k, 5)), (t, t), "a second delete names nothing");

        bind(k, 0);
        assert_eq!(in_use(a.group()), 1, "unit 5 still holds it");
        bind_at(k, 5, 0);
        assert_eq!(in_use(a.group()), 0);
        assert_eq!(error(), GL_NO_ERROR);
    }
}

#[test]
fn a_context_that_goes_lets_go_of_a_deleted_texture() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program(D2);
    let t = texture(D2, OLD);
    let base = draw(p).base;
    let kept = texture(D2, NEW);
    let b = Ctx::new(a.group());
    bind_at(D2, 3, t);
    /* a framebuffer goes with its context too */
    let drawn = texture(D2, NEW);
    let drawn_base = draw(p).base;
    framebuffer_with(drawn);
    bind(D2, kept);

    a.current();
    delete(t);
    delete(drawn);
    assert_eq!((frees(base), frees(drawn_base), in_use(a.group())), (0, 0, 3));
    drop(b);
    a.current();
    assert_eq!((frees(base), frees(drawn_base), in_use(a.group())), (1, 1, 1));
    assert!(is_texture(kept), "a texture with a name stays");
    assert_eq!(draw(p).texel, [NEW; 4]);
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_deleted_texture_outlives_the_context_that_deleted_it() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program(D2);
    let t = texture(D2, OLD);
    let b = Ctx::new(a.group());
    bind(D2, t);
    a.current();
    delete(t);
    drop(a);
    b.current();
    let s = draw(p);
    assert_eq!((s.texel, frees(s.base)), ([OLD; 4], 0));
    /* the group's end gives it back, once */
    drop(b);
    assert_eq!(frees(s.base), 1);
}

/// EGL holds the group for a context that was never current, so has no GL
/// context yet.
#[test]
fn a_group_held_without_a_context_keeps_no_deleted_texture() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program(D2);
    let t = texture(D2, OLD);
    let base = draw(p).base;
    let group = a.group();
    framebuffer_with(t);
    delete(t);
    assert_eq!(frees(base), 0);
    /* A's EGLContext and the other one */
    assert_eq!([context::gl_group_alloc(group), context::gl_group_alloc(group)], [group; 2]);
    drop(a);
    context::gl_group_release(group);
    assert_eq!((frees(base), in_use(group)), (1, 0));
    context::gl_group_release(group);
    assert_eq!(frees(base), 1);
}

#[test]
fn a_framebuffer_and_a_unit_of_two_contexts_hold_it_together() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program(D2);
    let b = Ctx::new(a.group());
    for (framebuffer_in_b, framebuffer_first) in [(false, false), (false, true), (true, false), (true, true)] {
        a.current();
        let t = texture(D2, OLD);
        let base = draw(p).base;
        let owner = if framebuffer_in_b { &b } else { &a };
        owner.current();
        let fb = framebuffer_with(t);
        b.current();
        bind(D2, t);
        a.current();
        delete(t);

        let unit_goes = || {
            b.current();
            assert_eq!(draw(p).texel, [OLD; 4]);
            bind(D2, 0);
        };
        let framebuffer_goes = || {
            owner.current();
            delete_framebuffer(fb);
        };
        if framebuffer_first {
            framebuffer_goes();
            assert_eq!(frees(base), 0, "the unit still holds it");
            unit_goes();
        } else {
            unit_goes();
            assert_eq!(frees(base), 0, "the framebuffer still holds it");
            framebuffer_goes();
        }
        assert_eq!((frees(base), in_use(a.group())), (1, 0));
        assert_eq!(error(), GL_NO_ERROR);
    }
}

/// Binding the deleted name makes a new object under it (ES 3.0 3.8.1); the
/// units that hold the old one follow it to the slot it moves to.
#[test]
fn the_deleted_name_bound_again_is_another_texture() {
    let _rig = rig();
    yakogl::gl::texture::SRGB_DECODE_FORCED.store(true, core::sync::atomic::Ordering::Relaxed);
    let decode = || {
        let mut v = 0;
        // SAFETY: one GLint out.
        unsafe { glGetTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_SRGB_DECODE_EXT, &mut v) };
        v as GLenum
    };
    let a = Ctx::new(GROUP_NONE);
    let p = program(D2);
    let t = texture(D2, OLD);
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_SRGB_DECODE_EXT, GL_SKIP_DECODE_EXT as GLint) };
    let b = Ctx::new(a.group());
    bind(D2, t);
    bind_at(D2, 2, t);
    let before = draw(p);

    a.current();
    delete(t);
    bind(D2, t);
    fill(D2, NEW);
    assert!(is_texture(t));
    assert_eq!((draw(p).texel, decode()), ([NEW; 4], GL_DECODE_EXT));
    b.current();
    assert_eq!((draw(p), decode()), (before, GL_SKIP_DECODE_EXT), "B keeps the old object, and its parameters");
    assert_ne!(bound(D2), t);

    /* B binds the name too: the new object, the old one goes with unit 2 */
    bind(D2, t);
    assert_eq!((draw(p).texel, frees(before.base)), ([NEW; 4], 0));
    bind_at(D2, 2, t);
    assert_eq!((frees(before.base), in_use(a.group())), (1, 1));

    /* the context that holds the deleted texture binds its name itself */
    a.current();
    delete(t);
    b.current();
    bind_at(D2, 2, 0);
    let held = draw(p);
    bind(D2, t);
    fill(D2, OLD);
    assert_eq!((draw(p).texel, bound(D2)), ([OLD; 4], t));
    assert_eq!((frees(held.base), in_use(a.group())), (1, 1));
    assert_eq!(error(), GL_NO_ERROR);
    yakogl::gl::texture::SRGB_DECODE_FORCED.store(false, core::sync::atomic::Ordering::Relaxed);
}

/// With every slot taken the deleted texture cannot move out of its name's:
/// it goes, and the units that held it hold nothing rather than the new one.
#[test]
fn with_no_free_slot_the_units_lose_the_deleted_texture() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program(D2);
    let t = texture(D2, OLD);
    let b = Ctx::new(a.group());
    bind(D2, t);
    let before = draw(p);
    a.current();
    delete(t);
    while in_use(a.group()) < MAX_TEXTURES - 1 {
        gen();
    }
    bind(D2, t);
    fill(D2, NEW);
    assert_eq!(draw(p).texel, [NEW; 4]);
    assert_eq!(frees(before.base), 1);
    b.current();
    assert_eq!(bound(D2), 0, "nothing, and not the new texture");
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn another_group_keeps_its_own_and_holds_nothing_of_this_one() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let pa = program(D2);
    let t = texture(D2, OLD);
    let base = draw(pa).base;
    let c = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), c.group());
    let pc = program(D2);
    assert_eq!(texture(D2, NEW), t, "the same name, or this proves nothing");
    let own = draw(pc);

    a.current();
    delete(t);
    assert_eq!((frees(base), in_use(a.group())), (1, 0), "the other group's binding holds nothing here");
    c.current();
    assert!(is_texture(t));
    assert_eq!((bound(D2), draw(pc), frees(own.base)), (t, own, 0));
    drop(a);
    c.current();
    assert_eq!((draw(pc), frees(own.base)), (own, 0));
    assert_eq!(error(), GL_NO_ERROR);
}
