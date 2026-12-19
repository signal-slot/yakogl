// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//!
//! Re-attaching the image an attachment point already holds, behind the
//! default-off option `gl_set_reattach_same_keeps` (src/gl/framebuffer.rs,
//! plan #518, issue #1006). glmark2 shadow re-attaches its depth texture
//! to its framebuffer object every frame (`scene-shadow.cpp`,
//! `DepthRenderTarget::enable`); `replace_attachment` then emitted the
//! window's parked clear as a clear-only kick, and the window's draw loaded
//! what it stored (docs/notes/am62p-shadow-refract.md, "Kick 1 is dead").
//!
//! * off (the default): the re-attach emits the window's parked clear as a
//!   clear-only kick, as before the option;
//! * on: the same frame has no clear-only kick; the window's clear rides in
//!   the window's draw, and the window ends with the same pixels;
//! * on: draw into a texture, re-attach it, read back: the draw is there,
//!   and no clear reached the back end;
//! * on: attaching a different texture logs the same kicks as with the
//!   option off.
//!
//! The back end is the stand-in of tests/gl_pending_clear_rebind.rs: a draw
//! that carries a clear fills its target with the clear colour, a draw with
//! geometry then fills it with `DRAWN`; each call is logged.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test gl_reattach_same
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_reattach_same
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", any(feature = "gpu-powervr", feature = "gpu-v3d")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};

use yakogl::backend::{self, GlesDraw, YakoglBackend, GLES_HEAP_PROGRAM, GLES_HEAP_SHADER};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the stand-in platform ------------------------------------------------------ */

/// One call of the back end's `draw`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rec {
    target: u64,
    /// The draw carries a colour clear (fused, or a clear-only kick).
    clear: Option<[u8; 4]>,
    /// The draw has geometry (a clear-only kick has none).
    geometry: bool,
}

struct Log {
    draws: Vec<Rec>,
}

static LOG: Mutex<Log> = Mutex::new(Log { draws: Vec::new() });

fn log() -> MutexGuard<'static, Log> {
    LOG.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a geometry draw paints (its whole target, the stand-in ignores the
/// shader).
const DRAWN: [u8; 4] = [10, 200, 30, 255];

fn unorm8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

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
    unsafe { *out = OsalGpuMem { cpu: core::ptr::null_mut(), gpu: phys, phys, size, impl_: core::ptr::null_mut() } };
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

/// The stand-in GPU: logs the draw, then paints its 32-bit target (the
/// clear colour as RGBA bytes over the whole target for a colour clear,
/// then `DRAWN` for a draw with geometry).
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the core passes a valid draw.
    let d = unsafe { &*d };
    let clear = (d.do_clear && d.color_write).then(|| unorm8(d.clear_rgba));
    let geometry = d.index_count != 0;
    log().draws.push(Rec { target: d.target_gpu, clear, geometry });
    if d.target_gpu == 0 {
        return 0;
    }
    let pitch = backend::draw_pitch(d) as usize;
    for px in [clear, geometry.then_some(DRAWN)].into_iter().flatten() {
        for y in 0..d.target_h as usize {
            for x in 0..d.target_w as usize {
                let p = (d.target_gpu as *mut u8).wrapping_add((y * pitch + x) * 4);
                // SAFETY: the target holds `target_h` rows of `pitch` pixels.
                unsafe { core::ptr::copy_nonoverlapping(px.as_ptr(), p, 4) };
            }
        }
    }
    0
}

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"gl_reattach_same".as_ptr() as *const c_char,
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

/* ---- the context: an EGL window, framebuffer objects, a program ------------------ */

const W: u32 = 8;
const H: u32 = 4;
/// The framebuffer objects' size.
const N: GLsizei = 4;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

struct Rig {
    dpy: EGLDisplay,
    surface: EGLSurface,
    prog: GLuint,
}

// SAFETY: the handles are used under SERIAL alone.
unsafe impl Send for Rig {}

