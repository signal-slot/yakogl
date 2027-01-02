// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): one 4x renderbuffer on two
//! colour attachment points is never complete and then refused (issue #24).
//!
//! ES 3.0.6 lets one image be attached at several points (writes through two
//! draw buffers leave undefined values, section 4.2.1), and no completeness
//! rule of 4.4.4.2 names it. This back end does not draw 4x samples through
//! two draw buffers into one image, so glCheckFramebufferStatus says
//! GL_FRAMEBUFFER_UNSUPPORTED, and draws and clears give
//! GL_INVALID_FRAMEBUFFER_OPERATION with nothing submitted.
//!
//! The walk: every colour format stored with 4 samples, the image on two of
//! three attachment points (another image on the third), every draw buffer
//! list, without and with a depth/stencil image. A list that names both
//! points is unsupported; every other list, the image on one draw buffer and
//! an unused attachment included, is complete and drawn. A half-float image
//! (one sample a pixel in the back end) and a single-sampled one are drawn
//! with every list, as before.
//!
//! The stand-in GPU is tests/common/gc_msaa_model.rs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_one_image_twice
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::c_void;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::{glClearBufferfi, glClearBufferfv};
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::backend::gc_refused_draws;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
#[allow(dead_code)]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/// Every format that may be colour-renderable; those stored with 4 samples
/// are walked.
const FORMATS: [GLenum; 20] = [
    GL_R8,
    GL_RG8,
    GL_RGB8,
    GL_RGBA8,
    GL_RGB565,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGB10_A2,
    GL_SRGB8_ALPHA8,
    GL_R16F,
    GL_RG16F,
    GL_RGB16F,
    GL_RGBA16F,
    GL_R32F,
    GL_RG32F,
    GL_RGBA32F,
    GL_R11F_G11F_B10F,
    GL_RGBA8UI,
    GL_RGBA16I,
    GL_RGB10_A2UI,
];

/// The two of three attachment points that hold the one image.
const PAIRS: [[usize; 2]; 3] = [[0, 1], [0, 2], [1, 2]];

fn half(f: GLenum) -> bool {
    matches!(f, GL_R16F | GL_RG16F | GL_RGB16F | GL_RGBA16F)
}

fn rb_of(samples: GLsizei, f: GLenum) -> GLuint {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, f, 16, 16);
    }
    rb
}

fn formats_4x() -> Vec<GLenum> {
    let all: Vec<GLenum> = FORMATS
        .into_iter()
        .filter(|&f| {
            let rb = rb_of(4, f);
            let ok = err() == GL_NO_ERROR && rb_samples(rb) == 4;
            clear_errors();
            // SAFETY: a name made above.
            unsafe { glDeleteRenderbuffers(1, &rb) };
            ok
        })
        .collect();
    for f in [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGBA16F, GL_R16F] {
        assert!(all.contains(&f), "{f:#x} is stored with 4 samples");
    }
    all
}

/// A program that writes all three draw buffers.
fn program() -> GLuint {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS: &str = "#version 300 es\nprecision highp float;\n\
        layout(location = 0) out vec4 a;\nlayout(location = 1) out vec4 b;\nlayout(location = 2) out vec4 c;\n\
        void main() { a = vec4(1.0, 0.0, 0.0, 1.0); b = a; c = a; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

fn quad(prog: GLuint) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 16, 16);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
}

fn refusals() -> (u32, u64) {
    (gc_refused_draws(), yakogl::backend::draws_refused() as u64)
}

