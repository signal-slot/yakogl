// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glInvalidateFramebuffer / glInvalidateSubFramebuffer on a 4x framebuffer
//! object of the GC7000UL (i.MX8MP), through the GL API into the Vivante
//! back end, on the host (item gc-msaa-invalidate-tests).
//!
//! What the GL core does (src/gl/framebuffer.rs `multisample_contents_gone`):
//! a whole-attachment `glInvalidateFramebuffer` tells the back end that each
//! named multisample renderbuffer's contents are gone
//! (`YakoglBackend::attachment_gone`, keyed on the renderbuffer's id). For a
//! colour renderbuffer that is all: its samples are its own storage
//! (docs/notes/gc-tiled-storage.md), which stays allocated and untouched, so
//! there is no slot to free, nothing to resolve and nothing to load back, and
//! the next job is its own draws alone. `glInvalidateSubFramebuffer` keeps
//! everything (a sub-rectangle may), and the single-sample attachments keep
//! their contents.
//!
//! ES 3.0 4.5.1 leaves the named contents undefined, so where a pixel or a
//! sample lies outside everything drawn after an invalidate these tests pin
//! today's result (the samples survive) and say so; the drawn region is what
//! is asserted as the specification's.
//!
//! The harness (stand-in OSAL, GPU model, recorders) is that of
//! `tests/common/gc_msaa_model.rs`, see its header.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_invalidate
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
/* the pixel helpers serve the `msaa-fbo` tests */
#![cfg_attr(not(feature = "msaa-fbo"), allow(dead_code))]

use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::types::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- helpers of this file ---------------------------------------------------- */

/// glInvalidateFramebuffer of `atts` on `target`, and the GL error.
fn invalidate(target: GLenum, atts: &[GLenum]) -> GLenum {
    clear_errors();
    // SAFETY: `atts` is readable for its length.
    unsafe { glInvalidateFramebuffer(target, atts.len() as GLsizei, atts.as_ptr()) };
    err()
}

/// glInvalidateSubFramebuffer of `atts` over the rectangle `r` (x, y, w, h).
fn invalidate_sub(atts: &[GLenum], r: [GLint; 4]) -> GLenum {
    clear_errors();
    // SAFETY: `atts` is readable for its length.
    unsafe { glInvalidateSubFramebuffer(GL_FRAMEBUFFER, atts.len() as GLsizei, atts.as_ptr(), r[0], r[1], r[2], r[3]) };
    err()
}

/// The first job of every case: clear black, the left of pixel 8's middle in
/// red (pixel 8 holds two red samples), into the renderbuffer's own samples.
/// The back end's view of the draw.
fn first_job(fbo: &Fbo) -> Seen {
    let own = samples_of(fbo.colour);
    let d = ms_draws();
    expect_layers([all(BLACK8), left_half_edge(RED8)]);
    clear(BLACK);
    let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
    assert_in_place(&s, own, "the first job");
    assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw, no reload");
    s
}

/// The right of pixel 8's middle in blue, without a clear: the draw after an
/// invalidate. One 4x draw into the renderbuffer's samples at `own`, and no
/// other: nothing is loaded back, whatever was invalidated.
fn second_job(own: u64) {
    let d = ms_draws();
    expect_layers([right_half_edge(BLUE8)]);
    assert_in_place(&draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE), own, "the second job");
    assert_eq!(ms_draws_since(d), [own], "the draw alone: no reload draw");
}

/// The bytes of the samples of `fbo`'s colour renderbuffer, as they lie.
fn sample_bytes(fbo: &Fbo) -> Vec<u8> {
    let (own, l) = samples_of_sized(fbo.colour, (SIZE, SIZE));
    // SAFETY: a plain GL call.
    unsafe { yakogl::gl::state::glFinish() };
    with_platform(|p| bytes(p, own, l.bytes as usize).to_vec())
}

/// The sample store keeps no scratch: a renderbuffer's samples are its own.
fn no_slot() {
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch is kept for a renderbuffer");
}

const CA0: GLenum = GL_COLOR_ATTACHMENT0;

/* ---- colour ---------------------------------------------------------------- */

