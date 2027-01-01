// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glClear and glClearBuffer on a 4x framebuffer object on the GC7000UL
//! (i.MX8MP), then the resolve, through the GL API into the Vivante back end,
//! on the host (item gc-msaa-clear-tests).
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x supertiled
//! scratch takes the next queued [`Layer`] (the samples the PE would write),
//! an RS 2x2 downsample averages them into the renderbuffer's storage, and
//! the GL core's resolve blit reads that back. A clear is a draw into the
//! scratch too, so each test queues one layer per 4x draw it expects and
//! the file pins the layers the back end really asks for (a whole clear is
//! one draw and needs no reload; a partial one reloads first).
//!
//! Every test needs `msaa-fbo`; the crate `cfg` names it, so a build without
//! it compiles an empty file and no row counts it as running these tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_clear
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
/* the pixel helpers serve the `msaa-fbo` tests */
#![allow(dead_code, unused_imports)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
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

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
#[cfg(feature = "msaa-fbo")]
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

#[cfg(feature = "msaa-fbo")]
const RED8: [u8; 4] = [255, 0, 0, 255];
#[cfg(feature = "msaa-fbo")]
const BLUE8: [u8; 4] = [0, 0, 255, 255];
#[cfg(feature = "msaa-fbo")]
const BLACK8: [u8; 4] = [0, 0, 0, 255];

/* ---- gc-msaa-pad: 4x FBOs of sizes that are not multiples of 16 x 4 -------- */

/// What the model writes into the padding of a 4x scratch
/// (`Platform::pad_garbage`): no resolve may carry it into a target.
#[cfg(feature = "msaa-fbo")]
const GARBAGE8: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
/// What a test fills a 4x target's whole storage allocation with before the
/// job: the bytes outside the target's rectangle must keep it.
#[cfg(feature = "msaa-fbo")]
const SENTINEL: u8 = 0x5a;

/// A bound `w` x `h` framebuffer with a 4x RGBA8 colour renderbuffer, or a
/// 1x one at `samples` 0.
#[cfg(feature = "msaa-fbo")]
fn framebuffer_sized(samples: GLsizei, w: u32, h: u32) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples}");
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(rb_samples(rb), samples);
    Fbo { fb, colour: rb, depth: None }
}

/* ---- the cases ------------------------------------------------------------- */

/// Resolve `fbo` into a fresh 1x FBO, left bound for reading.
#[cfg(feature = "msaa-fbo")]
fn resolve_and_read(fbo: &Fbo) -> Fbo {
    let (e, dst) = resolve_blit(fbo, GL_COLOR_BUFFER_BIT);
    assert_eq!(e, GL_NO_ERROR);
    dst
}

/// glClear of a 4x RGBA8 FBO: one 4x draw (no reload: the clear covers the
/// whole target), the job ends in the RS downsample, and the resolve blit
/// reads the clear colour in every pixel.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_whole_clear_resolves_to_the_clear_colour() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let (m, d) = (kicked(), ms_draws());
        expect_layers([all([0, 255, 0, 255])]);
        clear([0.0, 1.0, 0.0, 1.0]);
        assert_eq!(ms_draws_since(d).len(), 1, "the clear is the job's one 4x draw, no reload");
        assert!(downsamples(&kicks_since(m)), "the job ends in the RS downsample");
        assert_eq!(err(), GL_NO_ERROR);
        let _dst = resolve_and_read(&fbo);
        for x in [0, 7, 15] {
            assert_eq!(pixel(x), [0, 255, 0, 255], "pixel {x}");
        }
    });
}

/// A clear colour that is not a whole step: 0.5 stores as 128 (round to
/// nearest) in every sample, and the average of equal samples is itself.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_half_value_clear_resolves_to_itself() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all([128, 64, 255, 255])]);
        clear([128.0 / 255.0, 64.0 / 255.0, 1.0, 1.0]);
        assert_eq!(ms_draws_since(d).len(), 1);
        let _dst = resolve_and_read(&fbo);
        assert!(near(pixel(4), [128, 64, 255, 255]), "{:?}", pixel(4));
    });
}

/// A scissored clear after a whole clear: the second job draws on in the
/// kept samples (no reload), the clear writes only the scissor's samples, so
/// pixels 0..8 take the clear colour and the rest keep the first clear.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_scissored_clear_touches_only_its_rectangle() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        clear_scissored_left_half(&fbo, d);
    });
}

