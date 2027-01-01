// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Interleaved draws and resolves on one 4x framebuffer object of the GC7000UL
//! (i.MX8MP), through the GL API into the Vivante back end, on the host (item
//! gc-msaa-order-tests). Colour only.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x supertiled
//! scratch takes the next queued [`Layer`], an RS 2x2 downsample averages the
//! samples into the renderbuffer's storage and the GL core's resolve blit reads
//! that back. A single-sample draw (a 1x FBO) is not modelled:
//! such a target is checked by what the back end was given (`samples`, target
//! address, identity), by the kicks (no 4x scratch draw, no RS resolve
//! into it) and by its storage staying what it was.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_order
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
#![allow(dead_code, unused_imports)]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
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

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

const RED8: [u8; 4] = [255, 0, 0, 255];

const BLUE8: [u8; 4] = [0, 0, 255, 255];

const BLACK8: [u8; 4] = [0, 0, 0, 255];

/* ---- the switch tests --------------------------------------------------------- */

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const GREEN8: [u8; 4] = [0, 255, 0, 255];

/* ---- the order tests ----------------------------------------------------------- */

fn bind(fb: GLuint) {
    // SAFETY: a framebuffer this test made, or 0 (the window).
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/// Pixels (3, 8), (8, 8) and (13, 8) of the bound read framebuffer.
fn row() -> [[u8; 4]; 3] {
    [pixel(3), pixel(8), pixel(13)]
}

/// Resolve `a` into a fresh 1x target and read its row.
fn resolved(a: &Fbo) -> [[u8; 4]; 3] {
    let (e, _dst) = resolve_blit(a, GL_COLOR_BUFFER_BIT);
    assert_eq!(e, GL_NO_ERROR);
    row()
}

/// Red over the whole target, then a green quad over the right half (from
/// pixel 8's edge), the two resolves between and after: the second shows red
/// on the left and green on the right, so the samples survive a resolve.
#[test]
fn samples_survive_a_resolve() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let d = ms_draws();
        expect_layers([all(BLACK8), all(RED8)]);
        clear(BLACK);
        assert_eq!(draw(RED).samples, 4);
        let first = resolved(&a);
        assert_eq!(first, [RED8; 3], "all red after the first resolve");
        bind(a.fb);
        expect_layers([right_half_edge(GREEN8)]);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, GREEN).samples, 4);
        let second = resolved(&a);
        assert_eq!(second[0], RED8, "left stays red");
        assert_eq!(second[2], GREEN8, "right is green");
        let mid = [128, 128, 0, 255];
        assert!(near(second[1], mid), "pixel 8 is half of each: {:?}", second[1]);
        assert_eq!(ms_draws_since(d).len(), 3, "the clear and the first draw, then one more: no reload");
    });
}

/// Two resolves with no draw between give the same pixels.
#[test]
fn two_resolves_without_a_draw_agree() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, RED).samples, 4);
        let one = resolved(&a);
        bind(a.fb);
        let two = resolved(&a);
        assert_eq!(one, two);
        assert_eq!(one[0], RED8);
        assert_eq!(one[2], BLACK8);
        assert_eq!(ms_draws_since(d).len(), 2, "the resolves are not draws");
    });
}

/// Clear, draw, then resolve into two different 1x targets: both equal.
#[test]
fn two_targets_get_the_same_resolve() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        expect_layers([all(BLACK8), left_half_edge(BLUE8)]);
        clear(BLACK);
        assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, BLUE).samples, 4);
        let (e1, d1) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e1, GL_NO_ERROR);
        let r1 = row();
        let (e2, d2) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e2, GL_NO_ERROR);
        let r2 = row();
        assert_ne!(d1.fb, d2.fb);
        assert_eq!(r1, r2);
        assert_eq!(r1[0], BLUE8);
        assert_eq!(r1[2], BLACK8);
    });
}

/// A draw into an unrelated 1x FBO between the 4x draw and its resolve leaves
/// the 4x samples and the resolve untouched, and the 1x target is not written
/// by the resolve (its storage is not modelled).
#[test]
fn an_unrelated_1x_draw_between_does_not_disturb_the_resolve() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, one.fb) };
        /* a 1x draw is not modelled: its storage stays as it was */
        let before = row();
        bind(a.fb);
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, RED).samples, 4);
        bind(one.fb);
        let s = draw(GREEN);
        assert_eq!(s.samples, 1, "single-sampled, no layer taken");
        bind(a.fb);
        let r = resolved(&a);
        assert_eq!(r[0], RED8);
        assert_eq!(r[2], BLACK8);
        assert!(near(r[1], [128, 0, 0, 255]), "{:?}", r[1]);
        assert_eq!(ms_draws_since(d).len(), 2, "the 1x draw is not a scratch draw");
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, one.fb) };
        assert_eq!(row(), before, "the resolve does not write the 1x target");
    });
}

/// A draw after a resolve, then a second resolve into the same target: it
/// shows the new draw over the old samples (draw, resolve, draw, resolve,
/// draw, resolve each add to the same samples).
#[test]
fn draw_resolve_cycles_accumulate() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        draw_left_of(HALF_EDGE_X, 0.5, RED);
        let r1 = resolved(&a);
        assert_eq!((r1[0], r1[2]), (RED8, BLACK8));
        bind(a.fb);
        expect_layers([right_half_edge(GREEN8)]);
        draw_quad(HALF_EDGE_X, 1.0, 0.5, GREEN);
        let r2 = resolved(&a);
        assert_eq!((r2[0], r2[2]), (RED8, GREEN8));
        bind(a.fb);
        expect_layers([left_half_edge(BLUE8)]);
        draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        let r3 = resolved(&a);
        assert_eq!((r3[0], r3[2]), (BLUE8, GREEN8));
    });
}
