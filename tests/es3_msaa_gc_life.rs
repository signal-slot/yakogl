// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x framebuffer objects on the GC7000UL (i.MX8MP), through the GL API into
//! Renderbuffer life on the GC7000UL's 4x FBOs: deleting, re-storing and
//! reusing 4x renderbuffers through the GL API (item gc-msaa-life-tests,
//! after gc-msaa-key).
//!
//! `src/vivante/msaa_fbo.rs` keeps one slot per 4x colour attachment, keyed on
//! `GlesDraw::target_id`/`target_gen` and freed from `gc_attachment_gone`.
//! What is checked here, with the stand-in OSAL and GPU model of
//! tests/common/gc_msaa_model.rs (see its module doc): a renderbuffer deleted
//! while attached loses its slot; a renderbuffer re-stored at a new size, at
//! 1x and back at 4x never loads samples of its earlier storage (the first
//! resolve shows only what was drawn since); creating and deleting 4x
//! renderbuffers in a loop does not grow the slot count; many live ones stay
//! within `msaa_store::MSAA_SLOTS`. Needs `msaa-fbo`: without it there is no
//! 4x renderbuffer to keep (tests/es3_msaa_gc.rs pins that).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_life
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
#![allow(dead_code)]

use core::ffi::c_void;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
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

/* ---- this file's helpers -------------------------------------------------------- */

/// Draw the quad `[left, right] x [-1, 1]` over a `w` x `h` viewport; once the
/// back end has recorded it, `layers` (given what it saw) queues the model's
/// 4x draws (a reload names the storage's address, known only now), then the
/// finish runs the model.
fn draw_with(w: u32, h: u32, left: f32, right: f32, rgba: [f32; 4], layers: impl FnOnce(&Seen) -> Vec<Layer>) -> Seen {
    let quad = [left, -1.0, 0.5, 1.0, right, -1.0, 0.5, 1.0, left, 1.0, 0.5, 1.0, right, 1.0, 0.5, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish below.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned().expect("the draw reached the back end");
    expect_layers(layers(&s));
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    s
}

/// Resolve blit of the 4x `read` (`w` x `h`) into a fresh 1x framebuffer; the
/// error and the target, left bound as the read framebuffer.
fn resolve_sized(read: &Fbo, w: u32, h: u32) -> (GLenum, Fbo) {
    let dst = framebuffer_sized(0, w, h);
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let (wi, hi) = (w as GLint, h as GLint);
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, wi, hi, 0, 0, wi, hi, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

/// Specify `rb`'s storage again (RGBA8, `samples`, `w` x `h`).
fn restore(rb: GLuint, samples: GLsizei, w: u32, h: u32) {
    // SAFETY: a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
    }
    assert_eq!(err(), GL_NO_ERROR, "re-store {samples}x {w}x{h}");
}

/// Clear black and draw red over the left half of the 16x16 target (the
/// edge falls on a pixel boundary), as 4x draws; the draw's `Seen`.
fn clear_and_draw_left(rgba8: [u8; 4], rgba: [f32; 4]) -> Seen {
    expect_layers([all(BLACK8), Layer::Paint(Box::new(move |sx, _| (sx < SIZE).then_some(rgba8)))]);
    clear(BLACK);
    draw_left_of(0.0, 0.5, rgba)
}

/* ---- the tests -------------------------------------------------------------------- */

/// The baseline of the others: a cleared and drawn 4x renderbuffer has a
/// slot keyed on its identity and resolves to what was drawn.
#[test]
fn a_4x_renderbuffer_draws_resolves_and_has_a_slot() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4x storage");
        let s = clear_and_draw_left(RED8, RED);
        assert_eq!(s.samples, 4);
        let (_, _, loadable) = yakogl::vivante::msaa_fbo::kept_id(s.ident.0).expect("a slot keyed on the id");
        assert!(loadable);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLACK8);
    });
}

