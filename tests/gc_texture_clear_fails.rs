// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin; host only,
//! not measured on a board): new texture storage whose clear fails is not
//! kept, old pool bytes would show (issue #24). The call is GL_OUT_OF_MEMORY,
//! the new allocation is returned once, and the texture is as a refused
//! allocation leaves it:
//!
//! - glTexImage2D, glTexStorage2D, glTexImage3D, glTexStorage3D and the
//!   compressed calls: no storage, and the texture takes the next call;
//! - a relayout for a level 0 that comes after another level (with the level
//!   to copy across, or with none): the old storage, layout and levels stay.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_texture_clear_fails
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The next allocation has no CPU view, so that it is zeroed through
    /// `gpu_write`, which refuses it.
    unwritable_next: bool,
    /// How often `gpu_write` refused.
    refused_writes: usize,
    /// Frees of memory that was not allocated (or was freed already).
    bad_frees: usize,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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
        let impl_ = mem.as_mut_ptr() as *mut c_void;
        let next = core::mem::take(&mut p.unwritable_next);
        let cpu = if next { core::ptr::null_mut() } else { impl_ };
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_ } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        /* an empty descriptor is a no-op (include/gles_osal.h, gpu_free) */
        if !(m.cpu.is_null() && m.gpu == 0 && m.size == 0 && m.impl_.is_null()) {
            with_platform(|p| match p.allocs.remove(&m.gpu) {
                Some(b) => core::mem::forget(b),
                None => p.bad_frees += 1,
            });
        }
        *mem = OsalGpuMem::ZERO;
    }
    0
}

/// The window's pages: host memory of their own, never freed by the library.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    let rc = unsafe { p_gpu_alloc(heap, size, flags, out) };
    if rc == 0 {
        // SAFETY: filled just above.
        let gpu = unsafe {
            (*out).phys = phys;
            (*out).gpu
        };
        with_platform(|p| p.allocs.remove(&gpu).map(core::mem::forget));
    }
    rc
}

