// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glInvalidateFramebuffer / glInvalidateSubFramebuffer on a 4x framebuffer
//! object of the GC7000UL (i.MX8MP), through the GL API into the Vivante
//! back end, on the host (item gc-msaa-invalidate-tests).
//!
//! What the GL core does (src/gl/framebuffer.rs `multisample_contents_gone`):
//! a whole-attachment `glInvalidateFramebuffer` tells the back end that each
//! named multisample renderbuffer's contents are gone
//! (`YakoglBackend::attachment_gone`, keyed on the renderbuffer's id), and the
//! back end frees that renderbuffer's slot (src/vivante/msaa_fbo.rs `gone`).
//! The next job into the target then starts from the renderbuffer's resolved
//! storage in every sample (the reload draw) unless it begins with a whole
//! clear. `glInvalidateSubFramebuffer` keeps everything (a sub-rectangle may),
//! and the single-sample attachments keep their contents. Only the colour
//! attachment has a slot; a depth/stencil invalidate frees none.
//!
//! ES 3.0 4.5.1 leaves the named contents undefined, so where a pixel lies
//! outside everything drawn after an invalidate these tests pin today's
//! result (the resolved image survives) and say so; the drawn region is what
//! is asserted as the specification's. No case fails today, so no
//! `#[ignore]` is needed.
//!
//! The harness (stand-in OSAL, GPU model, recorders) is that of
//! `tests/common/gc_msaa_model.rs`, see its header.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_invalidate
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
#![allow(dead_code)]
/* the pixel helpers serve the `msaa-fbo` tests */
#![cfg_attr(not(feature = "msaa-fbo"), allow(dead_code))]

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

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

const RED8: [u8; 4] = [255, 0, 0, 255];

const BLUE8: [u8; 4] = [0, 0, 255, 255];

const BLACK8: [u8; 4] = [0, 0, 0, 255];

/* ---- helpers of this file ---------------------------------------------------- */

/// glInvalidateFramebuffer of `atts` on `target`, and the GL error.
fn invalidate(target: GLenum, atts: &[GLenum]) -> GLenum {
    clear_errors();
    // SAFETY: `atts` is readable for its length.
    unsafe { glInvalidateFramebuffer(target, atts.len() as GLsizei, atts.as_ptr()) };
    err()
}

/// glInvalidateSubFramebuffer of `atts` over the rectangle `r` (x, y, w, h).
fn invalidate_sub(atts: &[GLenum], r: [GLint; 4]) -> GLenum {
    clear_errors();
    // SAFETY: `atts` is readable for its length.
    unsafe { glInvalidateSubFramebuffer(GL_FRAMEBUFFER, atts.len() as GLsizei, atts.as_ptr(), r[0], r[1], r[2], r[3]) };
    err()
}

/// The first job of every case: clear black, the left of pixel 8's middle in
/// red (pixel 8 holds two red samples). The back end's view of the draw.
fn first_job() -> Seen {
    let d = ms_draws();
    expect_layers([all(BLACK8), left_half_edge(RED8)]);
    clear(BLACK);
    let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
    assert_eq!(s.samples, 4);
    assert_eq!(ms_draws_since(d).len(), 2, "the clear and the draw, no reload");
    s
}

/// The right of pixel 8's middle in blue, without a clear: the draw after an
/// invalidate. Returns the number of 4x draws it took (`layers` are queued).
fn second_job(layers: impl IntoIterator<Item = Layer>) -> usize {
    let d = ms_draws();
    expect_layers(layers);
    assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
    ms_draws_since(d).len()
}

const CA0: GLenum = GL_COLOR_ATTACHMENT0;

/* ---- colour ---------------------------------------------------------------- */

/// Draw, invalidate the colour attachment, draw only the right of the pixel
/// row, resolve. No GL error; the back end is told the samples are gone and
/// frees the slot; the next job reloads the resolved storage into every
/// sample and the new draw is exact where it covers: pixel 13 blue, the edge
/// pixel half red (the reloaded average, two samples) and half blue.
/// Pinned today (undefined content, ES 3.0 4.5.1): the left, which the new
/// draw does not cover, keeps the resolved red.
#[test]
fn colour_invalidate_then_a_partial_draw() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job();
        let (id, target) = (s.ident.0, s.targets[0].0);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_some_and(|k| k.2), "the job's samples are kept");
        let (gone, slots) = (GONE.lock().unwrap().len(), yakogl::vivante::msaa_fbo::slots());

        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap()[gone..], [id], "the back end hears of the colour renderbuffer");
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "the slot is freed");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots - 1);
        assert_eq!(geti(GL_SAMPLES), 4, "the attachment is still a 4x one");
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);

        /* a reload of the resolved storage, then the draw */
        assert_eq!(second_job([Layer::Broadcast { src: target }, right_half_edge(BLUE8)]), 2);
        let (_, _, loadable) = yakogl::vivante::msaa_fbo::kept_id(id).expect("a new slot");
        assert!(loadable);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), BLUE8, "the drawn region is the new draw's");
        let edge = pixel(8);
        assert!(near(edge, [64, 0, 128, 255]), "reloaded edge in two samples, blue in two: {edge:?}");
        assert_eq!(pixel(3), RED8, "today: outside the new draw the resolved image survives");
        assert_eq!(with_platform(|p| p.resolves.len()) % 2, 0, "every job ended in its resolve");
    });
}