/// The body of the scissored clear.
#[cfg(feature = "msaa-fbo")]
fn clear_scissored_left_half(fbo: &Fbo, d: usize) {
    /* the right half is first painted blue and resolved, so that "untouched"
     * has a colour to keep */
    // SAFETY: plain GL calls.
    unsafe { glDisable(GL_SCISSOR_TEST) };
    expect_layers([all(BLUE8)]);
    clear(BLUE);
    assert_eq!(ms_draws_since(d).len(), 1);
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(0, 0, 8, SIZE as GLsizei);
    }
    let d = ms_draws();
    /* the second job starts from the kept samples: no reload, one clear
     * draw painting only the scissor's samples (sample columns 0..16) */
    expect_layers([Layer::Paint(Box::new(|sx, _| (sx < 16).then_some(RED8)))]);
    clear(RED);
    let n = ms_draws_since(d).len();
    assert_eq!(n, 1, "a scissored clear into kept samples is one draw");
    /* the scissor also limits a blit's destination: off for the resolve */
    // SAFETY: a plain GL call.
    unsafe { glDisable(GL_SCISSOR_TEST) };
    let _dst = resolve_and_read(fbo);
    assert_eq!(pixel(3), RED8, "inside the scissor");
    assert_eq!(pixel(7), RED8, "the scissor's last pixel");
    assert_eq!(pixel(8), BLUE8, "outside the scissor: kept");
    assert_eq!(pixel(13), BLUE8, "outside the scissor: kept");
}

/// glClearBufferfv on attachment 0 is the same clear: one 4x draw, the
/// resolve shows the colour.
#[cfg(feature = "msaa-fbo")]
#[test]
fn clear_bufferfv_on_attachment_0_resolves_to_its_colour() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all([0, 0, 255, 255])]);
        let c = [0.0f32, 0.0, 1.0, 1.0];
        // SAFETY: four floats.
        unsafe { glClearBufferfv(GL_COLOR, 0, c.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(ms_draws_since(d).len(), 1, "one 4x draw, no reload");
        let _dst = resolve_and_read(&fbo);
        for x in [0, 8, 15] {
            assert_eq!(pixel(x), BLUE8, "pixel {x}");
        }
    });
}

/// A clear followed by a half-FBO draw in the same job: the clear is one
/// draw, the quad of pixels 0..8 another, and the resolve is exact on
/// both sides (the edge is on a pixel boundary, so no pixel averages).
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_clear_then_a_half_draw_resolves_both_halves() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, _| (sx < 16).then_some(RED8)))]);
        clear(BLACK);
        /* NDC x of pixel edge 8 is 0 */
        let s = draw_left_of(0.0, 0.5, RED);
        assert_eq!(s.samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2, "the clear and the draw");
        let _dst = resolve_and_read(&fbo);
        assert_eq!(pixel(0), RED8);
        assert_eq!(pixel(7), RED8);
        assert_eq!(pixel(8), BLACK8);
        assert_eq!(pixel(15), BLACK8);
    });
}

/// A clear of a 4x FBO of 119x131 (not a multiple of 16x4: gc-msaa-pad):
/// the clear is one 4x draw, the RS resolves the padded window into a
/// temporary, and the resolve blit reads the clear colour in every pixel of
/// the rectangle. The scratch's padding holds garbage that reaches nothing.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_clear_of_a_119x131_4x_fbo_resolves_to_the_clear_colour() {
    let (w, h) = (119u32, 131u32);
    on_gc7000(|| {
        with_platform(|p| {
            p.extent = Some((w, h));
            p.pad_garbage = Some(GARBAGE8);
        });
        let fbo = framebuffer_sized(4, w, h);
        let (m, d) = (kicked(), ms_draws());
        expect_layers([all([10, 200, 30, 255])]);
        // SAFETY: plain GL calls.
        unsafe {
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            glClearColor(10.0 / 255.0, 200.0 / 255.0, 30.0 / 255.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(ms_draws_since(d).len(), 1, "the clear is the job's one 4x draw");
        assert!(downsamples(&kicks_since(m)), "the job ends in the RS downsample");
        let dst = framebuffer_sized(0, w, h);
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: plain GL calls on names this test made; room for w x h RGBA8.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glBlitFramebuffer(
                0,
                0,
                w as GLint,
                h as GLint,
                0,
                0,
                w as GLint,
                h as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
            assert_eq!(err(), GL_NO_ERROR);
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                assert!(near(got, [10, 200, 30, 255]), "pixel ({x}, {y}): {got:?}");
            }
        }
    });
}
