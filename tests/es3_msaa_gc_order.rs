// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Interleaved draws and resolves on one 4x framebuffer object of the GC7000UL
//! (i.MX8MP), through the GL API into the Vivante back end, on the host (item
//! gc-msaa-order-tests). Colour only.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x supertiled
//! scratch takes the next queued [`Layer`], an RS 2x2 downsample averages the
//! samples into the renderbuffer's storage and the GL core's resolve blit reads
//! that back. A single-sample draw (a 1x FBO) is not modelled:
//! such a target is checked by what the back end was given (`samples`, target
//! address, identity), by the kicks (no 4x scratch draw, no RS resolve
//! into it) and by its storage staying what it was.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_order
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
#![allow(dead_code, unused_imports)]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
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

/* ---- the switch tests --------------------------------------------------------- */

const GREEN8: [u8; 4] = [0, 255, 0, 255];

/* ---- the order tests ----------------------------------------------------------- */

/// Pixels (3, 8), (8, 8) and (13, 8) of the bound read framebuffer.
fn row() -> [[u8; 4]; 3] {
    [pixel(3), pixel(8), pixel(13)]
}

/// Resolve `a` into a fresh 1x target and read its row.
fn resolved(a: &Fbo) -> [[u8; 4]; 3] {
    let (e, _dst) = resolve_blit(a, GL_COLOR_BUFFER_BIT);
    assert_eq!(e, GL_NO_ERROR);
    row()
}

/// Red over the whole target, then a green quad over the right half (from
/// pixel 8's edge), the two resolves between and after: the second shows red
/// on the left and green on the right, so the samples survive a resolve.
#[test]
fn samples_survive_a_resolve() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let d = ms_draws();
        expect_layers([all(BLACK8), all(RED8)]);
        clear(BLACK);
        assert_eq!(draw(RED).samples, 4);
        let first = resolved(&a);
        assert_eq!(first, [RED8; 3], "all red after the first resolve");
        bind(a.fb);
        expect_layers([right_half_edge(GREEN8)]);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, GREEN).samples, 4);
        let second = resolved(&a);
        assert_eq!(second[0], RED8, "left stays red");
        assert_eq!(second[2], GREEN8, "right is green");
        let mid = [128, 128, 0, 255];
        assert!(near(second[1], mid), "pixel 8 is half of each: {:?}", second[1]);
        assert_eq!(ms_draws_since(d).len(), 3, "the clear and the first draw, then one more: no reload");
    });
}

/// Two resolves with no draw between give the same pixels.
#[test]
fn two_resolves_without_a_draw_agree() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, RED).samples, 4);
        let one = resolved(&a);
        bind(a.fb);
        let two = resolved(&a);
        assert_eq!(one, two);
        assert_eq!(one[0], RED8);
        assert_eq!(one[2], BLACK8);
        assert_eq!(ms_draws_since(d).len(), 2, "the resolves are not draws");
    });
}

/// Clear, draw, then resolve into two different 1x targets: both equal.
#[test]
fn two_targets_get_the_same_resolve() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        expect_layers([all(BLACK8), left_half_edge(BLUE8)]);
        clear(BLACK);
        assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, BLUE).samples, 4);
        let (e1, d1) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e1, GL_NO_ERROR);
        let r1 = row();
        let (e2, d2) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e2, GL_NO_ERROR);
        let r2 = row();
        assert_ne!(d1.fb, d2.fb);
        assert_eq!(r1, r2);
        assert_eq!(r1[0], BLUE8);
        assert_eq!(r1[2], BLACK8);
    });
}

/// A draw into an unrelated 1x FBO between the 4x draw and its resolve leaves
/// the 4x samples and the resolve untouched, and the 1x target is not written
/// by the resolve (its storage is not modelled).
#[test]
fn an_unrelated_1x_draw_between_does_not_disturb_the_resolve() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, one.fb) };
        /* a 1x draw is not modelled: its storage stays as it was */
        let before = row();
        bind(a.fb);
        let d = ms_draws();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        assert_eq!(draw_left_of(HALF_EDGE_X, 0.5, RED).samples, 4);
        bind(one.fb);
        let s = draw(GREEN);
        assert_eq!(s.samples, 1, "single-sampled, no layer taken");
        bind(a.fb);
        let r = resolved(&a);
        assert_eq!(r[0], RED8);
        assert_eq!(r[2], BLACK8);
        assert!(near(r[1], [128, 0, 0, 255]), "{:?}", r[1]);
        assert_eq!(ms_draws_since(d).len(), 2, "the 1x draw is not a scratch draw");
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, one.fb) };
        assert_eq!(row(), before, "the resolve does not write the 1x target");
    });
}

/// A draw after a resolve, then a second resolve into the same target: it
/// shows the new draw over the old samples (draw, resolve, draw, resolve,
/// draw, resolve each add to the same samples).
#[test]
fn draw_resolve_cycles_accumulate() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        draw_left_of(HALF_EDGE_X, 0.5, RED);
        let r1 = resolved(&a);
        assert_eq!((r1[0], r1[2]), (RED8, BLACK8));
        bind(a.fb);
        expect_layers([right_half_edge(GREEN8)]);
        draw_quad(HALF_EDGE_X, 1.0, 0.5, GREEN);
        let r2 = resolved(&a);
        assert_eq!((r2[0], r2[2]), (RED8, GREEN8));
        bind(a.fb);
        expect_layers([left_half_edge(BLUE8)]);
        draw_left_of(HALF_EDGE_X, 0.5, BLUE);
        let r3 = resolved(&a);
        assert_eq!((r3[0], r3[2]), (BLUE8, GREEN8));
    });
}