/// Invalidate, then a job that begins with a whole clear: no reload draw, and
/// nothing of the old samples is left anywhere (no stale red): the drawn
/// region is the whole target.
#[test]
fn colour_invalidate_then_clear_has_no_stale_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let d = ms_draws();
        expect_layers([all(BLACK8), right_half_edge(BLUE8)]);
        clear(BLACK);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).ident, s.ident, "the same attachment");
        assert_eq!(ms_draws_since(d).len(), 2, "the clear and the draw: no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLACK8, "no red of the invalidated samples");
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [0, 0, 128, 255]), "two blue samples over the clear: {edge:?}");
    });
}

/// The invalidate names a point the framebuffer does not use, or is the
/// second one in a row: no error, nothing freed twice, the next job reloads.
#[test]
fn repeated_and_unattached_invalidates_are_harmless() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job();
        let target = s.targets[0].0;
        /* a colour point without an attachment is legal; so is depth with none */
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0 + 1]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_DRAW_FRAMEBUFFER, &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_some(), "the colour slot is untouched");
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0, CA0]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[]), GL_NO_ERROR);
        assert_eq!(second_job([Layer::Broadcast { src: target }, right_half_edge(BLUE8)]), 2);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), BLUE8);
    });
}

/// Resolve straight after the invalidate, with no draw in between: legal
/// (the contents are undefined, not an error), nothing crashes, and today the
/// resolved storage still holds the last resolve.
#[test]
fn resolve_straight_after_an_invalidate() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let _ = first_job();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "today: the last resolve's storage");
        assert_eq!(pixel(13), BLACK8);
    });
}

/* ---- depth and stencil ------------------------------------------------------ */

/// A 4x framebuffer with colour and depth/stencil: invalidating only the
/// depth/stencil (as a depth point, a stencil point, the packed point, or
/// all three) is no error and frees no colour slot (the colour samples are
/// not touched), so the next job draws on without a reload and keeps the
/// left of the row; the back end hears of the depth/stencil renderbuffer.
#[test]
fn depth_stencil_invalidate_keeps_the_colour_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let s = first_job();
        for atts in [
            &[GL_DEPTH_ATTACHMENT][..],
            &[GL_STENCIL_ATTACHMENT],
            &[GL_DEPTH_STENCIL_ATTACHMENT],
            &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT],
        ] {
            let gone = GONE.lock().unwrap().len();
            assert_eq!(invalidate(GL_FRAMEBUFFER, atts), GL_NO_ERROR, "{atts:#x?}");
            assert!(GONE.lock().unwrap()[gone..].iter().all(|&i| i != s.ident.0), "{atts:#x?}: not the colour's id");
            assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_some_and(|k| k.2), "{atts:#x?}");
        }
        assert_eq!(second_job([right_half_edge(BLUE8)]), 1, "no reload: the colour samples were kept");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "the kept colour");
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 128, 255]), "two red samples kept, two blue drawn: {edge:?}");
    });
}

/// Colour and depth/stencil invalidated together: the colour slot is freed,
/// the next job reloads and its draw is exact where it covers.
#[test]
fn colour_and_depth_stencil_invalidated_together() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let s = first_job();
        let target = s.targets[0].0;
        let gone = GONE.lock().unwrap().len();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0, GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        assert!(GONE.lock().unwrap()[gone..].contains(&s.ident.0), "the colour renderbuffer is among them");
        assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_none());
        assert_eq!(second_job([Layer::Broadcast { src: target }, right_half_edge(BLUE8)]), 2);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), BLUE8);
        assert!(near(pixel(8), [64, 0, 128, 255]));
    });
}

/// The depth/stencil attachment of a 4x framebuffer is still usable after
/// its invalidate: a clear of every buffer and a draw run, and the resolve
/// of the colour is exact.
#[test]
fn clear_of_all_buffers_after_a_depth_stencil_invalidate() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let _ = first_job();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        let d = ms_draws();
        expect_layers([all(BLACK8), right_half_edge(BLUE8)]);
        clear(BLACK);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLACK8);
        assert_eq!(pixel(13), BLUE8);
    });
}

/* ---- glInvalidateSubFramebuffer --------------------------------------------- */

