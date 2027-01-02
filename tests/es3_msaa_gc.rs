// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x framebuffer objects on the GC7000UL (i.MX8MP), through the GL API into
//! the Vivante back end, on the host (items msaa-pin-gc-file, gc-msaa-fbo).
//!
//! docs/notes/es3-msaa-renderbuffers.md (a), (c3), docs/notes/gc-tiled-storage.md:
//! the back end's `max_samples` is 4 only in a `msaa-fbo` build
//! (src/vivante/backend.rs), and then a 4x colour renderbuffer's storage is
//! the image of its samples (src/vivante/ms_colour.rs; gl/framebuffer.rs
//! `rb_ms_colour_samples`): its draws render straight into it, it lives and
//! dies with the renderbuffer, and only a colour glBlitFramebuffer out of it
//! averages the samples, through the RS into a temporary. Nothing is resolved
//! where a job ends, and no scratch, slot or reload draw exists for a
//! renderbuffer (src/vivante/msaa_fbo.rs now serves 4x surfaces only).
//! Without the feature `max_samples` is 0: `GL_MAX_SAMPLES` is 1,
//! `glRenderbufferStorageMultisample` gives `GL_INVALID_OPERATION` for 2 or
//! more samples, one sample is plain storage and draws reach the back end
//! single-sampled. The window's 4x stays behind the `gc_debug_msaa` knob in
//! both builds.
//!
//! The real `yakogl_backend_vivante` runs on the stand-in OSAL and the GPU
//! model of `tests/common/gc_msaa_model.rs` (read its module doc). What the PE
//! rasterises is the test's to say (each queued [`Layer`] is the coverage the
//! GL draw has at 4x); what is checked is the wiring: that the PE draws into
//! the renderbuffer's own storage at the samples' pitch, that the RS reads
//! the same storage at the same pitch for a blit and writes neither storage,
//! which draws are recorded (no reload draw), and the pixels the GL core's
//! resolve blit then reads. How the hardware averages and which sample
//! pattern it uses is a board fact (note (f3)).
//!
//! Every test takes the lock: the online compiler's store is one static.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_msaa_gc
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]
/* not every helper of the shared modules is used here */
#![allow(dead_code)]

#[cfg(feature = "msaa-fbo")]
use core::ffi::c_void;
#[cfg(feature = "msaa-fbo")]
use yakogl::backend::*;
use yakogl::gl::consts::*;
#[cfg(feature = "msaa-fbo")]
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::*;
#[cfg(feature = "msaa-fbo")]
use yakogl::gl::state::*;
use yakogl::gl::types::*;
#[cfg(feature = "msaa-fbo")]
use yakogl::gl::vertex::*;
use yakogl::vivante::backend::yakogl_backend_vivante;
#[cfg(feature = "msaa-fbo")]
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::draw;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- feature off: the pins of the single-sampled FBOs ----------------------- */

/// Without `msaa-fbo` the table's `max_samples` stays 0 and `GL_MAX_SAMPLES`
/// is 1 (`src/gl/msaa.rs` `max_samples_query`), below ES 3.0's minimum of 4.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn max_samples_stays_zero_without_msaa_fbo() {
    assert_eq!(yakogl_backend_vivante.max_samples, 0);
    const { assert!(!yakogl::vivante::msaa_fbo::ON) };
    on_gc7000(|| assert_eq!(geti(GL_MAX_SAMPLES), 1));
}

/// `glGetInternalformativ`: one sample count, 1, for a renderable format; no
/// counts for an integer one (ES 3.0 4.4.2.1).
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn internalformat_counts_today() {
    on_gc7000(|| {
        for f in [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGB565, GL_R8, GL_RG8, GL_RGBA4, GL_RGB5_A1, GL_RGB8] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 1, "{f:#x}");
            assert_eq!(internalformat(f, GL_SAMPLES), 1, "{f:#x}");
        }
        for f in [GL_R8I, GL_RG16UI, GL_RGBA32I, GL_RGB10_A2UI] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 0, "{f:#x}");
        }
    });
}

