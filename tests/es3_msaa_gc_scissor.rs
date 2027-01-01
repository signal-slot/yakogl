// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits from a 4x framebuffer object of the GC7000UL (i.MX8MP) into a
//! single-sample framebuffer with the scissor test on, through the GL API into
//! the Vivante back end, on the host (item gc-msaa-scissor-tests). ES 3.0
//! (4.3.3): glBlitFramebuffer obeys the scissor test; only pixels inside the
//! scissor box are written. The rig is that of `tests/es3_msaa_gc_region.rs`.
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
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_scissor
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
use yakogl::gl::state::*;
use yakogl::gl::types::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the scissor tests ---------------------------------------------------------- */

fn scissor(x: i32, y: i32, w: i32, h: i32) {
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(x, y, w, h);
    }
}

fn scissor_off() {
    // SAFETY: a plain GL call.
    unsafe { glDisable(GL_SCISSOR_TEST) };
}

/// Pixels inside `[x0, x1) x [y0, y1)` are the pattern, the others stay green.
fn check(a_blit: GLenum, px: &[[u8; 4]], r: (u32, u32, u32, u32), what: &str) {
    assert_eq!(a_blit, GL_NO_ERROR, "{what}: GL error");
    check_region(px, r.0, r.1, r.2, r.3, what);
}

/// (1) A scissor box inside the destination rectangle clips the resolve.
#[test]
fn scissor_inside_destination() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        scissor(4, 3, 6, 5);
        let e = blit_rect(0, 0, 16, 16);
        scissor_off();
        let px = dump(&dst);
        check(e, &px, (4, 3, 10, 8), "inner scissor");
    });
}

/// (1) The same with a source/destination sub-rectangle partly outside the box.
#[test]
fn scissor_clips_sub_rectangle() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        scissor(6, 6, 8, 8);
        let e = blit_rect(2, 2, 10, 10);
        scissor_off();
        let px = dump(&dst);
        check(e, &px, (6, 6, 10, 10), "rect and scissor intersect");
    });
}

/// (2) A scissor box over the whole destination changes nothing.
#[test]
fn full_scissor_equals_none() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        scissor(0, 0, SIZE as i32, SIZE as i32);
        let e = blit_rect(0, 0, 16, 16);
        scissor_off();
        let px = dump(&dst);
        check(e, &px, (0, 0, 16, 16), "full scissor");
    });
}

/// (3) A scissor box that misses the destination writes nothing, no error.
#[test]
fn disjoint_scissor_writes_nothing() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        scissor(20, 20, 4, 4);
        let e = blit_rect(0, 0, 16, 16);
        scissor_off();
        let px = dump(&dst);
        check(e, &px, (0, 0, 0, 0), "disjoint scissor");
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glIsEnabled(GL_SCISSOR_TEST) }, 0);
    });
}

/// (3) A zero-sized box also writes nothing.
#[test]
fn empty_scissor_writes_nothing() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        scissor(5, 5, 0, 0);
        let e = blit_rect(0, 0, 16, 16);
        scissor_off();
        let px = dump(&dst);
        check(e, &px, (0, 0, 0, 0), "empty scissor");
    });
}

/// (4) After glDisable the next resolve writes the whole rectangle.
#[test]
fn disable_restores_full_resolve() {
    on_gc7000(|| {
        let a = patterned();
        let dst = green_dst(&a);
        scissor(4, 4, 4, 4);
        let e = blit_rect(0, 0, 16, 16);
        let px = dump(&dst);
        check(e, &px, (4, 4, 8, 8), "scissored");
        scissor_off();
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        }
        let e = blit_rect(0, 0, 16, 16);
        let px = dump(&dst);
        check(e, &px, (0, 0, 16, 16), "after disable");
    });
}