/// The sub-rectangle form keeps everything (a sub-rectangle may): no error,
/// the back end is not told, the slot stays loadable, the next job draws on
/// without a reload. Rectangles inside, partly outside, empty and wholly
/// outside the framebuffer are all legal (ES 3.0 4.5.1).
#[test]
fn sub_invalidate_keeps_the_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let s = first_job();
        let gone = GONE.lock().unwrap().len();
        let n = SIZE as GLint;
        for r in [[0, 0, n, n], [2, 2, 4, 4], [-4, -4, 8, 8], [n, n, 4, 4], [0, 0, 0, 0], [100, 100, 5, 5]] {
            assert_eq!(invalidate_sub(&[CA0, GL_DEPTH_STENCIL_ATTACHMENT], r), GL_NO_ERROR, "{r:?}");
        }
        assert_eq!(GONE.lock().unwrap().len(), gone, "no attachment_gone for a sub-rectangle");
        assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_some_and(|k| k.2));
        assert_eq!(second_job([right_half_edge(BLUE8)]), 1, "no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        assert!(near(pixel(8), [128, 0, 128, 255]));
    });
}

/// The sub form's errors on a 4x framebuffer: a negative size is
/// `GL_INVALID_VALUE`, a bad target `GL_INVALID_ENUM`, a bad attachment point
/// is the whole form's error; the slot survives each.
#[test]
fn sub_invalidate_errors_leave_the_slot() {
    on_gc7000(|| {
        let _fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job();
        assert_eq!(invalidate_sub(&[CA0], [0, 0, -1, 4]), GL_INVALID_VALUE);
        assert_eq!(invalidate_sub(&[CA0], [0, 0, 4, -1]), GL_INVALID_VALUE);
        clear_errors();
        // SAFETY: a readable attachment list.
        unsafe { glInvalidateSubFramebuffer(0x1234, 1, [CA0].as_ptr(), 0, 0, 4, 4) };
        assert_eq!(err(), GL_INVALID_ENUM);
        assert_eq!(invalidate_sub(&[GL_BACK], [0, 0, 4, 4]), GL_INVALID_ENUM);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_BACK]), GL_INVALID_ENUM);
        assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_some_and(|k| k.2), "an error frees nothing");
    });
}

/* ---- invalidate and re-storage ----------------------------------------------- */

/// Invalidate, then specify the storage again at the same size (the stand-in
/// hands the address back): the renderbuffer's generation moves, nothing of
/// the old samples is loaded, and the next job reloads the new, zeroed
/// storage. No error anywhere, no slot twice. A further invalidate of the
/// new storage frees its slot again.
#[test]
fn invalidate_then_re_storage() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job();
        let (id, gen, old) = (s.ident.0, s.ident.1, s.targets[0].0);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made; the same size and format again.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none());
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);

        let d = ms_draws();
        expect_layers([Layer::Broadcast { src: old }, left_half_edge(BLUE8)]);
        let s2 = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        assert_eq!(s2.ident.0, id);
        assert!(s2.ident.1 > gen, "the generation moved");
        assert_eq!(ms_draws_since(d).len(), 2, "a reload of the new storage");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8, "the drawn region, no red of the old samples");
        assert_eq!(pixel(13), [0, 0, 0, 0], "the new storage's zeros");

        /* invalidate the new storage: its slot goes */
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none());
    });
}

/// Invalidate, then re-storage as a single-sample renderbuffer and back to 4x:
/// completeness stays, draws follow the new count, and the 4x again starts
/// from no samples.
#[test]
fn invalidate_then_re_storage_through_one_sample_and_back() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(draw(RED).samples, 1, "a single-sample draw after the re-storage");
        assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_none(), "no slot for a 1x draw");
        // SAFETY: a renderbuffer this test made.
        unsafe {
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let d = ms_draws();
        expect_layers([Layer::Broadcast { src: s.targets[0].0 }, all(BLUE8)]);
        assert_eq!(draw(BLUE).samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8);
        assert_eq!(pixel(13), BLUE8);
    });
}

/* ---- single-sample attachments ------------------------------------------------ */

/// A 1x framebuffer's invalidate tells the back end nothing (a 1x
/// renderbuffer has no samples to drop) and the framebuffer stays usable.
#[test]
fn a_one_sample_invalidate_is_a_no_op() {
    on_gc7000(|| {
        let _fbo = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).unwrap();
        assert_eq!(draw(RED).samples, 1);
        let gone = GONE.lock().unwrap().len();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0, GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap().len(), gone);
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(draw(BLUE).samples, 1, "still drawable (the model runs no 1x draw: no pixels to read)");
    });
}

/// Invalidating a 4x framebuffer leaves another live 4x framebuffer's slot
/// alone.
#[test]
fn invalidate_frees_only_its_own_slot() {
    on_gc7000(|| {
        let a = framebuffer(4, None).expect("4 samples are legal storage");
        let sa = first_job();
        let b = framebuffer(4, None).expect("4 samples are legal storage");
        let sb = first_job();
        assert_ne!(sa.ident.0, sb.ident.0);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR, "b is bound");
        assert!(yakogl::vivante::msaa_fbo::kept_id(sb.ident.0).is_none());
        assert!(yakogl::vivante::msaa_fbo::kept_id(sa.ident.0).is_some_and(|k| k.2), "a keeps its samples");
        let _ = (a, b);
    });
}