/// Deleting the renderbuffer while it is attached to the bound framebuffer
/// tells the back end (`attachment_gone`) and frees its slot, by id and by
/// address; the slot count drops by one.
#[test]
fn deleting_an_attached_4x_renderbuffer_frees_its_slot() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4x storage");
        let s = clear_and_draw_left(RED8, RED);
        let (id, target) = (s.ident.0, s.targets[0].0);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_some());
        let (slots, gone) = (yakogl::vivante::msaa_fbo::slots(), GONE.lock().unwrap().len());
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap()[gone..], [id], "the back end is told once");
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "the slot is gone by id");
        assert!(yakogl::vivante::msaa_fbo::kept(target).is_none(), "and by address");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots - 1);
    });
}

/// The renderbuffer's framebuffer is not the bound one when the name is
/// deleted: the GL core keeps the image while a framebuffer holds it (the
/// orphan rule, gl/framebuffer.rs `glDeleteRenderbuffers`), so the slot stays
/// and the framebuffer still draws and resolves at 4x; deleting the
/// framebuffer lets the image go, and the slot with it.
#[test]
fn an_orphaned_4x_renderbuffer_keeps_its_slot_until_its_framebuffer_goes() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4x storage");
        let s = clear_and_draw_left(RED8, RED);
        let id = s.ident.0;
        let slots = yakogl::vivante::msaa_fbo::slots();
        // SAFETY: names this test made; framebuffer 0 is the window.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_some(), "the framebuffer still holds the image");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots);

        /* the orphan still draws on in its kept samples and resolves */
        bind(fbo.fb);
        expect_layers([Layer::Paint(Box::new(|sx, _| (sx >= SIZE).then_some(BLUE8)))]);
        let s2 = draw_quad(0.0, 1.0, 0.5, BLUE);
        assert_eq!((s2.samples, s2.ident.0), (4, id));
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);

        // SAFETY: a framebuffer this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo.fb);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "the image went with its last holder");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), slots - 1);
    });
}

/// A renderbuffer name stored again at 4x and a new size: new storage, a new
/// generation; the first job loads the new storage (zeros), never the 16x16
/// samples, and the first resolve shows only the new draw.
#[test]
fn a_4x_renderbuffer_stored_again_at_a_new_size_loads_no_old_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4x storage");
        let old = clear_and_draw_left(RED8, RED);
        let (id, gen) = old.ident;
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_some_and(|k| k.2));
        const W: u32 = 32;
        restore(fbo.colour, 4, W, W);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "the old samples went with the old storage");
        with_platform(|p| p.extent = Some((W, W)));
        let d = ms_draws();
        /* no clear: the job starts from the new storage; blue over the left half */
        let s = draw_with(W, W, -1.0, 0.0, BLUE, |s| {
            let src = s.targets[0].0;
            vec![Layer::Broadcast { src }, Layer::Paint(Box::new(|sx, _| (sx < W).then_some(BLUE8)))]
        });
        assert_eq!((s.samples, s.size, s.ident.0), (4, (W, W), id));
        assert!(s.ident.1 > gen, "a new generation: {gen} then {}", s.ident.1);
        assert_eq!(ms_draws_since(d).len(), 2, "a reload of the new storage, then the draw");
        let (e, _dst) = resolve_sized(&fbo, W, W);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(8), BLUE8, "the new draw");
        assert_eq!(pixel(24), [0, 0, 0, 0], "the new storage's zeros, no old black or red");
    });
}

