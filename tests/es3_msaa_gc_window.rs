// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits between a 4x framebuffer object and the default framebuffer
//! on the GC7000UL (i.MX8MP), through the GL API into the Vivante back end,
//! on the host (item gc-msaa-window-tests; docs/notes/es3-msaa-renderbuffers.md,
//! GC7000UL section; ES 3.0.6 section 4.3.3 "BlitFramebuffer"). Colour only.
//!
//! The harness (the stand-in OSAL, its GPU model and the recorders) is that
//! of tests/common/gc_msaa_model.rs; see its header. The host
//! context's window is 64x64 and single-sample: the window here is a plain
//! target for the resolve, drawn nowhere else. The 4x renderbuffer holds its
//! samples in its own storage; the blit averages them into a temporary and
//! copies the rectangle into the window's rows. The 1x reference is
//! analytic (the stand-in executes no 1x draw): a pixel the quad
//! covers is its colour, one it misses is the clear colour, and a half-covered
//! pixel of a 4x resolve is the average of its samples, within the edge
//! tolerance `near`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_window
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
use yakogl::gl::framebuffer::*;
use yakogl::gl::types::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/* ---- the window ---------------------------------------------------------------- */

/// RGBA8 of the window's pixels `[0, SIZE)` x `[0, SIZE)`, row by row.
fn window_block() -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    // SAFETY: plain GL calls; four writable bytes per read.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, 0) };
    for y in 0..SIZE as i32 {
        for x in 0..SIZE as i32 {
            let mut p = [0xeeu8; 4];
            // SAFETY: four writable bytes.
            unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
            out.push(p);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "reading the window");
    out
}

fn at(block: &[[u8; 4]], x: usize, y: usize) -> [u8; 4] {
    block[y * SIZE as usize + x]
}

/// `glBlitFramebuffer` from `read` to the window (`dst` = x0, y0, x1, y1) of
/// the colour buffer; the GL error.
fn blit_to_window(read: GLuint, src: [GLint; 4], dst: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe {
        glBlitFramebuffer(
            src[0],
            src[1],
            src[2],
            src[3],
            dst[0],
            dst[1],
            dst[2],
            dst[3],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
        )
    };
    err()
}

const FULL: [GLint; 4] = [0, 0, SIZE as GLint, SIZE as GLint];

/// A 4x FBO drawn whole red, in its renderbuffer's own samples (one draw: a
/// renderbuffer has no reload), and left bound.
fn drawn_red_4x() -> Fbo {
    let fbo = framebuffer(4, None).expect("4 samples are legal storage");
    let (own, d) = (samples_of(fbo.colour), ms_draws());
    expect_layers([all(RED8)]);
    assert_in_place(&draw(RED), own, "the red draw");
    assert_eq!(ms_draws_since(d), [own], "one draw, into the storage");
    fbo
}

/* ---- (a) a 4x FBO resolves into the window --------------------------------------- */