/// Draw, invalidate the colour attachment, draw only the right of the pixel
/// row, resolve. No GL error; the back end is told the samples are gone, and
/// nothing else happens: the storage stays, its bytes are as they were, no
/// resolve is made, and the next job is its one draw with no reload. The new
/// draw is exact where it covers: pixel 13 blue.
/// Pinned today (undefined content, ES 3.0 4.5.1): the samples the new draw
/// does not cover keep what they held, so the left stays red and the edge
/// pixel keeps its two red samples beside the two blue ones.
#[test]
fn colour_invalidate_then_a_partial_draw() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let (id, own) = (s.ident.0, s.targets[0].0);
        let (gone, r, before) = (GONE.lock().unwrap().len(), resolves(), sample_bytes(&fbo));

        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap()[gone..], [id], "the back end hears of the colour renderbuffer");
        assert!(allocation_live(own), "the storage stays");
        assert!(sample_bytes(&fbo) == before, "and its samples are untouched");
        assert_eq!(resolves_since(r), [], "an invalidate resolves nothing");
        no_slot();
        assert_eq!(geti(GL_SAMPLES), 4, "the attachment is still a 4x one");
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);

        second_job(own);
        assert_eq!(resolves_since(r), [], "nor does the job after it");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), BLUE8, "the drawn region is the new draw's");
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 128, 255]), "today: two red samples kept, two blue drawn: {edge:?}");
        assert_eq!(pixel(3), RED8, "today: outside the new draw the samples survive");
        assert_eq!(resolves_since(r).len(), 1, "the blit is the one resolve");
    });
}

/// Invalidate, then a job that begins with a whole clear: nothing of the old
/// samples is left anywhere (no stale red): the drawn region is the whole
/// target.
#[test]
fn colour_invalidate_then_clear_has_no_stale_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let own = s.targets[0].0;
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let d = ms_draws();
        expect_layers([all(BLACK8), right_half_edge(BLUE8)]);
        clear(BLACK);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).ident, s.ident, "the same attachment");
        assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw: no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLACK8, "no red of the invalidated samples");
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [0, 0, 128, 255]), "two blue samples over the clear: {edge:?}");
    });
}

/// The invalidate names a point the framebuffer does not use, or is the
/// second one in a row: no error, the storage is not freed (once or twice),
/// and the next job is its one draw.
#[test]
fn repeated_and_unattached_invalidates_are_harmless() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let own = s.targets[0].0;
        let before = sample_bytes(&fbo);
        /* a colour point without an attachment is legal; so is depth with none */
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_COLOR_ATTACHMENT0 + 1]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_DRAW_FRAMEBUFFER, &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0, CA0]), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[]), GL_NO_ERROR);
        assert!(allocation_live(own) && sample_bytes(&fbo) == before, "the colour samples are untouched");
        second_job(own);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), BLUE8);
    });
}

/// Resolve straight after the invalidate, with no draw in between: legal
/// (the contents are undefined, not an error), nothing crashes, and today the
/// blit averages the samples the storage still holds.
#[test]
fn resolve_straight_after_an_invalidate() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let r = resolves();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "the blit's resolve: {made:x?}");
        assert_eq!(made[0].0, s.targets[0].0, "of the renderbuffer's samples");
        assert_eq!(pixel(3), RED8, "today: the samples as they were drawn");
        assert_eq!(pixel(13), BLACK8);
        assert!(near(pixel(8), [128, 0, 0, 255]), "today: the edge's average: {:?}", pixel(8));
    });
}

/* ---- depth and stencil ------------------------------------------------------ */

/// A 4x framebuffer with colour and depth/stencil: invalidating only the
/// depth/stencil (as a depth point, a stencil point, the packed point, or
/// all three) is no error and does not touch the colour samples, so the next
/// job draws on and keeps the left of the row; the back end does not hear of
/// the colour renderbuffer.
#[test]
fn depth_stencil_invalidate_keeps_the_colour_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let before = sample_bytes(&fbo);
        for atts in [
            &[GL_DEPTH_ATTACHMENT][..],
            &[GL_STENCIL_ATTACHMENT],
            &[GL_DEPTH_STENCIL_ATTACHMENT],
            &[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT],
        ] {
            let gone = GONE.lock().unwrap().len();
            assert_eq!(invalidate(GL_FRAMEBUFFER, atts), GL_NO_ERROR, "{atts:#x?}");
            assert!(GONE.lock().unwrap()[gone..].iter().all(|&i| i != s.ident.0), "{atts:#x?}: not the colour's id");
            assert!(sample_bytes(&fbo) == before, "{atts:#x?}: the colour samples are untouched");
        }
        second_job(s.targets[0].0);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "the kept colour");
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 128, 255]), "two red samples kept, two blue drawn: {edge:?}");
    });
}

