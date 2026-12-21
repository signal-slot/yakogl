// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-core 4x framebuffers at dEQP's sizes (119x131, 40x40) and at edge sizes
//! (1x1, 1x4096, 4096x1, up to GL_MAX_RENDERBUFFER_SIZE, and GL_INVALID_VALUE
//! above it), on the 4x stand-in back end of tests/es3_msaa_gl.rs (its helpers
//! are copied here): renderbuffer storage, completeness, `GlesDraw::samples`,
//! target size and viewport, and the resolve blit (equal odd-sized rectangles
//! are accepted, differing rectangles are GL_INVALID_OPERATION).
//!
//! HOST-ONLY: the stand-in back end resolves by filling memory; nothing here
//! was run on a GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_msaa_gl_sizes
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context::tex_pitch;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed by one draw.
#[derive(Clone, Debug)]
struct Seen {
    draws: bool,
    samples: u8,
    target_w: u32,
    target_h: u32,
    viewport: [i32; 4],
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
static PENDING: Mutex<Vec<(u64, u32, u32)>> = Mutex::new(Vec::new());

/// The colour the stand-in's job-end resolve leaves in an RGBA8 target.
const RESOLVED: [u8; 4] = [0x40, 0x80, 0xc0, 0xff];

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        samples: d.samples,
        target_w: d.target_w,
        target_h: d.target_h,
        viewport: d.viewport,
    });
    if d.samples > 1 {
        PENDING.lock().unwrap().push((d.target_gpu, d.target_w, d.target_h));
    }
    0
}

/// The jobs are complete: `rb.mem` of every 4x renderbuffer drawn holds the
/// resolved colour (RGBA8, rows of tex_pitch(w) pixels).
unsafe extern "C" fn b_finish_resolve() -> i32 {
    for (gpu, w, h) in core::mem::take(&mut *PENDING.lock().unwrap()) {
        let px = core::slice::from_raw_parts_mut(gpu as *mut [u8; 4], (tex_pitch(w) * h) as usize);
        px.fill(RESOLVED);
    }
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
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
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-msaa-gl".as_ptr() as *const c_char,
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

/// [`BACKEND`] with the multisample capability on: it keeps 4 samples.
static BACKEND_MS4: YakoglBackend = YakoglBackend { max_samples: 4, finish: Some(b_finish_resolve), ..BACKEND };

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context with the stand-in back end of today: no multisample capability.
fn context() -> MutexGuard<'static, ()> {
    context_on(&BACKEND)
}

