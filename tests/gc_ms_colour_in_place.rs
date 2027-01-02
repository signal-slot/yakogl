// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only): the GL core stores a 4x
//! colour renderbuffer as the image of its samples and nothing else (issue
//! #24, docs/notes/gc-tiled-storage.md; gl/framebuffer.rs
//! `rb_ms_colour_samples`, `vivante::ms_colour`).
//!
//! Such a renderbuffer has no linear rows, no scratch in the back end's
//! sample store and no second copy. Its draws go straight into its storage,
//! one target or several in one draw. Nothing is averaged where a stream
//! ends, when the framebuffer changes, when the renderbuffer is invalidated
//! or when it is deleted: the one GL event that averages the samples is a
//! colour glBlitFramebuffer out of it, which the resolve engine makes into a
//! temporary. What is checked:
//!
//! - one target: the storage is the layout of samples, the pixel engine
//!   draws into it, a later draw draws on in the same samples with no reload,
//!   and only the blit resolves;
//! - several targets in one draw: each is drawn in its own samples and each
//!   read buffer resolves its own;
//! - more live 4x renderbuffers than the sample store had slots: every one
//!   keeps its samples across the others' draws;
//! - a blit whose temporary is refused gives GL_OUT_OF_MEMORY and leaves the
//!   destination and the samples as they were; the next blit works.
//!
//! The stand-in OSAL and its model of the pixel and resolve engines are
//! those of `tests/common/gc_msaa_model.rs`. What the part draws with these
//! words is a board's to show.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_colour_in_place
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
use yakogl::backend::HOST_DRAW_TARGETS;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::ms_colour;
use yakogl::vivante::msaa_fbo;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

const YELLOW8: [u8; 4] = [255, 255, 0, 255];
const GREEN8: [u8; 4] = [0, 255, 0, 255];

/// The colour output `k` of [`draw_mrt`] writes, as GL floats and as bytes.
fn colour_of(k: usize) -> ([f32; 4], [u8; 4]) {
    [(RED, RED8), (GREEN, GREEN8), (BLUE, BLUE8), ([1.0, 1.0, 0.0, 1.0], YELLOW8)][k]
}

/// A bound 4x framebuffer of `n` RGBA8 renderbuffers, all draw buffers on.
fn mrt_fbo(n: usize) -> (GLuint, Vec<GLuint>) {
    HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    assert!(geti(GL_MAX_DRAW_BUFFERS) as usize >= n, "GL_MAX_DRAW_BUFFERS");
    let mut fb = 0;
    let (mut rbs, mut bufs) = (Vec::new(), Vec::new());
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

/// Draw the quad `[left, right] x [-1, 1]` with a fragment shader writing
/// `colour_of((k + shift) % 4)` to output `k` of `n`; what the back end got
/// for the draw.
fn draw_mrt(n: usize, shift: usize, left: f32, right: f32) -> Seen {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for k in 0..n {
        fs += &format!("layout(location = {k}) out vec4 o{k};\n");
    }
    fs += "void main() {\n";
    for k in 0..n {
        let c = colour_of((k + shift) % 4).0;
        fs += &format!("  o{k} = vec4({:?}, {:?}, {:?}, {:?});\n", c[0], c[1], c[2], c[3]);
    }
    fs += "}\n";
    let quad = [left, -1.0, 0.5, 1.0, right, -1.0, 0.5, 1.0, left, 1.0, 0.5, 1.0, right, 1.0, 0.5, 1.0];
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

/// Resolve blit of attachment `k` of `fb` into a fresh single-sampled
/// framebuffer, left bound as the read framebuffer; the GL error.
fn resolve_attachment(fb: GLuint, k: usize) -> GLenum {
    let dst = framebuffer(0, None).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0 + k as GLenum);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    let e = err();
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    e
}

/// The bytes of the `SIZE` x `SIZE` 4x renderbuffer `rb`'s storage.
fn samples_bytes(rb: GLuint) -> Vec<u8> {
    let (own, l) = samples_of_sized(rb, (SIZE, SIZE));
    with_platform(|p| bytes(p, own, l.bytes as usize).to_vec())
}

/// One target. The storage is the layout of the samples (linear rows of the
/// pixels would be a sixteenth of it here), the draws go into it, and no GL
/// event but the blit averages it.
#[test]
fn one_target_holds_its_samples_and_only_a_blit_averages_them() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let (own, l) = samples_of_sized(fbo.colour, (SIZE, SIZE));
        assert_eq!(l, ms_colour::layout_of(SIZE, SIZE, yakogl::backend::GLES_SURF_RGBA8888).unwrap());
        assert!(l.bytes as usize > (SIZE * SIZE * 4) as usize, "more than rows of pixels");
        let (m, d, r) = (kicked(), ms_draws(), resolves());

        /* job 1: a clear and the left half, its edge through pixel 8 */
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_in_place(&draw_left_of(HALF_EDGE_X, 0.5, RED), own, "job 1");
        assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw, into the storage");
        let w = kicks_since(m);
        let pe: Vec<u64> = w.iter().filter(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| u64::from(*v)).collect();
        assert!(!pe.is_empty() && pe.iter().all(|a| *a == own), "the pixel engine's target is the storage: {pe:x?}");
        assert_eq!(w.iter().rev().find(|(r, _)| *r == GC_PE_COLOR_STRIDE).unwrap().1, l.pitch, "a row of samples");

        /* the events that used to resolve, and resolve nothing now: the end
         * of the stream (above), an invalidate of another attachment point,
         * a draw into another framebuffer, and coming back */
        let other = framebuffer(0, None).expect("a single-sampled framebuffer");
        let _ = draw(BLUE);
        bind(fbo.fb);
        let none = [GL_DEPTH_ATTACHMENT];
        // SAFETY: one enum in.
        unsafe { glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, none.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
        // SAFETY: names this test made.
        unsafe {
            glDeleteFramebuffers(1, &other.fb);
            glDeleteRenderbuffers(1, &other.colour);
        }

        /* job 2: the right half, no clear: the same samples, no reload */
        let d = ms_draws();
        expect_layers([right_half_edge(BLUE8)]);
        assert_in_place(&draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE), own, "job 2");
        assert_eq!(ms_draws_since(d), [own], "one draw: nothing is loaded back");
        assert_eq!(resolves_since(r), [], "no GL event so far averaged the samples");
        assert!(!downsamples(&kicks_since(m)));
        assert_eq!(msaa_fbo::slots(), 0, "the sample store keeps nothing for a renderbuffer");

        /* the blit averages, straight into its destination (the whole image
         * is the engine's window), and leaves the samples */
        let before = samples_bytes(fbo.colour);
        let (e, dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "the blit's resolve: {made:x?}");
        assert_eq!(made[0].0, own, "read from the storage");
        assert_eq!(made[0].1, rb_gpu(dst.colour), "written into the destination's storage");
        assert!(samples_bytes(fbo.colour) == before, "the samples are as they were drawn");
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        assert!(near(pixel(8), [128, 0, 128, 255]), "two samples of each job: {:?}", pixel(8));

        /* deleting it resolves nothing either, and frees the samples */
        let (r, live) = (resolves(), live_allocations_of(l.bytes as usize));
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert_eq!(resolves_since(r), [], "a deleted renderbuffer is not resolved");
        assert_eq!(live_allocations_of(l.bytes as usize), live - 1, "its samples go with it");
    });
}

