// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a texture whose storage the back end
//! owns is TILED, and an EGLImage's siblings read rows at a pitch
//! (issue #24, docs/notes/gc-tiled-storage.md section 6 row 16, step A).
//! `eglCreateImageKHR` of an owned RGBA8 2D texture or an owned cube face is
//! refused (EGL_BAD_PARAMETER, no image), and the texture's storage is left
//! as it was. Sources that are not owned behave as before: a linear RGBA8
//! 2D texture and a linear cube face give an image, a depth texture and a
//! compressed one are refused as they always were.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_eglimage
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) ---------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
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
        p.allocs.insert(gpu, Alloc { mem, size });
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

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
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

/// The bytes of the live allocation at GPU address `gpu`.
fn storage(gpu: u64) -> Vec<u8> {
    with_platform(|p| {
        let a = p.allocs.get(&gpu).unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        // SAFETY: the allocation holds `size` bytes.
        unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.size) }.to_vec()
    })
}

fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, a current
/// EGL context (ES 3) on a pbuffer and `owned` as the owned-storage switch
/// while it runs.
fn on_gc7000(owned_on: bool, case: impl FnOnce(EGLDisplay)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        owned::set_enabled(owned_on);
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
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy)));
    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(dpy, c);
        eglDestroySurface(dpy, s);
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(false);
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

/* ---- the sources ------------------------------------------------------- */

const SIZE: u32 = 16;

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

fn texel(x: u32, y: u32, salt: u32) -> [u8; 4] {
    [(x * 7 + salt) as u8, (y * 5 + salt) as u8, (x + y + salt * 3) as u8, 0xff]
}

fn rgba_image(salt: u32) -> Vec<u8> {
    (0..SIZE).flat_map(|y| (0..SIZE).flat_map(move |x| texel(x, y, salt))).collect()
}

/// A SIZE x SIZE RGBA8 2D texture with level 0 defined; its name.
fn make_2d() -> GLuint {
    let img = rgba_image(1);
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; `img` holds SIZE x SIZE RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            SIZE as GLint,
            SIZE as GLint,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            img.as_ptr().cast(),
        );
    }
    no_error("glTexImage2D");
    name
}

/// A SIZE x SIZE RGBA8 cube with level 0 of every face defined; its name.
fn make_cube() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each face's `img` holds SIZE x SIZE RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_CUBE_MAP, name);
        for f in 0..6u32 {
            let img = rgba_image(10 + f);
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                SIZE as GLint,
                SIZE as GLint,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                img.as_ptr().cast(),
            );
        }
    }
    no_error("glTexImage2D cube");
    name
}

fn make_depth() -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; no data.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            SIZE as GLint,
            SIZE as GLint,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
    }
    no_error("glTexImage2D depth");
    name
}

fn make_compressed() -> GLuint {
    let mut name: GLuint = 0;
    let blocks = vec![0u8; (SIZE / 4 * SIZE / 4 * 8) as usize];
    // SAFETY: plain GL calls; `blocks` holds the 4x4 ETC2 RGB blocks.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glCompressedTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_COMPRESSED_RGB8_ETC2,
            SIZE as GLint,
            SIZE as GLint,
            0,
            blocks.len() as GLsizei,
            blocks.as_ptr().cast(),
        );
    }
    no_error("glCompressedTexImage2D");
    name
}

/// eglCreateImageKHR of `name` for `target` in the current context: the
/// image (null when refused) and the EGL error.
fn create(dpy: EGLDisplay, target: u32, name: GLuint) -> (EGLImage, EGLint) {
    // SAFETY: plain EGL calls with the live current context.
    unsafe {
        let c = eglGetCurrentContext();
        let img = eglCreateImageKHR(dpy, c, target as EGLenum, name as usize as EGLClientBuffer, core::ptr::null());
        (img, eglGetError())
    }
}

/// An owned texture's storage is the one allocation the tests find new.
fn new_alloc(before: &[u64]) -> u64 {
    let now = live();
    let new: Vec<u64> = now.into_iter().filter(|a| !before.contains(a)).collect();
    assert!(!new.is_empty(), "the texture has storage");
    *new.iter().max_by_key(|a| storage(**a).len()).unwrap()
}

/* ---- the cases ---------------------------------------------------------- */

/// An owned RGBA8 2D texture is no image source: EGL_BAD_PARAMETER (the
/// refusals of eglCreateImageKHR for a texture the implementation cannot
/// share, EGL_KHR_gl_texture_2D_image), and its tiles stay as they were.
#[test]
fn an_owned_2d_texture_is_refused() {
    on_gc7000(true, |dpy| {
        let before = live();
        let t = make_2d();
        let at = new_alloc(&before);
        let tiles = storage(at);
        let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
        assert!(img.is_null(), "an EGLImage of an owned 2D texture");
        assert_eq!(err, EGL_BAD_PARAMETER);
        assert_eq!(storage(at), tiles, "the refused image left the storage as it was");
        /* the texture is still its own: a second try is refused alike */
        let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
        assert!(img.is_null() && err == EGL_BAD_PARAMETER);
    });
}

/// Each face of an owned cube is refused alike.
#[test]
fn an_owned_cube_face_is_refused() {
    on_gc7000(true, |dpy| {
        let before = live();
        let t = make_cube();
        let at = new_alloc(&before);
        let tiles = storage(at);
        for f in 0..6u32 {
            let (img, err) = create(dpy, EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X as u32 + f, t);
            assert!(img.is_null(), "an EGLImage of owned cube face {f}");
            assert_eq!(err, EGL_BAD_PARAMETER, "face {f}");
        }
        assert_eq!(storage(at), tiles, "the refused images left the storage as it was");
    });
}

/// Sources that are not owned (the depth and compressed textures here) are
/// refused with the error they always gave.
#[test]
fn a_depth_or_compressed_source_is_refused_as_before() {
    for owned_on in [true, false] {
        on_gc7000(owned_on, |dpy| {
            for t in [make_depth(), make_compressed()] {
                let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
                assert!(img.is_null(), "owned {owned_on}: an EGLImage of a depth or compressed texture");
                assert_eq!(err, EGL_BAD_PARAMETER);
            }
        });
    }
}

/// With the storage not owned, the 2D texture and the cube face still give
/// an image whose rows are the texture's linear texels.
#[test]
fn a_linear_source_gives_an_image_as_before() {
    on_gc7000(false, |dpy| {
        let t = make_2d();
        let (img, err) = create(dpy, EGL_GL_TEXTURE_2D as u32, t);
        assert!(!img.is_null(), "an EGLImage of a linear 2D texture: 0x{err:x}");
        // SAFETY: the image made above.
        assert_eq!(unsafe { eglDestroyImageKHR(dpy, img) }, 1);

        let cube = make_cube();
        for f in 0..6u32 {
            let (img, err) = create(dpy, EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X as u32 + f, cube);
            assert!(!img.is_null(), "an EGLImage of linear cube face {f}: 0x{err:x}");
            // SAFETY: the image made above.
            assert_eq!(unsafe { eglDestroyImageKHR(dpy, img) }, 1);
        }
    });
}
