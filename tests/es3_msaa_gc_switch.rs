// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Draws that alternate between a 4x framebuffer object, a 1x one and the
//! window on the GC7000UL (i.MX8MP), through the GL API into the Vivante back
//! end, on the host (item gc-msaa-switch-tests). Colour only.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x supertiled
//! scratch takes the next queued [`Layer`], an RS 2x2 downsample averages the
//! samples into the renderbuffer's storage and the GL core's resolve blit reads
//! that back. A single-sample draw (the 1x FBO, the window) is not modelled:
//! such a target is checked by what the back end was given (`samples`, target
//! address, identity), by the kicks (no 4x scratch draw, no RS resolve
//! into it) and by its storage staying what it was.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_switch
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

/* ---- the switch tests --------------------------------------------------------- */

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const GREEN8: [u8; 4] = [0, 255, 0, 255];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

fn bind(fb: GLuint) {
    // SAFETY: a framebuffer this test made, or 0 (the window).
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/// A draw that must reach the back end single-sampled: no layer is queued, so
/// a 4x draw here would fail the model; the target it names is returned.
fn draw_single(rgba: [f32; 4]) -> Seen {
    let s = draw(rgba);
    assert_eq!(s.samples, 1, "a single-sample target is drawn single-sampled");
    s
}

/// The pixel (8, 8) of `fb`'s storage, read through the GL core.
fn read_at(fb: GLuint) -> [u8; 4] {
    // SAFETY: a framebuffer this test made.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, fb) };
    pixel(8)
}

/// One pass of the sequence: 4x (clear black, left of pixel 8's edge in `a`),
/// 1x (`b`), the window (`b`), then the 4x one again (right of the edge in
/// `b`), and its resolve. `first` says A has no slot yet. Returns A's edge
/// pixel after the resolve.
fn pass(a: &Fbo, one: &Fbo, left: ([f32; 4], [u8; 4]), right: ([f32; 4], [u8; 4]), first: bool) -> Seen4 {
    let (m, d) = (kicked(), ms_draws());
    let _ = (m, first);

    /* 4x: a whole clear, then the left half */
    bind(a.fb);
    assert_eq!(geti(GL_SAMPLES), 4);
    expect_layers([all(BLACK8), left_half_edge(left.1)]);
    clear(BLACK);
    let sa = draw_left_of(HALF_EDGE_X, 0.5, left.0);
    assert_eq!(sa.samples, 4);
    let scratch = ms_draws_since(d);
    assert_eq!(scratch.len(), 2, "the clear and the draw, into the scratch");
    let (slot, _) = yakogl::vivante::msaa_fbo::kept(sa.targets[0].0).expect("A keeps a slot");
    assert_eq!(scratch, [slot, slot]);
    let resolves_a = with_platform(|p| p.resolves.len());

    /* 1x: no 4x draw, no resolve */
    bind(one.fb);
    assert_eq!(geti(GL_SAMPLES), 0);
    let d1 = ms_draws();
    let sb = draw_single(GREEN);
    assert_eq!(ms_draws_since(d1), Vec::<u64>::new(), "the 1x draw is not a scratch draw");
    assert_ne!(sb.targets[0].0, sa.targets[0].0, "its own storage");
    assert_ne!(sb.ident, sa.ident, "its own identity");
    assert_eq!(sb.size, (SIZE, SIZE));

    /* the window */
    bind(0);
    let d2 = ms_draws();
    let sw = draw_single(WHITE);
    assert_eq!(ms_draws_since(d2), Vec::<u64>::new(), "the window draw is not a scratch draw");
    assert_ne!(sw.targets[0].0, sa.targets[0].0);
    assert_ne!(sw.targets[0].0, sb.targets[0].0);

    /* the 4x one again: draws on in the kept samples, no reload */
    bind(a.fb);
    assert_eq!(geti(GL_SAMPLES), 4);
    let d3 = ms_draws();
    expect_layers([right_half_edge(right.1)]);
    let sa2 = draw_quad(HALF_EDGE_X, 1.0, 0.5, right.0);
    assert_eq!((sa2.samples, sa2.targets[0].0, sa2.ident), (4, sa.targets[0].0, sa.ident));
    assert_eq!(ms_draws_since(d3), [slot], "one draw into the kept scratch: no reload");
    assert_eq!(yakogl::vivante::msaa_fbo::kept(sa.targets[0].0).map(|k| k.0), Some(slot));

    /* every RS resolve since A's first job went to A's storage, none to 1x */
    let _ = resolves_a;
    with_platform(|p| {
        assert!(p.resolves.iter().all(|&(s, t)| s == slot && t == sa.targets[0].0), "{:?}", p.resolves);
    });
    let (e, _dst) = resolve_blit(a, GL_COLOR_BUFFER_BIT);
    assert_eq!(e, GL_NO_ERROR);
    Seen4 { a: sa, one: sb, window: sw, edge: [pixel(3), pixel(8), pixel(13)] }
}

struct Seen4 {
    a: Seen,
    one: Seen,
    window: Seen,
    /// A's pixels (3, 8), (8, 8) and (13, 8) after the resolve.
    edge: [[u8; 4]; 3],
}

fn check_edge(e: &[[u8; 4]; 3], left: [u8; 4], right: [u8; 4]) {
    assert_eq!(e[0], left, "interior left, exact");
    assert_eq!(e[2], right, "interior right, exact");
    let mid: Vec<u8> = left.iter().zip(right).map(|(l, r)| ((u16::from(*l) + u16::from(r)) / 2) as u8).collect();
    assert!(near(e[1], [mid[0], mid[1], mid[2], 255]), "two samples of each: {:?} vs {mid:?}", e[1]);
}

/// 4x, 1x, window, 4x again, each with its own colour: the 4x FBO keeps the
/// samples of its first job across the two switches (pixel 8 is half the
/// first colour, half the second) and neither other target is its resolve's
/// destination.
#[test]
fn each_target_keeps_its_own_contents() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let before = read_at(one.fb);
        let r = pass(&a, &one, (RED, RED8), (BLUE, BLUE8), true);
        check_edge(&r.edge, RED8, BLUE8);
        assert_ne!(r.edge[0], GREEN8);
        assert_eq!(read_at(one.fb), before, "the 1x target is not touched by A's resolves");
        assert_ne!(r.one.targets[0].0, r.window.targets[0].0);
    });
}

