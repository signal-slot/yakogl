// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glGenerateMipmap
//! of a texture on an EGLImage's storage makes its levels (issue #24). It
//! returned with no error and no new level. GL_OES_EGL_image, issue 1: the
//! implementation should allocate the arrays the call specifies and copy the
//! existing data, so the texture leaves the image's storage.
//!
//! For storage the back end owns (tiled) and for the GL core's linear chain:
//!
//! - A source with an old chain, a source without one, a sibling and a cube
//!   map whose face is the image get the levels that the same texture without
//!   an image gets (the control, whose level 1 is checked by hand).
//! - The other users of the image keep its storage and its texels; a later
//!   write to either side is not seen on the other; the last user frees the
//!   storage, once.
//! - Refused GPU memory gives GL_OUT_OF_MEMORY, and the texture is as it was:
//!   its levels, and its place on the image.
//! - A glClear that waits for the next draw is in the copied level. The back
//!   end is offered the texture's own storage to draw the chain in.
//! - A native XRGB8888 buffer's texture gets opaque levels. From then on it is
//!   an ordinary texture: level 0 specified again, by glTexImage2D or
//!   glCopyTexImage2D, leaves the other levels, and uploads keep their alpha.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_image_generate_mipmap
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use yakogl::backend::{GlesTextureBind, YakoglBackend};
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
    /// The next stream fills this allocation with these words: what a GPU
    /// would draw.
    draws: Option<(u64, u64)>,
    /// The storage of each chain the GL core offered the back end.
    offered: Vec<u64>,
    /// The application's own buffer, mapped through `map_phys`.
    pixmap: Vec<u32>,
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

unsafe extern "C" fn p_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        let cpu = p.pixmap.as_mut_ptr() as *mut c_void;
        assert!(size <= p.pixmap.len() * 4, "the mapping lies in the buffer");
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu: phys, phys, size, impl_: cpu } };
    });
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        if let Some((at, v)) = p.draws.take() {
            p.allocs.get_mut(&at).expect("the target is alive when it is drawn").fill(v);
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
    map_phys: Some(p_map_phys),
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

/// Does the back end make the chains it is offered? The stand-in GPU draws
/// nothing, so a case that reads texels leaves them to the GL core's filter.
static GPU_CHAIN: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn chain_hook(b: *const GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: the GL core passes a live binding.
    with_platform(|p| p.offered.push(unsafe { (*b).base_gpu }));
    if !GPU_CHAIN.load(Ordering::Relaxed) {
        return 0;
    }
    // SAFETY: the caller's arguments, passed on.
    unsafe { yakogl::vivante::mipmap::gc_generate_mipmap(b, levels) }
}

static OWNED_TABLE: YakoglBackend =
    YakoglBackend { generate_mipmap: Some(chain_hook), ..yakogl::vivante::backend::yakogl_backend_vivante };

/// The Vivante table under another name: the back end owns no layout then
/// (`vivante_table_installed`), and every texture is the GL core's linear
/// chain.
static LINEAR_TABLE: YakoglBackend = YakoglBackend { name: c"vivante, linear textures".as_ptr(), ..OWNED_TABLE };

/// Run `case` with the Vivante back end up on the stand-in OSAL and a
/// current EGL context (ES 3) on a pbuffer.
fn on_gc7000(storage: Storage, case: impl FnOnce(EGLDisplay)) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = match storage {
            Storage::Owned => &OWNED_TABLE,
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
    GPU_CHAIN.store(false, Ordering::Relaxed); /* a case that failed left it on */
    let faults = with_platform(|p| {
        p.full = false;
        p.draws = None;
        p.offered.clear();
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

/* ---- textures ------------------------------------------------------------ */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

type Size = (u32, u32);

/// A power of two, and two non-power-of-two sizes, one of them odd.
const SIZES: [Size; 3] = [(16, 16), (12, 20), (13, 7)];

fn levels_of((w, h): Size) -> u32 {
    w.max(h).ilog2() + 1
}

fn level_size((w, h): Size, l: u32) -> Size {
    ((w >> l).max(1), (h >> l).max(1))
}

/// RGBA8 texels that differ by place, channel and `salt`.
fn image((w, h): Size, salt: u32) -> Vec<u8> {
    let texel = |x: u32, y: u32| [(x * 7 + salt) as u8, (y * 5 + 2 * salt) as u8, (x + y + salt * 3) as u8, 0xff];
    (0..h).flat_map(|y| (0..w).flat_map(move |x| texel(x, y))).collect()
}

/// [`image`] with an alpha that is not 1.
fn translucent(size: Size, salt: u32) -> Vec<u8> {
    image(size, salt).as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2], 40]).collect()
}

/// The 2x2 box, rounded half up, of an image with even sides.
fn halved((w, h): Size, px: &[u8]) -> Vec<u8> {
    let at = |x: u32, y: u32, c: u32| u32::from(px[((y * w + x) * 4 + c) as usize]);
    let texel = |x: u32, y: u32, c: u32| {
        let (x, y) = (2 * x, 2 * y);
        ((at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c) + 2) / 4) as u8
    };
    (0..h / 2).flat_map(|y| (0..w / 2).flat_map(move |x| (0..4).map(move |c| texel(x, y, c)))).collect()
}