/// Draw buffer `k` on where bit `k` of `on` is set.
fn draw_buffers(on: u8) {
    let list: [GLenum; 3] =
        core::array::from_fn(|k| if on & 1 << k != 0 { GL_COLOR_ATTACHMENT0 + k as GLenum } else { GL_NONE });
    // SAFETY: the list outlives the call.
    unsafe { glDrawBuffers(3, list.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "glDrawBuffers");
}

/// The bound framebuffer is complete: its clears and a draw are made.
fn drawn(prog: GLuint, on: u8, depth: bool, what: &str) {
    /* enough for every 4x draw; what is drawn is other tests' */
    expect_layers((0..16).map(|_| all([0, 0, 0, 255])));
    let (mark, before) = (kicked(), refusals());
    // SAFETY: plain GL calls; the value holds four floats.
    unsafe {
        clear(BLACK);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: glClear");
        for k in (0..3).filter(|k| on & 1 << k != 0) {
            glClearBufferfv(GL_COLOR, k, GREEN.as_ptr());
            assert_eq!(glGetError(), GL_NO_ERROR, "{what}: glClearBufferfv {k}");
        }
        if depth {
            glClearBufferfi(GL_DEPTH_STENCIL, 0, 1.0, 0);
            assert_eq!(glGetError(), GL_NO_ERROR, "{what}: glClearBufferfi");
            glEnable(GL_DEPTH_TEST);
        }
        quad(prog);
        glDisable(GL_DEPTH_TEST);
        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: the draw");
        glFinish();
    }
    assert_eq!(refusals(), before, "{what}: complete, then refused");
    if on != 0 {
        assert!(kicked() > mark, "{what}: submitted");
    }
    with_platform(|p| p.layers.clear());
}

/// The bound framebuffer is unsupported: draws and clears are GL errors and
/// nothing reaches the back end.
fn unsupported(prog: GLuint, on: u8, what: &str) {
    let (mark, before) = (kicked(), refusals());
    let check = |call: &str| {
        // SAFETY: a plain GL call.
        let e = unsafe { glGetError() };
        assert_eq!(e, GL_INVALID_FRAMEBUFFER_OPERATION, "{what}: {call}");
    };
    quad(prog);
    check("the draw");
    clear(BLACK);
    check("glClear");
    for k in (0..3).filter(|k| on & 1 << k != 0) {
        // SAFETY: the value holds four floats.
        unsafe { glClearBufferfv(GL_COLOR, k, GREEN.as_ptr()) };
        check("glClearBufferfv");
    }
    assert_eq!((kicked(), refusals()), (mark, before), "{what}: nothing reaches the back end");
}

/// One image of `samples` samples and format `f` on the points of `pair`,
/// another on the third point, with every draw buffer list.
fn walk(prog: GLuint, samples: GLsizei, f: GLenum, pair: [usize; 2], depth: bool) {
    let (twice, other) = (rb_of(samples, f), rb_of(samples, f));
    let ds = depth.then(|| rb_of(samples, GL_DEPTH24_STENCIL8));
    assert_eq!(err(), GL_NO_ERROR, "{f:#x}: storage");
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for k in 0..3 {
            let rb = if pair.contains(&k) { twice } else { other };
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + k as GLenum, GL_RENDERBUFFER, rb);
        }
        if let Some(rb) = ds {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
    }
    let both_bits = 1u8 << pair[0] | 1 << pair[1];
    /* the full list first and last: the status follows glDrawBuffers */
    for on in [7, 0, 1, 2, 3, 4, 5, 6, 7] {
        draw_buffers(on);
        let what = format!("{f:#x} x{samples} on {pair:?}, draw buffers {on:03b}, depth {depth}");
        /* a half float is one sample a pixel in the back end, and beside a
         * depth image of four it is unsupported (gc_fbo_unsupported) */
        let beside_depth = samples > 1 && half(f) && depth && on != 0;
        let twice_named = samples > 1 && !half(f) && on & both_bits == both_bits;
        let want = if beside_depth || twice_named { GL_FRAMEBUFFER_UNSUPPORTED } else { GL_FRAMEBUFFER_COMPLETE };
        // SAFETY: a plain GL call.
        let got = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
        if got == GL_FRAMEBUFFER_COMPLETE {
            drawn(prog, on, depth, &what);
        } else {
            unsupported(prog, on, &what);
        }
        assert_eq!(got, want, "{what}");
    }
    // SAFETY: names made above.
    unsafe {
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(2, [twice, other].as_ptr());
        if let Some(rb) = ds {
            glDeleteRenderbuffers(1, &rb);
        }
    }
    assert_eq!(err(), GL_NO_ERROR);
}

#[test]
fn one_4x_image_on_two_draw_buffers_is_unsupported_and_on_one_is_drawn() {
    on_gc7000(|| {
        let prog = program();
        for f in formats_4x() {
            for pair in PAIRS {
                walk(prog, 4, f, pair, false);
                walk(prog, 4, f, pair, true);
            }
        }
    });
}

#[test]
fn one_single_sampled_image_on_two_draw_buffers_stays_drawn() {
    on_gc7000(|| {
        let prog = program();
        for pair in PAIRS {
            walk(prog, 0, GL_RGBA8, pair, false);
            walk(prog, 0, GL_RGBA8, pair, true);
        }
    });
}