/// The context with `table` as the back end (a test that swapped in the 4x
/// one does not leak it into the next).
fn context_on(table: &'static YakoglBackend) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: a static table; the lock above serialises the tests. Plain GL calls.
    unsafe {
        backend::g_backend = table;
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    PENDING.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

/// The context with a stand-in back end that says `max_samples` 4.
fn context_ms4() -> MutexGuard<'static, ()> {
    context_on(&BACKEND_MS4)
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

fn geti(pname: GLenum) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: one GLint out.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/* ---- framebuffers, the program, the draw ------------------------------- */

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
    w: GLsizei,
    h: GLsizei,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// `glRenderbufferStorageMultisample` on a fresh renderbuffer (left bound).
fn storage_sized(samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
    }
    (err(), rb)
}

fn rb_param(rb: GLuint, pname: GLenum) -> GLint {
    let mut v: GLint = -777;
    // SAFETY: plain GL calls; one GLint out.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

/// A bound `w`x`h` framebuffer with one RGBA8 renderbuffer of `samples`.
fn framebuffer(samples: GLsizei, w: GLsizei, h: GLsizei) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new(), w, h };
    let (e, rb) = storage_sized(samples, GL_RGBA8, w, h);
    fbo.rbs.push(rb);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
    assert_eq!(err(), GL_NO_ERROR);
    Ok(fbo)
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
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

/// The current program: one float output.
fn program() {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

fn draw_unfinished() {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

/// Draw one triangle and hand back what the back end was given for it.
fn draw() -> Seen {
    SEEN.lock().unwrap().clear();
    draw_unfinished();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

fn blit(read: GLuint, draw_fb: GLuint, src: [GLint; 4], dst: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw_fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(
            src[0],
            src[1],
            src[2],
            src[3],
            dst[0],
            dst[1],
            dst[2],
            dst[3],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
        );
    }
    err()
}

/// All `w`x`h` RGBA8 pixels of colour attachment 0 of single-sample `fb`.
fn pixels(fb: GLuint, w: GLsizei, h: GLsizei) -> Vec<[u8; 4]> {
    let mut px = vec![[0x11u8; 4]; (w * h) as usize];
    // SAFETY: room for w*h RGBA/UNSIGNED_BYTE pixels (PACK_ALIGNMENT 4 holds for RGBA).
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px
}

/// Draw into the bound 4x `src` with the viewport set to its size; what the
/// back end saw.
fn draw_4x(src: &Fbo) -> Seen {
    program();
    // SAFETY: plain GL call.
    unsafe { glViewport(0, 0, src.w, src.h) };
    draw()
}

/* ---- the sizes -------------------------------------------------------------- */

/// dEQP's two sizes, an odd one and a square one, then 1x1 and the thin edges.
const SIZES: [(GLsizei, GLsizei); 7] = [(119, 131), (40, 40), (1, 1), (1, 4096), (4096, 1), (3, 4096), (4096, 5)];

/// Storage keeps 4 samples at every size, and the size and format come back.
#[test]
fn storage_keeps_four_samples_at_every_size() {
    let _g = context_ms4();
    for (w, h) in SIZES {
        let (e, rb) = storage_sized(4, GL_RGBA8, w, h);
        assert_eq!(e, GL_NO_ERROR, "{w}x{h}");
        assert_eq!(rb_param(rb, GL_RENDERBUFFER_SAMPLES), 4, "{w}x{h}");
        assert_eq!(rb_param(rb, GL_RENDERBUFFER_WIDTH), w);
        assert_eq!(rb_param(rb, GL_RENDERBUFFER_HEIGHT), h);
        assert_eq!(rb_param(rb, GL_RENDERBUFFER_INTERNAL_FORMAT), GL_RGBA8 as GLint);
        // SAFETY: a name this test made.
        unsafe { glDeleteRenderbuffers(1, &rb) };
    }
}

/// GL_MAX_RENDERBUFFER_SIZE bounds the sizes: the maximum is accepted in
/// either direction, one more is GL_INVALID_VALUE, at 4x as at 1x.
#[test]
fn storage_above_max_renderbuffer_size_is_invalid_value() {
    let _g = context_ms4();
    let max = geti(GL_MAX_RENDERBUFFER_SIZE);
    assert!(max >= 4096, "ES 3.0 minimum");
    for (w, h) in [(max, 1), (1, max)] {
        let (e, rb) = storage_sized(4, GL_RGBA8, w, h);
        assert_eq!((e, rb_param(rb, GL_RENDERBUFFER_SAMPLES)), (GL_NO_ERROR, 4), "{w}x{h}");
    }
    for samples in [0, 4] {
        for (w, h) in [(max + 1, 1), (1, max + 1), (max + 1, max + 1)] {
            let (e, _) = storage_sized(samples, GL_RGBA8, w, h);
            assert_eq!(e, GL_INVALID_VALUE, "{samples}x {w}x{h}");
        }
    }
    /* a refused respecification leaves the old storage */
    let (e, rb) = storage_sized(4, GL_RGBA8, 40, 40);
    assert_eq!(e, GL_NO_ERROR);
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, max + 1, 40) };
    assert_eq!(err(), GL_INVALID_VALUE);
    assert_eq!(rb_param(rb, GL_RENDERBUFFER_WIDTH), 40);
    assert_eq!(rb_param(rb, GL_RENDERBUFFER_SAMPLES), 4);
}

/// A 4x framebuffer of any size is complete; mixing it with a 1x attachment
/// of the same size is GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE.
#[test]
fn completeness_at_every_size() {
    let _g = context_ms4();
    for (w, h) in SIZES {
        let f = framebuffer(4, w, h).unwrap();
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "{w}x{h}");
        let (e, rb) = storage_sized(0, GL_DEPTH_COMPONENT24, w, h);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: names this test made.
        unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE, "{w}x{h} 4x colour, 1x depth");
        let (e, rb4) = storage_sized(4, GL_DEPTH_COMPONENT24, w, h);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: names this test made.
        unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb4);
            glDeleteRenderbuffers(1, &rb);
            glDeleteRenderbuffers(1, &rb4);
        }
        drop(f);
    }
}

/// The draw reaches the back end with 4 samples, the target's size and the
/// viewport set; a 1x framebuffer of the same size draws with one sample.
#[test]
fn draw_samples_target_and_viewport_at_every_size() {
    let _g = context_ms4();
    for (w, h) in SIZES {
        let f = framebuffer(4, w, h).unwrap();
        let s = draw_4x(&f);
        assert_eq!(s.samples, 4, "{w}x{h}");
        assert_eq!((s.target_w, s.target_h), (w as u32, h as u32), "{w}x{h}");
        assert_eq!(s.viewport, [0, 0, w, h], "{w}x{h}");
        drop(f);
        let f1 = framebuffer(0, w, h).unwrap();
        let s = draw_4x(&f1);
        assert_eq!(s.samples, 1, "{w}x{h} 1x");
        assert_eq!((s.target_w, s.target_h), (w as u32, h as u32));
    }
}