/// 4 (and 2) samples: `GL_INVALID_OPERATION`, past `GL_MAX_SAMPLES`.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn four_samples_is_invalid_operation() {
    on_gc7000(|| {
        assert_eq!(storage(4, GL_RGBA8).0, GL_INVALID_OPERATION);
        assert_eq!(storage(2, GL_RGBA8).0, GL_INVALID_OPERATION);
        assert_eq!(storage(4, GL_DEPTH24_STENCIL8).0, GL_INVALID_OPERATION);
        assert_eq!(framebuffer(4, None).err(), Some(GL_INVALID_OPERATION));
    });
}

/// One sample is plain storage that reads back as 1; zero reads back as 0; the
/// framebuffer of the one-sample storage has "sample buffers" (completeness).
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn one_sample_is_plain_storage_and_reads_back() {
    on_gc7000(|| {
        let none = framebuffer(0, None).unwrap();
        assert_eq!(rb_samples(none.colour), 0);
        assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (0, 0));
        let one = framebuffer(1, None).unwrap();
        assert_eq!(rb_samples(one.colour), 1);
        assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (1, 1));
    });
}

/// A draw into a one-sample framebuffer reaches the back end with
/// `GlesDraw::samples` 1, one target of the renderbuffer's own size, and the
/// RS does not downsample in its kicks.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn a_draw_into_one_sample_reaches_the_back_end_single_sampled() {
    on_gc7000(|| {
        let _fbo = framebuffer(1, Some(GL_DEPTH24_STENCIL8)).unwrap();
        let m = kicked();
        let s = draw(RED);
        assert_eq!(s.samples, 1);
        assert_eq!(s.targets.len(), 1);
        assert_eq!(s.size, (SIZE, SIZE));
        assert!(!downsamples(&kicks_since(m)), "a single-sample draw makes no 4x resolve");
    });
}

/// A resolve blit from a one-sample framebuffer into a single-sample one is
/// the plain CPU copy and gives no error; a blit *into* a one-sample
/// framebuffer (it has sample buffers) is refused by the spec.
#[cfg(not(feature = "msaa-fbo"))]
#[test]
fn one_sample_blits_today() {
    on_gc7000(|| {
        let one = framebuffer(1, None).unwrap();
        let _ = draw(RED);
        let (e, _dst) = resolve_blit(&one, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let single = framebuffer(0, None).unwrap();
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, single.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, one.fb);
        }
        clear_errors();
        let n = SIZE as GLint;
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
        assert_eq!(err(), GL_INVALID_OPERATION);
    });
}

/* ---- both builds ------------------------------------------------------------- */

/// A negative count is `GL_INVALID_VALUE`, checked before the limit; an
/// integer format is refused at any count above 0, the spec's rule.
#[test]
fn negative_and_integer_counts_are_refused() {
    on_gc7000(|| {
        assert_eq!(storage(-1, GL_RGBA8).0, GL_INVALID_VALUE);
        assert_eq!(storage(1, GL_RGBA8UI).0, GL_INVALID_OPERATION);
        assert_eq!(storage(4, GL_RGBA32UI).0, GL_INVALID_OPERATION);
    });
}

/// The same for the zero-sample framebuffer: one sample, and no scratch kept.
#[test]
fn a_draw_into_zero_samples_reaches_the_back_end_single_sampled() {
    on_gc7000(|| {
        let _fbo = framebuffer(0, None).unwrap();
        assert_eq!(draw(RED).samples, 1);
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);
    });
}

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/// The table says 4 under `msaa-fbo` (note (a), (b)1).
#[cfg(feature = "msaa-fbo")]
#[test]
fn max_samples_is_four() {
    assert_eq!(yakogl_backend_vivante.max_samples, 4);
    on_gc7000(|| assert_eq!(geti(GL_MAX_SAMPLES), 4));
}

/// The count 4 for the multisample-renderable formats, none for integer ones.
#[cfg(feature = "msaa-fbo")]
#[test]
fn internalformat_counts_four() {
    on_gc7000(|| {
        for f in [GL_RGBA8, GL_SRGB8_ALPHA8, GL_RGB10_A2, GL_RGB565, GL_R8, GL_RG8] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 1, "{f:#x}");
            assert_eq!(internalformat(f, GL_SAMPLES), 4, "{f:#x}");
        }
        for f in [GL_R8I, GL_RGBA32UI] {
            assert_eq!(internalformat(f, GL_NUM_SAMPLE_COUNTS), 0, "{f:#x}");
        }
    });
}