/// Several targets in one draw: each renderbuffer is drawn in its own
/// samples (the pixel engine's target 0 and the targets of the 8-target
/// bank, all super-tiled), a second draw draws on in all of them, and each
/// read buffer resolves its own attachment.
#[test]
fn several_targets_are_each_drawn_in_their_own_samples() {
    on_gc7000(|| {
        const N: usize = 3;
        let (fb, rbs) = mrt_fbo(N);
        let own: Vec<u64> = rbs.iter().map(|rb| samples_of(*rb)).collect();
        let (d, r) = (with_platform(|p| p.target_draws.len()), resolves());

        /* the left half in each target's colour, then the right half in the
         * next target's: two draws of all the targets */
        expect_layers((0..N).map(|k| left_half_edge(colour_of(k).1)));
        let s = draw_mrt(N, 0, -1.0, HALF_EDGE_X);
        assert_eq!((s.samples, s.targets.len()), (4, N));
        assert_eq!(s.targets.iter().map(|t| t.0).collect::<Vec<_>>(), own, "each target is its renderbuffer's storage");
        expect_layers((0..N).map(|k| right_half_edge(colour_of(k + 1).1)));
        let s = draw_mrt(N, 1, HALF_EDGE_X, 1.0);
        assert_eq!(s.targets.iter().map(|t| t.0).collect::<Vec<_>>(), own, "the second draw, the same storages");

        let drawn = with_platform(|p| {
            assert!(p.layers.is_empty(), "{} queued layers were not drawn", p.layers.len());
            p.target_draws[d..].to_vec()
        });
        assert_eq!(drawn.len(), 2, "two draws, no reload of any target");
        for targets in &drawn {
            assert_eq!(targets.iter().map(|t| t.addr).collect::<Vec<_>>(), own, "the pixel engine's targets");
            assert!(targets.iter().all(|t| t.layout == yakogl::vivante::layout::Layout::SuperTiled), "all super-tiled");
        }
        assert_eq!(resolves_since(r), [], "nothing is averaged by a draw");
        assert_eq!(msaa_fbo::slots(), 0);

        for (k, at) in own.iter().enumerate() {
            let r = resolves();
            assert_eq!(resolve_attachment(fb, k), GL_NO_ERROR, "target {k}");
            let made = resolves_since(r);
            assert_eq!(made.len(), 1, "target {k}: one resolve");
            assert_eq!(made[0].0, *at, "target {k}: its own samples are read");
            let (first, second) = (colour_of(k).1, colour_of(k + 1).1);
            assert_eq!(pixel(3), first, "target {k}: the first draw");
            assert_eq!(pixel(13), second, "target {k}: the second draw");
            let (edge, mut half) = (pixel(8), [0u8; 4]);
            for (h, (a, b)) in half.iter_mut().zip(first.iter().zip(second)) {
                *h = ((u16::from(*a) + u16::from(b)).div_ceil(2)) as u8;
            }
            assert!(near(edge, half), "target {k}: two samples of each draw: {edge:?}, want {half:?}");
        }
    });
}