/// A viewport smaller than the framebuffer reaches the back end as set, and
/// GL_VIEWPORT reads back what was set.
#[test]
fn partial_viewport_on_a_4x_framebuffer() {
    let _g = context_ms4();
    let f = framebuffer(4, 119, 131).unwrap();
    program();
    // SAFETY: plain GL call.
    unsafe { glViewport(3, 5, 101, 77) };
    let s = draw();
    assert_eq!(s.viewport, [3, 5, 101, 77]);
    assert_eq!(s.samples, 4);
    let mut vp = [0 as GLint; 4];
    // SAFETY: four GLints out.
    unsafe { glGetIntegerv(GL_VIEWPORT, vp.as_mut_ptr()) };
    assert_eq!(vp, [3, 5, 101, 77]);
    drop(f);
}

/// A drawn 4x framebuffer resolves into a 1x one of the same size: every
/// pixel is the resolved colour. Equal rectangles are accepted, odd-sized
/// and offset ones too.
#[test]
fn resolve_blit_with_equal_rectangles() {
    let _g = context_ms4();
    for (w, h) in [(119, 131), (40, 40), (1, 1), (1, 4096), (4096, 1)] {
        let dst = framebuffer(0, w, h).unwrap();
        let src = framebuffer(4, w, h).unwrap();
        draw_4x(&src);
        assert_eq!(blit(src.fb, dst.fb, [0, 0, w, h], [0, 0, w, h]), GL_NO_ERROR, "{w}x{h}");
        let px = pixels(dst.fb, w, h);
        let bad: Vec<_> = px.iter().enumerate().filter(|(_, p)| **p != RESOLVED).take(3).collect();
        assert!(bad.is_empty(), "{w}x{h}: {} bad e.g. {bad:?}", px.iter().filter(|p| **p != RESOLVED).count());
    }
    /* an odd-sized, odd-offset sub-rectangle */
    let (w, h) = (119, 131);
    let dst = framebuffer(0, w, h).unwrap();
    let src = framebuffer(4, w, h).unwrap();
    draw_4x(&src);
    let r = [7, 11, 114, 128];
    assert_eq!(blit(src.fb, dst.fb, r, r), GL_NO_ERROR);
    let px = pixels(dst.fb, w, h);
    for (i, p) in px.iter().enumerate() {
        let (x, y) = ((i as GLint) % w, (i as GLint) / w);
        let inside = x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
        assert_eq!(*p, if inside { RESOLVED } else { [0; 4] }, "pixel ({x}, {y})");
    }
}

/// Resolve rectangles that differ (a moved one, a scaled one, a one-pixel
/// growth) are GL_INVALID_OPERATION at every size, and copy nothing.
#[test]
fn resolve_blit_with_differing_rectangles_is_invalid_operation() {
    let _g = context_ms4();
    for (w, h) in [(119, 131), (40, 40), (3, 3), (1, 4096)] {
        let dst = framebuffer(0, w, h).unwrap();
        let src = framebuffer(4, w, h).unwrap();
        draw_4x(&src);
        let full = [0, 0, w, h];
        assert_eq!(blit(src.fb, dst.fb, full, [0, 0, w, h + 1]), GL_INVALID_OPERATION, "{w}x{h} grown");
        assert_eq!(blit(src.fb, dst.fb, full, [0, 0, 2 * w, h]), GL_INVALID_OPERATION, "{w}x{h} scaled");
        assert_eq!(blit(src.fb, dst.fb, [0, 0, w - 1, h], [1, 0, w, h]), GL_INVALID_OPERATION, "{w}x{h} moved");
        assert!(pixels(dst.fb, w, h).iter().all(|p| *p == [0; 4]), "{w}x{h}: no copy");
    }
}

/// A resolve into a destination of another size is fine while the
/// rectangles are equal, and the destination's size does not change that
/// rule: the same rectangle on both sides inside the smaller one.
#[test]
fn resolve_into_a_smaller_destination_with_equal_rectangles() {
    let _g = context_ms4();
    let dst = framebuffer(0, 40, 40).unwrap();
    let src = framebuffer(4, 119, 131).unwrap();
    draw_4x(&src);
    let r = [0, 0, 40, 40];
    assert_eq!(blit(src.fb, dst.fb, r, r), GL_NO_ERROR);
    assert!(pixels(dst.fb, 40, 40).iter().all(|p| *p == RESOLVED));
    /* the whole source into the smaller destination is a different rectangle */
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 119, 131], [0, 0, 40, 40]), GL_INVALID_OPERATION);
}
