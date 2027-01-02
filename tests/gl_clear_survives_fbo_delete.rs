// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A pending glClear of a framebuffer object that is then deleted still
//! reaches the images attached to it (issue #24): the object goes, a texture,
//! a renderbuffer and an EGLImage's storage stay and hold the clear colour
//! (ES 3.0 4.4.2: deleting a framebuffer leaves the attached images alone).
//! The clear is pending either with the framebuffer still bound or left for
//! the window (for a renderbuffer of this library's own storage that is the
//! parked clear, docs/notes/pvr-extra-kick.md).
//!
//! The back end is a stand-in that paints colour clears into host memory, so
//! what runs is the GL core of the GPU feature.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_clear_survives_fbo_delete
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_clear_survives_fbo_delete
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gl_clear_survives_fbo_delete
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test gl_clear_survives_fbo_delete
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::{self, GlesDraw, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER};
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform and back end ----------------------------------------- */

unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if out.is_null() || size == 0 {
        return -22;
    }
    let layout = std::alloc::Layout::from_size_align(size, 4096).expect("a layout");
    // SAFETY: a non-zero size; kept for the process (a few small buffers).
    let p = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!p.is_null(), "host allocation of {size} bytes");
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: p.cast(), gpu: p as u64, phys: p as u64, size, impl_: p.cast() } };
    0
}

unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}

unsafe extern "C" fn m_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: `out` is a valid out-parameter of the library's call.
    unsafe { *out = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: phys, phys, size, impl_: phys as *mut c_void } };
    0
}

unsafe extern "C" fn m_gpu_rw(_m: *mut OsalGpuMem, _off: usize, _p: *mut c_void, _n: usize) -> i32 {
    0
}

unsafe extern "C" fn m_gpu_write(m: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: forwarded as received.
    unsafe { m_gpu_rw(m, off, src.cast_mut(), n) }
}

unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}

/// The display: a window needs one; what it shows is not under test (the
/// swap's present may show an earlier frame's buffer).
unsafe extern "C" fn m_present(_mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: Some(m_map_phys),
    gpu_write: Some(m_gpu_write),
    gpu_read: Some(m_gpu_rw),
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: Some(m_present),
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

unsafe extern "C" fn b_init() -> i32 {
    0
}

unsafe extern "C" fn b_heap_base(heap: u32) -> u64 {
    match heap {
        GLES_HEAP_SHADER => 0x1000_0000,
        GLES_HEAP_PROGRAM => 0x2000_0000,
        _ => 0x4000_0000,
    }
}

unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// The stand-in GPU: a colour clear paints its whole 32-bit target (the
/// clear colour as RGBA bytes). No draw here has geometry.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a valid draw.
    let d = unsafe { &*d };
    if !(d.do_clear && d.color_write) || d.target_gpu == 0 {
        return 0;
    }
    let px = d.clear_rgba.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    let pitch = backend::draw_pitch(d) as usize;
    for y in 0..d.target_h as usize {
        for x in 0..d.target_w as usize {
            let p = (d.target_gpu as *mut u8).wrapping_add((y * pitch + x) * 4);
            // SAFETY: the target holds `target_h` rows of `pitch` pixels.
            unsafe { core::ptr::copy_nonoverlapping(px.as_ptr(), p, 4) };
        }
    }
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"gl_clear_survives_fbo_delete".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: Some(b_ok),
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

/* ---- the context: an EGL window ------------------------------------------------- */

const N: GLsizei = 64;
const PIXELS: usize = (N * N) as usize;

/* Green and blue: green reads the same whichever way red and blue are
 * stored, and blue is what the images hold before the clear. */
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

static SERIAL: Mutex<usize> = Mutex::new(0);
static ONCE: Once = Once::new();

/// The context (its display, as a number), current, on the window.
fn rig() -> MutexGuard<'static, usize> {
    let mut g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        #[rustfmt::skip]
        let cfg_list = [
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8,
            EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
        ];
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        let win = native(GLES_NATIVE_FORMAT_XRGB8888);
        let win = Box::leak(Box::new(win));
        // SAFETY: the tables are statics, the window leaked; every pointer
        // passed is live for its call.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let dpy = eglGetDisplay(core::ptr::null_mut());
            assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1);
            let mut cfg = core::ptr::null_mut();
            let mut n = 0;
            assert_eq!(eglChooseConfig(dpy, cfg_list.as_ptr(), &mut cfg, 1, &mut n), 1);
            let surface = eglCreateWindowSurface(dpy, cfg, win, core::ptr::null());
            assert!(!surface.is_null(), "eglCreateWindowSurface: {:#x}", eglGetError());
            let c = eglCreateContext(dpy, cfg, core::ptr::null_mut(), ctx_list.as_ptr());
            assert!(!c.is_null());
            assert_eq!(eglMakeCurrent(dpy, surface, surface, c), 1);
            *g = dpy as usize;
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

/// A native buffer of N x N pixels on host memory (kept for the process).
fn native(format: u32) -> GlesNativeWindow {
    let pixels = Box::leak(vec![0u8; PIXELS * 4 + 4096].into_boxed_slice());
    let phys = (pixels.as_mut_ptr() as u64 + 4095) & !4095;
    GlesNativeWindow { phys, width: N as u32, height: N as u32, stride_bytes: N as u32 * 4, format }
}

fn no_error(what: &str) {
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

/// An N x N RGBA8 texture that holds BLUE.
fn texture() -> GLuint {
    let blue = [BLUE; PIXELS];
    let mut t = 0;
    // SAFETY: room for one name; N x N RGBA8 pixels.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let p = blue.as_ptr() as *const c_void;
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, N, N, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    }
    no_error("texture");
    t
}

