// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glReadBuffer on a 4x read framebuffer on the GC7000UL (i.MX8MP), through
//! the GL API into the Vivante back end, on the host (item
//! gc-msaa-readbuf-tests; the GL-core version is tests/es3_msaa_gl_readbuf.rs).
//!
//! The harness is that of tests/common/gc_msaa_model.rs; see its header for
//! the GPU model.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_readbuf
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]
/* the GL helpers are those of tests/es3_msaa_gc.rs; this file uses part of them */
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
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

/// Use a program writing the constant `rgba`.
fn colour_program(rgba: [f32; 4]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:?}, {:?}, {:?}, {:?}); }}\n",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, SIZE, SIZE)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
    }
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, SIZE as GLsizei, SIZE as GLsizei) };
    (err(), rb)
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

struct Fbo {
    fb: GLuint,
    colour: GLuint,
    depth: Option<GLuint>,
}

/// A bound `SIZE` x `SIZE` framebuffer with a `colour_format` renderbuffer of
/// `samples` and, when `depth` names a format, a depth renderbuffer of the
/// same count. A storage error comes back as `Err(error)`.
fn framebuffer_of(samples: GLsizei, colour_format: GLenum, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (e, colour) = storage(samples, colour_format);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour) };
    let depth = match depth {
        Some(f) => {
            let (e, rb) = storage(samples, f);
            if e != GL_NO_ERROR {
                return Err(e);
            }
            let attach = if f == GL_DEPTH24_STENCIL8 { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_DEPTH_ATTACHMENT };
            // SAFETY: a renderbuffer this test made.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attach, GL_RENDERBUFFER, rb) };
            Some(rb)
        }
        None => None,
    };
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "samples {samples}");
    Ok(Fbo { fb, colour, depth })
}

/// [`framebuffer_of`] with an RGBA8 colour renderbuffer.
fn framebuffer(samples: GLsizei, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    framebuffer_of(samples, GL_RGBA8, depth)
}

/// Draw the quad `[left, right] x [-1, 1]` at depth `z` in `rgba` and hand
/// back what the back end was given for it. The NDC x of pixel edge `px` is
/// `px / SIZE * 2 - 1`.
fn draw_quad(left: f32, right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    let quad = [left, -1.0, z, 1.0, right, -1.0, z, 1.0, left, 1.0, z, 1.0, right, 1.0, z, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// Draw the quad `[-1, right] x [-1, 1]` (see [`draw_quad`]).
fn draw_left_of(right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    draw_quad(-1.0, right, z, rgba)
}

/// A whole-target draw of `rgba`.
fn draw(rgba: [f32; 4]) -> Seen {
    draw_left_of(1.0, 0.5, rgba)
}

fn clear(rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
}

/// Resolve blit of `read` into a fresh single-sample framebuffer of the same
/// size (with a depth/stencil renderbuffer), `mask` as the buffers; the GL
/// error and the target, left bound as the read framebuffer.
fn resolve_blit(read: &Fbo, mask: GLbitfield) -> (GLenum, Fbo) {
    let dst = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, mask, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

/// RGBA8 of pixel (`x`, 8) of the bound read framebuffer.
fn pixel(x: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    p
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

fn bytes8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v * 255.0 + 0.5) as u8)
}

/// A bound 4x framebuffer of `n` RGBA8 renderbuffers, all draw buffers on.
fn mrt_fbo(n: usize) -> (GLuint, Vec<GLuint>) {
    HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    let mut fb = 0;
    let mut rbs = Vec::new();
    let mut bufs = Vec::new();
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    for k in 0..n {
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR, "storage of target {k}");
        let at = GL_COLOR_ATTACHMENT0 + k as GLenum;
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb) };
        rbs.push(rb);
        bufs.push(at);
    }
    // SAFETY: `bufs` lists `n` enums.
    unsafe { glDrawBuffers(n as GLsizei, bufs.as_ptr()) };
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(err(), GL_NO_ERROR);
    (fb, rbs)
}

fn clear_buffer(k: usize, c: [f32; 4]) {
    // SAFETY: four GLfloats in.
    unsafe { glClearBufferfv(GL_COLOR, k as GLint, c.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
}

/// glReadBuffer(`rb`) on `read`, then a whole-surface colour blit into a
/// fresh 1x FBO; the error, the target, and its centre pixel (left bound as
/// the read framebuffer). The target starts black.
fn resolve_with(read: GLuint, rb: GLenum) -> (GLenum, Fbo, [u8; 4]) {
    let dst = framebuffer(0, None).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glReadBuffer(rb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    let p = pixel(8);
    (e, dst, p)
}

/// Make attachment `k` of the bound 4x framebuffer the only enabled draw
/// buffer and clear it to `c`: one job, one 4x draw into that target's slot.
fn clear_only(k: usize, c: [f32; 4]) {
    let b: Vec<GLenum> = (0..2).map(|i| if i == k { GL_COLOR_ATTACHMENT0 + i as GLenum } else { GL_NONE }).collect();
    // SAFETY: two enums.
    unsafe { glDrawBuffers(2, b.as_ptr()) };
    expect_layers([all(bytes8(c))]);
    let d = ms_draws();
    clear_buffer(k, c);
    assert_eq!(ms_draws(), d + 1, "attachment {k}: one 4x draw");
}

/// A 4x framebuffer of two RGBA8 attachments, attachment 0 cleared to red
/// and attachment 1 to green, each in a job of its own (one enabled draw
/// buffer at a time: what the back end keeps samples for).
fn red_green() -> GLuint {
    let (fb, _rbs) = mrt_fbo(2);
    clear_only(0, RED);
    clear_only(1, GREEN);
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), 2, "a slot per attachment");
    fb
}

fn assert_clean() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        assert!(p.layers.is_empty(), "{} queued 4x draws were not made", p.layers.len());
    });
}