/// Colour and depth/stencil invalidated together: the back end hears of the
/// colour renderbuffer, the storage stays, and the next job's one draw is
/// exact where it covers.
#[test]
fn colour_and_depth_stencil_invalidated_together() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let own = s.targets[0].0;
        let gone = GONE.lock().unwrap().len();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0, GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        assert!(GONE.lock().unwrap()[gone..].contains(&s.ident.0), "the colour renderbuffer is among them");
        assert!(allocation_live(own), "the storage stays");
        no_slot();
        second_job(own);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), BLUE8);
        assert!(near(pixel(8), [128, 0, 128, 255]), "today: the red samples survive: {:?}", pixel(8));
    });
}

/// The depth/stencil attachment of a 4x framebuffer is still usable after
/// its invalidate: a clear of every buffer and a draw run, and the resolve
/// of the colour is exact.
#[test]
fn clear_of_all_buffers_after_a_depth_stencil_invalidate() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let _ = first_job(&fbo);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        let d = ms_draws();
        expect_layers([all(BLACK8), right_half_edge(BLUE8)]);
        clear(BLACK);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLACK8);
        assert_eq!(pixel(13), BLUE8);
    });
}

/* ---- glInvalidateSubFramebuffer --------------------------------------------- */

/// The sub-rectangle form keeps everything (a sub-rectangle may): no error,
/// the back end is not told, the samples are untouched, the next job draws
/// on. Rectangles inside, partly outside, empty and wholly outside the
/// framebuffer are all legal (ES 3.0 4.5.1).
#[test]
fn sub_invalidate_keeps_the_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let (gone, before) = (GONE.lock().unwrap().len(), sample_bytes(&fbo));
        let n = SIZE as GLint;
        for r in [[0, 0, n, n], [2, 2, 4, 4], [-4, -4, 8, 8], [n, n, 4, 4], [0, 0, 0, 0], [100, 100, 5, 5]] {
            assert_eq!(invalidate_sub(&[CA0, GL_DEPTH_STENCIL_ATTACHMENT], r), GL_NO_ERROR, "{r:?}");
        }
        assert_eq!(GONE.lock().unwrap().len(), gone, "no attachment_gone for a sub-rectangle");
        assert!(sample_bytes(&fbo) == before, "the samples are untouched");
        second_job(s.targets[0].0);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        assert!(near(pixel(8), [128, 0, 128, 255]));
    });
}

/// The sub form's errors on a 4x framebuffer: a negative size is
/// `GL_INVALID_VALUE`, a bad target `GL_INVALID_ENUM`, a bad attachment point
/// is the whole form's error; the samples survive each, and the back end is
/// told nothing.
#[test]
fn sub_invalidate_errors_leave_the_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let (gone, before) = (GONE.lock().unwrap().len(), sample_bytes(&fbo));
        assert_eq!(invalidate_sub(&[CA0], [0, 0, -1, 4]), GL_INVALID_VALUE);
        assert_eq!(invalidate_sub(&[CA0], [0, 0, 4, -1]), GL_INVALID_VALUE);
        clear_errors();
        // SAFETY: a readable attachment list.
        unsafe { glInvalidateSubFramebuffer(0x1234, 1, [CA0].as_ptr(), 0, 0, 4, 4) };
        assert_eq!(err(), GL_INVALID_ENUM);
        assert_eq!(invalidate_sub(&[GL_BACK], [0, 0, 4, 4]), GL_INVALID_ENUM);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[GL_BACK]), GL_INVALID_ENUM);
        assert_eq!(GONE.lock().unwrap().len(), gone, "an error tells the back end nothing");
        assert!(allocation_live(s.targets[0].0) && sample_bytes(&fbo) == before, "an error frees nothing");
    });
}

/* ---- invalidate and re-storage ----------------------------------------------- */