/// A 4x FBO drawn whole red, blitted to framebuffer 0 with the same
/// rectangle: every window pixel of the rectangle is the 1x reference (red),
/// and the window beyond the rectangle is untouched. The blit is the one
/// resolve: the RS averages the renderbuffer's samples into a temporary,
/// never into the window's rows, and the CPU copies the rectangle.
#[test]
fn a_4x_draw_resolves_into_the_window() {
    on_gc7000(|| {
        let before = {
            let b = window_block();
            // SAFETY: a plain GL call.
            unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, 0) };
            let mut p = [0xeeu8; 4];
            // SAFETY: four writable bytes.
            unsafe { glReadPixels(SIZE as GLint, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
            (b, p)
        };
        assert!(!before.0.iter().all(|p| near(*p, RED8)), "the window does not start red");
        let fbo = drawn_red_4x();
        let r = resolves();
        assert_eq!(r, 0, "the draw's kick resolved nothing");
        assert_eq!(blit_to_window(fbo.fb, FULL, FULL), GL_NO_ERROR);
        let made = resolves_since(r);
        assert_eq!(made.len(), 1, "the blit's resolve: {made:x?}");
        assert_eq!(made[0].0, samples_of(fbo.colour), "the RS reads the renderbuffer's samples");
        assert!(!allocation_live(made[0].1), "into a temporary, freed");
        assert!(window_block().iter().all(|p| near(*p, RED8)), "the window holds the red draw");
        // SAFETY: four writable bytes.
        let mut p = [0xeeu8; 4];
        unsafe { glReadPixels(SIZE as GLint, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
        assert_eq!(p, before.1, "a pixel outside the rectangle is untouched");
    });
}

/// A half-covered edge: the 4x FBO is cleared black and drawn red left of
/// pixel 8.5; its resolve into the window is red inside, black outside and
/// the average (two of four samples) at the edge pixel.
#[test]
fn a_half_covered_edge_resolves_into_the_window() {
    on_gc7000(|| {
        let fbo = framebuffer(4, None).expect("4 samples are legal storage");
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let s = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(s.samples, 4);
        assert_eq!(blit_to_window(fbo.fb, FULL, FULL), GL_NO_ERROR);
        let w = window_block();
        for y in [0, 8, 15] {
            assert!(near(at(&w, 3, y), RED8), "interior {:?}", at(&w, 3, y));
            assert!(near(at(&w, 13, y), BLACK8), "outside {:?}", at(&w, 13, y));
            assert!(near(at(&w, 8, y), [128, 0, 0, 255]), "edge {:?}", at(&w, 8, y));
        }
    });
}

/// A sub-rectangle with the same source and destination corners resolves
/// only those pixels: the rest of the window keeps what it had.
#[test]
fn a_matching_sub_rectangle_resolves_only_itself() {
    on_gc7000(|| {
        let fbo = drawn_red_4x();
        let before = window_block();
        assert_eq!(blit_to_window(fbo.fb, [4, 4, 12, 12], [4, 4, 12, 12]), GL_NO_ERROR);
        let w = window_block();
        for y in 0..SIZE as usize {
            for x in 0..SIZE as usize {
                if (4..12).contains(&x) && (4..12).contains(&y) {
                    assert!(near(at(&w, x, y), RED8), "inside ({x},{y}) {:?}", at(&w, x, y));
                } else {
                    assert_eq!(at(&w, x, y), at(&before, x, y), "outside ({x},{y}) changed");
                }
            }
        }
    });
}

/* ---- (b) the ES 3.0 errors of a resolve into the window ---------------------------- */

/// A scaled rectangle, a rectangle at another place, and a 4x format the
/// window does not have each give `GL_INVALID_OPERATION` and leave the window
/// as it was (here: red from a first, legal resolve).
#[test]
fn an_invalid_resolve_into_the_window_changes_nothing() {
    on_gc7000(|| {
        let fbo = drawn_red_4x();
        assert_eq!(blit_to_window(fbo.fb, FULL, FULL), GL_NO_ERROR);
        let red = window_block();

        /* scaled: the destination is twice the source */
        assert_eq!(
            blit_to_window(fbo.fb, FULL, [0, 0, 2 * SIZE as GLint, 2 * SIZE as GLint]),
            GL_INVALID_OPERATION,
            "scaled"
        );
        assert_eq!(window_block(), red, "scaled: the window is unchanged");

        /* scaled the other way, and mirrored */
        assert_eq!(
            blit_to_window(fbo.fb, FULL, [0, 0, SIZE as GLint / 2, SIZE as GLint / 2]),
            GL_INVALID_OPERATION,
            "shrunk"
        );
        assert_eq!(
            blit_to_window(fbo.fb, FULL, [SIZE as GLint, 0, 0, SIZE as GLint]),
            GL_INVALID_OPERATION,
            "mirrored"
        );
        assert_eq!(window_block(), red, "shrunk, mirrored: the window is unchanged");

        /* mismatched: the same size at another place */
        assert_eq!(blit_to_window(fbo.fb, [0, 0, 8, 8], [8, 8, 16, 16]), GL_INVALID_OPERATION, "moved");
        assert_eq!(window_block(), red, "moved: the window is unchanged");

        /* mismatched format: an RGB565 4x FBO into the RGBA8 window */
        let rgb565 = framebuffer_of(4, GL_RGB565, None).expect("a 4x RGB565 FBO");
        assert_eq!(blit_to_window(rgb565.fb, FULL, FULL), GL_INVALID_OPERATION, "format");
        assert_eq!(window_block(), red, "format: the window is unchanged");

        /* and the legal blit still works after the errors */
        assert_eq!(blit_to_window(fbo.fb, FULL, FULL), GL_NO_ERROR);
        assert_eq!(window_block(), red);
    });
}

/* ---- (c) the window into a single-sample FBO ----------------------------------------- */

/// A blit from the window into a 1x FBO is a plain copy, as before the 4x
/// FBOs: no error, and the RS does not downsample (the window is single
/// sample here), the same rectangle or scaled.
#[test]
fn a_window_blit_into_a_1x_fbo_is_a_plain_copy() {
    on_gc7000(|| {
        let ms = drawn_red_4x();
        assert_eq!(blit_to_window(ms.fb, FULL, FULL), GL_NO_ERROR);
        let one = framebuffer(0, None).expect("a single-sample FBO");
        let m = kicked();
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, one.fb);
        }
        clear_errors();
        let n = SIZE as GLint;
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
        assert_eq!(err(), GL_NO_ERROR, "same rectangle");
        // SAFETY: a plain GL call.
        unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, one.fb) };
        assert!(near(pixel(3), RED8), "the copy holds the window's red: {:?}", pixel(3));
        assert!(!downsamples(&kicks_since(m)), "a single-sample read makes no 4x resolve");
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
            glBlitFramebuffer(0, 0, n, n, 0, 0, n / 2, n / 2, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        }
        assert_eq!(err(), GL_NO_ERROR, "a scaled copy of a single-sample window is legal");
    });
}
