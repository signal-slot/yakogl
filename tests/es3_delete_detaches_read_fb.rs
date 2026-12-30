// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Deleting a renderbuffer or a texture detaches it from the framebuffers
//! that are bound -- GL_DRAW_FRAMEBUFFER's and GL_READ_FRAMEBUFFER's (ES 3.0
//! 4.4.2) -- and from no other (issue #24).
//!
//! Each object is attached to a framebuffer bound only as the read one, to one
//! bound to both targets (by GL_FRAMEBUFFER, which is also an ES 2.0
//! context's one binding, and by the two targets apart), and to one that is
//! not bound. Checked: the attachment's object type, the completeness status
//! and whether the storage is freed.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_delete_detaches_read_fb
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in OSAL (as tests/gc_owned_rb_eglimage.rs) ----------------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// current EGL context (ES 3) on a pbuffer.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    // SAFETY: plain EGL calls with live handles; the lists are EGL_NONE-terminated.
    let (dpy, s, c) = unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let cfg_list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let mut cfg: EGLConfig = core::ptr::null_mut();
        let mut n = 0;
        assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1, "eglChooseConfig");
        assert_eq!(n, 1, "a pbuffer config");
        let pb = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
        let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
        assert!(!s.is_null(), "a pbuffer");
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let c = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
        assert!(!c.is_null(), "a context");
        assert_eq!(eglMakeCurrent(dpy, s, s, c), 1, "eglMakeCurrent");
        (dpy, s, c)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(dpy, c);
        eglDestroySurface(dpy, s);
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- the objects ---------------------------------------------------------- */

const SIZE: GLsizei = 16;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// What is attached and then deleted.
#[derive(Clone, Copy, Debug)]
enum Object {
    Renderbuffer,
    Texture,
}

impl Object {
    fn object_type(self) -> GLenum {
        match self {
            Object::Renderbuffer => GL_RENDERBUFFER,
            Object::Texture => GL_TEXTURE,
        }
    }

    /// A SIZE x SIZE RGBA8 one with storage: its name and the GPU address.
    fn make(self) -> (GLuint, u64) {
        let ctx = || context::current().expect("a current context");
        let mut name = 0;
        let gpu = match self {
            Object::Renderbuffer => {
                // SAFETY: plain GL calls.
                unsafe {
                    glGenRenderbuffers(1, &mut name);
                    glBindRenderbuffer(GL_RENDERBUFFER, name);
                    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
                }
                let slot = names::slot_of(ctx(), Kind::Renderbuffer, name).expect("a renderbuffer");
                ctx().renderbuffer_object(slot).expect("a renderbuffer object").mem.gpu
            }
            Object::Texture => {
                // SAFETY: plain GL calls.
                unsafe {
                    glGenTextures(1, &mut name);
                    glBindTexture(GL_TEXTURE_2D, name);
                    glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, SIZE, SIZE);
                }
                let slot = names::slot_of(ctx(), Kind::Texture, name).expect("a texture");
                ctx().texture_object(slot).expect("a texture object").mem.gpu
            }
        };
        no_error("storage");
        assert!(live().contains(&gpu), "{self:?}: it has storage");
        (name, gpu)
    }

    /// Attach `name` as colour attachment 0 of the GL_FRAMEBUFFER one.
    fn attach(self, name: GLuint) {
        // SAFETY: plain GL calls.
        unsafe {
            match self {
                Object::Renderbuffer => {
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, name)
                }
                Object::Texture => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0),
            }
        }
        no_error("attach");
    }

    fn delete(self, name: GLuint) {
        // SAFETY: one readable name.
        unsafe {
            match self {
                Object::Renderbuffer => glDeleteRenderbuffers(1, &name),
                Object::Texture => glDeleteTextures(1, &name),
            }
        }
        no_error("delete");
    }
}

fn bind(target: GLenum, fb: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(target, fb) };
    no_error("glBindFramebuffer");
}