/// More live 4x renderbuffers than the sample store had slots
/// (`msaa_store::MSAA_SLOTS`): each has an allocation of its own, none is
/// evicted or reloaded, and each keeps the samples of its first draw across
/// the draws into all the others.
#[test]
fn more_live_renderbuffers_than_the_store_had_slots_all_keep_their_samples() {
    on_gc7000(|| {
        let n = yakogl::msaa_store::MSAA_SLOTS + 3;
        let bytes_each = ms_colour::layout_of(SIZE, SIZE, yakogl::backend::GLES_SURF_RGBA8888).unwrap().bytes as usize;
        let live = live_allocations_of(bytes_each);
        let fbos: Vec<Fbo> = (0..n).map(|_| framebuffer(4, None).expect("4x storage")).collect();
        let own: Vec<u64> = fbos.iter().map(|f| samples_of(f.colour)).collect();
        assert_eq!(live_allocations_of(bytes_each), live + n, "one allocation of samples a renderbuffer");
        for (i, a) in own.iter().enumerate() {
            assert!(!own[..i].contains(a), "renderbuffer {i} has storage of its own");
        }
        let r = resolves();

        /* round 1: every target cleared and its left half drawn */
        for (f, at) in fbos.iter().zip(&own) {
            bind(f.fb);
            let d = ms_draws();
            expect_layers([all(BLACK8), left_half_edge(RED8)]);
            clear(BLACK);
            assert_in_place(&draw_left_of(HALF_EDGE_X, 0.5, RED), *at, "round 1");
            assert_eq!(ms_draws_since(d), [*at, *at]);
        }
        /* round 2, the other way round: the right half, no clear */
        for (f, at) in fbos.iter().zip(&own).rev() {
            bind(f.fb);
            let d = ms_draws();
            expect_layers([right_half_edge(BLUE8)]);
            assert_in_place(&draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE), *at, "round 2");
            assert_eq!(ms_draws_since(d), [*at], "the draw alone: no reload of an evicted target");
        }
        assert_eq!(resolves_since(r), [], "no switch between the targets resolved one");
        assert_eq!(msaa_fbo::slots(), 0);
        assert_eq!(live_allocations_of(bytes_each), live + n, "and none made a scratch");

        for (i, f) in fbos.iter().enumerate() {
            let (e, _dst) = resolve_blit(f, GL_COLOR_BUFFER_BIT);
            assert_eq!(e, GL_NO_ERROR, "renderbuffer {i}");
            assert_eq!(pixel(3), RED8, "renderbuffer {i}");
            assert_eq!(pixel(13), BLUE8, "renderbuffer {i}");
            let edge = pixel(8);
            assert!(near(edge, [128, 0, 128, 255]), "renderbuffer {i}: both rounds' samples: {edge:?}");
        }
    });
}

/// The resolve of a blit whose rectangle is not the engine's window (here it
/// starts at pixel (1, 1)) needs a temporary. When its allocation is refused the
/// blit gives GL_OUT_OF_MEMORY, the destination keeps every pixel and the
/// samples are untouched; the same blit works once there is memory.
#[test]
fn a_refused_resolve_temporary_is_out_of_memory_and_moves_nothing() {
    on_gc7000(|| {
        let a = patterned();
        let (own, l) = samples_of_sized(a.colour, (SIZE, SIZE));
        let before = samples_bytes(a.colour);
        let dst = green_dst(&a);
        let n = SIZE as i32;
        let win = ms_colour::window(&l, ms_colour::Rect { x: 1, y: 1, w: SIZE - 1, h: SIZE - 1 }).expect("a window");
        let tmp_bytes = (win.w * win.h * ms_colour::BPP) as usize;
        let r = resolves();
        with_platform(|p| p.refuse_bytes = Some(tmp_bytes));
        assert_eq!(blit_rect(1, 1, n, n), GL_OUT_OF_MEMORY, "the temporary is refused");
        assert_eq!(with_platform(|p| p.refused), 1, "the temporary's allocation, asked for once");
        with_platform(|p| p.refuse_bytes = None);
        assert_eq!(resolves_since(r), [], "nothing was resolved");
        assert!(samples_bytes(a.colour) == before, "the samples are untouched");
        let px = dump(&dst);
        assert!(px.iter().all(|p| *p == GREEN_PX), "the destination keeps every pixel");

        /* with memory, the same blit */
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        assert_eq!(blit_rect(1, 1, n, n), GL_NO_ERROR);
        let made = resolves_since(r);
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].0, own);
        check_region(&dump(&dst), 1, 1, SIZE, SIZE, "after the refusal");
    });
}