/// A 4x RGBA8 framebuffer: storage is legal, reads back 4, the framebuffer is
/// complete, and the draw reaches the back end with `samples` 4. The
/// renderbuffer's storage is the image of its samples, and the draw renders
/// straight into it: the pixel engine is pointed at the storage at the
/// samples' pitch, there is no scratch, no slot in the sample store, no
/// reload draw (the storage was zeroed when it was made) and no resolve in
/// the draw's kick. The samples are averaged only by the blit, into a
/// temporary the resolve engine writes, at the pitch the pixel engine drew.
#[cfg(feature = "msaa-fbo")]
#[test]
fn rgba8_4x_fbo_draws_four_samples_and_resolves() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        assert_eq!(rb_samples(fbo.colour), 4);
        assert_eq!(geti(GL_SAMPLES), 4);
        let (own, l) = samples_of_sized(fbo.colour, (SIZE, SIZE));
        let (m, d, r) = (kicked(), ms_draws(), resolves());
        expect_layers([all(RED8)]);
        let s = draw(RED);
        assert_eq!((s.samples, s.targets.len(), s.size), (4, 1, (SIZE, SIZE)));
        assert_in_place(&s, own, "RGBA8");
        let w = kicks_since(m);
        assert!(!downsamples(&w), "a draw's kick averages nothing");
        assert_eq!(resolves_since(r), [], "nothing is resolved where the job ends");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch is kept for a renderbuffer");
        assert_eq!(ms_draws_since(d), [own], "one draw, into the storage: no reload");
        let pe: Vec<u64> = w.iter().filter(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| u64::from(*v)).collect();
        assert!(!pe.is_empty() && pe.iter().all(|a| *a == own), "the PE is pointed at the storage: {pe:x?}");
        let pe_stride = w.iter().rev().find(|(r, _)| *r == GC_PE_COLOR_STRIDE).unwrap().1;
        assert_eq!(pe_stride, l.pitch, "a padded row of samples");
        assert_eq!(pe_stride, yakogl::msaa_hw::gc::scratch_pitch(SIZE, 4));

        /* the blit is the resolve */
        let (m, live) = (kicked(), live_allocations());
        let (e, dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "one resolve, the blit's: {made:x?}");
        let (src, to) = made[0];
        assert_eq!(src, own, "the RS reads the storage");
        /* the whole image is the engine's window: no temporary */
        assert_eq!(to, rb_gpu(dst.colour), "straight into the destination's storage");
        assert_eq!(live_allocations(), live + 2, "only the destination's two renderbuffers are new");
        let w = kicks_since(m);
        let src_stride = w.iter().rev().find(|(r, _)| *r == GC_RS_SOURCE_STRIDE).unwrap().1;
        assert_eq!((src_stride & !(0x8000_0000 | 0x0800_0000)) >> 2, pe_stride, "the RS reads the PE's pitch");
        assert_eq!(pixel(0), RED8);
        assert_eq!(pixel(15), RED8);
    });
}

/// A 4x RGBA8 FBO cleared and drawn with a half-covered edge, resolved by a
/// blit into a 1x FBO: the pixel the edge crosses averages its four samples
/// (two red, two black), the interior is exact. The clear and the draw are
/// the job's two 4x draws.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_half_covered_edge_resolves_to_the_average() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(s.samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2, "the clear and the draw, no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "interior, exact");
        assert_eq!(pixel(13), BLACK8, "outside, exact");
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 0, 255]), "two of four samples red: {edge:?}");
    });
}

/// A second job drawing into the same 4x FBO without a clear draws on in the
/// samples the first one left in the storage: the same address, no reload
/// draw, and pixel 8 ends with two red samples from job 1 and two blue ones
/// from job 2. A blit between the two jobs averages a copy and leaves the
/// samples as they are.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_second_job_draws_on_in_the_kept_samples() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let own = samples_of(fbo.colour);
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_in_place(&draw_left_of(HALF_EDGE_X, 0.5, RED), own, "job 1");
        assert_eq!(ms_draws_since(d), [own, own]);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert!(near(pixel(8), [128, 0, 0, 255]), "the edge after job 1: {:?}", pixel(8));

        /* job 2: the other half, no clear */
        bind(fbo.fb);
        let d = ms_draws();
        expect_layers([right_half_edge(BLUE8)]);
        assert_in_place(&draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE), own, "job 2");
        assert_eq!(ms_draws_since(d), [own], "one draw, into the same samples: no reload");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 128, 255]), "two red samples kept, two blue drawn: {edge:?}");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);
    });
}