unsafe extern "C" fn p_init(_platform: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

/// Only an allocation without a CPU view is written through here.
unsafe extern "C" fn p_gpu_write(_mem: *mut OsalGpuMem, _off: usize, _src: *const c_void, _n: usize) -> i32 {
    with_platform(|p| p.refused_writes += 1);
    -5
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

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: Some(p_map_phys),
    gpu_write: Some(p_gpu_write),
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, an
/// initialised EGL and an ES 3 context (not yet current).
fn on_gc7000(case: impl FnOnce(EGLDisplay, EGLContext)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics; plain
    // EGL calls with EGL_NONE-terminated lists.
    let (dpy, ctx) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "eglInitialize");
        let list = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, config(dpy), core::ptr::null_mut(), list.as_ptr());
        assert!(!ctx.is_null(), "a context: 0x{:x}", eglGetError());
        (dpy, ctx)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy, ctx)));
    // SAFETY: a live display.
    unsafe {
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    with_platform(|p| {
        /* leaked, not freed: an address a static still names stays memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
        p.unwritable_next = false;
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert_eq!(with_platform(|p| core::mem::take(&mut p.bad_frees)), 0, "an allocation returned twice");
}

/// The single-sampled RGBA8888 config with depth.
fn config(dpy: EGLDisplay) -> EGLConfig {
    let mut all: [EGLConfig; 8] = [core::ptr::null_mut(); 8];
    let mut n = 0;
    // SAFETY: room for eight configs and one value.
    unsafe {
        assert_eq!(eglGetConfigs(dpy, all.as_mut_ptr(), 8, &mut n), 1);
        all[..n as usize]
            .iter()
            .copied()
            .find(|&c| {
                let get = |a| {
                    let mut v = 0;
                    assert_eq!(eglGetConfigAttrib(dpy, c, a, &mut v), 1);
                    v
                };
                get(EGL_SAMPLES) <= 1 && get(EGL_RED_SIZE) == 8 && get(EGL_DEPTH_SIZE) == 24
            })
            .expect("a config")
    }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// Run `case` with an ES 3 context current on a pbuffer.
fn with_context(case: impl FnOnce()) {
    on_gc7000(|dpy, ctx| {
        let list = [EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE];
        // SAFETY: an EGL_NONE-terminated list; a live display and context.
        unsafe {
            let s = eglCreatePbufferSurface(dpy, config(dpy), list.as_ptr());
            assert!(!s.is_null());
            assert_eq!(eglMakeCurrent(dpy, s, s, ctx), 1);
        }
        case();
    });
}

/// `call` with the clear of the storage it allocates refused: it is
/// GL_OUT_OF_MEMORY and leaves the allocations `left`.
fn refused(what: &str, left: &[u64], call: impl FnOnce()) {
    let writes = with_platform(|p| {
        p.unwritable_next = true;
        p.refused_writes
    });
    call();
    assert_eq!(err(), GL_OUT_OF_MEMORY, "{what}");
    assert!(with_platform(|p| p.refused_writes) > writes, "{what}: the clear was tried");
    assert_eq!(live(), left, "{what}: the allocations kept");
}

fn texture(target: GLenum) -> GLuint {
    let mut t = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
    }
    t
}

fn delete(t: GLuint, before: &[u64], what: &str) {
    // SAFETY: one name.
    unsafe { glDeleteTextures(1, &t) };
    assert_eq!(err(), GL_NO_ERROR, "{what}");
    assert_eq!(live(), before, "{what}: all returned");
}

/// The framebuffer status with `attach` made on a framebuffer of its own.
fn status(attach: impl FnOnce()) -> GLenum {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        attach();
        let s = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        s
    }
}

fn status_2d(t: GLuint, level: GLint) -> GLenum {
    // SAFETY: a plain GL call.
    status(|| unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, level) })
}

/// A `w` x `h` GL_RGBA8 glTexImage2D of level `level`, of `pixels` or null.
fn image_2d(target: GLenum, level: GLint, w: i32, h: i32, pixels: Option<&[u8]>) {
    let p = pixels.map_or(core::ptr::null(), |p| p.as_ptr().cast());
    // SAFETY: `pixels` holds the image.
    unsafe { glTexImage2D(target, level, GL_RGBA8 as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p) };
}

#[test]
fn a_refused_clear_in_tex_image_2d_leaves_no_storage() {
    with_context(|| {
        let pixels = vec![0x5au8; 70 * 37 * 4];
        for (data, over_storage) in [(None, false), (None, true), (Some(&pixels[..]), false)] {
            let what = format!("data {}, over storage {over_storage}", data.is_some());
            let before = live();
            let t = texture(GL_TEXTURE_2D);
            if over_storage {
                image_2d(GL_TEXTURE_2D, 0, 16, 16, None);
                assert_eq!(err(), GL_NO_ERROR, "{what}");
            }
            refused(&what, &before, || image_2d(GL_TEXTURE_2D, 0, 70, 37, data));
            assert_eq!(status_2d(t, 0), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "{what}");
            image_2d(GL_TEXTURE_2D, 0, 70, 37, data);
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            assert_eq!(status_2d(t, 0), GL_FRAMEBUFFER_COMPLETE, "{what}");
            delete(t, &before, &what);
        }
    });
}

#[test]
fn a_refused_clear_in_tex_storage_2d_leaves_no_storage() {
    with_context(|| {
        for target in [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP] {
            for format in [GL_RGBA8, GL_RGBA32F, GL_DEPTH_COMPONENT24] {
                let what = format!("target 0x{target:x}, format 0x{format:x}");
                let before = live();
                let t = texture(target);
                // SAFETY: a plain GL call.
                let storage = || unsafe { glTexStorage2D(target, 3, format, 32, 32) };
                refused(&what, &before, storage);
                /* not immutable: the call is taken again */
                storage();
                assert_eq!(err(), GL_NO_ERROR, "{what}");
                delete(t, &before, &what);
            }
        }
    });
}

