// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glTexImage2D on
//! one face of a cube map that has a face made an EGLImage, at the size and
//! format the face has (issue #24). It takes the cube off the image's storage
//! (EGL_KHR_image_base: the siblings keep the old texels); the cube used to
//! get cleared storage, and its other five faces lost their texels.
//!
//! For storage the back end owns (tiled) and for the GL core's linear chain:
//!
//! - The five other faces keep their texels at every level, the cube stays
//!   complete and keeps GL_TEXTURE_MAX_LEVEL, and the new face has its own
//!   texels at level 0 and the old ones at the levels above.
//! - The image's siblings read the old face, and a later write to either side
//!   is not seen on the other. The last sibling frees the old storage, once.
//! - Refused GPU memory gives GL_OUT_OF_MEMORY, and the cube and the image
//!   still share the storage with every texel in it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_cube_image_respec
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::YakoglBackend;
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in OSAL: host memory, and streams that do nothing ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: u64,
    fence: i64,
    /// Refuse every allocation.
    full: bool,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The live allocations' GPU addresses.
fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        if p.full {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        /* addresses only count up, so a freed one never comes back */
        p.bump += (size as u64).div_ceil(4096) * 4096;
        let gpu = heap_base + p.bump;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| match p.allocs.remove(&m.gpu) {
        /* kept, not dropped: a late reader sees the old bytes */
        Some(old) => core::mem::forget(old),
        None if m.impl_.is_null() => {}
        None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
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

/// Who lays the cube out: the back end, in tiles, or the GL core, in rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Storage {
    Owned,
    Linear,
}

/// The Vivante table under another name: the back end owns no layout then
/// (`vivante_table_installed`), and every texture is the GL core's linear
/// chain.
static LINEAR_TABLE: YakoglBackend =
    YakoglBackend { name: c"vivante, linear textures".as_ptr(), ..yakogl::vivante::backend::yakogl_backend_vivante };

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// current EGL context (ES 3) on a pbuffer.
fn on_gc7000(storage: Storage, case: impl FnOnce(EGLDisplay)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = match storage {
            Storage::Owned => &yakogl::vivante::backend::yakogl_backend_vivante,
            Storage::Linear => &LINEAR_TABLE,
        };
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
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(dpy)));
    // SAFETY: the handles made above.
    unsafe {
        assert_eq!(eglMakeCurrent(dpy, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 1);
        eglDestroyContext(dpy, c);
        eglDestroySurface(dpy, s);
        eglTerminate(dpy);
        yakogl::vivante::backend::gc_shutdown();
    }
    let faults = with_platform(|p| {
        p.full = false;
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- the cube ------------------------------------------------------------ */

/// The face that is specified again, and the faces made images.
const FACE: u32 = 2;
const IMAGED: [u32; 2] = [FACE, 4];

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// `side` x `side` RGBA8 texels that differ by place and by `salt`.
fn image(side: u32, salt: u32) -> Vec<u8> {
    let texel = |x: u32, y: u32| [(x * 7 + salt) as u8, (y * 5 + 2 * salt) as u8, (x + y + salt * 3) as u8, 0xff];
    (0..side).flat_map(|y| (0..side).flat_map(move |x| texel(x, y))).collect()
}

fn salt(face: u32, level: u32) -> u32 {
    10 + face * 11 + level * 3
}

/// glTexImage2D of `level` of `face` of the bound cube; its error.
fn specify(face: u32, level: u32, side: u32, texels: Option<&[u8]>) -> GLenum {
    let px = texels.map_or(core::ptr::null(), |t| t.as_ptr().cast());
    let (level, side) = (level as GLint, side as GLsizei);
    let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
    // SAFETY: plain GL calls; `px` is null or holds side x side RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(target, level, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
        glGetError()
    }
}

/// Write every texel of level 0 of the texture bound to `bind` in place.
fn overwrite(bind: GLenum, name: GLuint, target: GLenum, side: u32, texels: &[u8]) {
    let side = side as GLsizei;
    // SAFETY: plain GL calls; `texels` holds side x side RGBA texels.
    unsafe {
        glBindTexture(bind, name);
        glTexSubImage2D(target, 0, 0, 0, side, side, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
    }
    no_error("glTexSubImage2D");
}

/// Level `level` of `target` of texture `t`, `side` texels wide, read back.
fn read(target: GLenum, t: GLuint, level: u32, side: u32) -> Vec<u8> {
    let mut out = vec![0u8; (side * side * 4) as usize];
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls; `out` holds side x side RGBA texels.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, t, level as GLint);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "0x{target:x} level {level}");
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        let side = side as GLsizei;
        glReadPixels(0, 0, side, side, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    no_error("read back");
    out
}

/// A cube with `levels` levels and two faces shared through EGLImages.
struct Shared {
    cube: GLuint,
    side: u32,
    levels: u32,
    /// The cube's storage when the images were made.
    at: u64,
    images: Vec<EGLImage>,
    /// A 2D texture on each image.
    siblings: Vec<GLuint>,
}

impl Shared {
    fn new(dpy: EGLDisplay, side: u32, levels: u32) -> Self {
        let before = live();
        let mut cube: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut cube);
            glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        }
        for l in 0..levels {
            for f in 0..6 {
                let side = side >> l;
                assert_eq!(specify(f, l, side, Some(&image(side, salt(f, l)))), GL_NO_ERROR, "face {f} level {l}");
            }
        }
        // SAFETY: a plain GL call.
        unsafe { glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAX_LEVEL, levels as GLint - 1) };
        no_error("the cube");
        let new: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
        assert_eq!(new.len(), 1, "the cube is one allocation: {new:x?}");
        let allocs = live();
        let images: Vec<EGLImage> = IMAGED
            .iter()
            .map(|f| {
                let target = (EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X as u32 + f) as EGLenum;
                // SAFETY: a plain EGL call with the live current context.
                let img = unsafe {
                    let c = eglGetCurrentContext();
                    eglCreateImageKHR(dpy, c, target, cube as usize as EGLClientBuffer, core::ptr::null())
                };
                assert!(!img.is_null(), "an image of face {f}");
                img
            })
            .collect();
        let siblings = images
            .iter()
            .map(|&img| {
                let mut name: GLuint = 0;
                // SAFETY: plain GL calls with a live image.
                unsafe {
                    glGenTextures(1, &mut name);
                    glBindTexture(GL_TEXTURE_2D, name);
                    glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES);
                }
                no_error("glEGLImageTargetTexture2DOES");
                name
            })
            .collect();
        assert_eq!(live(), allocs, "the images and siblings share the cube's storage");
        let s = Shared { cube, side, levels, at: new[0], images, siblings };
        s.check_cube(None);
        s.check_siblings();
        s
    }

    /// Every level of every face holds its first texels; of `but`, level 0
    /// is left out.
    fn check_cube(&self, but: Option<u32>) {
        for f in 0..6 {
            for l in u32::from(but == Some(f))..self.levels {
                let side = self.side >> l;
                let got = read(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, self.cube, l, side);
                assert!(got == image(side, salt(f, l)), "face {f} level {l} of the cube keeps its texels");
            }
        }
        let mut max = -1;
        // SAFETY: plain GL calls; one writable value.
        unsafe {
            glBindTexture(GL_TEXTURE_CUBE_MAP, self.cube);
            glGetTexParameteriv(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAX_LEVEL, &mut max);
        }
        assert_eq!(max, self.levels as GLint - 1, "GL_TEXTURE_MAX_LEVEL");
    }

    /// The image's siblings hold the faces' first texels.
    fn check_siblings(&self) {
        for (&f, &t) in IMAGED.iter().zip(&self.siblings) {
            let got = read(GL_TEXTURE_2D, t, 0, self.side);
            assert!(got == image(self.side, salt(f, 0)), "the sibling of face {f} reads the old face");
        }
    }

    fn bind(&self) {
        // SAFETY: a plain GL call.
        unsafe { glBindTexture(GL_TEXTURE_CUBE_MAP, self.cube) };
    }

    /// The images and the siblings go one by one: the old storage is freed
    /// with the last. (A second free is a fault `on_gc7000` reports.)
    fn drop_siblings(&self, dpy: EGLDisplay) {
        for &img in &self.images {
            // SAFETY: a live image.
            assert_eq!(unsafe { eglDestroyImageKHR(dpy, img) }, 1);
        }
        for t in &self.siblings {
            assert!(live().contains(&self.at), "a sibling still uses the old storage");
            // SAFETY: a live name.
            unsafe { glDeleteTextures(1, t) };
        }
        no_error("delete the siblings");
    }
}