/// More live 4x targets than the sample store had slots
/// (`msaa_store::MSAA_SLOTS`): none is evicted, because each holds its
/// samples in its own storage. The first target's next job draws on in its
/// samples with no reload draw, so pixel 8 keeps its two red samples beside
/// the two blue ones (a reload from a resolved image left a quarter red).
#[cfg(feature = "msaa-fbo")]
#[test]
fn more_targets_than_the_store_had_slots_all_keep_their_samples() {
    on_gc7000(|| {
        let a = framebuffer(4, None).expect("4 samples are legal storage");
        let (own, l) = samples_of_sized(a.colour, (SIZE, SIZE));
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_in_place(&draw_left_of(HALF_EDGE_X, 0.5, RED), own, "A");
        let live = live_allocations_of(l.bytes as usize);
        let mut others = vec![own];
        for _ in 0..yakogl::msaa_store::MSAA_SLOTS {
            let other = framebuffer(4, None).unwrap();
            expect_layers([all(BLACK8), all(BLACK8)]);
            clear(BLACK);
            let at = samples_of(other.colour);
            assert_in_place(&draw(BLACK), at, "another target");
            let _ = ms_draws_since(0);
            assert!(!others.contains(&at), "each target has storage of its own");
            others.push(at);
        }
        let now = live_allocations_of(l.bytes as usize);
        assert_eq!(now, live + yakogl::msaa_store::MSAA_SLOTS, "one allocation of samples a target");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "and no scratch");
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, a.fb) };
        let d = ms_draws();
        expect_layers([right_half_edge(BLUE8)]);
        assert_in_place(&draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE), own, "A again");
        assert_eq!(ms_draws_since(d), [own], "the draw alone: nothing to reload");
        let (e, _dst) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8);
        assert_eq!(pixel(13), BLUE8);
        let edge = pixel(8);
        assert!(near(edge, [128, 0, 128, 255]), "two red samples kept, two blue drawn: {edge:?}");
    });
}

/// After the storage is specified again at the same size (the stand-in hands
/// back the same address), no sample of the old storage comes back: the new
/// storage is zeroed when it is made, so a draw without a clear shows only
/// what was drawn since, and so does one after a clear. A deleted and re-made
/// renderbuffer at the same address is the same.
#[cfg(feature = "msaa-fbo")]
#[test]
fn no_stale_samples_after_a_same_size_respecification() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        expect_layers([all(BLACK8), all(RED8)]);
        clear(BLACK);
        let old = draw(RED).targets[0].0;
        assert_eq!(old, samples_of(fbo.colour));
        let (gone, live) = (GONE.lock().unwrap().len(), live_allocations());
        // SAFETY: a renderbuffer this test made; the same size and format again.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(GONE.lock().unwrap().len(), gone + 1, "the back end is told the colour samples are gone");
        assert_eq!(live_allocations(), live, "the old storage is freed, the new one made");

        /* no clear: the job starts from the new storage's zeros, not the old samples */
        let d = ms_draws();
        expect_layers([left_half_edge(BLUE8)]);
        let s = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        assert_eq!(s.targets[0].0, old, "the stand-in gave the storage its old address back");
        assert_eq!(ms_draws_since(d), [old], "the draw alone");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8, "no red from the old storage");
        assert_eq!(pixel(13), [0, 0, 0, 0], "the new storage's zeros");
        let edge = pixel(8);
        assert!(near(edge, [0, 0, 128, 128]), "no red in the edge pixel: {edge:?}");

        /* with a clear */
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
        expect_layers([all(BLACK8), left_half_edge(BLUE8)]);
        clear(BLACK);
        let _ = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), BLUE8);
        assert!(near(pixel(8), [0, 0, 128, 255]));

        /* deleted and made again: the same address, no samples */
        let live = live_allocations();
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert_eq!(live_allocations(), live - 1, "deleted: the samples went with the storage");
        assert!(!allocation_live(old));
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
        let d = ms_draws();
        expect_layers([left_half_edge(RED8)]);
        let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(s.targets[0].0, old, "the new renderbuffer at the old address");
        assert_eq!(ms_draws_since(d), [old], "the draw alone, into zeroed samples");
        let fbo2 = Fbo { fb: fbo.fb, colour: rb, depth: None };
        let (e, _dst) = resolve_blit(&fbo2, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), [0, 0, 0, 0], "no blue from the deleted renderbuffer");
    });
}