fn specify(target: GLenum, level: u32, (w, h): Size, px: &[u8]) {
    let (level, w, h) = (level as GLint, w as GLsizei, h as GLsizei);
    // SAFETY: plain GL calls; `px` holds w x h RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(target, level, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
    }
    no_error("glTexImage2D");
}

fn gen_bound(bind: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(bind, name);
    }
    name
}

fn delete(name: GLuint) {
    // SAFETY: a live name.
    unsafe { glDeleteTextures(1, &name) };
    no_error("glDeleteTextures");
}

/// A new 2D texture: level 0 is `px`; with `old_chain` every other level
/// holds texels that no filter of `px` makes.
fn texture(size: Size, px: &[u8], old_chain: bool) -> GLuint {
    let t = gen_bound(GL_TEXTURE_2D);
    specify(GL_TEXTURE_2D, 0, size, px);
    for l in 1..if old_chain { levels_of(size) } else { 1 } {
        let s = level_size(size, l);
        specify(GL_TEXTURE_2D, l, s, &image(s, 120 + l));
    }
    t
}

/// Write every texel of level 0 in place.
fn overwrite(t: GLuint, (w, h): Size, px: &[u8]) {
    // SAFETY: plain GL calls; `px` holds w x h RGBA texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        let (w, h) = (w as GLsizei, h as GLsizei);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
    }
    no_error("glTexSubImage2D");
}

/// Run `f` with a framebuffer bound whose colour is `level` of `t`.
fn attached(target: GLenum, t: GLuint, level: u32, f: impl FnOnce()) {
    let mut fbo = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, t, level as GLint);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "0x{target:x} level {level}");
        f();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    no_error("the framebuffer");
}

fn read_face(target: GLenum, t: GLuint, size: Size, level: u32) -> Vec<u8> {
    let (w, h) = level_size(size, level);
    let mut out = vec![0u8; (w * h * 4) as usize];
    attached(target, t, level, || {
        // SAFETY: plain GL calls; `out` holds w x h RGBA texels.
        unsafe {
            glPixelStorei(GL_PACK_ALIGNMENT, 1);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        }
    });
    out
}

fn read(t: GLuint, size: Size, level: u32) -> Vec<u8> {
    read_face(GL_TEXTURE_2D, t, size, level)
}

/// Every level of `t` from level `from`.
fn chain(t: GLuint, size: Size, from: u32) -> Vec<Vec<u8>> {
    (from..levels_of(size)).map(|l| read(t, size, l)).collect()
}

/// glGenerateMipmap of `t`; its error.
fn generate(bind: GLenum, t: GLuint) -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(bind, t);
        glGenerateMipmap(bind);
        glGetError()
    }
}

/// The chain of `px` in a texture that never was on an image.
fn control(size: Size, px: &[u8]) -> Vec<Vec<u8>> {
    let t = texture(size, px, false);
    assert_eq!(generate(GL_TEXTURE_2D, t), GL_NO_ERROR);
    let c = chain(t, size, 0);
    assert!(c[0] == px, "the control's level 0");
    if size.0.is_multiple_of(2) && size.1.is_multiple_of(2) {
        assert!(c[1] == halved(size, px), "the control's level 1 is the box of level 0");
    }
    delete(t);
    c
}

fn image_of(dpy: EGLDisplay, target: u32, t: GLuint) -> EGLImage {
    // SAFETY: a plain EGL call with the live current context.
    let img = unsafe {
        let c = eglGetCurrentContext();
        eglCreateImageKHR(dpy, c, target as EGLenum, t as usize as EGLClientBuffer, core::ptr::null())
    };
    assert!(!img.is_null(), "an image");
    img
}

fn sibling_of(img: EGLImage) -> GLuint {
    let t = gen_bound(GL_TEXTURE_2D);
    // SAFETY: a plain GL call with a live image.
    unsafe { glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img as GLeglImageOES) };
    no_error("glEGLImageTargetTexture2DOES");
    t
}

