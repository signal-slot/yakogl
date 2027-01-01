// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A renderbuffer deleted in one context of a share group lives on for the
//! others (ES 3.0 D.1.1 to D.1.3):
//!
//! - the name goes at once, in the whole group, and so does the binding of the
//!   context that deletes it;
//! - a framebuffer of another context keeps the object: a draw there renders
//!   into the old storage, and glReadPixels reads it, whatever is made under
//!   the next free name or under the same one; so does that context's binding;
//! - the storage is given back when the last holder lets go, a binding or a
//!   framebuffer of any context of the group, or when that context goes;
//! - another share group neither keeps the object nor loses its own.
//!
//! The back end is a stand-in that paints the whole storage of a draw's target
//! in one value and keeps what the draw names; the GL core is the real one.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_renderbuffer_share_group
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
use yakogl::gl::context::{self, GlContext, GROUP_NONE, MAX_RENDERBUFFERS};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::high_water::{self, Table};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ------------------------------------- */

/// What a draw renders into: the colour storage, the depth and the stencil
/// object.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    base: u64,
    size: (u32, u32),
    /// (id, generation) of the depth and of the stencil object.
    depth: (u32, u32),
    stencil: (u32, u32),
    ds_size: (u32, u32),
}

/// The target of the last draw.
static SEEN: Mutex<Option<Target>> = Mutex::new(None);
/// The byte a draw paints its target with.
static PAINT: Mutex<u8> = Mutex::new(0);
/// Every storage ever handed out: (address, bytes).
static STORAGES: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());
/// The addresses of the storages given back, in order.
static FREED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// The ids of the objects the back end was told are gone (each new storage of
/// one tells it too): the end of a depth renderbuffer whose samples the back
/// end keeps itself.
static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// How often the storage at `base` was given back.
fn frees(base: u64) -> usize {
    // SAFETY: a plain GL call; the OSAL may keep a free until the GPU is done.
    unsafe { glFinish() };
    held(&FREED).iter().filter(|&&b| b == base).count()
}

/// How often the back end was told that object `id` is gone.
fn gone(id: u32) -> usize {
    held(&GONE).iter().filter(|&&i| i == id).count()
}

unsafe extern "C" fn b_gone(id: u32) {
    held(&GONE).push(id);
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
    *held(&SEEN) = Some(Target {
        base: d.target_gpu,
        size: (d.target_w, d.target_h),
        depth: (d.depth_id, d.depth_gen),
        stencil: (d.stencil_id, d.stencil_gen),
        ds_size: (d.ds_w, d.ds_h),
    });
    /* all of the storage, so its layout does not matter */
    let storage = held(&STORAGES).iter().copied().find(|s| s.0 == d.target_gpu);
    let Some((base, bytes)) = storage else { return -1 };
    // SAFETY: an allocation of `o_gpu_alloc`, never unmapped; the stand-in's
    // GPU addresses are CPU addresses.
    unsafe { core::ptr::write_bytes(base as *mut u8, *held(&PAINT), bytes) };
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-renderbuffer-share-group".as_ptr() as *const c_char,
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
    attachment_gone: Some(b_gone),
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
    held(&STORAGES).push((cpu as u64, size));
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
        held(&FREED).push((*m).gpu);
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
    let g = held(&SERIAL);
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
    let mut r = 0;
    // SAFETY: room for one name.
    unsafe { glGenRenderbuffers(1, &mut r) };
    assert_ne!(r, 0);
    r
}

fn delete(r: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteRenderbuffers(1, &r) };
}

fn is_renderbuffer(r: GLuint) -> bool {
    // SAFETY: a plain GL call.
    unsafe { glIsRenderbuffer(r) == GL_TRUE_B }
}

fn bind(r: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindRenderbuffer(GL_RENDERBUFFER, r) };
}

fn bound() -> GLuint {
    let mut v = -1;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(GL_RENDERBUFFER_BINDING, &mut v) };
    v as GLuint
}