/// A square power-of-two and a non-power-of-two cube, with and without a
/// chain (levels defined: some or all).
const SHAPES: [(u32, u32); 4] = [(16, 1), (16, 5), (16, 3), (12, 1)];

fn each_shape(storage: Storage, case: impl Fn(EGLDisplay, u32, u32)) {
    for (side, levels) in SHAPES {
        println!("{storage:?} {side}x{side}, {levels} levels");
        on_gc7000(storage, |dpy| case(dpy, side, levels));
    }
}

/* ---- the cases ----------------------------------------------------------- */

fn face_again(storage: Storage) {
    each_shape(storage, |dpy, side, levels| {
        let s = Shared::new(dpy, side, levels);
        let new = image(side, 200);
        let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + FACE;
        s.bind();
        assert_eq!(specify(FACE, 0, side, Some(&new)), GL_NO_ERROR);
        s.check_cube(Some(FACE));
        assert!(read(face, s.cube, 0, side) == new, "the new face has its own texels");
        s.check_siblings();

        /* no longer shared: a write on one side stays there */
        overwrite(GL_TEXTURE_2D, s.siblings[1], GL_TEXTURE_2D, side, &image(side, 99));
        s.check_cube(Some(FACE));
        overwrite(GL_TEXTURE_2D, s.siblings[1], GL_TEXTURE_2D, side, &image(side, salt(IMAGED[1], 0)));
        let newer = image(side, 150);
        overwrite(GL_TEXTURE_CUBE_MAP, s.cube, face, side, &newer);
        s.check_siblings();
        assert!(read(face, s.cube, 0, side) == newer, "a sub-upload into the cube");

        /* the next faces find the cube's own storage */
        let allocs = live();
        s.bind();
        assert_eq!(specify(FACE, 0, side, Some(&new)), GL_NO_ERROR);
        assert_eq!(live(), allocs, "the cube's own storage is kept");

        s.drop_siblings(dpy);
        assert!(!live().contains(&s.at), "the last sibling freed the old storage");
        s.check_cube(Some(FACE));
        assert!(read(face, s.cube, 0, side) == new, "the cube after the siblings are gone");

        /* all six faces are on record: the cube has a chain to make */
        s.bind();
        // SAFETY: a plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
        no_error("glGenerateMipmap of the complete cube");
        // SAFETY: a live name.
        unsafe { glDeleteTextures(1, &s.cube) };
    });
}