fn destroy(dpy: EGLDisplay, img: EGLImage) {
    // SAFETY: a live image.
    assert_eq!(unsafe { eglDestroyImageKHR(dpy, img) }, 1);
}

/// The allocation `f` makes, its only one.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let before = live();
    let r = f();
    let new: Vec<u64> = live().into_iter().filter(|a| !before.contains(a)).collect();
    assert_eq!(new.len(), 1, "one allocation: {new:x?}");
    (r, new[0])
}

const STORAGES: [Storage; 2] = [Storage::Owned, Storage::Linear];

fn each(case: impl Fn(EGLDisplay, Size)) {
    for storage in STORAGES {
        for size in SIZES {
            println!("{storage:?} {size:?}");
            on_gc7000(storage, |dpy| case(dpy, size));
        }
    }
}

/* ---- the cases ----------------------------------------------------------- */

/// A source and a sibling on one image; the chain of one of them is made.
fn leaves(dpy: EGLDisplay, size: Size, old_chain: bool, of_sibling: bool) {
    let (px, newer, newest) = (image(size, 10), image(size, 60), image(size, 90));
    let want = control(size, &px);
    let (source, at) = allocated(|| texture(size, &px, false));
    /* a NPOT source's chain moves it to other storage */
    let (source, at) = if old_chain {
        delete(source);
        let before = live();
        let t = texture(size, &px, true);
        (t, *live().iter().find(|a| !before.contains(a)).expect("the source's storage"))
    } else {
        (source, at)
    };
    let img = image_of(dpy, EGL_GL_TEXTURE_2D_KHR as u32, source);
    let sibling = sibling_of(img);
    let (t, other) = if of_sibling { (sibling, source) } else { (source, sibling) };

    let (e, own) = allocated(|| generate(GL_TEXTURE_2D, t));
    assert_eq!(e, GL_NO_ERROR);
    assert!(live().contains(&at), "the image keeps its storage");
    assert!(chain(t, size, 0) == want, "the chain is the one made without an image");
    assert!(read(other, size, 0) == px, "the other user keeps its texels");

    /* on its own: no write on one side is seen on the other */
    overwrite(other, size, &newer);
    assert!(chain(t, size, 0) == want, "a write to the image's storage stays there");
    overwrite(t, size, &newest);
    assert!(read(other, size, 0) == newer, "a write to the texture stays there");
    let third = sibling_of(img);
    assert!(read(third, size, 0) == newer, "a new sibling finds the image's texels");

    /* again, in the storage it has now */
    let allocs = live();
    assert_eq!(generate(GL_TEXTURE_2D, t), GL_NO_ERROR);
    assert_eq!(live(), allocs, "the texture's own storage is kept");
    assert!(chain(t, size, 0) == control(size, &newest), "the second chain");

    destroy(dpy, img);
    delete(third);
    assert!(live().contains(&at), "a texture still uses the image's storage");
    delete(other);
    assert!(!live().contains(&at), "the last user freed the image's storage");
    delete(t);
    assert!(!live().contains(&own), "the texture freed its own");
}

#[test]
fn a_source_with_an_old_chain_gets_new_levels() {
    each(|dpy, size| leaves(dpy, size, true, false));
}

#[test]
fn a_source_without_a_chain_gets_its_levels() {
    each(|dpy, size| leaves(dpy, size, false, false));
}

#[test]
fn a_sibling_gets_its_levels() {
    each(|dpy, size| leaves(dpy, size, false, true));
}

#[test]
fn a_texture_without_an_image_gets_its_levels() {
    each(|_, size| {
        let px = image(size, 10);
        control(size, &px);
        let t = texture(size, &px, true);
        assert_eq!(generate(GL_TEXTURE_2D, t), GL_NO_ERROR);
        assert!(chain(t, size, 0) == control(size, &px), "an old chain is replaced");
    });
}