/// The samples follow the renderbuffer's storage, which the draw names by
/// `(target_id, target_gen)` and its address: respecifying the renderbuffer
/// bumps the generation and replaces the storage, deleting it frees the
/// storage, and a new renderbuffer at the same address shows nothing stale.
/// The sample store keeps no slot at any point.
#[cfg(feature = "msaa-fbo")]
#[test]
fn the_samples_follow_the_attachment_identity() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        expect_layers([all(BLACK8), all(RED8)]);
        clear(BLACK);
        let s = draw(RED);
        let (id, gen) = s.ident;
        assert_ne!(id, 0, "a renderbuffer has an identity");
        assert_in_place(&s, samples_of(fbo.colour), "the first storage");
        assert!(yakogl::vivante::msaa_fbo::kept_id(id).is_none(), "no slot is keyed on the id");
        let live = live_allocations();

        /* respecified: the generation moves, the samples are dropped */
        // SAFETY: a renderbuffer this test made.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, fbo.colour);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, SIZE as GLsizei, SIZE as GLsizei);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(live_allocations(), live, "one storage freed, one made");
        expect_layers([left_half_edge(BLUE8)]);
        let s2 = draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        assert_eq!(s2.ident.0, id, "the same renderbuffer");
        assert!(s2.ident.1 > gen, "the generation moved: {} then {}", gen, s2.ident.1);
        assert_in_place(&s2, samples_of(fbo.colour), "the second storage");
        let (e, _dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), [0, 0, 0, 0], "no red from the storage before");

        /* deleted: the storage is freed */
        let live = live_allocations();
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
            glDeleteRenderbuffers(1, &fbo.colour);
        }
        assert_eq!(live_allocations(), live - 1, "deleted: the storage is freed");

        /* a new renderbuffer, perhaps at the same address: another id, no stale samples */
        let (e, rb) = storage(4, GL_RGBA8);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(live_allocations(), live);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb) };
        let d = ms_draws();
        expect_layers([left_half_edge(RED8)]);
        let s3 = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_ne!(s3.ident.0, id, "a new renderbuffer is a new identity");
        assert_eq!(ms_draws_since(d), [samples_of(rb)], "the draw alone, into its own zeroed samples");
        let fbo2 = Fbo { fb: fbo.fb, colour: rb, depth: None };
        let (e, _dst) = resolve_blit(&fbo2, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(13), [0, 0, 0, 0], "no blue from the deleted renderbuffer");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);
    });
}