/// Without texels in the call the named face is undefined; the others and the
/// siblings are as with texels.
fn face_without_texels(storage: Storage) {
    each_shape(storage, |dpy, side, levels| {
        let s = Shared::new(dpy, side, levels);
        s.bind();
        assert_eq!(specify(FACE, 0, side, None), GL_NO_ERROR);
        s.check_cube(Some(FACE));
        s.check_siblings();
        s.drop_siblings(dpy);
        assert!(!live().contains(&s.at), "the last sibling freed the old storage");
    });
}

fn refused_memory(storage: Storage) {
    each_shape(storage, |dpy, side, levels| {
        let s = Shared::new(dpy, side, levels);
        let allocs = live();
        s.bind();
        with_platform(|p| p.full = true);
        let e = specify(FACE, 0, side, Some(&image(side, 200)));
        with_platform(|p| p.full = false);
        assert_eq!(e, GL_OUT_OF_MEMORY);
        assert_eq!(live(), allocs, "nothing allocated, nothing freed");
        s.check_cube(None);
        s.check_siblings();

        /* still one storage: a write through the cube reaches the sibling */
        let v = image(side, 77);
        overwrite(GL_TEXTURE_CUBE_MAP, s.cube, GL_TEXTURE_CUBE_MAP_POSITIVE_X + FACE, side, &v);
        assert!(read(GL_TEXTURE_2D, s.siblings[0], 0, side) == v, "the cube is still on the image");

        // SAFETY: a live name.
        unsafe { glDeleteTextures(1, &s.cube) };
        s.drop_siblings(dpy);
        assert!(!live().contains(&s.at), "the last user freed the storage");
    });
}

#[test]
fn a_face_specified_again_leaves_the_image_and_keeps_the_others_tiled() {
    face_again(Storage::Owned);
}

#[test]
fn a_face_specified_again_leaves_the_image_and_keeps_the_others_linear() {
    face_again(Storage::Linear);
}

#[test]
fn a_face_specified_without_texels_keeps_the_others_tiled() {
    face_without_texels(Storage::Owned);
}

#[test]
fn a_face_specified_without_texels_keeps_the_others_linear() {
    face_without_texels(Storage::Linear);
}

#[test]
fn refused_memory_leaves_the_cube_and_the_image_as_they_were_tiled() {
    refused_memory(Storage::Owned);
}

#[test]
fn refused_memory_leaves_the_cube_and_the_image_as_they_were_linear() {
    refused_memory(Storage::Linear);
}
