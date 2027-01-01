// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits that ES 3.0 refuses, from a 4x framebuffer object of the
//! GC7000UL (i.MX8MP), through the GL API into the real Vivante back end, on
//! the host (item gc-msaa-blit-errors-tests). For each refused blit the test
//! asserts the GL error, that no RS/BLT resolve and no 4x draw reached the
//! back end after the blit, and that the destination is unchanged (sentinel).
//! A valid resolve right after the errors must still work.
//!
//! HOST-ONLY: nothing here ran on a board; the GPU is a model.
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
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_blit_errors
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
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::regs::*;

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

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

fn bind(fb: GLuint) {
    // SAFETY: a framebuffer this test made, or 0 (the window).
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/* ---- the blit-error tests ------------------------------------------------------- */

fn pat(x: u32, y: u32) -> [u8; 4] {
    [(x * 16) as u8, (y * 16) as u8, 100, 255]
}

fn patterned() -> Fbo {
    let a = framebuffer(4, None).unwrap();
    expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))]);
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    a
}

/// A 4x FBO with a depth/stencil renderbuffer, drawn once.
fn patterned_ds() -> Fbo {
    let a = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).unwrap();
    expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))]);
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    a
}

/// A framebuffer over a `SIZE` x `SIZE` RGBA8 texture uploaded all `GREEN_PX`,
/// plus a depth/stencil renderbuffer when `ds`.
fn green_fbo(ds: bool) -> Fbo {
    let (mut fb, mut tex) = (0, 0);
    let green: Vec<u8> = (0..SIZE * SIZE).flat_map(|_| GREEN_PX).collect();
    // SAFETY: plain GL calls; `green` outlives the upload.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8 as GLint,
            SIZE as GLsizei,
            SIZE as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            green.as_ptr() as *const c_void,
        );
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    }
    let mut depth = None;
    if ds {
        let (e, rb) = storage(0, GL_DEPTH24_STENCIL8);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb) };
        depth = Some(rb);
    }
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(err(), GL_NO_ERROR);
    Fbo { fb, colour: tex, depth }
}

const GREEN_PX: [u8; 4] = [0, 255, 0, 255];

fn bind_rw(read: GLuint, draw: GLuint) {
    // SAFETY: framebuffers this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
    }
}

/// Every pixel of `fb` (row `y` at `[y * SIZE ..]`); leaves `fb` bound.
fn dump(fb: GLuint) -> Vec<[u8; 4]> {
    bind(fb);
    let n = SIZE as usize;
    let mut v = vec![0xeeu8; n * n * 4];
    // SAFETY: room for the whole target.
    unsafe { glReadPixels(0, 0, n as GLsizei, n as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR);
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

/// Does any write of the streams since `mark` kick the RS (a resolve or a
/// blit by the RS/BLT engine)?
fn rs_kicks(w: &[(u32, u32)]) -> usize {
    w.iter().filter(|(r, _)| *r == GC_RS_KICKER).count()
}

/// Blit `src` rectangle to `dst` rectangle with `mask` and `filter` from `a`
/// into `d`; assert `want` as the GL error, no RS kick, no 4x draw, and (when
/// `sentinel`) the destination pixels unchanged.
#[allow(clippy::too_many_arguments)]
fn refused(
    a: &Fbo,
    d: &Fbo,
    s: [i32; 4],
    t: [i32; 4],
    mask: GLbitfield,
    filter: GLenum,
    want: GLenum,
    sentinel: bool,
    what: &str,
) {
    let before = sentinel.then(|| dump(d.fb));
    bind_rw(a.fb, d.fb);
    let (mark, draws) = (kicked(), ms_draws());
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(s[0], s[1], s[2], s[3], t[0], t[1], t[2], t[3], mask, filter) };
    assert_eq!(err(), want, "{what}: GL error");
    let w = kicks_since(mark);
    assert_eq!(rs_kicks(&w), 0, "{what}: an RS/BLT resolve was submitted");
    assert!(!downsamples(&w), "{what}: a downsample was submitted");
    assert_eq!(ms_draws(), draws, "{what}: a 4x draw was submitted");
    if let Some(before) = before {
        assert_eq!(dump(d.fb), before, "{what}: the destination changed");
    }
    bind_rw(a.fb, d.fb);
}

const N: i32 = SIZE as i32;

/// The valid resolve: the whole pattern lands in a green destination.
fn valid_resolve(a: &Fbo, d: &Fbo) {
    bind_rw(a.fb, d.fb);
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, N, N, 0, 0, N, N, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    assert_eq!(err(), GL_NO_ERROR, "the valid resolve");
    let px = dump(d.fb);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (got, want) = (px[(y * SIZE + x) as usize], pat(x, y));
            assert!(near(got, want), "valid resolve: pixel ({x}, {y}) got {got:?}, want {want:?}");
        }
    }
}

#[test]
fn scaled_resolve() {
    on_gc7000(|| {
        let a = patterned();
        let d = green_fbo(false);
        refused(
            &a,
            &d,
            [0, 0, N, N],
            [0, 0, N / 2, N / 2],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "scaled down",
        );
        refused(
            &a,
            &d,
            [0, 0, N / 2, N / 2],
            [0, 0, N, N],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "scaled up",
        );
        valid_resolve(&a, &d);
    });
}

#[test]
fn differing_rectangles() {
    on_gc7000(|| {
        let a = patterned();
        let d = green_fbo(false);
        refused(
            &a,
            &d,
            [0, 0, 8, 8],
            [4, 4, 12, 12],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "offset",
        );
        refused(
            &a,
            &d,
            [0, 0, 8, 8],
            [0, 0, 8, 9],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "height",
        );
        valid_resolve(&a, &d);
    });
}

#[test]
fn format_mismatch_rgba8_into_rgb565() {
    on_gc7000(|| {
        let a = patterned();
        let d = framebuffer_of(0, GL_RGB565, None).expect("an RGB565 target");
        refused(
            &a,
            &d,
            [0, 0, N, N],
            [0, 0, N, N],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "rgb565",
        );
        let g = green_fbo(false);
        valid_resolve(&a, &g);
    });
}

#[test]
fn multisample_destination() {
    on_gc7000(|| {
        let a = patterned();
        let d = framebuffer(4, None).unwrap();
        refused(
            &a,
            &d,
            [0, 0, N, N],
            [0, 0, N, N],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            false,
            "4x destination",
        );
        let g = green_fbo(false);
        valid_resolve(&a, &g);
    });
}

#[test]
fn depth_stencil_resolve_with_linear() {
    on_gc7000(|| {
        let a = patterned_ds();
        let d = green_fbo(true);
        for (mask, what) in [
            (GL_DEPTH_BUFFER_BIT, "depth"),
            (GL_STENCIL_BUFFER_BIT, "stencil"),
            (GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT, "all"),
        ] {
            refused(&a, &d, [0, 0, N, N], [0, 0, N, N], mask, GL_LINEAR, GL_INVALID_OPERATION, true, what);
        }
        valid_resolve(&a, &d);
    });
}