#[test]
fn a_cube_map_whose_face_is_an_image_gets_its_levels() {
    for storage in STORAGES {
        for side in [16, 12] {
            on_gc7000(storage, |dpy| {
                let size = (side, side);
                let cube = gen_bound(GL_TEXTURE_CUBE_MAP);
                let faces = || (0..6).map(|f| (GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, image(size, 10 + 11 * f)));
                let (_, at) = allocated(|| faces().for_each(|(face, px)| specify(face, 0, size, &px)));
                let img = image_of(dpy, EGL_GL_TEXTURE_CUBE_MAP_POSITIVE_X as u32 + 2, cube);
                let sibling = sibling_of(img);
                assert_eq!(generate(GL_TEXTURE_CUBE_MAP, cube), GL_NO_ERROR);
                for (face, px) in faces() {
                    assert!(read_face(face, cube, size, 0) == px, "{storage:?} 0x{face:x}: level 0");
                    let (l1, half) = (read_face(face, cube, size, 1), halved(size, &px));
                    assert!(l1 == half, "{storage:?} 0x{face:x}: level 1");
                    assert!(read_face(face, cube, size, 2) == halved((side / 2, side / 2), &half), "level 2");
                }
                assert!(read(sibling, size, 0) == image(size, 32), "the sibling keeps the face");
                destroy(dpy, img);
                delete(cube);
                assert!(live().contains(&at), "the sibling still uses the image's storage");
                delete(sibling);
                assert!(!live().contains(&at), "freed with its last user");
            });
        }
    }
}

#[test]
fn refused_memory_leaves_the_texture_as_it_was() {
    each(|dpy, size| {
        for of_sibling in [false, true] {
            let px = image(size, 10);
            let source = texture(size, &px, true);
            let old = chain(source, size, 1);
            let img = image_of(dpy, EGL_GL_TEXTURE_2D_KHR as u32, source);
            let sibling = sibling_of(img);
            let (t, other) = if of_sibling { (sibling, source) } else { (source, sibling) };
            let allocs = live();
            with_platform(|p| p.full = true);
            let e = generate(GL_TEXTURE_2D, t);
            with_platform(|p| p.full = false);
            assert_eq!(e, GL_OUT_OF_MEMORY);
            assert_eq!(live(), allocs, "nothing allocated, nothing freed");
            assert!(read(t, size, 0) == px && read(other, size, 0) == px, "level 0");
            assert!(chain(source, size, 1) == old, "the source's old levels");

            /* still on the image, both ways */
            let (a, b) = (image(size, 60), image(size, 90));
            overwrite(t, size, &a);
            assert!(read(other, size, 0) == a, "the texture still writes the image's storage");
            overwrite(other, size, &b);
            assert!(read(t, size, 0) == b, "and reads it");

            assert_eq!(generate(GL_TEXTURE_2D, t), GL_NO_ERROR);
            assert!(chain(t, size, 0) == control(size, &b), "the chain once there is memory");
            destroy(dpy, img);
            delete(source);
            delete(sibling);
        }
    });
}

#[test]
fn a_waiting_clear_is_in_the_copied_level() {
    each(|dpy, size| {
        for of_sibling in [false, true] {
            let (source, at) = allocated(|| texture(size, &image(size, 10), false));
            let img = image_of(dpy, EGL_GL_TEXTURE_2D_KHR as u32, source);
            let sibling = sibling_of(img);
            let t = if of_sibling { sibling } else { source };
            /* cleared through the source; the stand-in GPU draws B,G,R,A */
            attached(GL_TEXTURE_2D, source, 0, || {
                // SAFETY: plain GL calls.
                unsafe {
                    glClearColor(1.0, 0.0, 0.2, 1.0);
                    glClear(GL_COLOR_BUFFER_BIT);
                }
                with_platform(|p| p.draws = Some((at, 0xffff_0033_ffff_0033)));
                assert_eq!(generate(GL_TEXTURE_2D, t), GL_NO_ERROR);
                assert!(with_platform(|p| p.draws.is_none()), "the clear was submitted");
            });
            for (l, px) in chain(t, size, 0).iter().enumerate() {
                assert!(px.as_chunks::<4>().0.iter().all(|p| *p == [0xff, 0, 0x33, 0xff]), "level {l}: {:?}", &px[..4]);
            }
            destroy(dpy, img);
            delete(source);
            delete(sibling);
        }
    });
}

#[test]
fn the_back_end_is_offered_the_textures_own_storage() {
    on_gc7000(Storage::Owned, |dpy| {
        let size = (16, 16);
        let source = texture(size, &image(size, 10), false);
        let img = image_of(dpy, EGL_GL_TEXTURE_2D_KHR as u32, source);
        let sibling = sibling_of(img);
        GPU_CHAIN.store(true, Ordering::Relaxed);
        let (e, own) = allocated(|| generate(GL_TEXTURE_2D, sibling));
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(with_platform(|p| core::mem::take(&mut p.offered)), [own]);
        let c = yakogl::gl::context::current().expect("the context");
        let t = &c.objs_ref().textures[sibling as usize];
        assert!(t.chain_in_backend && !t.external && t.pe_order, "the GPU draws the chain from B,G,R,A texels");
    });
}