/// sRGB: the RS averages the encoded bytes as A8R8G8B8 (note (f3), (f5):
/// pinned here; whether that is inside dEQP's tolerance is a board fact),
/// so an SRGB8_ALPHA8 4x FBO resolves through the same words as RGBA8.
/// A 4x RGB10_A2 renderbuffer is stored as RGBA8888 (gl/framebuffer.rs
/// `rgb10a2_renderbuffer_surface`), since the RS has no row for the packed
/// 10/10/10/2 word, and resolves through those words too. Both hold their
/// samples in their own storage, and the words are the blit's. A 4x float
/// FBO (RGBA16F) draws single-sampled: no downsample in its kick or its
/// blit's.
#[cfg(feature = "msaa-fbo")]
#[test]
fn srgb_and_rgb10_a2_resolve_as_a8r8g8b8_and_float_draws_single_sampled() {
    on_gc7000(|| {
        let a8r8g8b8 = yakogl::msaa_hw::gc::rs_config_resolve(yakogl::msaa_hw::gc::RS_FORMAT_A8R8G8B8);
        for (f, surf) in [(GL_SRGB8_ALPHA8, GLES_SURF_SRGB8_A8), (GL_RGB10_A2, GLES_SURF_RGBA8888)] {
            let fbo = framebuffer_of(4, f, None).expect("4x storage");
            let m = kicked();
            expect_layers([all(BLACK8), all(RED8)]);
            clear(BLACK);
            let s = draw(RED);
            assert_eq!(s.targets[0].1, surf, "{f:#x}");
            assert_in_place(&s, samples_of(fbo.colour), "the format");
            assert!(!downsamples(&kicks_since(m)), "{f:#x}: the draws' kicks average nothing");
            let m = kicked();
            let (mut dst_fb, mut dst_rb) = (0, 0);
            // SAFETY: plain GL calls on names this test makes: a 1x destination of the same format.
            unsafe {
                glGenFramebuffers(1, &mut dst_fb);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst_fb);
                glGenRenderbuffers(1, &mut dst_rb);
                glBindRenderbuffer(GL_RENDERBUFFER, dst_rb);
                glRenderbufferStorage(GL_RENDERBUFFER, f, SIZE as GLsizei, SIZE as GLsizei);
                glFramebufferRenderbuffer(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, dst_rb);
                glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
                let n = SIZE as GLint;
                glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            }
            assert_eq!(err(), GL_NO_ERROR, "{f:#x}: the resolve blit");
            let w = kicks_since(m);
            let both = GC_RS_DOWNSAMPLE_X | GC_RS_DOWNSAMPLE_Y;
            let cfg: Vec<u32> = w.iter().filter(|(r, v)| *r == GC_RS_CONFIG && v & both == both).map(|w| w.1).collect();
            /* sRGB to itself is written straight into the TILED destination;
             * RGB10_A2, stored as RGBA8888, goes through the temporary and
             * the CPU's rounding to its bits */
            let tiled = if f == GL_SRGB8_ALPHA8 { GC_RS_DEST_TILED } else { 0 };
            assert_eq!(cfg, [a8r8g8b8 | tiled], "{f:#x}: one averaging resolve, as A8R8G8B8");
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);
        }

        {
            let (f, surf) = (GL_RGBA16F, GLES_SURF_RGBA16F);
            let _fbo = framebuffer_of(4, f, None).expect("4x storage");
            let m = kicked();
            let s = draw(BLUE);
            assert_eq!((s.samples, s.targets[0].1), (4, surf), "{f:#x}: the GL core promised 4 samples");
            assert!(!downsamples(&kicks_since(m)), "{f:#x}: drawn single-sampled, nothing to resolve");
            assert!(yakogl::vivante::msaa_fbo::kept(s.targets[0].0).is_none(), "{f:#x}");
        }
    });
}

/// A resolve blit that is scaled, or whose regions differ, is
/// `GL_INVALID_OPERATION` (ES 3.0 4.3.3).
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_scaled_or_shifted_resolve_is_invalid_operation() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let dst = framebuffer(0, None).unwrap();
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        for (s, d) in [([0, 0, 16, 16], [0, 0, 8, 8]), ([0, 0, 8, 8], [4, 4, 12, 12]), ([0, 0, 16, 16], [0, 0, 16, 15])]
        {
            clear_errors();
            // SAFETY: a plain GL call.
            unsafe {
                glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], GL_COLOR_BUFFER_BIT, GL_NEAREST)
            };
            assert_eq!(err(), GL_INVALID_OPERATION, "{s:?} -> {d:?}");
        }
    });
}