fn renderbuffer() -> GLuint {
    let mut r = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenRenderbuffers(1, &mut r);
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8_OES, N, N);
    }
    no_error("renderbuffer");
    r
}

#[derive(Clone, Copy)]
enum Image {
    Texture(GLuint),
    Renderbuffer(GLuint),
}

/// A new framebuffer object with `image` as its colour attachment, bound.
fn framebuffer(image: Image) -> GLuint {
    let mut fb = 0;
    // SAFETY: room for one name; the image is live.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match image {
            Image::Texture(t) => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0),
            Image::Renderbuffer(r) => {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, r)
            }
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    no_error("framebuffer");
    fb
}

fn clear(c: [u8; 4]) {
    let [r, g, b, a] = c.map(|v| f32::from(v) / 255.0);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(r, g, b, a);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    no_error("glClear");
}

/// glClear(GREEN) of a framebuffer of `image`, which is then deleted while
/// still bound, or (`left`) after the window is bound again.
fn clear_and_delete(image: Image, left: bool) {
    let fb = framebuffer(image);
    clear(GREEN);
    // SAFETY: a name made above.
    unsafe {
        if left {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        glDeleteFramebuffers(1, &fb);
        glFinish();
    }
    no_error("glDeleteFramebuffers");
}

/// The distinct pixels of `image`, read through a new framebuffer object.
fn read(image: Image) -> Vec<[u8; 4]> {
    let fb = framebuffer(image);
    let mut px = vec![[0x77u8; 4]; PIXELS];
    // SAFETY: room for N x N RGBA8 pixels; a name made above.
    unsafe {
        glReadPixels(0, 0, N, N, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        glDeleteFramebuffers(1, &fb);
    }
    no_error("glReadPixels");
    px.sort();
    px.dedup();
    px
}

/* ---- the rows ----------------------------------------------------------------------- */

fn a_texture_holds_the_clear(left: bool) {
    let _g = rig();
    let t = Image::Texture(texture());
    assert_eq!(read(t), [BLUE]);
    clear_and_delete(t, left);
    assert_eq!(read(t), [GREEN]);
}

#[test]
fn a_texture_bound() {
    a_texture_holds_the_clear(false);
}

#[test]
fn a_texture_left() {
    a_texture_holds_the_clear(true);
}

fn a_renderbuffer_holds_the_clear(left: bool) {
    let _g = rig();
    let r = Image::Renderbuffer(renderbuffer());
    let fb = framebuffer(r);
    clear(BLUE);
    // SAFETY: a name made above.
    unsafe {
        glFinish();
        glDeleteFramebuffers(1, &fb);
    }
    assert_eq!(read(r), [BLUE]);
    clear_and_delete(r, left);
    assert_eq!(read(r), [GREEN]);
}

#[test]
fn a_renderbuffer_bound() {
    a_renderbuffer_holds_the_clear(false);
}

/// The parked clear: a full clear of a renderbuffer left for the window.
#[test]
fn a_renderbuffer_parked() {
    a_renderbuffer_holds_the_clear(true);
}

/// An EGLImage of a native pixmap: the clear goes through one sibling's
/// framebuffer, and the pixmap's own memory holds it.
fn an_eglimage_holds_the_clear(renderbuffer_sibling: bool, left: bool) {
    let g = rig();
    let dpy = *g as EGLDisplay;
    let mut pixmap = native(GLES_NATIVE_FORMAT_RGBA8888);
    // SAFETY: a native buffer's description, read during the call.
    let img = unsafe {
        let buffer = (&raw mut pixmap).cast();
        eglCreateImageKHR(dpy, core::ptr::null_mut(), EGL_NATIVE_PIXMAP_KHR as EGLenum, buffer, core::ptr::null())
    };
    assert!(!img.is_null(), "eglCreateImageKHR");
    let mut name = 0;
    // SAFETY: room for one name; a live image.
    let sibling = unsafe {
        if renderbuffer_sibling {
            glGenRenderbuffers(1, &mut name);
            glBindRenderbuffer(GL_RENDERBUFFER, name);
            glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img);
            Image::Renderbuffer(name)
        } else {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_2D, name);
            glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, img);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            Image::Texture(name)
        }
    };
    no_error("the sibling");
    let memory = || {
        // SAFETY: the pixmap is PIXELS pixels of host memory, kept for the process.
        let mut px = unsafe { core::ptr::read_volatile(pixmap.phys as *const [[u8; 4]; PIXELS]) }.to_vec();
        px.sort();
        px.dedup();
        px
    };
    assert_eq!(memory(), [[0; 4]]);
    clear_and_delete(sibling, left);
    assert_eq!(memory(), [GREEN]);
}

#[test]
fn an_eglimage_texture_bound() {
    an_eglimage_holds_the_clear(false, false);
}

#[test]
fn an_eglimage_texture_left() {
    an_eglimage_holds_the_clear(false, true);
}

#[test]
fn an_eglimage_renderbuffer_bound() {
    an_eglimage_holds_the_clear(true, false);
}

#[test]
fn an_eglimage_renderbuffer_left() {
    an_eglimage_holds_the_clear(true, true);
}

/// The clear goes with the object: a framebuffer made afterwards, which may
/// get the deleted one's name, does not receive it.
#[test]
fn a_new_framebuffer_does_not_get_the_clear() {
    let _g = rig();
    let (a, b) = (Image::Texture(texture()), Image::Texture(texture()));
    let fb = framebuffer(a);
    clear(GREEN);
    /* no glFinish: nothing else may settle the clear before the next bind */
    // SAFETY: a name made above.
    unsafe { glDeleteFramebuffers(1, &fb) };
    assert_eq!(read(b), [BLUE]);
}
