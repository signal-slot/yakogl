// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glClear and glClearBuffer on a 4x framebuffer object on the GC7000UL
//! (i.MX8MP), then the resolve, through the GL API into the Vivante back end,
//! on the host (item gc-msaa-clear-tests).
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x
//! renderbuffer's own storage (the supertiled image of its samples) takes
//! the next queued [`Layer`] (the samples the PE would write), and the GL
//! core's resolve blit has the RS average them 2x2 into a temporary it
//! copies from. A clear is a draw into the samples too, so each test queues
//! one layer per 4x draw it expects and the file pins the layers the back
//! end really asks for (a whole clear is one draw, and so is a partial one:
//! the samples it leaves alone are still in the storage). No job ends in a
//! resolve.
//!
//! Every test needs `msaa-fbo`; the crate `cfg` names it, so a build without
//! it compiles an empty file and no row counts it as running these tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_clear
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
/* the pixel helpers serve the `msaa-fbo` tests */
#![allow(dead_code, unused_imports)]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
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
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/* ---- gc-msaa-pad: 4x FBOs of sizes that are not multiples of 16 x 4 -------- */

/* ---- the cases ------------------------------------------------------------- */

/// Resolve `fbo` into a fresh 1x FBO, left bound for reading.
#[cfg(feature = "msaa-fbo")]
fn resolve_and_read(fbo: &Fbo) -> Fbo {
    let (e, dst) = resolve_blit(fbo, GL_COLOR_BUFFER_BIT);
    assert_eq!(e, GL_NO_ERROR);
    dst
}

/// glClear of a 4x RGBA8 FBO: one 4x draw into the renderbuffer's own
/// samples, no resolve where the job ends; the resolve blit is the one RS
/// downsample, and reads the clear colour in every pixel.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_whole_clear_resolves_to_the_clear_colour() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let own = samples_of(fbo.colour);
        let (m, d, r) = (kicked(), ms_draws(), resolves());
        expect_layers([all([0, 255, 0, 255])]);
        clear([0.0, 1.0, 0.0, 1.0]);
        assert_eq!(ms_draws_since(d), [own], "the clear is the job's one 4x draw, into the storage");
        assert!(!downsamples(&kicks_since(m)), "the job does not end in a resolve");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "no scratch");
        assert_eq!(err(), GL_NO_ERROR);
        let m = kicked();
        let _dst = resolve_and_read(&fbo);
        assert!(downsamples(&kicks_since(m)), "the blit is the RS downsample");
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "one resolve, the blit's: {made:x?}");
        assert_eq!(made[0].0, own, "of the storage");
        for x in [0, 7, 15] {
            assert_eq!(pixel(x), [0, 255, 0, 255], "pixel {x}");
        }
    });
}

/// A clear colour that is not a whole step: 0.5 stores as 128 (round to
/// nearest) in every sample, and the average of equal samples is itself.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_half_value_clear_resolves_to_itself() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all([128, 64, 255, 255])]);
        clear([128.0 / 255.0, 64.0 / 255.0, 1.0, 1.0]);
        assert_eq!(ms_draws_since(d).len(), 1);
        let _dst = resolve_and_read(&fbo);
        assert!(near(pixel(4), [128, 64, 255, 255]), "{:?}", pixel(4));
    });
}

/// A scissored clear after a whole clear: the second job draws on in the
/// samples the storage holds (no reload), the clear writes only the
/// scissor's samples, so pixels 0..8 take the clear colour and the rest keep
/// the first clear.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_scissored_clear_touches_only_its_rectangle() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        clear_scissored_left_half(&fbo, d);
    });
}

/// The body of the scissored clear.
#[cfg(feature = "msaa-fbo")]
fn clear_scissored_left_half(fbo: &Fbo, d: usize) {
    let own = samples_of(fbo.colour);
    /* the whole target is first painted blue, so that "untouched" has a
     * colour to keep */
    // SAFETY: plain GL calls.
    unsafe { glDisable(GL_SCISSOR_TEST) };
    expect_layers([all(BLUE8)]);
    clear(BLUE);
    assert_eq!(ms_draws_since(d), [own]);
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(0, 0, 8, SIZE as GLsizei);
    }
    let d = ms_draws();
    /* the second job starts from the samples in the storage: no reload,
     * one clear draw painting only the scissor's samples (sample columns
     * 0..16) */
    expect_layers([Layer::Paint(Box::new(|sx, _| (sx < 16).then_some(RED8)))]);
    clear(RED);
    assert_eq!(ms_draws_since(d), [own], "a scissored clear into the kept samples is one draw");
    /* the scissor also limits a blit's destination: off for the resolve */
    // SAFETY: a plain GL call.
    unsafe { glDisable(GL_SCISSOR_TEST) };
    let _dst = resolve_and_read(fbo);
    assert_eq!(pixel(3), RED8, "inside the scissor");
    assert_eq!(pixel(7), RED8, "the scissor's last pixel");
    assert_eq!(pixel(8), BLUE8, "outside the scissor: kept");
    assert_eq!(pixel(13), BLUE8, "outside the scissor: kept");
}

