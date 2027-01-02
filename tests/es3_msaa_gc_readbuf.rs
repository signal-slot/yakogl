// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glReadBuffer on a 4x read framebuffer on the GC7000UL (i.MX8MP), through
//! the GL API into the Vivante back end, on the host (item
//! gc-msaa-readbuf-tests; the GL-core version is tests/es3_msaa_gl_readbuf.rs).
//!
//! The harness is that of tests/common/gc_msaa_model.rs; see its header for
//! the GPU model. Each 4x renderbuffer holds its samples in its own storage,
//! whatever the draw buffers are, and the blit averages the samples of the
//! attachment the read buffer names, out of that attachment's storage.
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
/// buffer and clear it to `c`: one job, one 4x draw into that attachment's
/// own samples at `own`.
fn clear_only(k: usize, c: [f32; 4], own: u64) {
    let b: Vec<GLenum> = (0..2).map(|i| if i == k { GL_COLOR_ATTACHMENT0 + i as GLenum } else { GL_NONE }).collect();
    // SAFETY: two enums.
    unsafe { glDrawBuffers(2, b.as_ptr()) };
    expect_layers([all(bytes8(c))]);
    let d = ms_draws();
    clear_buffer(k, c);
    assert_eq!(ms_draws_since(d), [own], "attachment {k}: one 4x draw, into its own storage");
}

/// A 4x framebuffer of two RGBA8 attachments, attachment 0 cleared to red
/// and attachment 1 to green, each in a job of its own (one enabled draw
/// buffer at a time). Each attachment has its own allocation of samples; no
/// scratch is kept and nothing is resolved with the clears.
fn red_green() -> GLuint {
    let before = live_allocations_of(sample_bytes());
    let (fb, rbs) = mrt_fbo(2);
    let own: Vec<u64> = rbs.iter().map(|rb| samples_of(*rb)).collect();
    assert_ne!(own[0], own[1], "each attachment has storage of its own");
    assert_eq!(live_allocations_of(sample_bytes()), before + 2, "an allocation of samples per attachment");
    clear_only(0, RED, own[0]);
    clear_only(1, GREEN, own[1]);
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch");
    assert_eq!(resolves(), 0, "the clears resolve nothing");
    OWN.with(|o| *o.borrow_mut() = own);
    fb
}

thread_local! {
    /// The storage of the two attachments [`red_green`] made last.
    static OWN: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The bytes of a `SIZE` x `SIZE` image of 4x samples.
fn sample_bytes() -> usize {
    yakogl::vivante::ms_colour::layout_of(SIZE, SIZE, GLES_SURF_RGBA8888).expect("a layout of samples").bytes as usize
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
/// to ATTACHMENT0 gives attachment 0's, and so on in either order. Each blit
/// makes one resolve, out of the storage of the attachment it reads.
#[test]
fn each_read_buffer_resolves_its_attachment() {
    on_gc7000(|| {
        let fb = red_green();
        let own = OWN.with(|o| o.borrow().clone());
        for (rb, c) in [
            (GL_COLOR_ATTACHMENT1, GREEN),
            (GL_COLOR_ATTACHMENT0, RED),
            (GL_COLOR_ATTACHMENT0, RED),
            (GL_COLOR_ATTACHMENT1, GREEN),
            (GL_COLOR_ATTACHMENT0, RED),
        ] {
            let r = resolves();
            let (e, _dst, p) = resolve_with(fb, rb);
            assert_eq!(e, GL_NO_ERROR, "read buffer {rb:#x}");
            assert_eq!(p, bytes8(c), "read buffer {rb:#x}");
            let made: Vec<u64> = resolves_since(r).iter().map(|m| m.0).collect();
            assert_eq!(made, [own[(rb - GL_COLOR_ATTACHMENT0) as usize]], "read buffer {rb:#x}: its own samples");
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
/// copied into the draw framebuffer, nothing is resolved and no error is
/// raised (as the GL core: tests/es3_msaa_gl_readbuf.rs).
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
        assert_eq!(resolves(), 0, "and nothing averaged");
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

/// With both draw buffers enabled both attachments keep their samples: the
/// draw has two 4x targets, each drawn in its own storage (target 0 in the
/// PE's registers, target 1 in the bank; tests/es3_msaa_gc_mrt.rs). A clear
/// of one draw buffer writes that attachment alone. No scratch is made and no
/// RS downsample runs with the clears; each read buffer then resolves its own
/// attachment's colour.
#[test]
fn both_draw_buffers_enabled_keep_their_samples() {
    on_gc7000(|| {
        let (fb, rbs) = mrt_fbo(2);
        let own: Vec<u64> = rbs.iter().map(|rb| samples_of(*rb)).collect();
        let d = ms_draws();
        let m = with_platform(|p| p.kicks.len());
        let t = with_platform(|p| p.target_draws.len());
        expect_layers([all(bytes8(RED)), all(bytes8(GREEN))]);
        clear_buffer(0, RED);
        clear_buffer(1, GREEN);
        assert_eq!(ms_draws_since(d), [own[0], own[0]], "two 4x draws, target 0 the first attachment's storage");
        let drawn: Vec<Vec<(u64, bool)>> = with_platform(|p| {
            p.target_draws[t..].iter().map(|d| d.iter().map(|t| (t.addr, t.mask != 0)).collect()).collect()
        });
        assert_eq!(
            drawn,
            [[(own[0], true), (own[1], false)], [(own[0], false), (own[1], true)]],
            "each clear names both storages and writes its own"
        );
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch");
        assert!(!downsamples(&kicks_since(m)), "no RS downsample with the clears");
        for (rb, c) in [(GL_COLOR_ATTACHMENT1, GREEN), (GL_COLOR_ATTACHMENT0, RED), (GL_COLOR_ATTACHMENT1, GREEN)] {
            let r = resolves();
            let (e, _dst, p) = resolve_with(fb, rb);
            assert_eq!(e, GL_NO_ERROR, "read buffer {rb:#x}");
            assert_eq!(p, bytes8(c), "read buffer {rb:#x}: its attachment's colour");
            let made: Vec<u64> = resolves_since(r).iter().map(|m| m.0).collect();
            assert_eq!(made, [own[(rb - GL_COLOR_ATTACHMENT0) as usize]], "read buffer {rb:#x}: its own samples");
        }
        assert_eq!(ms_draws(), d + 2);
        assert_clean();
    });
}
