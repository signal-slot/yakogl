// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x framebuffer objects with several colour targets on the GC7000UL
//! (i.MX8MP), through the GL API into the Vivante back end, on the host
//! (item gc-msaa-mrt-tests; the one-target cases are tests/es3_msaa_gc.rs).
//!
//! The harness (stand-in OSAL, GPU model, recorders) is that of
//! tests/common/gc_msaa_model.rs; see its header. The back end
//! draws `backend::HOST_DRAW_TARGETS` (4, `GLES_MAX_TARGETS`) colour targets
//! here, as tests/es3_mrt4_gc.rs.
//!
//! **What the back end does today.** `vivante::msaa_fbo::unsupported`
//! answers a draw with more than one colour target "more than one colour
//! target": the 8-RT bank is drawn in place, never through a supertiled
//! scratch, so the draw is single-sampled, there is no slot, no RS
//! downsample and nothing for the model to rasterise. The tests that pin this
//! pass; the tests of the expected result (a slot per target keyed on
//! `GlesDraw::target_ids[k]`, each cleared, drawn and resolved on its own)
//! are `#[ignore]`d with `src/vivante/msaa_fbo.rs` as the owner. They are
//! written against that interface: the layers of the model are queued per
//! draw into a scratch, in target order.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_mrt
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

/* ---- several 4x colour targets ---------------------------------------------- */

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

/// The clear colour of target `k`, and the colour its output `k` is drawn in:
/// distinct for every target.
fn clear_of(k: usize) -> [f32; 4] {
    [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.0, 1.0], [0.0, 0.5, 0.0, 1.0], [0.5, 0.5, 0.0, 1.0]][k]
}

fn draw_of(k: usize) -> [f32; 4] {
    [RED, GREEN, BLUE, YELLOW][k]
}

fn bytes8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v * 255.0 + 0.5) as u8)
}

/// What the back end draws as the most colour targets: the GL core's
/// GL_MAX_DRAW_BUFFERS under `HOST_DRAW_TARGETS` (as tests/es3_mrt4_gc.rs).
fn max_targets() -> usize {
    HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    let n = geti(GL_MAX_DRAW_BUFFERS);
    assert!(n >= 2, "GL_MAX_DRAW_BUFFERS {n}");
    assert_eq!(geti(GL_MAX_COLOR_ATTACHMENTS), n);
    n as usize
}

/// A bound 4x framebuffer of `n` RGBA8 renderbuffers, all draw buffers on.
fn mrt_fbo(n: usize) -> (GLuint, Vec<GLuint>) {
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
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE, "{n} targets at 4x");
    assert_eq!(err(), GL_NO_ERROR);
    (fb, rbs)
}

fn clear_all(n: usize) {
    for k in 0..n {
        // SAFETY: four GLfloats in.
        unsafe { glClearBufferfv(GL_COLOR, k as GLint, clear_of(k).as_ptr()) };
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// Draw the whole target with a fragment shader writing `draw_of(k)` to
/// output `k`; what the back end got for the draw.
fn draw_mrt(n: usize) -> Seen {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for k in 0..n {
        fs += &format!("layout(location = {k}) out vec4 o{k};\n");
    }
    fs += "void main() {\n";
    for k in 0..n {
        let c = draw_of(k);
        fs += &format!("  o{k} = vec4({:?}, {:?}, {:?}, {:?});\n", c[0], c[1], c[2], c[3]);
    }
    fs += "}\n";
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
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

/// Resolve attachment `k` of `read` (glReadBuffer) into a fresh 1x FBO and
/// read its centre pixel; the 1x FBO is left as the read framebuffer.
fn resolve_target(read: GLuint, k: usize) -> [u8; 4] {
    let dst = framebuffer(0, None).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glReadBuffer(GL_COLOR_ATTACHMENT0 + k as GLenum);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    assert_eq!(err(), GL_NO_ERROR, "resolve of target {k}");
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    pixel(8)
}

/// Pin, today: a draw into a 4x FBO with several colour targets reaches the
/// back end with `samples` 4 and every target, but the back end keeps no
/// samples for it (`msaa_fbo::unsupported`: more than one colour target):
/// no slot, no draw into a supertiled scratch, no RS downsample.
#[test]
fn several_4x_targets_are_drawn_single_sampled_today() {
    on_gc7000(|| {
        let max = max_targets();
        for n in [2, max] {
            let (fb, rbs) = mrt_fbo(n);
            let (m, d, slots) = (kicked(), ms_draws(), yakogl::vivante::msaa_fbo::slots());
            clear_all(n);
            let s = draw_mrt(n);
            assert_eq!((s.samples, s.targets.len()), (4, n), "{n} targets");
            let mut ids: Vec<u32> = s.ident_all.clone();
            assert!(ids.iter().all(|&i| i != 0), "every renderbuffer has an identity: {ids:?}");
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), n, "distinct identities");
            let mut addrs: Vec<u64> = s.targets.iter().map(|t| t.0).collect();
            addrs.sort_unstable();
            addrs.dedup();
            assert_eq!(addrs.len(), n, "distinct storage");
            for id in &ids {
                assert!(yakogl::vivante::msaa_fbo::kept_id(*id).is_none(), "no slot for target id {id}");
            }
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots, "no slot made");
            assert_eq!(ms_draws(), d, "nothing drawn into a scratch");
            assert!(!downsamples(&kicks_since(m)), "no RS downsample");
            /* deleting a renderbuffer tells the back end and frees nothing */
            let gone = GONE.lock().unwrap().len();
            // SAFETY: names this test made.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glDeleteRenderbuffers(1, &rbs[0]);
            }
            assert_eq!(GONE.lock().unwrap().len(), gone + 1);
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots);
        }
    });
}