/// Depth and stencil of a 4x framebuffer resolve to one sample a pixel
/// (note (b)8: which sample is the implementation's, ES 3.0 4.3.3). The blit
/// is legal and the resolved framebuffer stays complete and drawable.
///
/// The GPU model runs neither the depth test nor a 1x draw, so the colour
/// checks are the colour resolve's, and the depth and stencil are checked in
/// the renderbuffers' storage: the 4x renderbuffer is one owned SUPER_TILED
/// D24S8 resource that holds its samples (twice the width and height,
/// gl/framebuffer.rs `ms_depth_scale`; every draw names that storage as its
/// depth surface), its
/// words are seeded with a different value in each sample, and the
/// destination's words hold each pixel's sample 0 (the top-left word of its
/// 2x2 block, gl/framebuffer.rs `owned_read`). The 1x
/// destination is one owned SUPER_TILED D24S8 resource too (`vivante::owned`):
/// the GL core writes the planes through the texel hooks into its storage,
/// which the test untiles ([`owned_words`]).
#[cfg(feature = "msaa-fbo")]
#[test]
fn depth_resolve_keeps_one_sample() {
    on_gc7000(|| {
        let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
        assert_eq!(rb_samples(fbo.depth.unwrap()), 4);
        let mark = kicked();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
            /* the draw writes stencil too, so both planes are live */
            glEnable(GL_STENCIL_TEST);
            glStencilFunc(GL_ALWAYS, 0x40, 0xff);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        }
        let s = draw_left_of(HALF_EDGE_X, 0.0, RED);
        assert_eq!(s.samples, 4);
        /* the level's words: sample (i, j) of pixel (x, y) is texel row
         * 2y + j, column 2x + i, at its super-tiled place */
        let word = |r: usize, c: usize| ((r * 131 + c * 7 + 1) as u32) << 8 | ((r & 1) << 1 | (c & 1)) as u32 | 0x40;
        let (l, st) = owned_storage_at(fbo.depth.unwrap(), 2);
        assert!(l.is_super_tiled(), "a 4x depth image is super-tiled");
        let g = 2 * SIZE as usize;
        let src: Vec<u8> = (0..g * g).flat_map(|k| word(k / g, k % g).to_le_bytes()).collect();
        yakogl::vivante::owned::write_rect(&l, st, 0, 0, 0, 0, g as u32, g as u32, &src, g * 4);
        let (e, dst) = resolve_blit(&fbo, GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        assert_eq!(pixel(3), RED8, "the colour interior");
        /* the destination's planes: sample 0 of each pixel */
        let n = SIZE as usize;
        let got = owned_words(dst.depth.unwrap());
        for y in 0..n {
            for x in 0..n {
                let (w, g) = (word(2 * y, 2 * x), got[y * n + x]);
                /* the depth went through a float: within one step of 24 bits */
                assert!((g >> 8).abs_diff(w >> 8) <= 1, "depth at ({x}, {y}): {:#x} for {:#x}", g >> 8, w >> 8);
                assert_eq!(g & 0xff, w & 0xff, "stencil at ({x}, {y}): sample 0's");
            }
        }
        /* and the resolved framebuffer is drawable at one sample */
        // SAFETY: plain GL calls on a name this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, dst.fb) };
        assert_eq!(draw_left_of(1.0, 0.0, BLUE).samples, 1);
        /* the samples were drawn in the 4x renderbuffer's own storage and
         * the 1x draw in the destination's: no other depth surface */
        let storages = [rb_gpu(fbo.depth.unwrap()), rb_gpu(dst.depth.unwrap())];
        assert_depth_drawn_in(&kicks_since(mark), &storages, "the 4x draw and the 1x draw");
        // SAFETY: plain GL calls.
        unsafe {
            glDisable(GL_DEPTH_TEST);
            glDisable(GL_STENCIL_TEST);
        }
    });
}

/* ---- gc-msaa-pad: 4x FBOs of sizes that are not multiples of 16 x 4 -------- */

/// The resolved pixel `(x, y)` of [`pad_pattern`], as GL R,G,B,A: blue in
/// the last column and the last row (the RS window's padding begins right
/// after them), red left of pixel 10, pixel 10 half red, black elsewhere.
#[cfg(feature = "msaa-fbo")]
fn pad_expected(w: u32, h: u32, x: u32, y: u32) -> [u8; 4] {
    if x == w - 1 || y == h - 1 {
        BLUE8
    } else if x < 10 {
        RED8
    } else if x == 10 {
        [128, 0, 0, 255]
    } else {
        BLACK8
    }
}

/// The samples the PE writes for [`pad_expected`] over a black clear: pixel
/// 10's left two samples (sample column 20) red, its right two untouched.
#[cfg(feature = "msaa-fbo")]
fn pad_pattern(w: u32, h: u32) -> Layer {
    Layer::Paint(Box::new(
        move |sx, sy| {
            if sx / 2 == w - 1 || sy / 2 == h - 1 {
                Some(BLUE8)
            } else {
                (sx <= 20).then_some(RED8)
            }
        },
    ))
}

