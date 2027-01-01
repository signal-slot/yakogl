// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits that ES 3.0 refuses, from a 4x framebuffer object of the
//! GC7000UL (i.MX8MP), through the GL API into the real Vivante back end, on
//! the host (item gc-msaa-blit-errors-tests). For each refused blit the test
//! asserts the GL error, that no RS/BLT resolve and no 4x draw reached the
//! back end after the blit, and that the destination is unchanged (sentinel).
//! A valid resolve right after the errors must still work.
//!
//! HOST-ONLY: nothing here ran on a board; the GPU is a model.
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
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_blit_errors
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
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/* ---- the blit-error tests ------------------------------------------------------- */

/// A 4x FBO with a depth/stencil renderbuffer, drawn once.
fn patterned_ds() -> Fbo {
    let a = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).unwrap();
    expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))]);
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    a
}

/// A framebuffer over a `SIZE` x `SIZE` RGBA8 texture uploaded all `GREEN_PX`,
/// plus a depth/stencil renderbuffer when `ds`.
fn green_fbo(ds: bool) -> Fbo {
    let (mut fb, mut tex) = (0, 0);
    let green: Vec<u8> = (0..SIZE * SIZE).flat_map(|_| GREEN_PX).collect();
    // SAFETY: plain GL calls; `green` outlives the upload.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8 as GLint,
            SIZE as GLsizei,
            SIZE as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            green.as_ptr() as *const c_void,
        );
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    }
    let mut depth = None;
    if ds {
        let (e, rb) = storage(0, GL_DEPTH24_STENCIL8);
        assert_eq!(e, GL_NO_ERROR);
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb) };
        depth = Some(rb);
    }
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(err(), GL_NO_ERROR);
    Fbo { fb, colour: tex, depth }
}

fn bind_rw(read: GLuint, draw: GLuint) {
    // SAFETY: framebuffers this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
    }
}

/// Every pixel of `fb` (row `y` at `[y * SIZE ..]`); leaves `fb` bound.
fn dump(fb: GLuint) -> Vec<[u8; 4]> {
    bind(fb);
    let n = SIZE as usize;
    let mut v = vec![0xeeu8; n * n * 4];
    // SAFETY: room for the whole target.
    unsafe { glReadPixels(0, 0, n as GLsizei, n as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR);
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

/// Does any write of the streams since `mark` kick the RS (a resolve or a
/// blit by the RS/BLT engine)?
fn rs_kicks(w: &[(u32, u32)]) -> usize {
    w.iter().filter(|(r, _)| *r == GC_RS_KICKER).count()
}

/// Blit `src` rectangle to `dst` rectangle with `mask` and `filter` from `a`
/// into `d`; assert `want` as the GL error, no RS kick, no 4x draw, and (when
/// `sentinel`) the destination pixels unchanged.
#[allow(clippy::too_many_arguments)]
fn refused(
    a: &Fbo,
    d: &Fbo,
    s: [i32; 4],
    t: [i32; 4],
    mask: GLbitfield,
    filter: GLenum,
    want: GLenum,
    sentinel: bool,
    what: &str,
) {
    let before = sentinel.then(|| dump(d.fb));
    bind_rw(a.fb, d.fb);
    let (mark, draws) = (kicked(), ms_draws());
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(s[0], s[1], s[2], s[3], t[0], t[1], t[2], t[3], mask, filter) };
    assert_eq!(err(), want, "{what}: GL error");
    let w = kicks_since(mark);
    assert_eq!(rs_kicks(&w), 0, "{what}: an RS/BLT resolve was submitted");
    assert!(!downsamples(&w), "{what}: a downsample was submitted");
    assert_eq!(ms_draws(), draws, "{what}: a 4x draw was submitted");
    if let Some(before) = before {
        assert_eq!(dump(d.fb), before, "{what}: the destination changed");
    }
    bind_rw(a.fb, d.fb);
}

const N: i32 = SIZE as i32;

/// The valid resolve: the whole pattern lands in a green destination.
fn valid_resolve(a: &Fbo, d: &Fbo) {
    bind_rw(a.fb, d.fb);
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, N, N, 0, 0, N, N, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    assert_eq!(err(), GL_NO_ERROR, "the valid resolve");
    let px = dump(d.fb);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (got, want) = (px[(y * SIZE + x) as usize], pat(x, y));
            assert!(near(got, want), "valid resolve: pixel ({x}, {y}) got {got:?}, want {want:?}");
        }
    }
}

#[test]
fn scaled_resolve() {
    on_gc7000(|| {
        let a = patterned();
        let d = green_fbo(false);
        refused(
            &a,
            &d,
            [0, 0, N, N],
            [0, 0, N / 2, N / 2],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "scaled down",
        );
        refused(
            &a,
            &d,
            [0, 0, N / 2, N / 2],
            [0, 0, N, N],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "scaled up",
        );
        valid_resolve(&a, &d);
    });
}

#[test]
fn differing_rectangles() {
    on_gc7000(|| {
        let a = patterned();
        let d = green_fbo(false);
        refused(
            &a,
            &d,
            [0, 0, 8, 8],
            [4, 4, 12, 12],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "offset",
        );
        refused(
            &a,
            &d,
            [0, 0, 8, 8],
            [0, 0, 8, 9],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "height",
        );
        valid_resolve(&a, &d);
    });
}

#[test]
fn format_mismatch_rgba8_into_rgb565() {
    on_gc7000(|| {
        let a = patterned();
        let d = framebuffer_of(0, GL_RGB565, None).expect("an RGB565 target");
        refused(
            &a,
            &d,
            [0, 0, N, N],
            [0, 0, N, N],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            true,
            "rgb565",
        );
        let g = green_fbo(false);
        valid_resolve(&a, &g);
    });
}

#[test]
fn multisample_destination() {
    on_gc7000(|| {
        let a = patterned();
        let d = framebuffer(4, None).unwrap();
        refused(
            &a,
            &d,
            [0, 0, N, N],
            [0, 0, N, N],
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            GL_INVALID_OPERATION,
            false,
            "4x destination",
        );
        let g = green_fbo(false);
        valid_resolve(&a, &g);
    });
}

#[test]
fn depth_stencil_resolve_with_linear() {
    on_gc7000(|| {
        let a = patterned_ds();
        let d = green_fbo(true);
        for (mask, what) in [
            (GL_DEPTH_BUFFER_BIT, "depth"),
            (GL_STENCIL_BUFFER_BIT, "stencil"),
            (GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT, "all"),
        ] {
            refused(&a, &d, [0, 0, N, N], [0, 0, N, N], mask, GL_LINEAR, GL_INVALID_OPERATION, true, what);
        }
        valid_resolve(&a, &d);
    });
}