/// The same sequence twice, the second with other colours, on the same three
/// targets: no state of the first (slot, scratch, MSAA or tile-status
/// registers) bleeds into the second.
#[test]
fn the_sequence_repeats_without_stale_state() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let r1 = pass(&a, &one, (RED, RED8), (BLUE, BLUE8), true);
        check_edge(&r1.edge, RED8, BLUE8);
        let r2 = pass(&a, &one, (GREEN, GREEN8), (RED, RED8), false);
        check_edge(&r2.edge, GREEN8, RED8);
        assert_eq!(r1.a.targets[0], r2.a.targets[0], "the same storage");
        assert_eq!(r1.a.ident, r2.a.ident, "the same identity");
        assert_eq!(r1.one.targets[0], r2.one.targets[0]);
        assert_eq!(r1.window.targets[0], r2.window.targets[0]);
        /* the PE and RS state of the 1x and window jobs does not carry the 4x
         * supertiling or downsample: every kick that names no 4x draw has no
         * downsample, checked on the last single-sample kick */
        let m = kicked();
        bind(one.fb);
        let _ = draw_single(WHITE);
        let w = kicks_since(m);
        assert!(!downsamples(&w), "a 1x job does not resolve");
        let fmt = w.iter().rev().find(|(r, _)| *r == GC_PE_COLOR_FORMAT).map(|(_, v)| *v).expect("a PE format write");
        assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "a 1x job is not supertiled");
    });
}

/// A third pass after a longer run keeps working: 4x, window, 1x order too.
#[test]
fn the_other_order_works_too() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let d = ms_draws();
        bind(0);
        let _ = draw_single(WHITE);
        bind(one.fb);
        let _ = draw_single(GREEN);
        bind(a.fb);
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let sa = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(sa.samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2, "no 4x draw for the other two");
        bind(0);
        let _ = draw_single(BLUE);
        bind(a.fb);
        expect_layers([right_half_edge(BLUE8)]);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
        let (e, _dst) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        check_edge(&[pixel(3), pixel(8), pixel(13)], RED8, BLUE8);
    });
}

/// `GL_SAMPLES` follows the bound draw framebuffer, not the read one.
#[test]
fn gl_samples_follows_the_draw_framebuffer() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let pair = |read: GLuint, draw: GLuint| {
            // SAFETY: framebuffers this test made, or 0.
            unsafe {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            }
            (geti(GL_SAMPLES), geti(GL_SAMPLE_BUFFERS))
        };
        assert_eq!(pair(one.fb, a.fb), (4, 1));
        assert_eq!(pair(a.fb, one.fb), (0, 0));
        assert_eq!(pair(a.fb, a.fb), (4, 1));
        let w = pair(a.fb, 0);
        assert_eq!(pair(0, a.fb), (4, 1));
        assert_eq!(pair(0, one.fb), (0, 0));
        assert!(w.0 <= 1 || w.0 == 4, "the window's own count: {w:?}");
        bind(a.fb);
        assert_eq!(geti(GL_SAMPLES), 4);
        bind(0);
        let win = geti(GL_SAMPLES);
        bind(one.fb);
        assert_eq!(geti(GL_SAMPLES), 0);
        bind(0);
        assert_eq!(geti(GL_SAMPLES), win, "the window's count is stable");
        bind(a.fb);
        assert_eq!(geti(GL_SAMPLES), 4);
    });
}
