// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits of a sub-rectangle of a 4x framebuffer object of the GC7000UL
//! (i.MX8MP) into a single-sample framebuffer, through the GL API into the
//! Vivante back end, on the host (item gc-msaa-region-tests). The source and
//! destination rectangles are equal and cover only part of the surface.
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
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_region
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

/* ---- the region tests ----------------------------------------------------------- */

/// The colour of pixel (`x`, `y`) of the source pattern: distinct per pixel.
fn pat(x: u32, y: u32) -> [u8; 4] {
    [(x * 16) as u8, (y * 16) as u8, 100, 255]
}

/// A 4x FBO drawn with the pattern (every sample of a pixel alike), left bound.
fn patterned() -> Fbo {
    let a = framebuffer(4, None).unwrap();
    expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))]);
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    a
}

/// A fresh 1x destination: a texture uploaded all `GREEN` (a clear of a 1x
/// target is not modelled), attached to a framebuffer, left bound as the draw
/// framebuffer with `a` as the read framebuffer.
fn green_dst(a: &Fbo) -> Fbo {
    let mut fb = 0;
    let mut tex = 0;
    let green: Vec<u8> = (0..SIZE * SIZE).flat_map(|_| [0u8, 255, 0, 255]).collect();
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
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
    }
    assert_eq!(err(), GL_NO_ERROR);
    Fbo { fb, colour: tex, depth: None }
}

/// Blit the rectangle `[x0, x1) x [y0, y1)` of both; the GL error.
fn blit_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> GLenum {
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(x0, y0, x1, y1, x0, y0, x1, y1, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    err()
}

/// Every pixel of the read framebuffer `dst`, row `y` at `[y * SIZE ..]`.
fn dump(dst: &Fbo) -> Vec<[u8; 4]> {
    bind(dst.fb);
    let n = SIZE as usize;
    let mut v = vec![0xeeu8; n * n * 4];
    // SAFETY: room for the whole target.
    unsafe { glReadPixels(0, 0, n as GLsizei, n as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void) };
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

const GREEN_PX: [u8; 4] = [0, 255, 0, 255];

/// The pixels inside `[x0, x1) x [y0, y1)` are the pattern, the others stay green.
fn check_region(px: &[[u8; 4]], x0: u32, y0: u32, x1: u32, y1: u32, what: &str) {
    for y in 0..SIZE {
        for x in 0..SIZE {
            let got = px[(y * SIZE + x) as usize];
            let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            let want = if inside { pat(x, y) } else { GREEN_PX };
            assert!(near(got, want), "{what}: pixel ({x}, {y}) got {got:?}, want {want:?}");
        }
    }
}

/// Today's behaviour: the RS resolve is queued with the draw, for the whole
/// target, and the GL core copies the blit's rectangle out of the resolved
/// storage. One resolve, window 2*SIZE x 2*SIZE samples (RS_WINDOW_SIZE), the
/// destination stride a whole row (SIZE * 4 bytes), the destination at the
/// storage's base (aligned, never offset by the rectangle), the source stride
/// that of the 4x scratch (256 bytes: 2 * SIZE samples padded to 64, supertiled). The addresses are
/// the storage's and the scratch's: the rectangle moves neither.
fn pin_whole_surface(rs: &[(u32, u32, u32, u32, u32)], what: &str) {
    assert_eq!(rs.len(), 1, "{what}: one resolve for the draw, none for the blit: {rs:x?}");
    let (src, dst, sstride, dstride, win) = rs[0];
    assert_eq!(win, (2 * SIZE) << 16 | (2 * SIZE), "{what}: whole-surface window");
    assert_eq!(dstride, SIZE * 4, "{what}: destination stride is a whole row");
    assert_eq!((sstride & 0x00ff_ffff) >> 2, 256, "{what}: source stride: the 4x scratch row, padded to 64 samples");
    assert_eq!(dst % 64, 0, "{what}: destination is the storage base, not offset by the rectangle");
    assert_eq!(src % 64, 0, "{what}: source is the scratch base");
}

fn run_region(x0: i32, y0: i32, x1: i32, y1: i32, what: &str) {
    on_gc7000(|| {
        let mark = kicked();
        let a = patterned();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(x0, y0, x1, y1), GL_NO_ERROR, "{what}");
        let px = dump(&dst);
        check_region(&px, x0 as u32, y0 as u32, x1 as u32, y1 as u32, what);
        let rs = resolve_words(mark);
        pin_whole_surface(&rs, what);
    });
}

#[test]
fn inner_rectangle() {
    run_region(4, 4, 12, 8, "inner");
}

#[test]
fn right_and_top_edges() {
    run_region(10, 9, 16, 16, "right/top");
}

#[test]
fn odd_sized_rectangle() {
    run_region(3, 5, 10, 12, "odd");
}

#[test]
fn two_regions_one_after_another() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(1, 1, 6, 5), GL_NO_ERROR);
        let px = dump(&dst);
        check_region(&px, 1, 1, 6, 5, "first");
        bind(a.fb);
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        assert_eq!(blit_rect(9, 7, 15, 14), GL_NO_ERROR);
        let px = dump(&dst);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let first = (1..6).contains(&x) && (1..5).contains(&y);
                let second = (9..15).contains(&x) && (7..14).contains(&y);
                let want = if first || second { pat(x, y) } else { GREEN_PX };
                let got = px[(y * SIZE + x) as usize];
                assert!(near(got, want), "pixel ({x}, {y}) got {got:?}, want {want:?}");
            }
        }
    });
}

/// Expected result, not today's: a blit of a sub-rectangle resolves only that
/// rectangle (RS window of the rectangle in samples, destination address and
/// stride matching it, see docs/notes/gc-msaa-addresses.md), so the RS does no
/// work for pixels the blit does not copy. Today the window is the whole surface.
#[test]
#[ignore = "defect: the RS resolve covers the whole 4x surface for every rectangle blit; only the GL core copy is clipped"]
fn the_resolve_window_is_the_rectangle() {
    on_gc7000(|| {
        let mark = kicked();
        let a = patterned();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(4, 4, 12, 8), GL_NO_ERROR);
        let _ = dump(&dst);
        let rs = resolve_words(mark);
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0].4, (2 * 4) << 16 | (2 * 8), "window of the 8x4 rectangle in samples");
    });
}