/// Give the bound renderbuffer storage.
fn storage(format: GLenum, w: GLsizei, h: GLsizei) {
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, format, w, h) };
    assert_eq!(error(), GL_NO_ERROR, "the storage");
}

/// The format and the size the bound renderbuffer says it has.
fn described() -> (GLenum, GLint, GLint) {
    let get = |pname| {
        let mut v = -1;
        // SAFETY: one GLint out.
        unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v) };
        v
    };
    let d = (get(GL_RENDERBUFFER_INTERNAL_FORMAT) as GLenum, get(GL_RENDERBUFFER_WIDTH), get(GL_RENDERBUFFER_HEIGHT));
    assert_eq!(error(), GL_NO_ERROR, "the queries");
    d
}

/// A new renderbuffer, left bound.
fn renderbuffer(format: GLenum, w: GLsizei, h: GLsizei) -> GLuint {
    let r = gen();
    bind(r);
    storage(format, w, h);
    r
}

fn bind_framebuffer(fb: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/// Attach `r` to the bound framebuffer (0: detach what is there).
fn attach(point: GLenum, r: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, r) };
    assert_eq!(error(), GL_NO_ERROR, "the attachment");
}

/// A framebuffer of the current context with colour renderbuffer `r`, left
/// bound.
fn framebuffer_with(r: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: room for one name.
    unsafe { glGenFramebuffers(1, &mut fb) };
    bind_framebuffer(fb);
    attach(GL_COLOR_ATTACHMENT0, r);
    fb
}

fn delete_framebuffer(fb: GLuint) {
    // SAFETY: one name.
    unsafe { glDeleteFramebuffers(1, &fb) };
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

/// A program of the group; the stand-in paints, whatever it computes.
fn program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nout vec4 c;\nvoid main() { c = vec4(1.0); }\n";
    let mut ok = 0;
    // SAFETY: plain GL calls.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        p
    };
    assert_eq!((ok, error()), (1, GL_NO_ERROR), "the program");
    p
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// Paint the bound framebuffer with `v`: what the draw rendered into.
fn draw(program: GLuint, v: u8) -> Target {
    *held(&SEEN) = None;
    *held(&PAINT) = v;
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 16, 16);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glUseProgram(program);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(error(), GL_NO_ERROR, "draw");
    held(&SEEN).expect("the draw reached the back end")
}

/// The pixel at (x, y) of the bound framebuffer.
fn read(x: GLint, y: GLint) -> [u8; 4] {
    let mut px = [0x11; 4];
    // SAFETY: room for one RGBA8 pixel.
    unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_eq!(error(), GL_NO_ERROR, "glReadPixels");
    px
}

/// The renderbuffer slots share group `group` has in use.
fn in_use(group: u8) -> usize {
    high_water::live(Table::Renderbuffers, group)
}

const OLD: u8 = 0x40;
const NEW: u8 = 0xa0;
const SIDE: GLsizei = 16;

/* ---- the tests -------------------------------------------------------------- */

/// A framebuffer of B holds a renderbuffer, A deletes it and makes another
/// one, of `format` and `w` x `h`.
fn a_deleted_colour_renderbuffer_is_still_the_target(format: GLenum, w: GLsizei, h: GLsizei) {
    for bound_in_b in [true, false] {
        let _rig = rig();
        let a = Ctx::new(GROUP_NONE);
        let p = program();
        let old = renderbuffer(GL_RGBA8, SIDE, SIDE);
        let b = Ctx::new(a.group());
        let fb = framebuffer_with(old);
        let before = draw(p, OLD);
        assert_eq!((before.size, read(15, 15)), ((16, 16), [OLD; 4]));
        if !bound_in_b {
            bind_framebuffer(0);
        }

        a.current();
        delete(old);
        let new = renderbuffer(format, w, h);
        framebuffer_with(new);
        let made = draw(p, NEW);

        b.current();
        bind_framebuffer(fb);
        assert_eq!(read(15, 15), [OLD; 4], "B still reads the deleted renderbuffer's pixels");
        assert_eq!(draw(p, OLD + 1), before, "B still renders into the deleted renderbuffer");
        assert_eq!(read(0, 0), [OLD + 1; 4]);
        assert_ne!(made.base, before.base);
        assert_ne!(new, old, "the object is in use, so its name is not given out again");
        assert_eq!((frees(before.base), in_use(a.group())), (0, 2));

        /* the last attachment lets go: the storage goes, and the slot with it */
        attach(GL_COLOR_ATTACHMENT0, new);
        assert_eq!((frees(before.base), in_use(a.group())), (1, 1));
        assert_eq!(draw(p, NEW).base, made.base);
        assert_eq!(gen(), old);
        assert_eq!(error(), GL_NO_ERROR);
    }
}

