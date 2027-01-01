// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits of a sub-rectangle of a 4x framebuffer object of the GC7000UL
//! (i.MX8MP) into a single-sample framebuffer, through the GL API into the
//! Vivante back end, on the host (item gc-msaa-region-tests). The source and
//! destination rectangles are equal and cover only part of the surface.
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
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the region tests ----------------------------------------------------------- */

/// Today's behaviour: the RS resolve is queued with the draw, for the whole
/// target, and the GL core copies the blit's rectangle out of the resolved
/// storage. One resolve, window 2*SIZE x 2*SIZE samples (RS_WINDOW_SIZE), the
/// destination stride a whole row (SIZE * 4 bytes), the destination at the
/// storage's base (aligned, never offset by the rectangle), the source stride
/// that of the 4x scratch (256 bytes: 2 * SIZE samples padded to 64, supertiled). The addresses are
/// the storage's and the scratch's: the rectangle moves neither.
fn pin_whole_surface(rs: &[(u32, u32, u32, u32, u32)], what: &str) {
    assert_eq!(rs.len(), 1, "{what}: one resolve for the draw, none for the blit: {rs:x?}");
    let (src, dst, sstride, dstride, win) = rs[0];
    assert_eq!(win, (2 * SIZE) << 16 | (2 * SIZE), "{what}: whole-surface window");
    assert_eq!(dstride, SIZE * 4, "{what}: destination stride is a whole row");
    assert_eq!((sstride & 0x00ff_ffff) >> 2, 256, "{what}: source stride: the 4x scratch row, padded to 64 samples");
    assert_eq!(dst % 64, 0, "{what}: destination is the storage base, not offset by the rectangle");
    assert_eq!(src % 64, 0, "{what}: source is the scratch base");
}

fn run_region(x0: i32, y0: i32, x1: i32, y1: i32, what: &str) {
    on_gc7000(|| {
        let mark = kicked();
        let a = patterned();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(x0, y0, x1, y1), GL_NO_ERROR, "{what}");
        let px = dump(&dst);
        check_region(&px, x0 as u32, y0 as u32, x1 as u32, y1 as u32, what);
        let rs = resolve_words(mark);
        pin_whole_surface(&rs, what);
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

/// Expected result, not today's: a blit of a sub-rectangle resolves only that
/// rectangle (RS window of the rectangle in samples, destination address and
/// stride matching it, see docs/notes/gc-msaa-addresses.md), so the RS does no
/// work for pixels the blit does not copy. Today the window is the whole surface.
#[test]
#[ignore = "defect: the RS resolve covers the whole 4x surface for every rectangle blit; only the GL core copy is clipped"]
fn the_resolve_window_is_the_rectangle() {
    on_gc7000(|| {
        let mark = kicked();
        let a = patterned();
        let dst = green_dst(&a);
        assert_eq!(blit_rect(4, 4, 12, 8), GL_NO_ERROR);
        let _ = dump(&dst);
        let rs = resolve_words(mark);
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0].4, (2 * 4) << 16 | (2 * 8), "window of the 8x4 rectangle in samples");
    });
}