/// A new framebuffer with `name` attached, left bound to GL_FRAMEBUFFER.
fn fbo(object: Object, name: GLuint) -> GLuint {
    let mut fb = 0;
    // SAFETY: one writable name.
    unsafe { glGenFramebuffers(1, &mut fb) };
    bind(GL_FRAMEBUFFER, fb);
    object.attach(name);
    assert_eq!(status(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    fb
}

fn status(target: GLenum) -> GLenum {
    // SAFETY: a plain GL call.
    let s = unsafe { glCheckFramebufferStatus(target) };
    no_error("glCheckFramebufferStatus");
    s
}

/// The object type of colour attachment 0 of the framebuffer at `target`.
fn attached(target: GLenum) -> GLenum {
    let mut v: GLint = -1;
    // SAFETY: `v` is one writable GLint.
    unsafe {
        glGetFramebufferAttachmentParameteriv(
            target,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,
            &mut v,
        )
    };
    no_error("glGetFramebufferAttachmentParameteriv");
    v as GLenum
}

#[track_caller]
fn assert_detached(target: GLenum, what: &str) {
    assert_eq!(attached(target), GL_NONE, "{what}: detached");
    assert_eq!(status(target), GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT, "{what}");
}

#[track_caller]
fn assert_still_attached(target: GLenum, object: Object, what: &str) {
    assert_eq!(attached(target), object.object_type(), "{what}: still attached");
    assert_eq!(status(target), GL_FRAMEBUFFER_COMPLETE, "{what}");
}

fn delete_fbos(fbs: &[GLuint]) {
    // SAFETY: `fbs.len()` readable names.
    unsafe { glDeleteFramebuffers(fbs.len() as GLsizei, fbs.as_ptr()) };
    no_error("glDeleteFramebuffers");
}

/* ---- the cases ------------------------------------------------------------ */

/// Attached to the framebuffer bound as GL_READ_FRAMEBUFFER alone, the draw
/// one being the window or another framebuffer, which keeps its own image.
fn read_binding_only(object: Object) {
    on_gc7000(|| {
        for with_draw_fbo in [false, true] {
            let (name, gpu) = object.make();
            let read = fbo(object, name);
            let other = with_draw_fbo.then(|| {
                let (other, gpu) = object.make();
                (fbo(object, other), other, gpu)
            });
            bind(GL_READ_FRAMEBUFFER, read);
            bind(GL_DRAW_FRAMEBUFFER, other.map_or(0, |o| o.0));

            object.delete(name);
            assert_detached(GL_READ_FRAMEBUFFER, "read only");
            assert!(!live().contains(&gpu), "{object:?}: the storage is freed");
            if let Some((fb, other, gpu)) = other {
                assert_still_attached(GL_DRAW_FRAMEBUFFER, object, "the draw framebuffer's image");
                assert!(live().contains(&gpu));
                delete_fbos(&[fb]);
                object.delete(other);
                assert!(!live().contains(&gpu));
            }
            delete_fbos(&[read]);
        }
    });
}

/// Attached to the framebuffer bound to both targets.
fn both_bindings(object: Object) {
    on_gc7000(|| {
        for apart in [false, true] {
            let (name, gpu) = object.make();
            let fb = fbo(object, name);
            if apart {
                bind(GL_READ_FRAMEBUFFER, fb);
                bind(GL_DRAW_FRAMEBUFFER, fb);
            }

            object.delete(name);
            assert_detached(GL_READ_FRAMEBUFFER, "both, as read");
            assert_detached(GL_DRAW_FRAMEBUFFER, "both, as draw");
            assert!(!live().contains(&gpu), "{object:?}: the storage is freed");
            delete_fbos(&[fb]);
        }
    });
}

/// Attached to a framebuffer that is not bound: it keeps the image, and the
/// storage goes with that framebuffer. The same image on the read binding is
/// detached there alone.
fn unbound_framebuffer(object: Object) {
    on_gc7000(|| {
        for also_on_read in [false, true] {
            let (name, gpu) = object.make();
            let unbound = fbo(object, name);
            let read = also_on_read.then(|| fbo(object, name));
            bind(GL_FRAMEBUFFER, 0);
            if let Some(read) = read {
                bind(GL_READ_FRAMEBUFFER, read);
            }

            object.delete(name);
            if let Some(read) = read {
                assert_detached(GL_READ_FRAMEBUFFER, "read, beside an unbound holder");
                delete_fbos(&[read]);
            }
            assert!(live().contains(&gpu), "{object:?}: the storage is kept");
            bind(GL_READ_FRAMEBUFFER, unbound);
            assert_still_attached(GL_READ_FRAMEBUFFER, object, "unbound at the delete");
            delete_fbos(&[unbound]);
            assert!(!live().contains(&gpu), "{object:?}: freed with its last framebuffer");
        }
    });
}

#[test]
fn a_renderbuffer_on_the_read_binding_is_detached_and_freed() {
    read_binding_only(Object::Renderbuffer);
}

#[test]
fn a_texture_on_the_read_binding_is_detached_and_freed() {
    read_binding_only(Object::Texture);
}

#[test]
fn a_renderbuffer_on_both_bindings_is_detached_and_freed() {
    both_bindings(Object::Renderbuffer);
}

#[test]
fn a_texture_on_both_bindings_is_detached_and_freed() {
    both_bindings(Object::Texture);
}

#[test]
fn a_renderbuffer_on_an_unbound_framebuffer_stays_attached() {
    unbound_framebuffer(Object::Renderbuffer);
}

#[test]
fn a_texture_on_an_unbound_framebuffer_stays_attached() {
    unbound_framebuffer(Object::Texture);
}
