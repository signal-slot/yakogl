// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x framebuffer objects of each colour-renderable sized format on the
//! GC7000UL (i.MX8MP), through the GL API into the Vivante back end, on the
//! host (item gc-msaa-formats-tests; GPU model of
//! `tests/common/gc_msaa_model.rs`, see its module doc).
//!
//! For RGBA8, RGB8, RGB565, RGBA4, RGB5_A1, RGB10_A2 and SRGB8_ALPHA8: the
//! storage at 4 samples succeeds and reads back 4, the framebuffer is
//! complete, a clear and a draw of a known colour reach the back end at
//! `samples` 4 and are resolved by a blit into a 1x framebuffer of the same
//! format, which reads back the colour within the format's precision. The
//! integer formats report no sample counts and refuse multisample storage, as
//! the GL core decides (`src/gl/msaa.rs`).
//!
//! What the back end keeps in each case is pinned: every one of these
//! formats is stored as RGBA8888 (or the sRGB bytes) by the GL core, so each
//! gets the 4x scratch and the RS 2x2 downsample as A8R8G8B8. RGB10_A2 is its
//! own 10/10/10/2 surface at one sample, which the RS has no resolve row for;
//! with 4 samples it is RGBA8888 (`rgb10a2_keeps_its_samples_as_rgba8888`,
//! tests/gc_ms_rgb10a2.rs). The
//! board-unverified part is the same as in es3_msaa_gc.rs: the GPU model
//! stands in for the PE and the RS.
//!
//! SRGB8_ALPHA8 is read as B,G,R,A like RGBA8
//! (the back end stores it A8R8G8B8), so red reads back red
//! (`srgb_red_reads_back_as_red`); the other sRGB tests draw green, which a
//! red/blue swap leaves alone. Every test needs `msaa-fbo`; without it the
//! file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_formats
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![allow(dead_code)]
#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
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

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

const RED8: [u8; 4] = [255, 0, 0, 255];

const BLUE8: [u8; 4] = [0, 0, 255, 255];

const BLACK8: [u8; 4] = [0, 0, 0, 255];

/* ---- the formats -------------------------------------------------------------- */

/// Each colour-renderable sized format, the surface the GL core stores it in
/// (`GlesDraw::targets[0].1`), and the per-channel tolerance of its
/// precision in 8-bit steps, R,G,B,A: one step of the format's own channel
/// (`ceil(255 / (2^bits - 1))`, 9 for 5 bits, 5 for 6, 17 for 4, 85 for the
/// 2-bit alpha, 255 for the 1-bit alpha), at least 1 for the RS's rounding of
/// an average (es3_msaa_gc.rs `near`).
const FORMATS: [(GLenum, &str, u8, [u8; 4]); 7] = [
    (GL_RGBA8, "RGBA8", GLES_SURF_RGBA8888, [1, 1, 1, 1]),
    (GL_RGB8, "RGB8", GLES_SURF_RGBA8888, [1, 1, 1, 0]),
    (GL_RGB565, "RGB565", GLES_SURF_RGBA8888, [9, 5, 9, 0]),
    (GL_RGBA4, "RGBA4", GLES_SURF_RGBA8888, [17, 17, 17, 17]),
    (GL_RGB5_A1, "RGB5_A1", GLES_SURF_RGBA8888, [9, 9, 9, 255]),
    (GL_SRGB8_ALPHA8, "SRGB8_ALPHA8", GLES_SURF_SRGB8_A8, [1, 1, 1, 1]),
    (GL_RGB10_A2, "RGB10_A2", GLES_SURF_RGBA8888, [1, 1, 1, 85]),
];

/// The colour a format's tests draw, float and bytes: red, but green for
/// sRGB8_ALPHA8, which is symmetric under a red/blue swap (see
/// [`srgb_red_reads_back_as_red`]).
fn colour_of(f: GLenum) -> ([f32; 4], [u8; 4]) {
    if f == GL_SRGB8_ALPHA8 {
        ([0.0, 1.0, 0.0, 1.0], [0, 255, 0, 255])
    } else {
        (RED, RED8)
    }
}