/// Invalidate, then specify the storage again at the same size (the stand-in
/// hands the address back): the renderbuffer's generation moves, nothing of
/// the old samples is left, and the next job draws into the new, zeroed
/// storage. No error anywhere, and still one allocation of samples. A
/// further invalidate of the new storage leaves it in place.
#[test]
fn invalidate_then_re_storage() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let s = first_job(&fbo);
        let (id, gen, old) = (s.ident.0, s.ident.1, s.targets[0].0);
        let (_, l) = samples_of_sized(fbo.colour, (SIZE, SIZE));
        let live = live_allocations_of(l.bytes as usize);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made; the same size and format again.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(live_allocations_of(l.bytes as usize), live, "the old samples freed, the new ones made");
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);

        let d = ms_draws();
        expect_layers([left_half_edge(BLUE8)]);
        let s2 = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        assert_eq!(s2.ident.0, id);
        assert!(s2.ident.1 > gen, "the generation moved");
        assert_in_place(&s2, samples_of(fbo.colour), "the new storage");
        assert_eq!(ms_draws_since(d), [old], "the draw alone, at the address the stand-in gave back");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8, "the drawn region, no red of the old samples");
        assert_eq!(pixel(13), [0, 0, 0, 0], "the new storage's zeros");

        /* invalidate the new storage: it stays, and nothing is kept elsewhere */
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        assert!(allocation_live(old), "the samples stay where they are");
        no_slot();
    });
}

/// Invalidate, then re-storage as a single-sample renderbuffer and back to 4x:
/// completeness stays, draws follow the new count, and the 4x again starts
/// from zeroed samples of its own.
#[test]
fn invalidate_then_re_storage_through_one_sample_and_back() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let _ = first_job(&fbo);
        let (_, l) = samples_of_sized(fbo.colour, (SIZE, SIZE));
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let live = live_allocations_of(l.bytes as usize);
        // SAFETY: a renderbuffer this test made.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(live_allocations_of(l.bytes as usize), live - 1, "the samples went with the 4x storage");
        assert_eq!(draw(RED).samples, 1, "a single-sample draw after the re-storage");
        no_slot();
        // SAFETY: a renderbuffer this test made.
        unsafe {
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR);
        let own = samples_of(fbo.colour);
        let d = ms_draws();
        expect_layers([left_half_edge(BLUE8)]);
        assert_in_place(&draw_left_of(HALF_EDGE_X, 0.5, BLUE), own, "4x again");
        assert_eq!(ms_draws_since(d), [own], "the draw alone");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8);
        assert_eq!(pixel(13), [0, 0, 0, 0], "zeroed samples: no red of the first storage");
    });
}

/* ---- single-sample attachments ------------------------------------------------ */

/// A 1x framebuffer's invalidate tells the back end nothing (a 1x
/// renderbuffer has no samples to drop) and the framebuffer stays usable.
#[test]
fn a_one_sample_invalidate_is_a_no_op() {
    on_gc7000(|| {
        let _fbo = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).unwrap();
        assert_eq!(draw(RED).samples, 1);
        let gone = GONE.lock().unwrap().len();
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0, GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap().len(), gone);
        assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(draw(BLUE).samples, 1, "still drawable (the model runs no 1x draw: no pixels to read)");
    });
}

/// Invalidating a 4x framebuffer names only its own renderbuffer to the back
/// end and leaves another live 4x framebuffer's samples alone.
#[test]
fn invalidate_touches_only_its_own_samples() {
    on_gc7000(|| {
        let a = framebuffer(4, None).expect("4 samples are legal storage");
        let sa = first_job(&a);
        let b = framebuffer(4, None).expect("4 samples are legal storage");
        let sb = first_job(&b);
        assert_ne!(sa.ident.0, sb.ident.0);
        assert_ne!(sa.targets[0].0, sb.targets[0].0, "each has samples of its own");
        let (gone, before) = (GONE.lock().unwrap().len(), sample_bytes(&a));
        assert_eq!(invalidate(GL_FRAMEBUFFER, &[CA0]), GL_NO_ERROR, "b is bound");
        assert_eq!(GONE.lock().unwrap()[gone..], [sb.ident.0], "b's renderbuffer alone");
        assert!(sample_bytes(&a) == before, "a keeps its samples");
        let (e, _dst) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert!(near(pixel(8), [128, 0, 0, 255]), "a's edge: {:?}", pixel(8));
    });
}