#[test]
fn a_deleted_colour_renderbuffer_is_still_the_target_after_one_of_another_size() {
    a_deleted_colour_renderbuffer_is_still_the_target(GL_RGBA8, 4, 8);
}

#[test]
fn a_deleted_colour_renderbuffer_is_still_the_target_after_one_of_another_format() {
    a_deleted_colour_renderbuffer_is_still_the_target(GL_RGB565, SIDE, SIDE);
}

#[test]
fn a_deleted_depth_stencil_renderbuffer_is_still_the_one_tested_against() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let colour = renderbuffer(GL_RGBA8, SIDE, SIDE);
    let old = renderbuffer(GL_DEPTH24_STENCIL8, SIDE, SIDE);
    let b = Ctx::new(a.group());
    let fb = framebuffer_with(colour);
    attach(GL_DEPTH_STENCIL_ATTACHMENT, old);
    let before = draw(p, OLD);
    assert_eq!((before.depth, before.ds_size), (before.stencil, (16, 16)));
    assert_ne!(before.depth.0, 0);

    held(&GONE).clear();
    a.current();
    delete(old);
    let new = renderbuffer(GL_DEPTH24_STENCIL8, 32, 32);
    framebuffer_with(colour);
    attach(GL_DEPTH_STENCIL_ATTACHMENT, new);
    let made = draw(p, NEW);
    assert_ne!(made.depth.0, before.depth.0);

    b.current();
    assert_eq!(draw(p, OLD), before, "B still tests against the deleted renderbuffer");
    assert_eq!((gone(before.depth.0), in_use(a.group())), (0, 3));

    /* one of its two points lets go, then the other */
    attach(GL_DEPTH_ATTACHMENT, 0);
    assert_eq!((gone(before.depth.0), in_use(a.group())), (0, 3), "the stencil point still holds it");
    attach(GL_STENCIL_ATTACHMENT, 0);
    assert_eq!((gone(before.depth.0), in_use(a.group())), (1, 2));
    delete_framebuffer(fb);
    assert_eq!((gone(before.depth.0), in_use(a.group())), (1, 2));
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_binding_of_another_context_still_describes_the_deleted_renderbuffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let old = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(old);
    let base = draw(p, OLD).base;
    let b = Ctx::new(a.group());
    bind(old);

    a.current();
    delete(old);
    let new = renderbuffer(GL_RGB565, 4, 8);
    assert_eq!(described(), (GL_RGB565, 4, 8));
    b.current();
    assert_eq!(described(), (GL_RGBA8, SIDE, SIDE), "B's binding is the deleted renderbuffer");
    assert_ne!(bound(), new);
    assert_eq!((frees(base), in_use(a.group())), (0, 2));

    /* storage given through that binding is the old object's */
    storage(GL_RGBA4, 8, 8);
    assert_eq!((described(), frees(base)), ((GL_RGBA4, 8, 8), 1));
    a.current();
    assert_eq!(described(), (GL_RGB565, 4, 8), "A's renderbuffer is another one");

    /* B binds another one: the object goes, and its slot with it */
    b.current();
    bind(new);
    assert_eq!((described(), in_use(a.group())), ((GL_RGB565, 4, 8), 1));
    assert_eq!(gen(), old);
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn the_name_goes_in_the_whole_group_and_the_binding_in_the_deleting_context() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
    let b = Ctx::new(a.group());
    bind(r);
    assert!(is_renderbuffer(r));

    a.current();
    delete(r);
    assert_eq!((is_renderbuffer(r), bound()), (false, 0));
    b.current();
    assert_eq!((is_renderbuffer(r), bound()), (false, r), "the binding of this context stays");
    delete(r);
    assert_eq!((bound(), in_use(a.group())), (r, 1), "a second delete names nothing");
    bind(0);
    assert_eq!(in_use(a.group()), 0);
    assert_eq!(error(), GL_NO_ERROR);
}

