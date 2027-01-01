// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glReadBuffer on a 4x read framebuffer on the GC7000UL (i.MX8MP), through
//! the GL API into the Vivante back end, on the host (item
//! gc-msaa-readbuf-tests; the GL-core version is tests/es3_msaa_gl_readbuf.rs).
//!
//! The harness is that of tests/common/gc_msaa_model.rs; see its header for
//! the GPU model.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_readbuf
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

use std::sync::atomic::Ordering;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/// A bound 4x framebuffer of `n` RGBA8 renderbuffers, all draw buffers on.
fn mrt_fbo(n: usize) -> (GLuint, Vec<GLuint>) {
    HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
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
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(err(), GL_NO_ERROR);
    (fb, rbs)
}

fn clear_buffer(k: usize, c: [f32; 4]) {
    // SAFETY: four GLfloats in.
    unsafe { glClearBufferfv(GL_COLOR, k as GLint, c.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
}

/// glReadBuffer(`rb`) on `read`, then a whole-surface colour blit into a
/// fresh 1x FBO; the error, the target, and its centre pixel (left bound as
/// the read framebuffer). The target starts black.
fn resolve_with(read: GLuint, rb: GLenum) -> (GLenum, Fbo, [u8; 4]) {
    let dst = framebuffer(0, None).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glReadBuffer(rb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    let p = pixel(8);
    (e, dst, p)
}

/// Make attachment `k` of the bound 4x framebuffer the only enabled draw
/// buffer and clear it to `c`: one job, one 4x draw into that target's slot.
fn clear_only(k: usize, c: [f32; 4]) {
    let b: Vec<GLenum> = (0..2).map(|i| if i == k { GL_COLOR_ATTACHMENT0 + i as GLenum } else { GL_NONE }).collect();
    // SAFETY: two enums.
    unsafe { glDrawBuffers(2, b.as_ptr()) };
    expect_layers([all(bytes8(c))]);
    let d = ms_draws();
    clear_buffer(k, c);
    assert_eq!(ms_draws(), d + 1, "attachment {k}: one 4x draw");
}

/// A 4x framebuffer of two RGBA8 attachments, attachment 0 cleared to red
/// and attachment 1 to green, each in a job of its own (one enabled draw
/// buffer at a time: what the back end keeps samples for).
fn red_green() -> GLuint {
    let (fb, _rbs) = mrt_fbo(2);
    clear_only(0, RED);
    clear_only(1, GREEN);
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), 2, "a slot per attachment");
    fb
}

fn assert_clean() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        assert!(p.layers.is_empty(), "{} queued 4x draws were not made", p.layers.len());
    });
}

/// glReadBuffer(ATTACHMENT1) resolves attachment 1's colour, switching back
/// to ATTACHMENT0 gives attachment 0's, and so on in either order.
#[test]
fn each_read_buffer_resolves_its_attachment() {
    on_gc7000(|| {
        let fb = red_green();
        for (rb, c) in [
            (GL_COLOR_ATTACHMENT1, GREEN),
            (GL_COLOR_ATTACHMENT0, RED),
            (GL_COLOR_ATTACHMENT0, RED),
            (GL_COLOR_ATTACHMENT1, GREEN),
            (GL_COLOR_ATTACHMENT0, RED),
        ] {
            let (e, _dst, p) = resolve_with(fb, rb);
            assert_eq!(e, GL_NO_ERROR, "read buffer {rb:#x}");
            assert_eq!(p, bytes8(c), "read buffer {rb:#x}");
        }
        assert_clean();
    });
}

/// Every pixel of the resolve is the attachment's colour, not only the centre.
#[test]
fn the_whole_resolve_is_the_selected_colour() {
    on_gc7000(|| {
        let fb = red_green();
        let (e, _dst, _) = resolve_with(fb, GL_COLOR_ATTACHMENT1);
        assert_eq!(e, GL_NO_ERROR);
        for x in [0, 1, 7, 8, 14, 15] {
            assert_eq!(pixel(x), bytes8(GREEN), "pixel {x}");
        }
        assert_clean();
    });
}

/// With the read buffer GL_NONE the colour bit has no source: nothing is
/// copied into the draw framebuffer and no error is raised (as the GL core:
/// tests/es3_msaa_gl_readbuf.rs).
#[test]
fn read_buffer_none_copies_nothing() {
    on_gc7000(|| {
        let fb = red_green();
        let dst = framebuffer(0, None).expect("a single-sample target");
        let blit = |rb: GLenum| {
            // SAFETY: plain GL calls on names this test made.
            unsafe {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
                glReadBuffer(rb);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            }
            clear_errors();
            let n = SIZE as GLint;
            // SAFETY: a plain GL call.
            unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
            let e = err();
            // SAFETY: a plain GL call.
            unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
            (e, pixel(8))
        };
        assert_eq!(blit(GL_NONE), (GL_NO_ERROR, [0, 0, 0, 0]), "nothing copied into the fresh target");
        assert_eq!(blit(GL_COLOR_ATTACHMENT1), (GL_NO_ERROR, bytes8(GREEN)));
        assert_eq!(blit(GL_NONE), (GL_NO_ERROR, bytes8(GREEN)), "the target keeps the last resolve");
        assert_eq!(blit(GL_COLOR_ATTACHMENT0), (GL_NO_ERROR, bytes8(RED)));
        assert_clean();
    });
}

/// A 4x framebuffer whose only colour attachment is number 1 (draw buffer
/// COLOR_ATTACHMENT1): the read buffer selects it and the resolve is its colour.
#[test]
fn a_lone_attachment_1_resolves_through_read_buffer_1() {
    on_gc7000(|| {
        let mut fb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        let bufs = [GL_NONE, GL_COLOR_ATTACHMENT1];
        // SAFETY: a renderbuffer this test made; two enums.
        unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, rb);
            glDrawBuffers(2, bufs.as_ptr());
        }
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
        expect_layers([all(bytes8(GREEN))]);
        clear_buffer(1, GREEN);
        let (e, _dst, p) = resolve_with(fb, GL_COLOR_ATTACHMENT1);
        assert_eq!((e, p), (GL_NO_ERROR, bytes8(GREEN)));
        assert_clean();
    });
}

/// Pin, today: with both draw buffers enabled the back end keeps no samples
/// for either attachment (`msaa_fbo::unsupported`: more than one colour
/// target; tests/es3_msaa_gc_mrt.rs). The clears are drawn single-sampled,
/// no slot is made, nothing is drawn into a scratch and no RS downsample
/// runs; the blit raises no error and every read buffer resolves the same
/// untouched storage.
#[test]
fn both_draw_buffers_enabled_keeps_no_samples_today() {
    on_gc7000(|| {
        let (fb, _rbs) = mrt_fbo(2);
        let (d, slots) = (ms_draws(), yakogl::vivante::msaa_fbo::slots());
        let m = with_platform(|p| p.kicks.len());
        clear_buffer(0, RED);
        clear_buffer(1, GREEN);
        assert_eq!(ms_draws(), d, "nothing drawn into a scratch");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots, "no slot");
        for rb in [GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1] {
            let (e, _dst, p) = resolve_with(fb, rb);
            assert_eq!(e, GL_NO_ERROR, "read buffer {rb:#x}");
            assert_eq!(p, [0, 0, 0, 0], "read buffer {rb:#x}: neither colour reaches the target");
        }
        assert_eq!(ms_draws(), d);
        assert!(!downsamples(&kicks_since(m)), "no RS downsample");
        assert_clean();
    });
}
