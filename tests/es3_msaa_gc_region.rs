// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits of a sub-rectangle of a 4x framebuffer object of the GC7000UL
//! (i.MX8MP) into a single-sample framebuffer, through the GL API into the
//! Vivante back end, on the host (item gc-msaa-region-tests). The source and
//! destination rectangles are equal and cover only part of the surface.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x
//! renderbuffer's own supertiled samples takes the next queued [`Layer`], and
//! the blit is the resolve: the RS 2x2 downsample averages the window of the
//! blitted rectangle (`vivante::ms_colour::window`) out of those samples into
//! a temporary, and the GL core copies the rectangle out of that. Nothing is
//! resolved with the draw. A single-sample draw (a 1x FBO) is not modelled:
//! such a target is checked by what the back end was given (`samples`, target
//! address, identity), by the kicks (no 4x draw, no RS resolve into it) and
//! by its storage staying what it was.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_region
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
use yakogl::backend::GLES_SURF_RGBA8888;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::vivante::ms_colour;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the region tests ----------------------------------------------------------- */

/// The resolve engine's window for the blit of `[x0, x1) x [y0, y1)`: the
/// rectangle with its origin moved back to a super-tile's corner and its far
/// edges moved out to the RS's 16 x 4 pixels (`ms_colour::window`).
fn window_of(x0: i32, y0: i32, x1: i32, y1: i32) -> ms_colour::Rect {
    let l = ms_colour::layout_of(SIZE, SIZE, GLES_SURF_RGBA8888).expect("a layout of samples");
    let r = ms_colour::Rect { x: x0 as u32, y: y0 as u32, w: (x1 - x0) as u32, h: (y1 - y0) as u32 };
    ms_colour::window(&l, r).expect("a window")
}

/// The blit makes the one resolve, and the draw none: its window is that of
/// the rectangle in samples (RS_WINDOW_SIZE), not the whole surface; the
/// destination is a temporary of exactly the window (its stride the window's
/// row, its address aligned, never the renderbuffer's or the destination's
/// storage); the source is the renderbuffer's own storage at the window's
/// corner, read at the stride of its samples (256 bytes: 2 * SIZE samples
/// padded to 64, supertiled).
fn pin_rectangle_window(rs: &[(u32, u32, u32, u32, u32)], own: u64, win: ms_colour::Rect, what: &str) {
    assert_eq!(rs.len(), 1, "{what}: one resolve, the blit's, none for the draw: {rs:x?}");
    let (src, dst, sstride, dstride, window) = rs[0];
    assert_eq!(window, (2 * win.h) << 16 | (2 * win.w), "{what}: the rectangle's window, in samples");
    assert_eq!(dstride, win.w * 4, "{what}: destination stride is a row of the window");
    assert_eq!((sstride & 0x00ff_ffff) >> 2, 256, "{what}: source stride: the row of samples, padded to 64");
    assert_eq!(dst % 64, 0, "{what}: the temporary is aligned");
    assert_eq!((win.x, win.y), (0, 0), "{what}: a {SIZE}x{SIZE} image is one super-tile");
    assert_eq!(u64::from(src), own, "{what}: the source is the renderbuffer's own samples");
    assert!(!allocation_live(u64::from(dst)), "{what}: the temporary is freed");
}

fn run_region(x0: i32, y0: i32, x1: i32, y1: i32, what: &str) {
    on_gc7000(|| {
        let a = patterned();
        let own = samples_of(a.colour);
        assert_eq!(resolves(), 0, "{what}: nothing is resolved with the draw");
        let mark = kicked();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(x0, y0, x1, y1), GL_NO_ERROR, "{what}");
        let px = dump(&dst);
        check_region(&px, x0 as u32, y0 as u32, x1 as u32, y1 as u32, what);
        let rs = resolve_words(mark);
        pin_rectangle_window(&rs, own, window_of(x0, y0, x1, y1), what);
        assert_ne!(u64::from(rs[0].1), rb_gpu(a.colour), "{what}: never into the samples");
    });
}

#[test]
fn inner_rectangle() {
    run_region(4, 4, 12, 8, "inner");
}

#[test]
fn right_and_top_edges() {
    run_region(10, 9, 16, 16, "right/top");
}

#[test]
fn odd_sized_rectangle() {
    run_region(3, 5, 10, 12, "odd");
}

#[test]
fn two_regions_one_after_another() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(1, 1, 6, 5), GL_NO_ERROR);
        let px = dump(&dst);
        check_region(&px, 1, 1, 6, 5, "first");
        bind(a.fb);
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        assert_eq!(blit_rect(9, 7, 15, 14), GL_NO_ERROR);
        let px = dump(&dst);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let first = (1..6).contains(&x) && (1..5).contains(&y);
                let second = (9..15).contains(&x) && (7..14).contains(&y);
                let want = if first || second { pat(x, y) } else { GREEN_PX };
                let got = px[(y * SIZE + x) as usize];
                assert!(near(got, want), "pixel ({x}, {y}) got {got:?}, want {want:?}");
            }
        }
    });
}

/// A blit of a sub-rectangle resolves only that rectangle's window: the RS
/// does no work for the rows the window does not reach. The window is the
/// rectangle moved out to the RS's alignment (a super-tile's corner, 16 x 4
/// pixels), so an 8x4 rectangle at (4, 4) costs 16x8 pixels, not the 16x16
/// surface; and a second blit of another rectangle makes a resolve of its own.
#[test]
fn the_resolve_window_is_the_rectangle() {
    on_gc7000(|| {
        let a = patterned();
        let own = samples_of(a.colour);
        let mark = kicked();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(4, 4, 12, 8), GL_NO_ERROR);
        let _ = dump(&dst);
        let rs = resolve_words(mark);
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0].4, (2 * 8) << 16 | (2 * 16), "window of the 8x4 rectangle at (4, 4): 16x8 pixels, in samples");
        assert!(rs[0].4 != (2 * SIZE) << 16 | (2 * SIZE), "not the whole surface");
        pin_rectangle_window(&rs, own, window_of(4, 4, 12, 8), "8x4");

        /* the next blit resolves again, its own window */
        let mark = kicked();
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        assert_eq!(blit_rect(0, 0, 16, 2), GL_NO_ERROR);
        let rs = resolve_words(mark);
        pin_rectangle_window(&rs, own, window_of(0, 0, 16, 2), "16x2");
        assert_eq!(rs[0].4, (2 * 4) << 16 | (2 * 16), "16x4 pixels");
    });
}
