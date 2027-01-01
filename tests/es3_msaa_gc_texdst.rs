// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits of a 4x framebuffer object of the GC7000UL (i.MX8MP) into a
//! single-sample framebuffer whose colour attachment is level 1 of a 2D
//! texture, layer 2 of a 2D array texture or the -Z face of a cube map, through
//! the GL API into the Vivante back end, on the host (item
//! gc-msaa-texdst-tests). The GL calls are those of `tests/es3_msaa_gl_layer.rs`.
//! Each test fills every subresource with a sentinel, resolves a patterned 4x
//! FBO into one, and checks that only that subresource changed and that the
//! RS resolves went to the 4x FBO's own storage, not to the texture.
//!
//! HOST-ONLY: the GPU is the stand-in model of `tests/common/gc_msaa_model.rs`
//! (its module doc), not a GC7000UL; nothing here was run on a board.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_texdst
//! ```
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

/* ---- the texture destination tests --------------------------------------------- */

/// The colour of pixel (`x`, `y`) of the source pattern: distinct per pixel.
fn pat(x: u32, y: u32) -> [u8; 4] {
    [(x * 16) as u8, (y * 16) as u8, 100, 255]
}

/// A 4x FBO drawn with the pattern (every sample of a pixel alike).
fn patterned() -> Fbo {
    let a = framebuffer(4, None).unwrap();
    expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))]);
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    a
}

/// What every pixel of a destination holds before the resolve.
const SENTINEL: [u8; 4] = [0x12, 0x34, 0x56, 0xff];

fn sentinel_pixels(w: u32, h: u32) -> Vec<u8> {
    (0..w * h).flat_map(|_| SENTINEL).collect()
}

/// Which subresource of a texture an FBO attaches.
#[derive(Clone, Copy, Debug)]
enum Sub {
    Level(GLint),
    Layer(GLint),
    Face(GLenum),
}

/// A framebuffer with `tex` attached as `sub`; `target` is the texture's.
fn attach(target: GLenum, tex: GLuint, sub: Sub) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match sub {
            Sub::Level(l) => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, tex, l),
            Sub::Layer(l) => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, l),
            Sub::Face(f) => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, f, tex, 0),
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{sub:?}");
    }
    assert_eq!(err(), GL_NO_ERROR, "{sub:?}");
    fb
}

/// All `w` x `h` pixels of `fb`, row `y` at `[y * w ..]`.
fn read_fb(fb: GLuint, w: u32, h: u32) -> Vec<[u8; 4]> {
    let mut v = vec![0xeeu8; (w * h * 4) as usize];
    // SAFETY: room for the whole attachment.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

fn assert_sentinel(fb: GLuint, w: u32, h: u32, what: &str) {
    for (i, p) in read_fb(fb, w, h).iter().enumerate() {
        assert_eq!(*p, SENTINEL, "{what}: pixel ({}, {}) was written", i as u32 % w, i as u32 / w);
    }
}

fn assert_pattern(fb: GLuint, what: &str) {
    let px = read_fb(fb, SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let got = px[(y * SIZE + x) as usize];
            assert!(near(got, pat(x, y)), "{what}: pixel ({x}, {y}) got {got:?}, want {:?}", pat(x, y));
        }
    }
}

/// Resolve the patterned 4x FBO into `dst` (a `SIZE` x `SIZE` attachment) and
/// check what reached the back end: one RS 2x2 resolve, of the whole 4x
/// target, whose destination is neither the texture's storage nor offset by
/// the subresource (the GL core copies out of the renderbuffer's storage).
fn resolve_into(dst: GLuint) {
    let mark = kicked();
    let a = patterned();
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    assert_eq!(err(), GL_NO_ERROR);
    let rs = resolve_words(mark);
    assert_eq!(rs.len(), 1, "one resolve for the draw, none for the blit: {rs:x?}");
    let (src, d, sstride, dstride, win) = rs[0];
    assert_eq!(win, (2 * SIZE) << 16 | (2 * SIZE), "whole 4x target");
    assert_eq!(dstride, SIZE * 4, "destination stride is one renderbuffer row");
    assert_eq!((sstride & 0x00ff_ffff) >> 2, 256, "source stride of the supertiled scratch");
    assert_eq!((src % 64, d % 64), (0, 0));
    let drawn = ms_draws_since(0);
    assert!(!drawn.is_empty());
}

fn gen_tex(target: GLenum) -> GLuint {
    let mut tex = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(target, tex);
    }
    tex
}

#[test]
fn resolve_into_level_1_of_a_2d_texture() {
    on_gc7000(|| {
        let tex = gen_tex(GL_TEXTURE_2D);
        for l in 0..3u32 {
            let s = (2 * SIZE) >> l;
            let px = sentinel_pixels(s, s);
            // SAFETY: `px` holds the level.
            unsafe {
                glTexImage2D(
                    GL_TEXTURE_2D,
                    l as GLint,
                    GL_RGBA8 as GLint,
                    s as GLsizei,
                    s as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const c_void,
                );
            }
        }
        assert_eq!(err(), GL_NO_ERROR);
        let fbs: Vec<GLuint> = (0..3).map(|l| attach(GL_TEXTURE_2D, tex, Sub::Level(l))).collect();
        resolve_into(fbs[1]);
        assert_pattern(fbs[1], "level 1");
        assert_sentinel(fbs[0], 2 * SIZE, 2 * SIZE, "level 0");
        assert_sentinel(fbs[2], SIZE / 2, SIZE / 2, "level 2");
    });
}

#[test]
fn resolve_into_layer_2_of_an_array_texture() {
    on_gc7000(|| {
        let tex = gen_tex(GL_TEXTURE_2D_ARRAY);
        let px = sentinel_pixels(SIZE, SIZE * 4);
        // SAFETY: SIZE x SIZE x 4 pixels.
        unsafe {
            glTexImage3D(
                GL_TEXTURE_2D_ARRAY,
                0,
                GL_RGBA8 as GLint,
                SIZE as GLsizei,
                SIZE as GLsizei,
                4,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
        assert_eq!(err(), GL_NO_ERROR);
        let fbs: Vec<GLuint> = (0..4).map(|l| attach(GL_TEXTURE_2D_ARRAY, tex, Sub::Layer(l))).collect();
        resolve_into(fbs[2]);
        assert_pattern(fbs[2], "layer 2");
        for l in [0, 1, 3] {
            assert_sentinel(fbs[l], SIZE, SIZE, &format!("layer {l}"));
        }
    });
}

#[test]
fn resolve_into_the_negative_z_face_of_a_cube_map() {
    on_gc7000(|| {
        let tex = gen_tex(GL_TEXTURE_CUBE_MAP);
        let px = sentinel_pixels(SIZE, SIZE);
        for f in 0..6 {
            // SAFETY: `px` holds the face.
            unsafe {
                glTexImage2D(
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                    0,
                    GL_RGBA8 as GLint,
                    SIZE as GLsizei,
                    SIZE as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const c_void,
                );
            }
        }
        assert_eq!(err(), GL_NO_ERROR);
        let fbs: Vec<GLuint> =
            (0..6).map(|f| attach(GL_TEXTURE_CUBE_MAP, tex, Sub::Face(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f))).collect();
        resolve_into(fbs[5]);
        assert_pattern(fbs[5], "face -Z");
        for f in 0..5 {
            assert_sentinel(fbs[f], SIZE, SIZE, &format!("face {f}"));
        }
    });
}