/// glReadBuffer(ATTACHMENT1) resolves attachment 1's colour, switching back
/// to ATTACHMENT0 gives attachment 0's, and so on in either order.
#[test]
fn each_read_buffer_resolves_its_attachment() {
    on_gc7000(|| {
        let fb = red_green();
        for (rb, c) in [
            (GL_COLOR_ATTACHMENT1, GREEN),
            (GL_COLOR_ATTACHMENT0, RED),
            (GL_COLOR_ATTACHMENT0, RED),
            (GL_COLOR_ATTACHMENT1, GREEN),
            (GL_COLOR_ATTACHMENT0, RED),
        ] {
            let (e, _dst, p) = resolve_with(fb, rb);
            assert_eq!(e, GL_NO_ERROR, "read buffer {rb:#x}");
            assert_eq!(p, bytes8(c), "read buffer {rb:#x}");
        }
        assert_clean();
    });
}

/// Every pixel of the resolve is the attachment's colour, not only the centre.
#[test]
fn the_whole_resolve_is_the_selected_colour() {
    on_gc7000(|| {
        let fb = red_green();
        let (e, _dst, _) = resolve_with(fb, GL_COLOR_ATTACHMENT1);
        assert_eq!(e, GL_NO_ERROR);
        for x in [0, 1, 7, 8, 14, 15] {
            assert_eq!(pixel(x), bytes8(GREEN), "pixel {x}");
        }
        assert_clean();
    });
}

/// With the read buffer GL_NONE the colour bit has no source: nothing is
/// copied into the draw framebuffer and no error is raised (as the GL core:
/// tests/es3_msaa_gl_readbuf.rs).
#[test]
fn read_buffer_none_copies_nothing() {
    on_gc7000(|| {
        let fb = red_green();
        let dst = framebuffer(0, None).expect("a single-sample target");
        let blit = |rb: GLenum| {
            // SAFETY: plain GL calls on names this test made.
            unsafe {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
                glReadBuffer(rb);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            }
            clear_errors();
            let n = SIZE as GLint;
            // SAFETY: a plain GL call.
            unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
            let e = err();
            // SAFETY: a plain GL call.
            unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
            (e, pixel(8))
        };
        assert_eq!(blit(GL_NONE), (GL_NO_ERROR, [0, 0, 0, 0]), "nothing copied into the fresh target");
        assert_eq!(blit(GL_COLOR_ATTACHMENT1), (GL_NO_ERROR, bytes8(GREEN)));
        assert_eq!(blit(GL_NONE), (GL_NO_ERROR, bytes8(GREEN)), "the target keeps the last resolve");
        assert_eq!(blit(GL_COLOR_ATTACHMENT0), (GL_NO_ERROR, bytes8(RED)));
        assert_clean();
    });
}

/// A 4x framebuffer whose only colour attachment is number 1 (draw buffer
/// COLOR_ATTACHMENT1): the read buffer selects it and the resolve is its colour.
#[test]
fn a_lone_attachment_1_resolves_through_read_buffer_1() {
    on_gc7000(|| {
        let mut fb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        let bufs = [GL_NONE, GL_COLOR_ATTACHMENT1];
        // SAFETY: a renderbuffer this test made; two enums.
        unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, rb);
            glDrawBuffers(2, bufs.as_ptr());
        }
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
        expect_layers([all(bytes8(GREEN))]);
        clear_buffer(1, GREEN);
        let (e, _dst, p) = resolve_with(fb, GL_COLOR_ATTACHMENT1);
        assert_eq!((e, p), (GL_NO_ERROR, bytes8(GREEN)));
        assert_clean();
    });
}

/// Pin, today: with both draw buffers enabled the back end keeps no samples
/// for either attachment (`msaa_fbo::unsupported`: more than one colour
/// target; tests/es3_msaa_gc_mrt.rs). The clears are drawn single-sampled,
/// no slot is made, nothing is drawn into a scratch and no RS downsample
/// runs; the blit raises no error and every read buffer resolves the same
/// untouched storage.
#[test]
fn both_draw_buffers_enabled_keeps_no_samples_today() {
    on_gc7000(|| {
        let (fb, _rbs) = mrt_fbo(2);
        let (d, slots) = (ms_draws(), yakogl::vivante::msaa_fbo::slots());
        let m = with_platform(|p| p.kicks.len());
        clear_buffer(0, RED);
        clear_buffer(1, GREEN);
        assert_eq!(ms_draws(), d, "nothing drawn into a scratch");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots, "no slot");
        for rb in [GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1] {
            let (e, _dst, p) = resolve_with(fb, rb);
            assert_eq!(e, GL_NO_ERROR, "read buffer {rb:#x}");
            assert_eq!(p, [0, 0, 0, 0], "read buffer {rb:#x}: neither colour reaches the target");
        }
        assert_eq!(ms_draws(), d);
        assert!(!downsamples(&kicks_since(m)), "no RS downsample");
        assert_clean();
    });
}