/// Immutable storage stays immutable, and with no level to make the texture
/// stays on the image.
#[test]
fn immutable_storage_and_a_chain_of_one_level() {
    each(|dpy, size| {
        let px = image(size, 10);
        let source = gen_bound(GL_TEXTURE_2D);
        // SAFETY: a plain GL call.
        unsafe { glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, size.0 as GLsizei, size.1 as GLsizei) };
        overwrite(source, size, &px);
        let img = image_of(dpy, EGL_GL_TEXTURE_2D_KHR as u32, source);
        let sibling = sibling_of(img);
        let allocs = live();
        let mut immutable = [0; 2];
        // SAFETY: plain GL calls; one writable value each.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 0);
            assert_eq!(generate(GL_TEXTURE_2D, sibling), GL_NO_ERROR);
            assert_eq!(live(), allocs, "no level to make: still on the image");
            assert_eq!(generate(GL_TEXTURE_2D, source), GL_NO_ERROR);
            glGetTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_IMMUTABLE_FORMAT, &mut immutable[0]);
            glGetTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_IMMUTABLE_LEVELS, &mut immutable[1]);
        }
        assert_eq!(immutable, [1, 3], "immutable, with its level count");
        let want = control(size, &px);
        assert!((0..3).all(|l| read(source, size, l) == want[l as usize]), "its three levels");
        assert!(read(sibling, size, 0) == px, "the sibling");
    });
}

#[test]
fn a_native_xrgb_buffer_s_texture_gets_opaque_levels() {
    each(|dpy, size| {
        let px = image(size, 10);
        /* B,G,R,X with X = 0, in rows of an even number of pixels */
        let pitch = (size.0 + 1) & !1;
        let mut words = vec![0u32; (pitch * size.1) as usize];
        for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i as u32 % size.0, i as u32 / size.0);
            words[(y * pitch + x) as usize] = u32::from_le_bytes([p[2], p[1], p[0], 0]);
        }
        with_platform(|p| p.pixmap = words.clone());
        let mut nb = GlesNativeWindow {
            width: size.0,
            height: size.1,
            stride_bytes: pitch * 4,
            format: GLES_NATIVE_FORMAT_XRGB8888,
            phys: 0x9000_0000,
        };
        // SAFETY: `nb` describes the platform's buffer.
        let img = unsafe {
            let buf = &mut nb as *mut GlesNativeWindow as EGLClientBuffer;
            eglCreateImage(dpy, core::ptr::null_mut(), EGL_NATIVE_PIXMAP_KHR as EGLenum, buf, core::ptr::null())
        };
        assert!(!img.is_null(), "an image of the buffer");
        let t = sibling_of(img);
        let want = control(size, &px);
        assert_eq!(generate(GL_TEXTURE_2D, t), GL_NO_ERROR);
        assert!(chain(t, size, 0) == want, "every level, alpha 1");
        assert!(with_platform(|p| p.pixmap == words), "the application's buffer is untouched");

        /* an ordinary texture from here on: another image in level 0 leaves
         * the levels above it */
        let defined = || {
            let c = yakogl::gl::context::current().expect("the context");
            c.objs_ref().textures[t as usize].level_defined
        };
        let whole = (1u16 << levels_of(size)) - 1;
        let clear = translucent(size, 60);
        specify(GL_TEXTURE_2D, 0, size, &clear);
        assert_eq!(defined(), whole, "glTexImage2D of level 0 keeps levels 1..");
        assert!(read(t, size, 0) == clear, "a new image has the alpha it was given");
        assert!(chain(t, size, 1) == want[1..], "levels 1.. are as they were");

        let other = texture(size, &px, false);
        attached(GL_TEXTURE_2D, other, 0, || {
            // SAFETY: plain GL calls.
            unsafe {
                glBindTexture(GL_TEXTURE_2D, t);
                glCopyTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 0, 0, size.0 as GLsizei, size.1 as GLsizei, 0);
            }
        });
        assert_eq!(defined(), whole, "glCopyTexImage2D of level 0 keeps levels 1..");
        assert!(chain(t, size, 0) == want, "the copied level 0 and the levels above it");

        /* an upload above level 0 keeps its alpha too */
        // SAFETY: a plain GL call.
        unsafe { glBindTexture(GL_TEXTURE_2D, t) };
        let (s1, clear) = (level_size(size, 1), translucent(level_size(size, 1), 90));
        specify(GL_TEXTURE_2D, 1, s1, &clear);
        assert!(read(t, size, 1) == clear, "level 1 has the alpha it was given");
        assert!(read(t, size, 0) == want[0] && chain(t, size, 2) == want[2..], "the other levels");
        delete(other);
        destroy(dpy, img);
    });
}