/// glClearBufferfv on attachment 0 is the same clear: one 4x draw into the
/// storage, the resolve blit shows the colour.
#[cfg(feature = "msaa-fbo")]
#[test]
fn clear_bufferfv_on_attachment_0_resolves_to_its_colour() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all([0, 0, 255, 255])]);
        let c = [0.0f32, 0.0, 1.0, 1.0];
        // SAFETY: four floats.
        unsafe { glClearBufferfv(GL_COLOR, 0, c.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(ms_draws_since(d), [samples_of(fbo.colour)], "one 4x draw, into the storage");
        let _dst = resolve_and_read(&fbo);
        for x in [0, 8, 15] {
            assert_eq!(pixel(x), BLUE8, "pixel {x}");
        }
    });
}

/// A clear followed by a half-FBO draw in the same job: the clear is one
/// draw, the quad of pixels 0..8 another, and the resolve is exact on
/// both sides (the edge is on a pixel boundary, so no pixel averages).
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_clear_then_a_half_draw_resolves_both_halves() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        let d = ms_draws();
        expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, _| (sx < 16).then_some(RED8)))]);
        clear(BLACK);
        /* NDC x of pixel edge 8 is 0 */
        let s = draw_left_of(0.0, 0.5, RED);
        let own = samples_of(fbo.colour);
        assert_in_place(&s, own, "the draw after the clear");
        assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw");
        let _dst = resolve_and_read(&fbo);
        assert_eq!(pixel(0), RED8);
        assert_eq!(pixel(7), RED8);
        assert_eq!(pixel(8), BLACK8);
        assert_eq!(pixel(15), BLACK8);
    });
}

/// A clear of a 4x FBO of 119x131 (not a multiple of 16x4: gc-msaa-pad):
/// the clear is one 4x draw into the renderbuffer's own samples, nothing is
/// resolved where the job ends, and the resolve blit has the RS average the
/// padded window into a temporary and reads the clear colour in every pixel
/// of the rectangle. The storage's padding holds garbage that reaches
/// nothing.
#[cfg(feature = "msaa-fbo")]
#[test]
fn a_clear_of_a_119x131_4x_fbo_resolves_to_the_clear_colour() {
    let (w, h) = (119u32, 131u32);
    on_gc7000(|| {
        with_platform(|p| {
            p.extent = Some((w, h));
            p.pad_garbage = Some(GARBAGE8);
        });
        let fbo = framebuffer_sized(4, w, h);
        let (own, l) = samples_of_sized(fbo.colour, (w, h));
        let (m, d, r) = (kicked(), ms_draws(), resolves());
        expect_layers([all([10, 200, 30, 255])]);
        // SAFETY: plain GL calls.
        unsafe {
            glViewport(0, 0, w as GLsizei, h as GLsizei);
            glClearColor(10.0 / 255.0, 200.0 / 255.0, 30.0 / 255.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(ms_draws_since(d), [own], "the clear is the job's one 4x draw");
        assert!(!downsamples(&kicks_since(m)), "the job does not end in a resolve");
        let dst = framebuffer_sized(0, w, h);
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: plain GL calls on names this test made; room for w x h RGBA8.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glBlitFramebuffer(
                0,
                0,
                w as GLint,
                h as GLint,
                0,
                0,
                w as GLint,
                h as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
            assert_eq!(err(), GL_NO_ERROR);
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "one resolve, the blit's: {made:x?}");
        let (src, tmp) = made[0];
        assert_eq!(src, own, "the RS reads the storage");
        assert!(!(own..own + u64::from(l.bytes)).contains(&tmp), "and writes a temporary, not the samples");
        assert!(tmp != rb_gpu(dst.colour) && !allocation_live(tmp), "nor the destination; and it is freed");
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                assert!(near(got, [10, 200, 30, 255]), "pixel ({x}, {y}): {got:?}");
            }
        }
    });
}