/// A resolve blit of `read` (the whole target) into a fresh 1x framebuffer of
/// `format`; the GL error and the target, left bound as the read framebuffer.
fn resolve_into(read: &Fbo, format: GLenum) -> (GLenum, Fbo) {
    let dst = framebuffer_of(0, format, None).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

fn within(got: [u8; 4], want: [u8; 4], step: [u8; 4]) -> bool {
    (0..4).all(|i| got[i].abs_diff(want[i]) <= step[i])
}

/// The expected readback of `rgba` in a format: alpha is 1 where the format
/// has none (RGB8, RGB565), and the readback is the format's own precision.
fn expected(name: &str, rgba: [u8; 4]) -> [u8; 4] {
    match name {
        "RGB8" | "RGB565" => [rgba[0], rgba[1], rgba[2], 255],
        _ => rgba,
    }
}

/// The count 4 for every format, and the storage keeps it: the renderbuffer
/// reads back 4 samples, the framebuffer is complete (`framebuffer_of` checks
/// it) and reports 4 samples and one sample buffer.
#[test]
fn every_format_keeps_four_samples() {
    on_gc7000(|| {
        for (f, name, _, _) in FORMATS {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 1, "{name}");
            assert_eq!(internalformat(f, GL_SAMPLES), 4, "{name}");
            let (e, rb) = storage(4, f);
            assert_eq!(e, GL_NO_ERROR, "{name}: 4 samples are legal storage");
            assert_eq!(rb_samples(rb), 4, "{name}");
            let fbo = framebuffer_of(4, f, None).unwrap_or_else(|e| panic!("{name}: {e:#x}"));
            assert_eq!(rb_samples(fbo.colour), 4, "{name}");
            assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (1, 4), "{name}");
        }
    });
}

/// A clear then a draw of a known colour into a 4x FBO of each format, then
/// the resolve blit into a 1x FBO of the same format: the draw reaches the
/// back end at `samples` 4 on the surface named in [`FORMATS`], the job ends
/// in the RS's 2x2 downsample as A8R8G8B8, and the colour reads back.
#[test]
fn every_format_draws_four_samples_and_resolves() {
    on_gc7000(|| {
        let a8r8g8b8 = yakogl::msaa_hw::gc::rs_config_resolve(yakogl::msaa_hw::gc::RS_FORMAT_A8R8G8B8);
        for (f, name, surf, step) in FORMATS {
            let fbo = framebuffer_of(4, f, None).unwrap_or_else(|e| panic!("{name}: {e:#x}"));
            let m = kicked();
            let (c, c8) = colour_of(f);
            with_platform(|p| p.layers.extend([all(BLACK8), all(c8)]));
            clear(BLACK);
            let s = draw(c);
            assert_eq!((s.samples, s.targets.len(), s.targets[0].1), (4, 1, surf), "{name}");
            let w = kicks_since(m);
            assert!(downsamples(&w), "{name}: the job ends in the RS downsample");
            let cfg = w.iter().rev().find(|(r, _)| *r == GC_RS_CONFIG).map(|w| w.1);
            assert_eq!(cfg, Some(a8r8g8b8), "{name}");
            assert!(yakogl::vivante::msaa_fbo::kept(s.targets[0].0).is_some(), "{name}: a slot for the 4x target");
            let (e, _dst) = resolve_into(&fbo, f);
            assert_eq!(e, GL_NO_ERROR, "{name}");
            for x in [0, 8, 15] {
                let got = pixel(x);
                assert!(within(got, expected(name, c8), step), "{name} x={x}: {got:?}");
            }
            clear_errors();
        }
        with_platform(|p| assert!(p.layers.is_empty(), "every queued 4x draw was made"));
    });
}

