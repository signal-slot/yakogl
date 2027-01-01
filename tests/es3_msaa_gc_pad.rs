// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x RGBA8 renderbuffer FBOs of the sizes dEQP draws at (119x131, 40x40) and
//! of the corner sizes (1x1, 17x5) on the GC7000UL (i.MX8MP), through the GL
//! API into the Vivante back end, on the host (item gc-pad-tests).
//!
//! gc-msaa-pad removed the limit that refused a 4x FBO whose width was not a
//! multiple of 16 or whose height was not a multiple of 4: the job ends in
//! the RS's 2x2 downsample over the padded rectangle
//! (`msaa_hw::gc::rs_resolve_extent`) into a temporary, and
//! `copy_resolved_rect` moves exactly `w` x `h` pixels into the storage.
//! `tests/es3_msaa_gc.rs` pins 119x131 and 40x40 at the job end; this file
//! goes on to the resolve blit into a single-sample FBO of the same size:
//!
//! * the pixels `glReadPixels` returns, the last column and the last row
//!   (the pixels next to the RS window's padding) included;
//! * the destination's whole allocation, filled with a guard pattern first:
//!   not one byte outside the blitted rectangle changes (the odd width's
//!   pitch column and the bytes past the last row included). The allocation
//!   is owned tiled storage (`vivante::owned`), read as one TILED level,
//!   as the draw into it says;
//! * a sub-rectangle with an unaligned origin, and one that runs to the
//!   target's far corner.
//!
//! The stand-in OSAL and the GPU model are those of
//! `tests/common/gc_msaa_model.rs`; the model writes
//! garbage into the scratch's padding (`Platform::pad_garbage`), which must
//! reach nothing. The kick is not executed on the host: how the hardware
//! averages and which sample pattern it uses is a board fact (note (f3)).
//!
//! Every test takes the lock: the online compiler's store is one static.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_pad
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

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::owned;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}
fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// Use a program writing the constant `rgba`.
fn colour_program(rgba: [f32; 4]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:?}, {:?}, {:?}, {:?}); }}\n",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, SIZE, SIZE)`
/// on a fresh renderbuffer, and the renderbuffer.

/* ---- the cases -------------------------------------------------------------- */

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const RED8: [u8; 4] = [255, 0, 0, 255];
const BLUE8: [u8; 4] = [0, 0, 255, 255];
const BLACK8: [u8; 4] = [0, 0, 0, 255];
/// What a test fills the destination's whole allocation with before the
/// blit: the bytes outside the blitted rectangle must keep it.
const SENTINEL: u8 = 0x5a;
/// What the model writes into the padding of a 4x scratch.
const GARBAGE8: [u8; 4] = [0x11, 0x22, 0x33, 0x44];

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

/// A bound `w` x `h` framebuffer with a `samples` RGBA8 colour renderbuffer.
fn framebuffer_sized(samples: GLsizei, w: u32, h: u32) -> GLuint {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples}");
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE, "{w}x{h}");
    let mut got = -1;
    // SAFETY: one value.
    unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut got) };
    assert_eq!(got, samples, "{w}x{h}: the renderbuffer keeps its real count");
    fb
}

/// Draw the whole-target quad in the bound framebuffer; what the back end
/// got for it. The job is not finished.
fn draw_whole(w: u32, h: u32, rgba: [f32; 4]) -> Seen {
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish the caller makes
    // (the attribute pointer is read at the draw).
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned();
    s.expect("the draw reached the back end")
}