#[test]
fn a_refused_clear_of_a_3d_texture_leaves_no_storage() {
    with_context(|| {
        for target in [GL_TEXTURE_3D, GL_TEXTURE_2D_ARRAY] {
            let image = || {
                // SAFETY: null data.
                unsafe {
                    glTexImage3D(
                        target,
                        0,
                        GL_RGBA8 as GLint,
                        20,
                        12,
                        5,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        core::ptr::null(),
                    )
                }
            };
            // SAFETY: a plain GL call.
            let storage = || unsafe { glTexStorage3D(target, 3, GL_RGBA8, 20, 12, 5) };
            for (what, call) in [("glTexImage3D", &image as &dyn Fn()), ("glTexStorage3D", &storage)] {
                let what = format!("{what}, target 0x{target:x}");
                let before = live();
                let t = texture(target);
                refused(&what, &before, call);
                let layer = status(|| {
                    // SAFETY: a plain GL call.
                    unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, 0) }
                });
                assert_eq!(layer, GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "{what}");
                call();
                assert_eq!(err(), GL_NO_ERROR, "{what}");
                delete(t, &before, &what);
            }
        }
    });
}

#[test]
fn a_refused_clear_of_a_compressed_texture_leaves_no_storage() {
    with_context(|| {
        const FMT: GLenum = GL_COMPRESSED_RGBA8_ETC2_EAC;
        let blocks = vec![0u8; 8 * 8 * 16];
        let cases = [(GL_TEXTURE_2D, GL_TEXTURE_2D), (GL_TEXTURE_CUBE_MAP, GL_TEXTURE_CUBE_MAP_POSITIVE_X)];
        for (target, face) in cases {
            for data in [core::ptr::null(), blocks.as_ptr().cast::<c_void>()] {
                let what = format!("target 0x{target:x}, data {}", !data.is_null());
                let before = live();
                let t = texture(target);
                // SAFETY: `blocks` holds the 32 x 32 image's 1024 bytes.
                let image = || unsafe { glCompressedTexImage2D(face, 0, FMT, 32, 32, 0, 1024, data) };
                refused(&what, &before, image);
                image();
                assert_eq!(err(), GL_NO_ERROR, "{what}");
                delete(t, &before, &what);
            }
            let what = format!("glTexStorage2D, target 0x{target:x}");
            let before = live();
            let t = texture(target);
            // SAFETY: a plain GL call.
            let storage = || unsafe { glTexStorage2D(target, 3, FMT, 32, 32) };
            refused(&what, &before, storage);
            storage();
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            delete(t, &before, &what);
        }
    });
}

/// Level 1 (8x8, red) comes first and lays out a 16x16 chain; a level 0 of
/// another size lays the texture out again. A refused clear of that new
/// storage keeps the old one with level 1 in it: a 16x16 level 0 then makes
/// it a complete chain with the red texels.
#[test]
fn a_refused_clear_in_a_relayout_keeps_the_texture() {
    with_context(|| {
        let red: Vec<u8> = [255, 0, 0, 255].repeat(8 * 8);
        /* (the new level 0, whether level 1 moves into its chain) */
        for (side, moves) in [(64, false), (17, true)] {
            let what = format!("level 0 of {side}, level 1 moves {moves}");
            let before = live();
            let t = texture(GL_TEXTURE_2D);
            image_2d(GL_TEXTURE_2D, 1, 8, 8, Some(&red));
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            let held = live();
            assert_eq!(held.len(), before.len() + 1, "{what}");

            refused(&what, &held, || image_2d(GL_TEXTURE_2D, 0, side, side, None));

            image_2d(GL_TEXTURE_2D, 0, 16, 16, None);
            assert_eq!(err(), GL_NO_ERROR, "{what}");
            assert_eq!(live(), held, "{what}: the chain level 1 laid out is still there");
            let mut fb = 0;
            let mut pixel = [0u8; 4];
            // SAFETY: plain GL calls; one pixel of room.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 1);
                glReadPixels(7, 7, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel.as_mut_ptr().cast());
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fb);
            }
            assert_eq!((err(), pixel), (GL_NO_ERROR, [255, 0, 0, 255]), "{what}");
            delete(t, &before, &what);
        }
    });
}