/// A 4x RGB10_A2 framebuffer is drawn with its samples: the GL core stores
/// it as RGBA8888 (`framebuffer::renderbuffer_surf_format` of 4 samples, as
/// Mesa's etnaviv), so the kick ends in the downsample and a slot keeps the
/// samples. A single-sample one stays `GLES_SURF_RGB10_A2`.
#[test]
fn rgb10a2_keeps_its_samples_as_rgba8888() {
    on_gc7000(|| {
        let _fbo = framebuffer_of(4, GL_RGB10_A2, None).unwrap_or_else(|e| panic!("RGB10_A2: {e:#x}"));
        let m = kicked();
        with_platform(|p| p.layers.extend([all(BLACK8), all(RED8)]));
        clear(BLACK);
        let s = draw(RED);
        assert_eq!((s.samples, s.targets.len(), s.targets[0].1), (4, 1, GLES_SURF_RGBA8888));
        assert!(downsamples(&kicks_since(m)), "the job ends in the RS downsample");
        assert!(yakogl::vivante::msaa_fbo::kept(s.targets[0].0).is_some());
        with_platform(|p| assert!(p.layers.is_empty(), "the 4x draw was made"));

        let _one = framebuffer_of(0, GL_RGB10_A2, None).unwrap_or_else(|e| panic!("RGB10_A2: {e:#x}"));
        let s = draw(RED);
        assert_eq!((s.samples.max(1), s.targets[0].1), (1, GLES_SURF_RGB10_A2));
    });
}

/// The same with a half-covered edge: the pixel the edge crosses averages
/// two red and two black samples in every format; interior and outside stay
/// exact.
#[test]
fn every_format_averages_a_half_covered_edge() {
    on_gc7000(|| {
        for (f, name, _, step) in FORMATS {
            let fbo = framebuffer_of(4, f, None).unwrap_or_else(|e| panic!("{name}: {e:#x}"));
            let (c, c8) = colour_of(f);
            with_platform(|p| p.layers.extend([all(BLACK8), left_half_edge(c8)]));
            clear(BLACK);
            assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, c).samples, 4, "{name}");
            let (e, _dst) = resolve_into(&fbo, f);
            assert_eq!(e, GL_NO_ERROR, "{name}");
            assert!(within(pixel(3), expected(name, c8), step), "{name}: interior");
            assert!(within(pixel(13), expected(name, BLACK8), step), "{name}: outside");
            let edge = pixel(8);
            assert!(
                within(
                    edge,
                    expected(name, [c8[0] / 2 + c8[0] % 2, c8[1] / 2 + c8[1] % 2, c8[2] / 2 + c8[2] % 2, 255]),
                    step
                ),
                "{name}: edge {edge:?}"
            );
            clear_errors();
        }
    });
}

/// The integer formats have no sample counts and refuse multisample storage
/// at any count above 0 (ES 3.0 4.4.2.1, `GL_INVALID_OPERATION`); at 0 they
/// are plain storage. Pinned as the GL core does it today.
#[test]
fn integer_formats_report_no_samples_and_refuse_storage() {
    on_gc7000(|| {
        for (f, name) in [
            (GL_R8I, "R8I"),
            (GL_R8UI, "R8UI"),
            (GL_RG16UI, "RG16UI"),
            (GL_RGBA8I, "RGBA8I"),
            (GL_RGBA8UI, "RGBA8UI"),
            (GL_RGBA32I, "RGBA32I"),
            (GL_RGBA32UI, "RGBA32UI"),
            (GL_RGB10_A2UI, "RGB10_A2UI"),
        ] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 0, "{name}");
            for n in [1, 2, 4] {
                assert_eq!(storage(n, f).0, GL_INVALID_OPERATION, "{name} at {n}");
            }
        }
    });
}

/// Red drawn into a 4x SRGB8_ALPHA8 FBO and resolved into a 1x one.
fn srgb_red_resolved() -> [u8; 4] {
    let fbo = framebuffer_of(4, GL_SRGB8_ALPHA8, None).unwrap();
    with_platform(|p| p.layers.extend([all(BLACK8), all(RED8)]));
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    let (e, _dst) = resolve_into(&fbo, GL_SRGB8_ALPHA8);
    assert_eq!(e, GL_NO_ERROR);
    pixel(8)
}

/// Expected: red into a 4x SRGB8_ALPHA8 FBO reads back as red. Owner: the
/// GL core's read of an sRGB renderbuffer on a back end whose PE stores
/// B,G,R,A (`gl/blit.rs`, `gl/framebuffer.rs` read-back); or
/// the Vivante back end, if the board's PE stores the sRGB format R,G,B,A
/// after all (GC7000UL board check, es3-msaa-renderbuffers.md (f3)).
#[test]
fn srgb_red_reads_back_as_red() {
    on_gc7000(|| assert_eq!(srgb_red_resolved(), RED8));
}