/// 4x, then 1x at the same size, then 4x again: the 1x phase draws single-
/// sampled with no slot, and the second 4x phase starts from the storage,
/// not from the first phase's samples.
#[test]
fn a_renderbuffer_stored_at_1x_then_4x_again_starts_from_its_storage() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4x storage");
        let first = clear_and_draw_left(RED8, RED);
        let id = first.ident.0;

        /* 1x: plain storage, drawn single-sampled, no 4x draw, no slot */
        restore(fbo.colour, 0, SIZE, SIZE);
        assert_eq!(rb_samples(fbo.colour), 0);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none());
        let d = ms_draws();
        let s = draw(BLUE);
        assert!(s.samples <= 1, "a 1x target draws single-sampled: {}", s.samples);
        /* the stand-in model does not paint single-sampled draws: only that
         * none went to a 4x scratch is checked */
        assert_eq!(ms_draws_since(d).len(), 0);
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "a 1x draw keeps no slot");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR, "a 1x to 1x blit");

        /* 4x again: the left half is drawn, the rest comes from the new storage */
        bind(fbo.fb);
        restore(fbo.colour, 4, SIZE, SIZE);
        assert_eq!(rb_samples(fbo.colour), 4);
        let d = ms_draws();
        let s = draw_with(SIZE, SIZE, -1.0, 0.0, RED, |s| {
            let src = s.targets[0].0;
            vec![Layer::Broadcast { src }, Layer::Paint(Box::new(|sx, _| (sx < SIZE).then_some(RED8)))]
        });
        assert_eq!(s.samples, 4);
        assert_eq!(s.ident.0, id);
        assert_eq!(ms_draws_since(d).len(), 2, "a reload, then the draw: nothing kept from the first 4x phase");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), [0, 0, 0, 0], "no black from the first 4x phase, no blue from the 1x one");
    });
}

/// Create, draw into and delete a 4x renderbuffer 64 times: the slot count is
/// back where it began after each round, so nothing grows without bound.
#[test]
fn creating_and_deleting_4x_renderbuffers_in_a_loop_keeps_the_slots_bounded() {
    on_gc7000(|| {
        let base = yakogl::vivante::msaa_fbo::slots();
        for round in 0..64 {
            let fbo = framebuffer(4, None).expect("4x storage");
            let s = clear_and_draw_left(RED8, RED);
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), base + 1, "round {round}");
            assert!(yakogl::vivante::msaa_fbo::kept_id(s.ident.0).is_some(), "round {round}");
            // SAFETY: names this test made.
            unsafe {
                glDeleteRenderbuffers(1, &fbo.colour);
                glDeleteFramebuffers(1, &fbo.fb);
            }
            assert_eq!(err(), GL_NO_ERROR);
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), base, "round {round}: the slot is freed");
        }
        let _ = ms_draws_since(0);
    });
}

/// One renderbuffer re-stored at 4x 64 times: each re-storage frees the last
/// slot, so at most one slot is ever held for it.
#[test]
fn re_storing_one_4x_renderbuffer_in_a_loop_holds_one_slot() {
    on_gc7000(|| {
        let base = yakogl::vivante::msaa_fbo::slots();
        let fbo = framebuffer(4, None).expect("4x storage");
        for round in 0..64 {
            restore(fbo.colour, 4, SIZE, SIZE);
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), base, "round {round}: re-stored, no slot yet");
            let _ = clear_and_draw_left(RED8, RED);
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), base + 1, "round {round}");
        }
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLACK8);
        let _ = ms_draws_since(0);
    });
}

/// Many live 4x renderbuffers, none deleted: the store evicts rather than
/// grows, so the slots never pass `MSAA_SLOTS`.
#[test]
fn many_live_4x_renderbuffers_stay_within_the_store() {
    on_gc7000(|| {
        let n = yakogl::msaa_store::MSAA_SLOTS * 3;
        let mut live = Vec::new();
        for round in 0..n {
            live.push(framebuffer(4, None).expect("4x storage"));
            let _ = clear_and_draw_left(RED8, RED);
            assert!(yakogl::vivante::msaa_fbo::slots() <= yakogl::msaa_store::MSAA_SLOTS, "round {round}");
        }
        /* an evicted one still resolves what was drawn: the RS wrote it at the job's end */
        let first = live.swap_remove(0);
        let (e, _dst) = resolve_blit(&first, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        let _ = ms_draws_since(0);
    });
}