static SERIAL: Mutex<Option<Rig>> = Mutex::new(None);
static ONCE: Once = Once::new();

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn shader(type_: GLenum, src: &str) -> GLuint {
    let src = std::ffi::CString::new(src).unwrap();
    // SAFETY: plain GL calls; `src` is NUL-terminated.
    unsafe {
        let s = glCreateShader(type_);
        glShaderSource(s, 1, &src.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile");
        s
    }
}

/// The context, current, with nothing pending, the log empty and the
/// option `on` or off.
fn rig(on: bool) -> MutexGuard<'static, Option<Rig>> {
    let mut g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        #[rustfmt::skip]
        let cfg_list = [
            EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_DEPTH_SIZE, 16,
            EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
        ];
        let ctx_list = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        let pixels = Box::leak(vec![0u8; (W * H * 4) as usize + 4096].into_boxed_slice());
        let phys = (pixels.as_mut_ptr() as u64 + 4095) & !4095;
        let win = Box::leak(Box::new(GlesNativeWindow {
            phys,
            width: W,
            height: H,
            stride_bytes: W * 4,
            format: GLES_NATIVE_FORMAT_XRGB8888,
        }));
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
            let (v, f) = (
                shader(GL_VERTEX_SHADER, "attribute vec4 p; void main() { gl_Position = p; }"),
                shader(GL_FRAGMENT_SHADER, "precision mediump float; void main() { gl_FragColor = vec4(1.0); }"),
            );
            let prog = glCreateProgram();
            glAttachShader(prog, v);
            glAttachShader(prog, f);
            glBindAttribLocation(prog, 0, c"p".as_ptr());
            glLinkProgram(prog);
            let mut ok = 0;
            glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link");
            *g = Some(Rig { dpy, surface, prog });
        }
    });
    gl_set_reattach_same_keeps(0);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_SCISSOR_TEST);
        glFinish();
    }
    while err() != GL_NO_ERROR {}
    log().draws.clear();
    gl_set_reattach_same_keeps(on as i32);
    g
}

/// An N x N RGBA8 texture (`depth`: a GL_DEPTH_COMPONENT24 one, glmark2
/// shadow's shadow map; sized, as an ES 3.0 report attaches only a sized
/// depth format).
fn texture(depth: bool) -> GLuint {
    let mut t = 0;
    let (internal, format, type_) = if depth {
        (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT)
    } else {
        (GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE)
    };
    // SAFETY: room for one name; a null image.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, N, N, 0, format, type_, core::ptr::null());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    assert_eq!(err(), GL_NO_ERROR, "texture");
    t
}

/// A framebuffer object with texture `t` at `point`, and the texture.
struct Fbo {
    fb: GLuint,
    tex: Vec<GLuint>,
}

impl Fbo {
    fn new(point: GLenum, t: GLuint) -> Fbo {
        let mut fb = 0;
        // SAFETY: room for one name; `t` is a texture this test made.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        assert_eq!(err(), GL_NO_ERROR, "framebuffer setup");
        Fbo { fb, tex: vec![t] }
    }

    fn bind(&self) {
        // SAFETY: plain GL calls on a name this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, self.fb);
            glViewport(0, 0, N, N);
        }
    }

    /// The distinct pixels of the bound framebuffer (glReadPixels, N x N).
    fn read(&self) -> Vec<[u8; 4]> {
        self.bind();
        let mut px = vec![0x77u8; (N * N) as usize * 4];
        // SAFETY: room for N x N RGBA8 pixels.
        unsafe { glReadPixels(0, 0, N, N, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
        assert_eq!(err(), GL_NO_ERROR, "glReadPixels");
        let mut v: Vec<[u8; 4]> = px.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        v.sort();
        v.dedup();
        v
    }
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteTextures(self.tex.len() as GLsizei, self.tex.as_ptr());
        }
    }
}

/// glFramebufferTexture2D of the bound framebuffer.
fn attach(point: GLenum, t: GLuint) {
    // SAFETY: plain GL call on a name this test made.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0) };
    assert_eq!(err(), GL_NO_ERROR, "glFramebufferTexture2D");
}

/// glClear of the bound framebuffer to `c`: every attachment, no scissor.
fn clear(c: [f32; 4], bits: GLbitfield) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(c[0], c[1], c[2], c[3]);
        glClear(bits);
    }
    assert_eq!(err(), GL_NO_ERROR, "glClear");
}

static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

fn draw(rig: &Rig) {
    // SAFETY: plain GL calls; the array is a static.
    unsafe {
        glUseProgram(rig.prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(err(), GL_NO_ERROR, "glDrawArrays");
}

fn swap(rig: &Rig) {
    // SAFETY: the rig's live display and surface.
    assert_eq!(unsafe { eglSwapBuffers(rig.dpy, rig.surface) }, 1, "eglSwapBuffers: {:#x}", unsafe { eglGetError() });
}

fn window() {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, W as GLint, H as GLint);
    }
}

/// The draws logged so far.
fn draws() -> Vec<Rec> {
    log().draws.clone()
}