/// Every way a context lets go of a deleted renderbuffer gives the storage
/// back, once.
#[test]
fn the_storage_is_given_back_when_the_last_holder_lets_go() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let b = Ctx::new(a.group());
    for (way, bound_too) in [("detach", false), ("detach", true), ("delete", false), ("delete", true)] {
        a.current();
        let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
        b.current();
        let fb = framebuffer_with(r);
        let base = draw(p, OLD).base;
        if bound_too {
            bind(r);
        }
        a.current();
        delete(r);
        assert_eq!(frees(base), 0);
        b.current();
        if way == "detach" {
            attach(GL_COLOR_ATTACHMENT0, 0);
        } else {
            delete_framebuffer(fb);
        }
        if bound_too {
            assert_eq!((frees(base), described()), (0, (GL_RGBA8, SIDE, SIDE)), "{way}: the binding still holds it");
            bind(0);
        }
        assert_eq!((frees(base), in_use(a.group())), (1, 0), "{way}, {bound_too}");
        delete_framebuffer(fb);
        assert_eq!((frees(base), error()), (1, GL_NO_ERROR));
    }
}

#[test]
fn a_context_that_goes_lets_go_of_a_deleted_renderbuffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let b = Ctx::new(a.group());
    /* one only bound, one only attached; B alone made and deletes the third */
    let only_bound = renderbuffer(GL_RGBA8, SIDE, SIDE);
    let fb = framebuffer_with(only_bound);
    let bound_base = draw(p, OLD).base;
    delete_framebuffer(fb);
    let attached = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(attached);
    let attached_base = draw(p, OLD).base;
    let own = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(own);
    let own_base = draw(p, OLD).base;
    bind_framebuffer(0);
    delete(own);
    bind(only_bound);

    a.current();
    let kept = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(kept);
    let kept_base = draw(p, NEW).base;
    delete(only_bound);
    delete(attached);
    let freed = || [bound_base, attached_base, own_base, kept_base].map(frees);
    assert_eq!((freed(), in_use(a.group())), ([0; 4], 4));
    drop(b);
    a.current();
    assert_eq!((freed(), in_use(a.group())), ([1, 1, 1, 0], 1));
    assert!(is_renderbuffer(kept), "a renderbuffer with a name stays");
    assert_eq!((draw(p, NEW).base, read(3, 3)), (kept_base, [NEW; 4]));
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn a_deleted_renderbuffer_outlives_the_context_that_deleted_it() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
    let b = Ctx::new(a.group());
    framebuffer_with(r);
    let before = draw(p, OLD);
    a.current();
    delete(r);
    drop(a);
    b.current();
    assert_eq!((read(5, 5), draw(p, NEW)), ([OLD; 4], before));
    assert_eq!(frees(before.base), 0);
    /* the group's end gives it back, once */
    drop(b);
    assert_eq!(frees(before.base), 1);
}

/// EGL holds the group for a context that was never current, so has no GL
/// context yet.
#[test]
fn a_group_held_without_a_context_keeps_no_deleted_renderbuffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(r);
    let base = draw(p, OLD).base;
    let group = a.group();
    bind_framebuffer(0);
    delete(r);
    assert_eq!(frees(base), 0);
    /* A's EGLContext and the other one */
    assert_eq!([context::gl_group_alloc(group), context::gl_group_alloc(group)], [group; 2]);
    drop(a);
    context::gl_group_release(group);
    assert_eq!((frees(base), in_use(group)), (1, 0));
    context::gl_group_release(group);
    assert_eq!(frees(base), 1);
}