/// The resolved pixel `(x, y)`, as GL R,G,B,A: blue in the last column and
/// the last row (the RS window's padding begins right after them), red left
/// of pixel 10, pixel 10 half red, black elsewhere.
fn expected(w: u32, h: u32, x: u32, y: u32) -> [u8; 4] {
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

/// The samples the PE writes for [`expected`] over a black clear: pixel 10's
/// left two samples (sample column 20) red, its right two untouched.
fn pattern(w: u32, h: u32) -> Layer {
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

/// Where a single-sampled `w` x `h` RGBA8 colour renderbuffer's pixels lie in
/// its storage, as the draw `t` into it was told (`GlesDraw::target_tiled`,
/// `target_pitch`): the layout, its row in bytes and the storage's bytes.
/// It is one TILED level of `vivante::owned`; anything else fails.
fn storage_of(t: &Seen, (w, h): (u32, u32)) -> (Layout, u32, u32) {
    let packed = (w + 1) & !1;
    let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, w, h, 1, 1).expect("an owned layout");
    let (layout, stride, bytes) = (Layout::Tiled, l.level[0].pitch, l.bytes);
    let row = if t.pitch == 0 { packed } else { t.pitch };
    assert_eq!((t.tiled, row * 4), (layout == Layout::Tiled, stride), "{w}x{h}: the draw's layout and row");
    (layout, stride, bytes)
}

/// The bytes of an allocation that are not what they must be, as (offset in
/// the allocation, the pixel whose byte it is, got, want), the first 8. The
/// `w` x `h` image starts `start` bytes in, laid out by `layout` at `stride`;
/// `want` gives a pixel's bytes as they lie, `None` for one that must keep
/// [`SENTINEL`], as must every byte that is no pixel's (padding included).
#[allow(clippy::type_complexity)]
fn wrong_bytes(
    all: &[u8],
    start: usize,
    (layout, stride): (Layout, u32),
    (w, h): (u32, u32),
    want: impl Fn(u32, u32) -> Option<[u8; 4]>,
) -> Vec<(usize, Option<(u32, u32)>, u8, u8)> {
    let mut must = vec![(None, SENTINEL); all.len()];
    for y in 0..h {
        for x in 0..w {
            let at = start + layout::offset(layout, x, y, 4, stride);
            for (m, v) in must[at..at + 4].iter_mut().zip(want(x, y).unwrap_or([SENTINEL; 4])) {
                assert!(m.0.is_none(), "two pixels share a byte");
                *m = (Some((x, y)), v);
            }
        }
    }
    let bytes = all.iter().zip(must).enumerate();
    bytes.filter(|(_, (b, m))| b.abs_diff(m.1) > 1).map(|(i, (b, m))| (i, m.0, *b, m.1)).take(8).collect()
}

/// A `w` x `h` 4x FBO, drawn (a black clear, then [`pattern`] over it) and
/// resolved with `glBlitFramebuffer(rect)` into a single-sample FBO of the
/// same size whose allocation was filled with [`SENTINEL`]: the pixels read
/// back and every byte of the allocation are checked. `rect` is
/// `(x0, y0, x1, y1)`, the same on both sides.
fn pad_case(w: u32, h: u32, rect: (u32, u32, u32, u32)) {
    use yakogl::msaa_hw::gc::rs_resolvable;
    assert_eq!(rs_resolvable(w, h), w % 16 == 0 && h % 4 == 0);
    on_gc7000(|| {
        with_platform(|p| {
            p.extent = Some((w, h));
            p.pad_garbage = Some(GARBAGE8);
        });
        let src = framebuffer_sized(4, w, h);
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        expect_layers([all(BLACK8), pattern(w, h)]);
        /* the layers are taken at the finish inside draw_whole */
        let s = draw_whole(w, h, RED);
        assert_eq!((s.samples, s.targets.len(), s.size), (4, 1, (w, h)), "{w}x{h} keeps 4 samples");
        with_platform(|p| {
            assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
            assert!(p.layers.is_empty(), "{} queued 4x draws were not made", p.layers.len());
        });

        /* the destination: a draw tells where its storage is; the allocation
         * is filled with the guard pattern afterwards */
        let dst = framebuffer_sized(0, w, h);
        let t = draw_whole(w, h, GREEN);
        assert_eq!(t.samples, 1);
        let target = t.targets[0].0;
        let (base, len) = with_platform(|p| {
            let (&base, a) = p.allocs.range_mut(..=target).next_back().expect("the storage's allocation");
            // SAFETY: the allocation's own bytes.
            let all = unsafe { core::slice::from_raw_parts_mut(a.as_mut_ptr() as *mut u8, a.len() * 8) };
            all.fill(SENTINEL);
            (base, all.len())
        });
        let (layout, stride, bytes_held) = storage_of(&t, (w, h));
        assert!(target - base + u64::from(bytes_held) <= len as u64, "the storage fits its allocation");

        let (x0, y0, x1, y1) = rect;
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glBlitFramebuffer(
                x0 as GLint,
                y0 as GLint,
                x1 as GLint,
                y1 as GLint,
                x0 as GLint,
                y0 as GLint,
                x1 as GLint,
                y1 as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
        }
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} blit {rect:?}");
        let inside = |x: u32, y: u32| (x0..x1).contains(&x) && (y0..y1).contains(&y);

        /* the pixels, the last column and row included */
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: room for w x h RGBA8 pixels.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                let want = if inside(x, y) { expected(w, h, x, y) } else { [SENTINEL; 4] };
                assert!(near(got, want), "{w}x{h} blit {rect:?} pixel ({x}, {y}): {got:?}, want {want:?}");
            }
        }

        /* the allocation: the rectangle, and not a byte else */
        let all = with_platform(|p| bytes(p, base, len).to_vec());
        let wrong = wrong_bytes(&all, (target - base) as usize, (layout, stride), (w, h), |x, y| {
            let [r, g, b, a] = expected(w, h, x, y);
            inside(x, y).then_some([b, g, r, a])
        });
        assert!(wrong.is_empty(), "{w}x{h} blit {rect:?}: (offset, pixel, got, want) {wrong:?}");
    });
}

/// The whole target, an inner rectangle with an unaligned origin, and one
/// from an unaligned origin to the far corner.
fn pad_size(w: u32, h: u32) {
    pad_case(w, h, (0, 0, w, h));
    if w >= 4 && h >= 3 {
        pad_case(w, h, (3, 1, w - 1, h - 1));
        pad_case(w, h, (3, 1, w, h));
    }
}

/// dEQP fbo.msaa's size: neither axis aligned.
#[test]
fn a_119x131_4x_fbo_resolves_into_a_1x_fbo() {
    pad_size(119, 131);
}

/// dEQP renderbuffer_resize's size: the height aligned, the width not.
#[test]
fn a_40x40_4x_fbo_resolves_into_a_1x_fbo() {
    pad_size(40, 40);
}

/// The smallest target: one pixel, all of it the last column and row.
#[test]
fn a_1x1_4x_fbo_resolves_into_a_1x_fbo() {
    pad_size(1, 1);
}

/// An odd width and a height of 5: the storage's pitch has a pad column.
#[test]
fn a_17x5_4x_fbo_resolves_into_a_1x_fbo() {
    pad_size(17, 5);
}