/// One frame of glmark2 shadow's shape: clear the window, bind the shadow
/// map's framebuffer, re-attach its depth texture, clear its depth and draw
/// into it, bind the window and draw. Returns the frame's kicks and the
/// window's target (the stand-in's address of the frame's buffer).
fn shadow_frame(rig: &Rig, shadow: &Fbo) -> (Vec<Rec>, u64) {
    log().draws.clear();
    window();
    clear(BLUE, GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    shadow.bind();
    attach(GL_DEPTH_ATTACHMENT, shadow.tex[0]);
    clear(RED, GL_DEPTH_BUFFER_BIT);
    draw(rig);
    window();
    draw(rig);
    let tw = draws().last().expect("the window's draw").target;
    swap(rig);
    (draws(), tw)
}

/* ---- the rows ----------------------------------------------------------------------- */

/// Off, the default: the re-attach emits the window's parked clear as a
/// clear-only kick, as before the option (three kicks a frame).
#[test]
fn off_the_reattach_emits_the_window_clear() {
    let g = rig(false);
    let rig = g.as_ref().unwrap();
    let shadow = Fbo::new(GL_DEPTH_ATTACHMENT, texture(true));
    for _ in 0..2 {
        let (d, tw) = shadow_frame(rig, &shadow);
        assert_eq!(d.len(), 3, "{d:?}");
        assert_eq!(d[0], Rec { target: tw, clear: Some(unorm8(BLUE)), geometry: false }, "the dead clear kick: {d:?}");
        assert!(d[1].geometry && d[1].target != tw, "the shadow map's draw: {d:?}");
        assert_eq!(d[2], Rec { target: tw, clear: None, geometry: true }, "the window's draw loads: {d:?}");
    }
}

/// On: the same frame has no clear-only kick; the window's clear rides in
/// the window's draw (two kicks a frame), and the frame's buffer holds the
/// same pixels.
#[test]
fn on_the_reattach_keeps_the_window_clear_parked() {
    let g = rig(true);
    let rig = g.as_ref().unwrap();
    let shadow = Fbo::new(GL_DEPTH_ATTACHMENT, texture(true));
    for _ in 0..2 {
        let (d, tw) = shadow_frame(rig, &shadow);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d[0].geometry && d[0].target != tw, "the shadow map's draw: {d:?}");
        assert_eq!(d[1], Rec { target: tw, clear: Some(unorm8(BLUE)), geometry: true }, "{d:?}");
        assert!(d.iter().all(|r| r.geometry), "no clear-only kick: {d:?}");
        // SAFETY: the stand-in's window buffers are host memory of W x H pixels.
        let px = unsafe { core::slice::from_raw_parts(tw as *const [u8; 4], (W * H) as usize) };
        assert!(px.iter().all(|p| *p == DRAWN), "the frame's buffer: {px:?}");
    }
}

/// On: draw into a colour texture, re-attach it, read back: the draw is
/// there, and no clear reached the back end.
#[test]
fn on_the_reattach_keeps_the_contents() {
    let g = rig(true);
    let rig = g.as_ref().unwrap();
    let f = Fbo::new(GL_COLOR_ATTACHMENT0, texture(false));
    f.bind();
    clear(RED, GL_COLOR_BUFFER_BIT);
    draw(rig);
    attach(GL_COLOR_ATTACHMENT0, f.tex[0]);
    assert_eq!(f.read(), [DRAWN], "the draw before the re-attach");
    attach(GL_COLOR_ATTACHMENT0, f.tex[0]);
    assert_eq!(f.read(), [DRAWN], "a second re-attach after the read");
    let d = draws();
    assert_eq!(d.len(), 1, "one kick, the draw with its clear: {d:?}");
    assert!(d[0].geometry && d[0].clear == Some(unorm8(RED)), "{d:?}");
}

/// The kicks of: clear the window, bind a framebuffer, attach a second
/// colour texture, draw, read back, with the option `on`.
fn other_texture_kicks(on: bool) -> (Vec<Rec>, Vec<[u8; 4]>) {
    let g = rig(on);
    let rig = g.as_ref().unwrap();
    let mut f = Fbo::new(GL_COLOR_ATTACHMENT0, texture(false));
    let other = texture(false);
    f.tex.push(other);
    window();
    clear(BLUE, GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    f.bind();
    attach(GL_COLOR_ATTACHMENT0, other);
    draw(rig);
    let px = f.read();
    let d = draws();
    /* the targets differ from run to run: keep what the rows compare */
    (d.into_iter().map(|r| Rec { target: 0, ..r }).collect(), px)
}

/// Attaching a different texture logs the same kicks with the option on as
/// with it off: the window's parked clear goes out at the attach.
#[test]
fn a_different_texture_behaves_as_before() {
    let off = other_texture_kicks(false);
    let on = other_texture_kicks(true);
    assert_eq!(on, off);
    assert_eq!(off.0[0], Rec { target: 0, clear: Some(unorm8(BLUE)), geometry: false }, "{off:?}");
    assert_eq!(off.1, [DRAWN]);
}