/// A 4x RGBA8 FBO of `w` x `h`, a size the RS cannot take as its window
/// (gc-msaa-pad): its draws keep 4 samples in the renderbuffer's own storage
/// (no single-sample fallback, no scratch), whose padding holds whatever the
/// pixel engine leaves there (garbage here). Nothing is resolved where the
/// job ends. The resolve blit into a 1x FBO of the same size averages the
/// padded rectangle (`ms_colour::window`, `rs_resolve_extent`) straight into
/// the destination's storage (`ms_colour::direct_window`: the whole image);
/// the destination then holds exactly the resolved `w` x `h`, the padding
/// reaches none of its pixels, and the samples are as they were.
#[cfg(feature = "msaa-fbo")]
fn a_padded_4x_fbo_resolves_exactly_its_rectangle(w: u32, h: u32) {
    use yakogl::msaa_hw::gc::{rs_resolvable, rs_resolve_extent, rs_window_resolve};
    assert!(!rs_resolvable(w, h), "{w}x{h} is a padded size");
    on_gc7000(|| {
        with_platform(|p| {
            p.extent = Some((w, h));
            p.pad_garbage = Some(GARBAGE8);
        });
        let fbo = framebuffer_sized(4, w, h);
        let (own, l) = samples_of_sized(fbo.colour, (w, h));
        let (m, d, r) = (kicked(), ms_draws(), resolves());
        colour_program(RED);
        SEEN.lock().unwrap().clear();
        let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
        expect_layers([all(BLACK8), pad_pattern(w, h)]);
        // SAFETY: plain GL calls; `quad` outlives the finish.
        unsafe {
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            glFinish();
        }
        assert_eq!(err(), GL_NO_ERROR);
        let seen = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned();
        let s = seen.expect("the draw reached the back end");
        assert_eq!((s.samples, s.targets.len(), s.size), (4, 1, (w, h)));
        assert_in_place(&s, own, "the padded size");

        /* kept at 4x: the clear and the draw into the storage, nothing resolved */
        assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw at 4x, no single-sample fallback");
        assert!(!downsamples(&kicks_since(m)), "the job does not end in a resolve");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0);
        let samples_before = with_platform(|p| bytes(p, own, l.bytes as usize).to_vec());

        /* the GL resolve blit: the padded window, straight into the
         * destination, whose padding takes what the window holds past the
         * image's edges */
        let m = kicked();
        let dst = framebuffer_sized(0, w, h);
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            let (wi, hi) = (w as GLint, h as GLint);
            glBlitFramebuffer(0, 0, wi, hi, 0, 0, wi, hi, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let kicked_words = kicks_since(m);
        assert!(downsamples(&kicked_words), "the blit is the RS downsample");
        let last = |reg: u32| kicked_words.iter().rev().find(|(r, _)| *r == reg).map(|w| w.1);
        let (ew, eh) = rs_resolve_extent(w, h);
        assert_eq!(last(GC_RS_WINDOW_SIZE), Some(rs_window_resolve(ew, eh)), "{ew}x{eh} pixels, in samples");
        assert_eq!(last(GC_RS_DEST_STRIDE), Some((ew * 4) << 2), "the destination's TILED rows, times four");
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "one resolve: {made:x?}");
        let (src, to) = made[0];
        assert_eq!(src, own, "the RS reads the storage");
        assert_eq!(to, rb_gpu(dst.colour), "the RS writes the destination's storage, never the samples");
        with_platform(|p| {
            assert!(bytes(p, own, l.bytes as usize) == &samples_before[..], "{w}x{h}: the blit left the samples alone")
        });

        /* the destination: exactly the resolved rectangle */
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: room for w x h RGBA8 pixels.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                let want = pad_expected(w, h, x, y);
                assert!(near(got, want), "{w}x{h} pixel ({x}, {y}): {got:?}, want {want:?}");
            }
        }
    });
}

/// dEQP fbo.msaa's size (gc-msaa-pad): neither axis aligned.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_119x131_4x_fbo_is_kept_and_resolves_exactly_its_rectangle() {
    a_padded_4x_fbo_resolves_exactly_its_rectangle(119, 131);
}

/// dEQP renderbuffer_resize's size: the height aligned, the width not.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_40x40_4x_fbo_is_kept_and_resolves_exactly_its_rectangle() {
    a_padded_4x_fbo_resolves_exactly_its_rectangle(40, 40);
}