/// Binding the deleted name makes a new object under it; the framebuffers and
/// the bindings that hold the old one follow it to the slot it moves to.
#[test]
fn the_deleted_name_bound_again_is_another_renderbuffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
    let b = Ctx::new(a.group());
    framebuffer_with(r);
    bind(r);
    let before = draw(p, OLD);

    a.current();
    delete(r);
    bind(r);
    storage(GL_RGB565, 4, 8);
    assert!(is_renderbuffer(r));
    let fa = framebuffer_with(r);
    let made = draw(p, NEW);
    b.current();
    assert_eq!((read(15, 15), described()), ([OLD; 4], (GL_RGBA8, SIDE, SIDE)), "B keeps the old object");
    assert_eq!(draw(p, OLD), before);
    assert_ne!(bound(), r);

    /* B binds the name too: the new object, the old one goes with the
     * framebuffer */
    bind(r);
    assert_eq!((described(), frees(before.base)), ((GL_RGB565, 4, 8), 0));
    attach(GL_COLOR_ATTACHMENT0, r);
    assert_eq!((frees(before.base), in_use(a.group())), (1, 1));
    attach(GL_COLOR_ATTACHMENT0, 0);

    /* the context whose binding alone holds the deleted one binds its name
     * itself */
    a.current();
    bind_framebuffer(0);
    delete(r);
    assert_eq!(frees(made.base), 0);
    delete_framebuffer(fa);
    assert_eq!(frees(made.base), 0, "B's binding holds it");
    b.current();
    bind(r);
    assert_eq!((frees(made.base), in_use(a.group()), bound()), (1, 1, r));
    storage(GL_RGBA8, SIDE, SIDE);
    attach(GL_COLOR_ATTACHMENT0, r);
    draw(p, NEW);
    assert_eq!(read(15, 15), [NEW; 4]);
    assert_eq!(error(), GL_NO_ERROR);
}

/// With every slot taken the deleted renderbuffer cannot move out of its
/// name's: it goes, and a binding that held it holds nothing.
#[test]
fn with_no_free_slot_the_binding_loses_the_deleted_renderbuffer() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let p = program();
    let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(r);
    let base = draw(p, OLD).base;
    let b = Ctx::new(a.group());
    bind(r);
    a.current();
    delete(r);
    while in_use(a.group()) < MAX_RENDERBUFFERS - 1 {
        gen();
    }
    bind(r);
    storage(GL_RGB565, 4, 8);
    assert_eq!(frees(base), 1);
    b.current();
    assert_eq!(bound(), 0, "nothing, and not the new renderbuffer");
    assert_eq!(error(), GL_NO_ERROR);
}

#[test]
fn another_group_keeps_its_own_and_holds_nothing_of_this_one() {
    let _rig = rig();
    let a = Ctx::new(GROUP_NONE);
    let pa = program();
    let r = renderbuffer(GL_RGBA8, SIDE, SIDE);
    framebuffer_with(r);
    let base = draw(pa, OLD).base;
    let c = Ctx::new(GROUP_NONE);
    assert_ne!(a.group(), c.group());
    let pc = program();
    assert_eq!(renderbuffer(GL_RGBA8, SIDE, SIDE), r, "the same name, or this proves nothing");
    framebuffer_with(r);
    let own = draw(pc, NEW);

    a.current();
    delete(r);
    assert_eq!((frees(base), in_use(a.group())), (1, 0), "the other group holds nothing here");
    c.current();
    assert!(is_renderbuffer(r));
    assert_eq!((bound(), read(15, 15), frees(own.base)), (r, [NEW; 4], 0));
    drop(a);
    c.current();
    assert_eq!((draw(pc, NEW), frees(own.base)), (own, 0));
    assert_eq!(error(), GL_NO_ERROR);
}
