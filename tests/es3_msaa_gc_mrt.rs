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
//! **What happens.** Every 4x colour renderbuffer holds its samples in its
//! own storage (`vivante::ms_colour`; gl/framebuffer.rs
//! `rb_ms_colour_samples`), and a draw with several of them is drawn 4x in
//! place (`backend::ms_in_place`): target 0 through the pixel engine's own
//! registers, targets 1 and up through the 8-target bank, each at its own
//! address with the super-tiled bits (tests/gc_ms_inplace_mrt.rs has the
//! words). There is no scratch and no slot of the sample store, nothing is
//! resolved where the job ends, and each attachment is averaged on its own by
//! the blit that reads it. The layers of the model are queued per target a
//! draw writes, in target order.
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

use core::ffi::c_void;
use std::sync::atomic::Ordering;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::glClearBufferfv;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- several 4x colour targets ---------------------------------------------- */

const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

/// The clear colour of target `k`, and the colour its output `k` is drawn in:
/// distinct for every target.
fn clear_of(k: usize) -> [f32; 4] {
    [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.0, 1.0], [0.0, 0.5, 0.0, 1.0], [0.5, 0.5, 0.0, 1.0]][k]
}

fn draw_of(k: usize) -> [f32; 4] {
    [RED, GREEN, BLUE, YELLOW][k]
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

/// A draw into a 4x FBO with several colour targets reaches the back end
/// with `samples` 4 and every target, each a renderbuffer of its own identity
/// and storage, and is drawn 4x into all of them at once: every target the
/// registers name is super-tiled, at its renderbuffer's own address and the
/// pitch of its samples. No slot of the sample store is made and no RS
/// downsample runs with the draws. Deleting a renderbuffer tells the back
/// end and frees that renderbuffer's samples alone.
#[test]
fn several_4x_targets_are_drawn_in_their_own_samples() {
    on_gc7000(|| {
        let max = max_targets();
        for n in [2, max] {
            let (fb, rbs) = mrt_fbo(n);
            let own: Vec<u64> = rbs.iter().map(|rb| samples_of(*rb)).collect();
            let l = samples_of_sized(rbs[0], (SIZE, SIZE)).1;
            let (m, d) = (kicked(), ms_draws());
            let t = with_platform(|p| p.target_draws.len());
            expect_job(n);
            clear_all(n);
            let s = draw_mrt(n);
            assert_eq!((s.samples, s.targets.len()), (4, n), "{n} targets");
            assert_in_place(&s, own[0], "target 0");
            assert_eq!(s.targets.iter().map(|t| t.0).collect::<Vec<_>>(), own, "{n}: each target its own storage");
            let mut ids: Vec<u32> = s.ident_all.clone();
            assert!(ids.iter().all(|&i| i != 0), "every renderbuffer has an identity: {ids:?}");
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), n, "distinct identities");
            let mut addrs = own.clone();
            addrs.sort_unstable();
            addrs.dedup();
            assert_eq!(addrs.len(), n, "distinct storage");
            for id in &ids {
                assert!(yakogl::vivante::msaa_fbo::kept_id(*id).is_none(), "no slot for target id {id}");
            }
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no slot made");
            /* the n clears and the draw, each with all n targets in the registers */
            assert_eq!(ms_draws_since(d), vec![own[0]; n + 1], "{n}: every draw is a 4x draw");
            let drawn = with_platform(|p| p.target_draws[t..].to_vec());
            for (i, targets) in drawn.iter().enumerate() {
                let named: Vec<u64> = targets.iter().map(|t| t.addr).collect();
                assert_eq!(named, own, "{n}, draw {i}: the storages, in target order");
                for (k, t) in targets.iter().enumerate() {
                    assert_eq!(
                        (t.layout, t.stride),
                        (yakogl::vivante::layout::Layout::SuperTiled, l.pitch),
                        "{n}, draw {i}, target {k}: super-tiled, a row of samples"
                    );
                }
            }
            assert!(!downsamples(&kicks_since(m)), "no RS downsample with the draws");
            /* deleting a renderbuffer tells the back end and frees its samples alone */
            let (gone, live) = (GONE.lock().unwrap().len(), live_allocations_of(l.bytes as usize));
            // SAFETY: names this test made.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glDeleteRenderbuffers(1, &rbs[0]);
            }
            assert_eq!(GONE.lock().unwrap().len(), gone + 1);
            assert_eq!(live_allocations_of(l.bytes as usize), live - 1, "{n}: one storage freed");
            assert!(!allocation_live(own[0]) && own[1..].iter().all(|a| allocation_live(*a)));
            /* the rest are freed with their renderbuffers, so the next round counts its own */
            // SAFETY: names this test made.
            unsafe { glDeleteRenderbuffers(n as GLsizei - 1, rbs[1..].as_ptr()) };
        }
    });
}

/// The queued layers of one expected job: every target cleared to its colour,
/// then every target drawn in its own.
fn expect_job(n: usize) {
    expect_layers((0..n).map(|k| all(bytes8(clear_of(k)))).chain((0..n).map(|k| all(bytes8(draw_of(k))))));
}

/// With `n` 4x colour targets each target has its own allocation of samples,
/// every output reaches its own target, each attachment resolves into a 1x
/// FBO in its own colour (one resolve a blit, out of that attachment's
/// storage), and deleting one renderbuffer frees only its samples: the others
/// still resolve their colour.
fn expect_several(n: usize) {
    let bytes = yakogl::vivante::ms_colour::layout_of(SIZE, SIZE, GLES_SURF_RGBA8888).unwrap().bytes as usize;
    let live = live_allocations_of(bytes);
    let (fb, rbs) = mrt_fbo(n);
    assert_eq!(live_allocations_of(bytes), live + n, "an allocation of samples per target");
    let own: Vec<u64> = rbs.iter().map(|rb| samples_of(*rb)).collect();
    expect_job(n);
    clear_all(n);
    let s = draw_mrt(n);
    assert_eq!((s.samples, s.targets.len()), (4, n));
    assert_eq!(s.targets.iter().map(|t| t.0).collect::<Vec<_>>(), own, "each target its own storage");
    let mut distinct = own.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), n, "distinct storages");
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch");
    assert_eq!(resolves(), 0, "nothing is resolved with the draws");
    for (k, at) in own.iter().enumerate() {
        let r = resolves();
        assert_eq!(resolve_target(fb, k), bytes8(draw_of(k)), "attachment {k}");
        let made: Vec<u64> = resolves_since(r).iter().map(|m| m.0).collect();
        assert_eq!(made, [*at], "attachment {k}: one resolve, of its own samples");
    }
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glDeleteRenderbuffers(1, &rbs[1]);
    }
    assert!(!allocation_live(own[1]), "its samples are freed");
    for (k, at) in own.iter().enumerate().filter(|(k, _)| *k != 1) {
        assert!(allocation_live(*at), "target {k}'s samples stay");
    }
    assert_eq!(live_allocations_of(bytes), live + n - 1);
    for k in (0..n).filter(|k| *k != 1) {
        assert_eq!(resolve_target(fb, k), bytes8(draw_of(k)), "attachment {k} after the delete");
    }
}

#[test]
fn two_4x_targets_have_their_own_samples_and_resolve_their_own_colour() {
    on_gc7000(|| {
        max_targets();
        expect_several(2);
    });
}

#[test]
fn the_most_4x_targets_have_their_own_samples_and_resolve_their_own_colour() {
    on_gc7000(|| {
        let n = max_targets();
        expect_several(n);
    });
}