/// The queued layers of one expected job: every target cleared to its colour,
/// then every target drawn in its own.
fn expect_job(n: usize) {
    expect_layers((0..n).map(|k| all(bytes8(clear_of(k)))).chain((0..n).map(|k| all(bytes8(draw_of(k))))));
}

/// The expected result with `n` 4x colour targets: each target has its own
/// slot (keyed on `target_ids[k]`), every output reaches its own target, each
/// attachment resolves into a 1x FBO in its own colour, and deleting one
/// renderbuffer frees only its slot.
fn expect_several(n: usize) {
    let (fb, rbs) = mrt_fbo(n);
    let slots = yakogl::vivante::msaa_fbo::slots();
    expect_job(n);
    clear_all(n);
    let s = draw_mrt(n);
    assert_eq!((s.samples, s.targets.len()), (4, n));
    let mut scratches: Vec<u64> = Vec::new();
    for (k, id) in s.ident_all.iter().enumerate() {
        let (scratch, _, loadable) =
            yakogl::vivante::msaa_fbo::kept_id(*id).unwrap_or_else(|| panic!("a slot for target {k}"));
        assert!(loadable, "target {k}");
        scratches.push(scratch);
    }
    scratches.sort_unstable();
    scratches.dedup();
    assert_eq!(scratches.len(), n, "distinct scratches");
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots + n);
    for k in 0..n {
        assert_eq!(resolve_target(fb, k), bytes8(draw_of(k)), "attachment {k}");
    }
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glDeleteRenderbuffers(1, &rbs[1]);
    }
    assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident_all[1]).is_none(), "its slot is freed");
    for (k, id) in s.ident_all.iter().enumerate().filter(|(k, _)| *k != 1) {
        assert!(yakogl::vivante::msaa_fbo::kept_id(*id).is_some(), "target {k}'s slot stays");
    }
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots + n - 1);
}

#[test]
#[ignore = "src/vivante/msaa_fbo.rs `unsupported`: a draw with more than one colour target is drawn single-sampled (the 8-RT bank is drawn in place, never through a scratch): no slot per target, no 4x draw, no resolve of a kept scratch"]
fn two_4x_targets_have_their_own_slots_and_resolve_their_own_colour() {
    on_gc7000(|| {
        max_targets();
        expect_several(2);
    });
}

#[test]
#[ignore = "src/vivante/msaa_fbo.rs `unsupported`: a draw with more than one colour target is drawn single-sampled (the 8-RT bank is drawn in place, never through a scratch): no slot per target, no 4x draw, no resolve of a kept scratch"]
fn the_most_4x_targets_have_their_own_slots_and_resolve_their_own_colour() {
    on_gc7000(|| {
        let n = max_targets();
        expect_several(n);
    });
}
